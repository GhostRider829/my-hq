//! Gemini through Google's Antigravity CLI (`agy acp`), next to Claude.
//!
//! One `agy acp` process per conversation: JSON-RPC lines both ways (the Agent
//! Client Protocol). Differences from Claude that the rest of HQ has to live with:
//! - The process needs a handshake before it takes a message, so messages wait
//!   in a queue until the session is open. Same for one sent while it is busy.
//! - It does not read CLAUDE.md, so HQ puts it in front of the first message.
//! - Effort is part of the model id, so there is no separate effort setting.
//!
//! Session ids are prefixed "agy:" so they are never handed to Claude.
//! HQ never picks a mode that skips approvals.

use crate::bridge::{clip, Decision, Event, SpawnOpts};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const PREFIX: &str = "agy:";

pub fn is_gemini(model: Option<&str>) -> bool {
    model.is_some_and(|m| m.starts_with("gemini"))
}

/// HQ's approval modes in `agy`'s words. Anything unknown asks first.
fn acp_mode(mode: &str) -> &'static str {
    match mode {
        "auto" => "auto",
        "plan" => "plan",
        _ => "default",
    }
}

/// HQ_AGY overrides (tests use it), then the winget folder, then PATH.
pub fn exe() -> PathBuf {
    if let Ok(p) = std::env::var("HQ_AGY") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let name = if cfg!(windows) { "agy.exe" } else { "agy" };
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let packages = Path::new(&local).join("Microsoft").join("WinGet").join("Packages");
        for d in std::fs::read_dir(packages).into_iter().flatten().flatten() {
            if d.file_name().to_string_lossy().starts_with("Google.AntigravityCLI") && d.path().join(name).is_file() {
                return d.path().join(name);
            }
        }
    }
    std::env::var_os("PATH")
        .and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|f| f.is_file()))
        .unwrap_or_default()
}

pub fn build_command(opts: &SpawnOpts) -> Command {
    let mut cmd = Command::new(exe());
    cmd.current_dir(&opts.cwd).arg("acp");
    // Stay on their signed-in plan, never a per-token key.
    cmd.env_remove("GEMINI_API_KEY");
    cmd.env_remove("GOOGLE_API_KEY");
    for (k, v) in &opts.env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

/// The instructions a new conversation starts with.
fn preamble(opts: &SpawnOpts) -> Option<String> {
    let mut out = opts.append_prompt.clone().unwrap_or_default();
    let global = opts.env.iter().find(|(k, _)| k == "CLAUDE_CONFIG_DIR").map(|(_, v)| Path::new(v).join("CLAUDE.md"));
    for f in global.into_iter().chain([opts.cwd.join("CLAUDE.md")]) {
        if let Ok(text) = std::fs::read_to_string(&f) {
            out.push_str(&format!("\n\nStanding instructions from {} (follow them):\n{text}", f.display()));
        }
    }
    (!out.trim().is_empty()).then(|| format!("<instructions>\n{}\n</instructions>\n\n", out.trim()))
}

/// Claude's content blocks as ACP ones.
fn acp_blocks(content: &[Value]) -> Vec<Value> {
    content
        .iter()
        .filter_map(|b| match sget(b, "type") {
            "text" => Some(json!({"type": "text", "text": sget(b, "text")})),
            "image" => Some(json!({"type": "image", "mimeType": sget(&b["source"], "media_type"), "data": sget(&b["source"], "data")})),
            _ => None,
        })
        .collect()
}

fn sget<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// What one stdout line leads to.
#[derive(Default)]
pub struct Out {
    pub events: Vec<Event>,
    /// Lines to write back to `agy`, in order.
    pub send: Vec<Value>,
    /// A permission request: (card id, tool name, what `answer` needs).
    pub permission: Option<(String, String, Value)>,
    /// The session could not be opened: end the process.
    pub fatal: bool,
}

/// What an answer from `agy` is the answer to.
#[derive(Clone, Copy)]
enum Call {
    Init,
    Open { load: bool },
    Model,
    Mode,
    /// A model or mode change in an open session.
    Change,
    Prompt,
}

/// The protocol state of one process.
#[derive(Default)]
pub struct Acp {
    cwd: String,
    add_dirs: Vec<String>,
    model: String,
    mode: String,
    preamble: Option<String>,
    resume: Option<String>,
    session: String,
    /// Session open, model and mode set.
    ready: bool,
    next_id: u64,
    calls: HashMap<u64, Call>,
    queue: VecDeque<Vec<Value>>,
    /// A prompt is being answered.
    running: bool,
    started: Option<Instant>,
    /// The reply block being streamed, and its message id.
    text: String,
    message: String,
    /// The whole reply of this turn.
    reply: String,
    tools: HashSet<String>,
    /// Permission requests (their JSON-RPC ids) still waiting for an answer.
    asking: Vec<Value>,
    window: u64,
}

impl Acp {
    pub fn new(opts: &SpawnOpts) -> Acp {
        Acp {
            cwd: opts.cwd.display().to_string(),
            add_dirs: opts.add_dirs.clone(),
            model: opts.model.clone().unwrap_or_default(),
            mode: acp_mode(opts.permission_mode.as_deref().unwrap_or("")).into(),
            preamble: preamble(opts),
            resume: opts.resume.as_deref().and_then(|r| r.strip_prefix(PREFIX)).map(String::from),
            ..Default::default()
        }
    }

    fn request(&mut self, call: Call, method: &str, params: Value) -> Value {
        self.next_id += 1;
        self.calls.insert(self.next_id, call);
        json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
    }

    /// The first line to write.
    pub fn start(&mut self) -> Value {
        self.request(Call::Init, "initialize", json!({"protocolVersion": 1, "clientCapabilities": {}}))
    }

    fn open(&mut self) -> Value {
        let mut p = json!({"cwd": self.cwd, "mcpServers": []});
        if !self.add_dirs.is_empty() {
            p["additionalDirectories"] = json!(self.add_dirs);
        }
        match self.resume.clone() {
            Some(id) => {
                p["sessionId"] = json!(id);
                self.session = id;
                self.request(Call::Open { load: true }, "session/load", p)
            }
            None => self.request(Call::Open { load: false }, "session/new", p),
        }
    }

    /// Takes a message. Returns the line to write now, if it can go now.
    pub fn prompt(&mut self, content: &[Value]) -> Option<Value> {
        self.queue.push_back(acp_blocks(content));
        self.next_prompt()
    }

    fn next_prompt(&mut self) -> Option<Value> {
        if !self.ready || self.running {
            return None;
        }
        let mut blocks = self.queue.pop_front()?;
        if let Some(first) = self.preamble.take() {
            match blocks.iter_mut().find(|b| b["type"] == "text") {
                Some(b) => b["text"] = json!(format!("{first}{}", sget(b, "text"))),
                None => blocks.insert(0, json!({"type": "text", "text": first})),
            }
        }
        self.running = true;
        self.started = Some(Instant::now());
        self.reply.clear();
        let p = json!({"sessionId": self.session, "prompt": blocks});
        Some(self.request(Call::Prompt, "session/prompt", p))
    }

    /// Change the model or the approval mode of this session.
    pub fn set(&mut self, what: &str, value: &str) -> Option<Value> {
        let (field, value, method, key) = match what {
            "model" if is_gemini(Some(value)) => (&mut self.model, value.to_string(), "session/set_model", "modelId"),
            "mode" => (&mut self.mode, acp_mode(value).to_string(), "session/set_mode", "modeId"),
            _ => return None,
        };
        if *field == value {
            return None;
        }
        field.clone_from(&value);
        if !self.ready {
            return None; // the handshake picks it up
        }
        let mut p = json!({"sessionId": self.session});
        p[key] = json!(value);
        Some(self.request(Call::Change, method, p))
    }

    /// Stop the turn. None = nothing is running yet, so end the process instead.
    pub fn cancel(&mut self) -> Option<Vec<Value>> {
        self.queue.clear();
        if !self.running {
            return None;
        }
        let mut out: Vec<Value> = self.asking.drain(..).map(|id| json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "cancelled"}}})).collect();
        out.push(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": self.session}}));
        Some(out)
    }

    /// The lines that answer the permission request `input` came from.
    pub fn answer(&mut self, input: &Value, d: &Decision) -> Result<Vec<Value>, String> {
        let id = &input["rpc_id"];
        let Some(i) = self.asking.iter().position(|x| x == id) else {
            return Err("That request is already settled.".into());
        };
        let (option, stop) = match d {
            Decision::Allow { .. } => (sget(input, "allow"), false),
            Decision::Deny { interrupt, .. } => (sget(input, "deny"), *interrupt),
        };
        if option.is_empty() {
            return Err("Gemini did not offer that choice.".into());
        }
        self.asking.remove(i);
        let mut out = vec![json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "selected", "optionId": option}}})];
        if stop {
            out.extend(self.cancel().unwrap_or_default());
        }
        Ok(out)
    }

    pub fn handle(&mut self, line: &str) -> Out {
        let mut out = Out::default();
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            out.events.push(Event::Log { text: clip(line, 500) });
            return out;
        };
        match v.get("method").and_then(Value::as_str) {
            Some("session/update") => self.update(&v["params"]["update"], &mut out),
            Some("session/request_permission") => self.ask(&v, &mut out),
            // We offered no other abilities; say so rather than leave it waiting.
            Some(_) if !v["id"].is_null() => out.send.push(json!({"jsonrpc": "2.0", "id": v["id"], "error": {"code": -32601, "message": "Not supported by HQ"}})),
            Some(_) => {}
            None => {
                if let Some(call) = v["id"].as_u64().and_then(|id| self.calls.remove(&id)) {
                    self.response(call, &v, &mut out);
                }
            }
        }
        out
    }

    fn response(&mut self, call: Call, v: &Value, out: &mut Out) {
        let error = v.get("error").map(|e| sget(e, "message").to_string());
        let result = &v["result"];
        match call {
            Call::Prompt => {
                self.flush(out);
                self.running = false;
                self.asking.clear();
                let cancelled = sget(result, "stopReason") == "cancelled";
                let subtype = match (&error, cancelled) {
                    (Some(_), _) => "gemini_error",
                    (None, true) => "interrupted",
                    _ => "success",
                };
                let text = error.unwrap_or_else(|| if cancelled { String::new() } else { self.reply.trim_end().to_string() });
                out.events.push(self.result(subtype, text));
                if let Some(next) = self.next_prompt() {
                    out.events.push(self.init());
                    out.send.push(next);
                }
            }
            Call::Change => {
                if let Some(e) = error {
                    out.events.push(Event::Text { text: format!("_Gemini would not change that setting: {e}_"), sub: false });
                }
            }
            Call::Open { load: true } if error.is_some() => {
                out.events.push(Event::Text { text: "_Gemini no longer has this chat, so this starts a fresh one._".into(), sub: false });
                self.resume = None;
                let line = self.open();
                out.send.push(line);
            }
            _ if error.is_some() => {
                self.queue.clear();
                let text = format!("{}\nIf it asks you to sign in: open a terminal, run agy, and sign in once.", error.unwrap_or_default());
                out.events.push(self.result("gemini_error", text));
                out.fatal = true;
            }
            Call::Init => {
                let line = self.open();
                out.send.push(line);
            }
            Call::Open { load } => {
                if load {
                    self.preamble = None; // it already has them
                } else {
                    self.session = sget(result, "sessionId").into();
                }
                let p = json!({"sessionId": self.session, "modelId": self.model});
                let line = self.request(Call::Model, "session/set_model", p);
                out.send.push(line);
            }
            Call::Model => {
                let p = json!({"sessionId": self.session, "modeId": self.mode});
                let line = self.request(Call::Mode, "session/set_mode", p);
                out.send.push(line);
            }
            Call::Mode => {
                self.ready = true;
                out.events.push(self.init());
                out.send.extend(self.next_prompt());
            }
        }
    }

    fn init(&self) -> Event {
        Event::Init { session_id: format!("{PREFIX}{}", self.session), model: self.model.clone(), cwd: self.cwd.clone(), permission_mode: String::new() }
    }

    fn result(&mut self, subtype: &str, text: String) -> Event {
        let mut windows = BTreeMap::new();
        if self.window > 0 {
            windows.insert(self.model.clone(), self.window);
        }
        Event::Result {
            subtype: subtype.into(),
            is_error: subtype != "success",
            text,
            session_id: if self.session.is_empty() { String::new() } else { format!("{PREFIX}{}", self.session) },
            duration_ms: self.started.take().map_or(0, |t| t.elapsed().as_millis() as u64),
            cost_usd: 0.0,
            num_turns: 1,
            windows,
            bookkeeping: false,
            auth_problem: false,
        }
    }

    /// Close the reply block being streamed.
    fn flush(&mut self, out: &mut Out) {
        let text = std::mem::take(&mut self.text);
        if !text.trim().is_empty() {
            out.events.push(Event::Text { text: text.trim_end().into(), sub: false });
        }
    }

    fn update(&mut self, u: &Value, out: &mut Out) {
        // Loading a session replays it; only what happens now is shown.
        if !self.ready {
            return;
        }
        match sget(u, "sessionUpdate") {
            "agent_message_chunk" => {
                let delta = sget(&u["content"], "text");
                if delta.is_empty() {
                    return;
                }
                let id = sget(u, "messageId");
                if id != self.message {
                    self.flush(out);
                    self.message = id.into();
                    if !self.reply.is_empty() {
                        self.reply.push_str("\n\n");
                    }
                }
                self.text.push_str(delta);
                self.reply.push_str(delta);
                out.events.push(Event::TextDelta { text: delta.into() });
            }
            "tool_call" | "tool_call_update" => {
                let id = sget(u, "toolCallId").to_string();
                if self.tools.insert(id.clone()) {
                    self.flush(out);
                    let name = sget(u, "name").to_string();
                    let what = target(u);
                    let summary = if what.is_empty() { name.clone() } else { format!("{name}: {}", clip(&what, 70)) };
                    out.events.push(Event::Tool { id: id.clone(), name, summary, detail: clip(&u["args"].to_string(), 600), sub: false });
                }
                let status = sget(u, "status");
                if status == "completed" || status == "failed" {
                    let preview = u["rawOutput"].as_str().or_else(|| u["content"][0]["content"]["text"].as_str()).unwrap_or("");
                    out.events.push(Event::ToolDone { id, is_error: status == "failed", preview: clip(preview, 300) });
                }
            }
            "usage_update" => self.window = u["size"].as_u64().unwrap_or(self.window),
            _ => {}
        }
    }

    fn ask(&mut self, v: &Value, out: &mut Out) {
        let call = &v["params"]["toolCall"];
        let option = |kind: &str| {
            let all = v["params"]["options"].as_array().into_iter().flatten();
            all.into_iter().find(|o| sget(o, "kind") == kind).map(|o| sget(o, "optionId").to_string()).unwrap_or_default()
        };
        self.flush(out);
        let id = v["id"].clone();
        let request_id = format!("agy-{}-{}", self.session, id.as_str().map(String::from).unwrap_or_else(|| id.to_string()));
        self.asking.push(id.clone());
        let tool = sget(call, "name").to_string();
        let what = target(call);
        let title = match sget(call, "kind") {
            "execute" => "Gemini wants to run a command".into(),
            "edit" => "Gemini wants to edit a file".into(),
            "delete" => "Gemini wants to delete a file".into(),
            _ => format!("Gemini wants to use {tool}"),
        };
        let detail = if what.is_empty() { clip(&call["args"].to_string(), 1200) } else { clip(&what, 1200) };
        out.events.push(Event::Permission { request_id: request_id.clone(), tool: tool.clone(), title, detail, kind: "tool".into(), questions: json!([]) });
        let input = json!({"rpc_id": id, "allow": option("allow_once"), "deny": option("reject_once")});
        out.permission = Some((request_id, tool, input));
    }
}

/// The command or path a tool call is about.
fn target(call: &Value) -> String {
    let a = &call["args"];
    ["CommandLine", "TargetFile", "Path", "AbsolutePath", "Query", "Url"]
        .iter()
        .map(|k| sget(a, k))
        .find(|x| !x.is_empty())
        .unwrap_or_else(|| sget(call, "title"))
        .to_string()
}

/// `agy models`, Gemini rows only (it also resells Claude, which HQ has already).
pub fn parse_models(out: &str) -> Vec<Value> {
    out.lines()
        .filter_map(|l| l.trim().split_once('\t'))
        .filter(|(id, _)| is_gemini(Some(id)))
        .map(|(id, name)| json!({"value": id, "name": name.trim()}))
        .collect()
}

pub fn models() -> Vec<Value> {
    let exe = exe();
    if !exe.is_file() {
        return vec![];
    }
    let mut cmd = Command::new(exe);
    cmd.arg("models").stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(cmd.output());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(30)) {
        Ok(Ok(o)) if o.status.success() => parse_models(&String::from_utf8_lossy(&o.stdout)),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_gemini_models_only() {
        let m = parse_models("Fetching available models...\ngemini-4-carbon-low\tGemini Carbon (Low)\nclaude-opus-5-5-low\tClaude Opus 5.5 (Low)\n");
        assert_eq!(m, vec![json!({"value": "gemini-4-carbon-low", "name": "Gemini Carbon (Low)"})]);
    }

    /// A session through its handshake, with one message waiting.
    fn open() -> (Acp, Out) {
        let mut a = Acp::new(&SpawnOpts { model: Some("gemini-x".into()), permission_mode: Some("manual".into()), ..Default::default() });
        a.start();
        assert!(a.prompt(&[json!({"type": "text", "text": "hi"})]).is_none(), "nothing goes before the session is open");
        assert_eq!(a.handle(r#"{"id":1,"result":{}}"#).send[0]["method"], "session/new");
        assert_eq!(a.handle(r#"{"id":2,"result":{"sessionId":"s1"}}"#).send[0]["method"], "session/set_model");
        let o = a.handle(r#"{"id":3,"result":{}}"#);
        assert_eq!(o.send[0]["params"]["modeId"], "default");
        let o = a.handle(r#"{"id":4,"result":{}}"#);
        (a, o)
    }

    #[test]
    fn handshake_then_prompt_then_reply() {
        let (mut a, o) = open();
        assert!(matches!(&o.events[0], Event::Init { session_id, .. } if session_id == "agy:s1"));
        assert_eq!(o.send[0]["method"], "session/prompt");
        let chunk = |t: &str| json!({"method": "session/update", "params": {"update": {"sessionUpdate": "agent_message_chunk", "messageId": "m1", "content": {"text": t}}}}).to_string();
        a.handle(&chunk("po"));
        a.handle(&chunk("ng"));
        assert!(a.prompt(&[json!({"type": "text", "text": "more"})]).is_none(), "one prompt at a time");
        let o = a.handle(r#"{"id":5,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(o.events[0], Event::Text { text: "pong".into(), sub: false });
        assert!(matches!(&o.events[1], Event::Result { text, is_error: false, .. } if text == "pong"));
        assert_eq!(o.send[0]["params"]["prompt"][0]["text"], "more", "the queued message goes next");
    }

    #[test]
    fn permission_cards_answer_with_the_offered_option() {
        let (mut a, _) = open();
        let ask = r#"{"method":"session/request_permission","id":"1","params":{"toolCall":{"name":"run_command","kind":"execute","args":{"CommandLine":"echo hi"}},"options":[{"optionId":"allow","kind":"allow_once"},{"optionId":"deny","kind":"reject_once"}]}}"#;
        let o = a.handle(ask);
        assert!(matches!(&o.events[0], Event::Permission { detail, .. } if detail == "echo hi"));
        let (_, _, input) = o.permission.unwrap();
        let yes = a.answer(&input, &Decision::Allow { answers: None }).unwrap();
        assert_eq!(yes[0]["id"], "1");
        assert_eq!(yes[0]["result"]["outcome"]["optionId"], "allow");
        assert!(a.answer(&input, &Decision::Allow { answers: None }).is_err(), "settled once");
        a.handle(ask);
        let no = a.answer(&input, &Decision::Deny { message: String::new(), interrupt: true }).unwrap();
        assert_eq!(no[0]["result"]["outcome"]["optionId"], "deny");
        assert_eq!(no[1]["method"], "session/cancel");
        let o = a.handle(r#"{"id":5,"result":{"stopReason":"cancelled"}}"#);
        assert!(matches!(&o.events[0], Event::Result { subtype, .. } if subtype == "interrupted"));
    }

    #[test]
    fn a_lost_session_starts_fresh_and_replay_stays_hidden() {
        let mut a = Acp::new(&SpawnOpts { model: Some("gemini-x".into()), resume: Some("agy:old".into()), ..Default::default() });
        a.start();
        assert_eq!(a.handle(r#"{"id":1,"result":{}}"#).send[0]["method"], "session/load");
        let replay = r#"{"method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"old"}}}}"#;
        assert!(a.handle(replay).events.is_empty());
        assert_eq!(a.handle(r#"{"id":2,"error":{"message":"Session not found"}}"#).send[0]["method"], "session/new");
    }
}
