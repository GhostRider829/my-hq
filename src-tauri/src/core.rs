//! The HQ core: config, live conversations, and one `call(cmd, args)` entry
//! point. The Tauri app and the hq-dev bridge both route the UI through this,
//! so the browser QA exercises the exact same code as the real window.

use crate::bridge::{self, Conversation, Decision, Event, SpawnOpts};
use crate::{agents, attach, channels, devprojects, dictate, fitness, notch, paths, phone, profiles, projects, sessions, ustabs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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
    pub(crate) convs: Mutex<HashMap<String, Conversation>>,
    pub(crate) emit: Emit,
    /// Held while starting or messaging a conversation, so two quick sends can't
    /// start two claude processes for one tab.
    pub(crate) send_lock: Mutex<()>,
    /// Agents at work in the Agents pane.
    pub(crate) chan: Mutex<channels::Live>,
    /// Held while the channel or agent list is read, changed and saved.
    pub(crate) chan_files: Mutex<()>,
    /// Facts the shell layer adds to `status` (hotkey that won, platform).
    pub extra_status: Mutex<serde_json::Map<String, Value>>,
    /// Id of the active profile. In memory only: every start is the startup profile.
    profile: Mutex<String>,
    /// What each conversation is up to, for outside agents that wait on one.
    runs: Mutex<HashMap<String, agents::Run>>,
    /// Held while the agent thread list is read, changed and saved.
    threads_lock: Mutex<()>,
    /// The page can take agent threads (its tabs are restored).
    ui_ready: AtomicBool,
    /// This process may open the agent gate (the app, or hq-dev --agents).
    gate_on: AtomicBool,
    gate: Mutex<Option<u16>>,
    counter: AtomicU64,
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
            chan: Mutex::new(channels::Live::default()),
            chan_files: Mutex::new(()),
            extra_status: Mutex::new(serde_json::Map::new()),
            runs: Mutex::new(HashMap::new()),
            threads_lock: Mutex::new(()),
            ui_ready: AtomicBool::new(false),
            gate_on: AtomicBool::new(false),
            gate: Mutex::new(None),
            counter: AtomicU64::new(0),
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
    pub(crate) fn state_dir(&self) -> PathBuf {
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
            "chan" => "agents",
            _ => return Ok(()),
        };
        let p = self.active_profile();
        let hidden = !p.panes.is_empty() && !p.panes.iter().any(|x| x == pane);
        // A guest profile has its own Claude login: other agents stay out of it.
        let background = p.guest && pane == "agents";
        if hidden || background {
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
            "running": self.convs.lock().unwrap().values().filter(|c| c.is_alive()).count() + self.chan.lock().unwrap().busy(),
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
        let live = self.convs.lock().unwrap().values().filter(|c| c.is_alive()).count() + self.chan.lock().unwrap().busy();
        if live > 0 && !args.get("stop_running").and_then(Value::as_bool).unwrap_or(false) {
            return Err(format!("running:{live}: {live} chat(s) are still running and would be stopped. Confirm to stop them and switch."));
        }
        // No run outlives its profile.
        self.stop_channels();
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

    fn stop_channels(&self) {
        let agents = self.chan.lock().unwrap().drain();
        for a in agents {
            a.kill();
        }
    }

    /// Kill every process HQ started. Called on quit.
    pub fn shutdown(&self) {
        if self.gate.lock().unwrap().is_some() {
            let _ = std::fs::remove_file(agents::gate_file(&self.config_dir));
        }
        self.stop_channels();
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
                if s_arg(args, "what") == "mode" {
                    self.thread_edit(|t| t.conv == s_arg(args, "conv"), |t| t.mode = s_arg(args, "value").into());
                }
                match conv {
                    // Switching between Claude and Gemini takes a new process, at the next message.
                    Some(c) if c.is_alive() && (s_arg(args, "what") != "model" || c.is_gemini() == s_arg(args, "value").starts_with("gemini")) => {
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
            "agents.list" => Ok(json!({
                "agents": agents::list(&self.config_dir),
                "exe": std::env::current_exe().map(|p| p.with_file_name("hq-agent.exe").display().to_string()).unwrap_or_default(),
            })),
            "agents.add" => {
                let a = agents::add(&self.config_dir, s_arg(args, "name"), s_arg(args, "scope"))?;
                self.open_gate();
                Ok(json!(a))
            }
            "agents.set" => {
                agents::set(&self.config_dir, s_arg(args, "id"), args.get("scope").and_then(Value::as_str), args.get("see_all").and_then(Value::as_bool))?;
                Ok(json!(true))
            }
            "agents.remove" => {
                agents::remove(&self.config_dir, s_arg(args, "id"))?;
                Ok(json!(true))
            }
            "agents.ready" => Ok(self.agents_ready()),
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
            "usage.tool" => crate::usage_more::get(s_arg(args, "tool"), args.get("force").and_then(Value::as_bool).unwrap_or(false)),
            "caps.refresh" => self.refresh_caps(),
            "gemini.models" => Ok(json!(crate::gemini::models())),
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
            c if c.starts_with("chan.") => self.chan_call(c, args),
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

    /// Let outside agents in (the app; hq-dev only with --agents). The port opens once
    /// there is an agent to use it.
    pub fn allow_agents(self: &Arc<Self>) {
        self.gate_on.store(true, Ordering::SeqCst);
        if !agents::list(&self.config_dir).is_empty() {
            self.open_gate();
        }
    }

    fn open_gate(self: &Arc<Self>) {
        let mut g = self.gate.lock().unwrap();
        if g.is_some() || !self.gate_on.load(Ordering::SeqCst) {
            return;
        }
        let me = Arc::downgrade(self);
        match agents::serve(&self.config_dir, move |key, op, args| me.upgrade().ok_or("HQ is closing.")?.agent_call(key, op, args)) {
            Ok(p) => *g = Some(p),
            Err(e) => eprintln!("{e}"),
        }
    }

    fn thread_edit(&self, which: impl Fn(&agents::Thread) -> bool, change: impl Fn(&mut agents::Thread)) {
        let _g = self.threads_lock.lock().unwrap();
        let mut all = agents::threads(&self.config_dir);
        let Some(t) = all.iter_mut().find(|t| which(t)) else { return };
        let before = t.clone();
        change(t);
        if *t != before {
            let _ = agents::save_threads(&self.config_dir, &mut all);
        }
    }

    fn live(&self, conv: &str) -> Option<Conversation> {
        self.convs.lock().unwrap().get(conv).filter(|c| c.is_alive()).cloned()
    }

    /// The page is up. Hands back agent threads that kept running through a reload,
    /// with the approval cards that were on screen.
    fn agents_ready(&self) -> Value {
        self.ui_ready.store(true, Ordering::SeqCst);
        let out: Vec<Value> = agents::threads(&self.config_dir)
            .iter()
            .filter_map(|t| self.live(&t.conv).map(|c| (t, c)))
            .map(|(t, c)| {
                let ids = c.pending_ids();
                let cards: Vec<Event> = self.runs.lock().unwrap().get(&t.conv).map(|r| r.cards.iter().filter(|(k, _)| ids.contains(k)).map(|(_, e)| e.clone()).collect()).unwrap_or_default();
                json!({"thread": t, "busy": c.is_busy(), "cards": cards})
            })
            .collect();
        json!(out)
    }

    /// (state, what the user is being asked, the last reply)
    fn conv_state(&self, conv: &str) -> (String, Vec<String>, String) {
        let c = self.live(conv);
        let run = self.runs.lock().unwrap().get(conv).cloned().unwrap_or_default();
        if let Some(c) = &c {
            let ids = c.pending_ids();
            if !ids.is_empty() {
                let asks = run.cards.iter().filter(|(k, _)| ids.contains(k)).filter_map(|(_, e)| match e {
                    Event::Permission { title, detail, .. } => Some(bridge::clip(&format!("{title} {detail}"), 400).trim().to_string()),
                    _ => None,
                });
                return ("needs_user".into(), asks.collect(), String::new());
            }
            if c.is_busy() || run.owed || run.is_settling() || !c.tasks().is_empty() {
                return ("working".into(), vec![], String::new());
            }
        }
        (if run.last.is_empty() { "idle".into() } else { run.last }, vec![], run.text)
    }

    fn thread_view(&self, a: &agents::Agent, t: &agents::Thread) -> Value {
        let (state, asks, reply) = self.conv_state(&t.conv);
        json!({"thread": t.id, "state": state, "started_by": t.agent_name, "yours": t.agent == a.id, "title": t.title, "cwd": t.cwd,
            "mode": t.mode, "created_ms": t.created_ms, "waiting_for": asks, "reply": reply})
    }

    /// One of the user's own chats, for an agent they allowed to see them.
    fn chat_view(&self, s: &sessions::SessionInfo) -> Value {
        let state = match s.state.as_str() {
            "working" => "working",
            "needs_you" => "needs_user",
            "done" => "done",
            _ => "idle",
        };
        json!({"thread": s.id, "state": state, "started_by": if s.agent.is_empty() { "user" } else { &s.agent }, "yours": false, "title": s.title, "cwd": s.cwd, "modified_ms": s.modified_ms})
    }

    /// Everything an outside agent can do. There is no op for answering an approval, for
    /// changing agents or scopes, or for writing into a chat the user started.
    fn agent_call(self: &Arc<Self>, key: &str, op: &str, args: &Value) -> Result<Value, String> {
        let a = agents::by_key(&self.config_dir, key).ok_or("HQ does not know this key. The user adds agents in HQ under System, Agents.")?;
        if op == "whoami" {
            return Ok(json!({"name": a.name, "scope": a.scope, "sees_all_chats": a.see_all, "max_running": agents::MAX_RUNNING}));
        }
        let p = self.active_profile();
        if p.guest {
            return Err(format!("HQ is on the {} profile right now. Agents only work on the user's.", p.name));
        }
        if !self.ui_ready.load(Ordering::SeqCst) {
            return Err("HQ is still starting. Try again in a few seconds.".into());
        }
        if a.scope == "read" && !matches!(op, "list" | "read" | "wait") {
            return Err(format!("{} is read only in HQ. The user can change that under System, Agents.", a.name));
        }
        let find = |id: &str| agents::threads(&self.config_dir).into_iter().find(|t| t.id == id || (!t.session.is_empty() && t.session == id));
        let id = s_arg(args, "thread");
        let mine = || {
            let t = find(id).ok_or_else(|| format!("No agent thread {id}. Agents can only write to threads they started."))?;
            if t.agent != a.id {
                return Err(format!("Thread {id} was started by {}. Agents can only write to threads they started.", t.agent_name));
            }
            Ok(t)
        };
        match op {
            "list" => {
                let all = agents::threads(&self.config_dir);
                let mut out: Vec<Value> = all.iter().rev().take(50).map(|t| self.thread_view(&a, t)).collect();
                if a.see_all {
                    let state = notch::claude_state(&paths::notch_dir());
                    let chats = sessions::list(&paths::projects_dir(), state.as_ref(), 60, false);
                    out.extend(chats.iter().filter(|s| !all.iter().any(|t| t.session == s.id)).map(|s| self.chat_view(s)));
                }
                Ok(json!({"threads": out}))
            }
            "read" => {
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20).clamp(1, 100) as usize;
                let (mut v, session) = match find(id) {
                    Some(t) => (self.thread_view(&a, &t), t.session),
                    None if a.see_all => {
                        let s = sessions::find_transcript(&paths::projects_dir(), id).and_then(|p| sessions::summarize(&p, 0)).ok_or_else(|| format!("No thread {id}."))?;
                        (self.chat_view(&s), s.id)
                    }
                    None => return Err(format!("No thread {id} that {} may read.", a.name)),
                };
                let h = if session.is_empty() { vec![] } else { sessions::history(&paths::projects_dir(), &session, limit).map(|h| h.items).unwrap_or_default() };
                v["messages"] = json!(h
                    .iter()
                    .map(|m| {
                        let from = match m.role.as_str() {
                            "user" if m.from.is_empty() => "user",
                            "user" => &m.from,
                            "assistant" => "Claude",
                            _ => "tool",
                        };
                        json!({"from": from, "text": bridge::clip(&m.text, 8000)})
                    })
                    .collect::<Vec<_>>());
                Ok(v)
            }
            "wait" => {
                let t = find(id).ok_or_else(|| format!("No agent thread {id}."))?;
                let end = std::time::Instant::now() + Duration::from_secs(args.get("timeout").and_then(Value::as_u64).unwrap_or(45).min(45));
                loop {
                    let v = self.thread_view(&a, &t);
                    if v["state"] != "working" || std::time::Instant::now() >= end {
                        return Ok(v);
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            "stop" => {
                let t = mine()?;
                self.call("talk.stop", &json!({"conv": t.conv}))?;
                Ok(self.thread_view(&a, &t))
            }
            "start" | "send" => self.agent_say(&a, op, args, if op == "send" { Some(mine()?) } else { None }),
            _ => Err(format!("Unknown operation {op}.")),
        }
    }

    fn agent_say(self: &Arc<Self>, a: &agents::Agent, op: &str, args: &Value, old: Option<agents::Thread>) -> Result<Value, String> {
        let text = s_arg(args, "text").trim();
        if text.is_empty() {
            return Err("The text is empty.".into());
        }
        let req = s_arg(args, "request_id");
        let (t, live) = {
            let _g = self.threads_lock.lock().unwrap();
            let mut all = agents::threads(&self.config_dir);
            if op == "start" && !req.is_empty() {
                if let Some(t) = all.iter().find(|t| t.agent == a.id && t.request_id == req) {
                    return Ok(self.thread_view(a, t));
                }
            }
            let live = old.as_ref().is_some_and(|t| self.live(&t.conv).is_some());
            let running = all.iter().filter(|t| t.agent == a.id && matches!(self.conv_state(&t.conv).0.as_str(), "working" | "needs_user")).count();
            let adds = old.as_ref().is_none_or(|t| !matches!(self.conv_state(&t.conv).0.as_str(), "working" | "needs_user"));
            if adds && running >= agents::MAX_RUNNING {
                return Err(format!("{} already has {running} threads running, the most HQ allows. Wait for one to finish.", a.name));
            }
            let t = match old {
                Some(t) => {
                    // the user may have given this thread more room than the agent has.
                    if a.scope == "ask" && t.mode != "manual" && t.mode != "plan" {
                        return Err(format!("The user switched this thread to a mode {} is not allowed to use. Start a new thread.", a.name));
                    }
                    t
                }
                None => {
                    let cwd = Some(s_arg(args, "cwd")).filter(|c| !c.is_empty()).map(String::from).unwrap_or_else(|| self.config().default_cwd);
                    let p = PathBuf::from(&cwd);
                    if !p.is_absolute() || !p.is_dir() {
                        return Err(format!("The folder does not exist: {cwd}. Give a full path."));
                    }
                    let model = s_arg(args, "model");
                    if model.starts_with('-') || !model.chars().all(|c| c.is_ascii_alphanumeric() || "-._[]:".contains(c)) {
                        return Err("That is not a model name.".into());
                    }
                    let title = Some(s_arg(args, "title").trim()).filter(|t| !t.is_empty()).unwrap_or(text);
                    let id = format!("a{:x}{:x}", agents::now_ms(), self.counter.fetch_add(1, Ordering::SeqCst));
                    let t = agents::Thread {
                        conv: id.clone(),
                        id,
                        agent: a.id.clone(),
                        agent_name: a.name.clone(),
                        title: title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect(),
                        cwd,
                        model: model.into(),
                        mode: if a.scope == "auto" { "auto" } else { "manual" }.into(),
                        request_id: req.into(),
                        created_ms: agents::now_ms(),
                        ..Default::default()
                    };
                    all.push(t.clone());
                    agents::save_threads(&self.config_dir, &mut all)?;
                    t
                }
            };
            // Counted as running from here, so a burst of starts can't pass the limit.
            self.runs.lock().unwrap().entry(t.conv.clone()).or_default().owed = true;
            (t, live)
        };
        // The page draws the message first; the replies that follow need a tab to land in.
        let prior = if live || t.session.is_empty() { Value::Null } else { json!(sessions::history(&paths::projects_dir(), &t.session, 300).ok()) };
        (self.emit)("hq-event", json!({"conv": t.conv, "event": {"type": "agent_message", "thread": t, "text": text, "prior": prior}}));
        let r = self.send(&json!({"conv": t.conv, "text": agents::sender_note(&a.name, text), "cwd": t.cwd, "resume": t.session, "model": t.model, "mode": t.mode}));
        if let Err(e) = r {
            if let Some(run) = self.runs.lock().unwrap().get_mut(&t.conv) {
                run.owed = false;
                run.last = "failed".into();
                run.text = e.clone();
            }
            (self.emit)("hq-event", json!({"conv": t.conv, "event": {"type": "agent_failed", "text": e}}));
            return Err(e);
        }
        Ok(self.thread_view(a, &t))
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
        // Claude and Gemini cannot share a process: switching sides replaces it.
        let asked = Some(s_arg(args, "model")).filter(|m| !m.is_empty());
        let gemini = crate::gemini::is_gemini(asked);
        let existing = match existing {
            Some(c) if c.is_gemini() != gemini => {
                c.retire();
                self.convs.lock().unwrap().remove(&conv_id);
                Some(c)
            }
            x => x,
        };
        let conv = match existing {
            Some(c) if c.is_alive() && c.is_gemini() == gemini => c,
            prev => {
                // New conversation, or its process exited: (re)start, continuing
                // the session it had so nothing is lost.
                let cfg = self.config();
                let cwd = Some(s_arg(args, "cwd")).filter(|c| !c.is_empty()).map(String::from).unwrap_or(cfg.default_cwd.clone());
                let resume = Some(s_arg(args, "resume"))
                    .filter(|r| !r.is_empty())
                    .map(String::from)
                    .or_else(|| prev.as_ref().and_then(|p| p.session_id()))
                    // A session only continues on the side that made it.
                    .filter(|r| r.starts_with(crate::gemini::PREFIX) == gemini);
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
                // A tab that continues an agent's thread takes the thread over (HQ restarted).
                let resumed = resume.clone().unwrap_or_default();
                let is_it = |t: &agents::Thread| t.conv == conv_id || (!resumed.is_empty() && t.session == resumed);
                self.thread_edit(is_it, |t| {
                    t.conv = conv_id.clone();
                    if !s_arg(args, "mode").is_empty() {
                        t.mode = s_arg(args, "mode").into();
                    }
                });
                let thread = agents::threads(&self.config_dir).into_iter().find(|t| is_it(t));
                let settings = thread.as_ref().filter(|t| t.mode != "auto").map(|_| agents::ask_settings());
                let project_prompt = match (&thread, project_prompt) {
                    (Some(t), p) => Some(agents::thread_prompt(&t.agent_name) + "\n\n" + &p.unwrap_or_default()),
                    (None, p) => p,
                };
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
                let opts = SpawnOpts { exe: PathBuf::from(&cfg.claude_path), cwd: PathBuf::from(&cwd), resume, model, permission_mode, effort, append_prompt, settings, add_dirs, env };
                let emit = self.emit.clone();
                let id2 = conv_id.clone();
                let me = Arc::downgrade(self);
                let sink: bridge::Sink = Arc::new(move |ev: Event| {
                    if let Event::Caps { commands, models } = &ev {
                        save_caps(&dir, commands, models, default_model);
                    }
                    if !matches!(ev, Event::TextDelta { .. }) {
                        if let Some(hq) = me.upgrade() {
                            hq.runs.lock().unwrap().entry(id2.clone()).or_default().on_event(&ev);
                            match &ev {
                                Event::Init { session_id, .. } if !session_id.is_empty() => hq.thread_edit(|t| t.conv == id2, |t| t.session = session_id.clone()),
                                Event::Mode { mode } => hq.thread_edit(|t| t.conv == id2, |t| t.mode = if mode == "default" { "manual".into() } else { mode.clone() }),
                                _ => {}
                            }
                        }
                    }
                    if id2.starts_with("ch:") {
                        if let Some(hq) = me.upgrade() {
                            hq.chan_event(&id2, &ev);
                        }
                    }
                    emit("hq-event", json!({"conv": id2, "event": ev}))
                });
                let c = Conversation::spawn(opts, sink)?;
                self.remember_cwd(&cwd);
                self.convs.lock().unwrap().insert(conv_id.clone(), c.clone());
                c
            }
        };
        {
            let mut runs = self.runs.lock().unwrap();
            let r = runs.entry(conv_id.clone()).or_default();
            r.owed = true;
            r.last.clear();
        }
        conv.send_content(content)?;
        Ok(json!({"pid": conv.pid()}))
    }
}
