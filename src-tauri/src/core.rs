//! The HQ core: config, live conversations, and one `call(cmd, args)` entry
//! point. The Tauri app and the hq-dev bridge both route the UI through this,
//! so the browser QA exercises the exact same code as the real window.

use crate::bridge::{self, Conversation, Decision, Event, SpawnOpts};
use crate::{attach, devprojects, dictate, fitness, notch, paths, phone, profiles, projects, sessions, ustabs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub default_cwd: String,
    pub recent_cwds: Vec<String>,
    /// "" = the default model from Claude Code settings.
    pub model: String,
    pub claude_path: String,
    /// "auto" (routine work runs, risky actions get stopped) or
    /// "ask" (a card for everything that isn't pre-allowed).
    pub approvals: String,
    pub include_temp: bool,
    /// Preferred global hotkey; empty = probe the built-in list.
    pub hotkey: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            default_cwd: paths::default_cwd().display().to_string(),
            recent_cwds: vec![],
            model: String::new(),
            claude_path: bridge::default_claude_path().display().to_string(),
            approvals: "auto".into(),
            include_temp: false,
            hotkey: String::new(),
        }
    }
}

/// Told to every HQ conversation, so long jobs run to the end instead of stopping to check in.
const HQ_PROMPT: &str = "You are running inside HQ, the user's desktop app for talking to Claude. They read your replies live (sometimes from their phone), can send more messages while you work (treat those as additions, not a restart), and often walk away while you run.\n\
- When a request takes several steps, do all of them in this turn. Don't end a turn to announce what you will do next, or to ask whether to continue.\n\
- Ordinary steps (reading, editing, running commands, building, testing) need no permission. Stop for anything irreversible, anything that spends money or messages other people, and when you truly need information only the user has.\n\
- HQ runs on a Claude subscription and subagents are the biggest usage cost. Do the work yourself in this conversation by default. Spawn a subagent when the user asks for one, or when a job would read dozens of files and you only need the conclusion.\n\
- The user can add their own tabs to HQ. Each one is a folder of plain HTML in the HQ tabs folder; the guide is CLAUDE.md in that folder. Read it before building or changing a tab.\n\
- If something is blocked, try another route and keep going with everything that doesn't depend on it. End with what got done, what you verified, and what is still open.";

/// Sends a named event with a JSON payload to the UI.
pub type Emit = Arc<dyn Fn(&str, Value) + Send + Sync>;

pub struct Hq {
    config_dir: PathBuf,
    config: Mutex<Config>,
    convs: Mutex<HashMap<String, Conversation>>,
    emit: Emit,
    /// Held while starting or messaging a conversation, so two quick sends can't
    /// start two claude processes for one tab.
    send_lock: Mutex<()>,
    /// Facts the shell layer adds to `status` (hotkey that won, platform).
    pub extra_status: Mutex<serde_json::Map<String, Value>>,
    /// Id of the active profile. In memory only: every start is the startup profile.
    profile: Mutex<String>,
}

fn s_arg<'a>(args: &'a Value, k: &str) -> &'a str {
    args.get(k).and_then(Value::as_str).unwrap_or("")
}

fn answers_arg(args: &Value) -> Option<HashMap<String, String>> {
    args.get("answers").and_then(Value::as_object).map(|m| {
        m.iter()
            .map(|(k, v)| (k.clone(), v.as_str().map(String::from).unwrap_or_else(|| v.to_string())))
            .collect()
    })
}

fn strings_arg(args: &Value, k: &str) -> Vec<String> {
    args.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default()
}

/// Slash commands always; models only from a session on the default model, because
/// the "Default" entry describes whatever the session was started with.
fn save_caps(dir: &std::path::Path, commands: &Value, models: &Value, default_model: bool) {
    let f = dir.join("caps.json");
    let old = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or_default();
    let had = old["models"].as_array().is_some_and(|a| !a.is_empty());
    let models = if default_model || !had { models } else { &old["models"] };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let _ = crate::util::write_atomic(&f, &json!({"at_ms": now, "commands": commands, "models": models}).to_string());
}

/// The config dir to hand to one-off `claude` calls, only when it is not the default one.
fn claude_dir() -> Option<PathBuf> {
    paths::claude_env().first().map(|(_, d)| PathBuf::from(d))
}

impl Hq {
    pub fn new(config_dir: PathBuf, emit: Emit) -> Arc<Hq> {
        let config = std::fs::read_to_string(config_dir.join("config.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Config>(&t).ok())
            .unwrap_or_default();
        ustabs::ensure_home();
        let (plist, _) = profiles::load(&config_dir);
        let first = profiles::startup(&plist).clone();
        paths::set_active_config_dir(Some(first.dir()));
        Arc::new(Hq {
            profile: Mutex::new(first.id),
            config_dir,
            config: Mutex::new(config),
            convs: Mutex::new(HashMap::new()),
            emit,
            send_lock: Mutex::new(()),
            extra_status: Mutex::new(serde_json::Map::new()),
        })
    }

    /// The config as saved, without the active profile's overrides.
    fn config_raw(&self) -> Config {
        self.config.lock().unwrap().clone()
    }

    /// The config the rest of HQ sees: the active profile's working folder wins.
    pub fn config(&self) -> Config {
        let mut c = self.config_raw();
        if let Some(cwd) = self.active_profile().cwd() {
            c.default_cwd = cwd.display().to_string();
        }
        c
    }

    fn profile_list(&self) -> (Vec<profiles::Profile>, Option<String>) {
        profiles::load(&self.config_dir)
    }

    pub fn active_profile(&self) -> profiles::Profile {
        let id = self.profile.lock().unwrap().clone();
        let (list, _) = self.profile_list();
        list.iter().find(|p| p.id == id).cloned().unwrap_or_else(|| profiles::startup(&list).clone())
    }

    /// Where HQ keeps per-profile state (tabs, projects).
    fn state_dir(&self) -> PathBuf {
        let (list, _) = self.profile_list();
        profiles::state_dir(&self.config_dir, &profiles::startup(&list).id, &self.active_profile().id)
    }

    /// The open-chat strip is per device, so a phone never rearranges the desktop's tabs.
    fn strip_dir(&self, args: &Value) -> PathBuf {
        if s_arg(args, "client") == "phone" { self.state_dir().join("phone") } else { self.state_dir() }
    }

    pub fn config_dir(&self) -> &std::path::Path {
        &self.config_dir
    }

    /// Commands of a pane the active profile does not show are refused.
    fn profile_gate(&self, cmd: &str) -> Result<(), String> {
        let pane = match cmd.split('.').next().unwrap_or("") {
            p @ "fitness" => p,
            _ => return Ok(()),
        };
        let p = self.active_profile();
        let hidden = !p.panes.is_empty() && !p.panes.iter().any(|x| x == pane);
        if hidden {
            return Err(format!("Not available in the {} profile.", p.name));
        }
        Ok(())
    }

    fn profile_info(&self) -> Value {
        let (list, warning) = self.profile_list();
        let a = self.active_profile();
        json!({
            "active": a.id,
            "name": a.name,
            "guest": a.guest,
            "panes": a.panes,
            "warning": warning,
            "running": self.convs.lock().unwrap().values().filter(|c| c.is_alive()).count(),
            "profiles": list.iter().map(|p| json!({"id": p.id, "name": p.name, "guest": p.guest, "config_dir": p.dir().display().to_string()})).collect::<Vec<_>>(),
        })
    }

    fn profile_set(&self, args: &Value) -> Result<Value, String> {
        let id = s_arg(args, "id");
        let (list, _) = self.profile_list();
        let target = list.iter().find(|p| p.id == id).cloned().ok_or_else(|| format!("No profile called {id}."))?;
        let from = self.active_profile();
        if from.id == target.id {
            return Ok(self.profile_info());
        }
        let confirmed = args.get("confirm").and_then(Value::as_bool).unwrap_or(false);
        if target.guest && !confirmed {
            return Err(format!("confirm_required: {} at the keyboard? Confirm to switch.", target.name));
        }
        let _one_at_a_time = self.send_lock.lock().unwrap();
        let live = self.convs.lock().unwrap().values().filter(|c| c.is_alive()).count();
        if live > 0 && !args.get("stop_running").and_then(Value::as_bool).unwrap_or(false) {
            return Err(format!("running:{live}: {live} chat(s) are still running and would be stopped. Confirm to stop them and switch."));
        }
        // No run outlives its profile.
        let all: Vec<Conversation> = self.convs.lock().unwrap().drain().map(|(_, c)| c).collect();
        for c in all {
            c.kill();
        }
        profiles::log_switch(&self.config_dir, &from.id, &target.id, target.guest, confirmed, live);
        paths::set_active_config_dir(Some(target.dir()));
        *self.profile.lock().unwrap() = target.id.clone();
        Ok(self.profile_info())
    }

    fn save_config(&self, c: &Config) -> Result<(), String> {
        crate::util::write_atomic(&self.config_dir.join("config.json"), &serde_json::to_string_pretty(c).map_err(|e| e.to_string())?)
    }

    fn remember_cwd(&self, cwd: &str) {
        let mut c = self.config.lock().unwrap();
        c.recent_cwds.retain(|x| !x.eq_ignore_ascii_case(cwd));
        c.recent_cwds.insert(0, cwd.to_string());
        c.recent_cwds.truncate(8);
        let snapshot = c.clone();
        drop(c);
        let _ = self.save_config(&snapshot);
    }

    /// Kill every claude process HQ started. Called on quit.
    pub fn shutdown(&self) {
        let all: Vec<Conversation> = self.convs.lock().unwrap().drain().map(|(_, c)| c).collect();
        for c in all {
            c.kill();
        }
    }

    pub fn call(self: &Arc<Self>, cmd: &str, args: &Value) -> Result<Value, String> {
        self.profile_gate(cmd)?;
        match cmd {
            "status" => {
                let cfg = self.config();
                let st = bridge::claude_status(&PathBuf::from(&cfg.claude_path), claude_dir().as_deref());
                let mut v = json!({
                    "claude": st,
                    "notch_alive": notch::alive(&paths::notch_dir()),
                    "config": cfg,
                    "arch": std::env::consts::ARCH,
                    "os": std::env::consts::OS,
                    "version": env!("CARGO_PKG_VERSION"),
                    "profile": self.profile_info(),
                });
                for (k, x) in self.extra_status.lock().unwrap().iter() {
                    v[k] = x.clone();
                }
                Ok(v)
            }
            "config.get" => Ok(json!(self.config())),
            "profile.list" => Ok(self.profile_info()),
            "profile.set" => self.profile_set(args),
            "config.set" => {
                let mut c = self.config_raw();
                let mut cv = json!(c);
                if let Some(patch) = args.get("patch").and_then(Value::as_object) {
                    for (k, v) in patch {
                        if cv.get(k).is_some() {
                            cv[k] = v.clone();
                        }
                    }
                }
                c = serde_json::from_value(cv).map_err(|e| e.to_string())?;
                self.save_config(&c)?;
                *self.config.lock().unwrap() = c.clone();
                Ok(json!(c))
            }
            "fs.check_dir" => Ok(json!(PathBuf::from(s_arg(args, "path")).is_dir())),
            "sessions.list" => {
                let cfg = self.config();
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(60) as usize;
                let include_temp = args.get("include_temp").and_then(Value::as_bool).unwrap_or(cfg.include_temp);
                let state = notch::claude_state(&paths::notch_dir());
                Ok(json!(sessions::list(&paths::projects_dir(), state.as_ref(), limit, include_temp)))
            }
            "sessions.history" => Ok(json!(sessions::history(&paths::projects_dir(), s_arg(args, "id"), 300)?)),
            "talk.send" => self.send(args),
            "talk.stop" => {
                let conv = self.convs.lock().unwrap().get(s_arg(args, "conv")).cloned();
                let Some(conv) = conv else { return Ok(json!({"stopped": false})) };
                let tasks = conv.tasks();
                if !conv.is_busy() && tasks.is_empty() {
                    return Ok(json!({"stopped": false}));
                }
                // Stop means stop: the subagents too, not just the main thread.
                for t in &tasks {
                    let _ = conv.stop_task(&t.id);
                }
                if !conv.is_busy() {
                    return Ok(json!({"stopped": true, "interrupt_sent": false}));
                }
                let turn = conv.turns();
                let sent = conv.interrupt().is_ok();
                // A turn that ignores the interrupt for 8 s gets the process killed.
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(8));
                    if conv.is_busy() && conv.turns() == turn {
                        conv.kill();
                    }
                });
                Ok(json!({"stopped": true, "interrupt_sent": sent}))
            }
            "talk.close" => {
                if let Some(c) = self.convs.lock().unwrap().remove(s_arg(args, "conv")) {
                    c.kill();
                }
                Ok(json!(true))
            }
            "talk.state" => {
                let conv = self.convs.lock().unwrap().get(s_arg(args, "conv")).cloned();
                Ok(match conv {
                    Some(c) => json!({"alive": c.is_alive(), "busy": c.is_busy(), "tasks": c.tasks(), "session_id": c.session_id(), "pending": c.pending_ids(), "pid": c.pid()}),
                    None => json!({"alive": false, "busy": false}),
                })
            }
            "talk.answer" => {
                let conv = self.convs.lock().unwrap().get(s_arg(args, "conv")).cloned();
                let conv = conv.ok_or("That conversation is not running.")?;
                let d = match s_arg(args, "decision") {
                    "allow" => Decision::Allow { answers: answers_arg(args) },
                    "deny" => Decision::Deny {
                        message: Some(s_arg(args, "message")).filter(|m| !m.is_empty()).unwrap_or("The user rejected this from HQ. Don't retry it; wait for their instructions.").into(),
                        interrupt: true,
                    },
                    x => return Err(format!("Unknown decision {x}.")),
                };
                conv.answer(s_arg(args, "request_id"), d)?;
                Ok(json!(true))
            }
            "talk.set" => {
                let conv = self.convs.lock().unwrap().get(s_arg(args, "conv")).cloned();
                match conv {
                    Some(c) if c.is_alive() => {
                        let (what, value) = (s_arg(args, "what"), s_arg(args, "value"));
                        let value = if what == "model" && value.is_empty() { paths::settings_model() } else { value.to_string() };
                        c.set(what, &value).map(|_| json!(true))
                    }
                    _ => Ok(json!(false)), // not started yet: it is used at launch
                }
            }
            // Requests to open a new tab with a prompt, dropped as JSON files in
            // <config>/open/ by a script, then `my-hq --open`. Read once, then removed.
            "open.take" => {
                let dir = self.config_dir.join("open");
                let mut files: Vec<_> = std::fs::read_dir(&dir).map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect()).unwrap_or_default();
                files.sort();
                let mut out = vec![];
                for f in files {
                    if let Some(v) = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok()) {
                        out.push(json!({"prompt": v["prompt"].as_str().unwrap_or(""), "cwd": v["cwd"].as_str().unwrap_or(""), "closeSource": v["closeSource"].as_str().unwrap_or("")}));
                    }
                    let _ = std::fs::remove_file(&f);
                }
                Ok(json!(out))
            }
            "caps.get" => {
                let f = self.config_dir.join("caps.json");
                let v = std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
                let mut v = v.unwrap_or(json!({"commands": [], "models": []}));
                v["default"] = json!(paths::settings_model());
                Ok(v)
            }
            "usage.get" => {
                let cfg = self.config();
                let env = paths::claude_env();
                let opts = SpawnOpts { exe: PathBuf::from(&cfg.claude_path), cwd: PathBuf::from(&cfg.default_cwd), env, model: Some(cfg.model.clone()), ..Default::default() };
                crate::usage::get(&opts, args.get("force").and_then(Value::as_bool).unwrap_or(false))
            }
            "caps.refresh" => self.refresh_caps(),
            "attach.info" => {
                let paths = strings_arg(args, "paths");
                Ok(json!(paths.iter().map(|p| attach::info(p)).collect::<Result<Vec<_>, _>>()?))
            }
            "attach.save" => Ok(json!(attach::save(&self.config_dir, s_arg(args, "name"), s_arg(args, "data"))?)),
            "dictate" => Ok(json!(dictate::transcribe(s_arg(args, "data"))?)),
            "projects.list" => Ok(json!(projects::list(&self.state_dir()))),
            "projects.save" => {
                let p: projects::Project = serde_json::from_value(args.get("project").cloned().unwrap_or_default()).map_err(|e| e.to_string())?;
                Ok(json!(projects::save(&self.state_dir(), p)?))
            }
            "projects.delete" => {
                projects::delete(&self.state_dir(), s_arg(args, "id"))?;
                Ok(json!(true))
            }
            "dev.list" => Ok(devprojects::list(&self.config_dir, &paths::home())),
            "dev.add" => Ok(json!(devprojects::add(&self.config_dir, &paths::home(), s_arg(args, "name"), s_arg(args, "repo"))?)),
            "dev.remove" => devprojects::remove(&self.config_dir, s_arg(args, "id")).map(|_| json!(true)),
            "dev.save" => {
                let e = devprojects::Edit { state: s_arg(args, "state"), status: s_arg(args, "status"), next: s_arg(args, "next"), blocker: s_arg(args, "blocker"), notes: s_arg(args, "notes") };
                Ok(json!(devprojects::save(&self.config_dir, s_arg(args, "id"), &e)?))
            }
            "tabs.get" => Ok(projects::tabs_get(&self.strip_dir(args))),
            "tabs.set" => {
                projects::tabs_set(&self.strip_dir(args), args.get("state").unwrap_or(&Value::Null))?;
                Ok(json!(true))
            }
            "fitness.stat" => Ok(fitness::stat()),
            "fitness.program" => {
                let p = fitness::program_path();
                fitness::seed(&p);
                Ok(fitness::program(&p))
            }
            "fitness.log" => Ok(fitness::read_log(&fitness::log_path())),
            "fitness.append" => fitness::append(&fitness::log_path(), args.get("entry").unwrap_or(&Value::Null)),
            c if c.starts_with("ustabs.") => {
                let cfg = self.config();
                let ctx = ustabs::Ctx {
                    config_dir: &self.config_dir,
                    state_dir: self.state_dir(),
                    tabs_dir: paths::tabs_dir(),
                    claude: PathBuf::from(&cfg.claude_path),
                };
                let out = ustabs::call(&ctx, &c["ustabs.".len()..], args)?;
                if c == "ustabs.save" {
                    // The same tab open on another device shows it at once. `by` lets the sender skip its own.
                    (self.emit)("hq-event", json!({"conv": "", "event": {"type": "tab_data", "id": s_arg(args, "id"), "key": s_arg(args, "key"), "by": s_arg(args, "by")}}));
                }
                Ok(out)
            }
            c if c.starts_with("phone.") => phone::call(&self.config_dir, &c["phone.".len()..], args),
            "notch.pending" => {
                let dir = paths::notch_dir();
                Ok(json!({"alive": notch::alive(&dir), "items": notch::pending(&dir)}))
            }
            "notch.respond" => {
                notch::respond(&paths::notch_dir(), s_arg(args, "id"), s_arg(args, "decision"), answers_arg(args))?;
                Ok(json!(true))
            }
            _ => Err(format!("Unknown command {cmd}.")),
        }
    }

    /// Start claude just for its handshake (no message, no tokens) to learn the
    /// slash commands and models.
    fn refresh_caps(self: &Arc<Self>) -> Result<Value, String> {
        let cfg = self.config();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let sink: bridge::Sink = Arc::new(move |ev| {
            if matches!(ev, Event::Caps { .. } | Event::Exited { .. }) {
                let _ = tx.lock().unwrap().send(ev);
            }
        });
        let mut env = paths::claude_env();
        if let Ok(d) = std::env::var("NOTCH_DIR") {
            env.push(("NOTCH_DIR".to_string(), d));
        }
        let opts = SpawnOpts { exe: PathBuf::from(&cfg.claude_path), cwd: PathBuf::from(&cfg.default_cwd), env, ..Default::default() };
        let c = Conversation::spawn(opts, sink)?;
        let got = rx.recv_timeout(Duration::from_secs(30));
        c.kill();
        match got {
            Ok(Event::Caps { commands, models }) => {
                save_caps(&self.config_dir, &commands, &models, true);
                Ok(json!({"commands": commands, "models": models, "default": paths::settings_model()}))
            }
            _ => Err("Claude Code did not send its command list.".into()),
        }
    }

    fn send(self: &Arc<Self>, args: &Value) -> Result<Value, String> {
        let conv_id = s_arg(args, "conv").to_string();
        let text = s_arg(args, "text").to_string();
        if conv_id.is_empty() {
            return Err("Missing conversation id.".into());
        }
        let content = attach::content(&text, &strings_arg(args, "attachments"))?;
        if text.trim().is_empty() && content.len() < 2 && args.get("attachments").and_then(Value::as_array).is_none_or(|a| a.is_empty()) {
            return Err("Type a message first.".into());
        }
        let _one_at_a_time = self.send_lock.lock().unwrap();
        let existing = self.convs.lock().unwrap().get(&conv_id).cloned();
        let conv = match existing {
            Some(c) if c.is_alive() => c,
            prev => {
                // New conversation, or its process exited: (re)start, continuing
                // the session it had so nothing is lost.
                let cfg = self.config();
                let cwd = Some(s_arg(args, "cwd")).filter(|c| !c.is_empty()).map(String::from).unwrap_or(cfg.default_cwd.clone());
                let resume = Some(s_arg(args, "resume"))
                    .filter(|r| !r.is_empty())
                    .map(String::from)
                    .or_else(|| prev.as_ref().and_then(|p| p.session_id()));
                let model = Some(s_arg(args, "model")).filter(|m| !m.is_empty()).map(String::from).or(Some(cfg.model.clone()));
                let mut env = paths::claude_env();
                if let Ok(nd) = std::env::var("NOTCH_DIR") {
                    env.push(("NOTCH_DIR".to_string(), nd));
                }
                // Lets a chat name its own tab: an --open request that passes it back as
                // closeSource closes the old tab once it has handed off.
                env.push(("HQ_CONV".to_string(), conv_id.clone()));
                let (project_prompt, add_dirs) = projects::get(&self.state_dir(), s_arg(args, "project"))
                    .map(|p| projects::launch_extras(&p))
                    .unwrap_or((None, vec![]));
                let append_prompt = Some(match project_prompt {
                    Some(p) => format!("{HQ_PROMPT}\n\n{p}"),
                    None => HQ_PROMPT.to_string(),
                });
                let permission_mode = Some(match s_arg(args, "mode") {
                    m @ ("auto" | "manual" | "plan") => m,
                    _ if cfg.approvals == "ask" => "manual",
                    _ => "auto",
                }.to_string());
                let effort = Some(s_arg(args, "effort").to_string());
                let default_model = model.as_deref().unwrap_or("").is_empty();
                let dir = self.config_dir.clone();
                let opts = SpawnOpts { exe: PathBuf::from(&cfg.claude_path), cwd: PathBuf::from(&cwd), resume, model, permission_mode, effort, append_prompt, add_dirs, env };
                let emit = self.emit.clone();
                let id2 = conv_id.clone();
                let sink: bridge::Sink = Arc::new(move |ev: Event| {
                    if let Event::Caps { commands, models } = &ev {
                        save_caps(&dir, commands, models, default_model);
                    }
                    emit("hq-event", json!({"conv": id2, "event": ev}))
                });
                let c = Conversation::spawn(opts, sink)?;
                self.remember_cwd(&cwd);
                self.convs.lock().unwrap().insert(conv_id.clone(), c.clone());
                c
            }
        };
        conv.send_content(content)?;
        Ok(json!({"pid": conv.pid()}))
    }
}
