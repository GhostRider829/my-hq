//! One driver for every agent that speaks the Agent Client Protocol (ACP): JSON-RPC,
//! one message per line, over the agent's stdin and stdout. Copilot, Antigravity and
//! OpenCode are all just a command line to this file. It turns what they say into the
//! same `Event`s Claude produces, so the rest of HQ treats every agent alike.
//!
//! HQ offers the agent no file or terminal access of its own, and never answers a
//! permission request by itself: each one becomes a card.

use crate::bridge::{clip, kill_tree, Event, Sink};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// ACP's "Authentication required".
const AUTH_REQUIRED: i64 = -32000;

#[derive(Clone, Debug, Default)]
pub struct AcpOpts {
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fail {
    pub text: String,
    pub auth: bool,
}

type Reply = Result<Value, Fail>;

struct Ask {
    /// JSON-RPC id, echoed back as sent (a number or a string, and 0 is valid).
    id: Value,
    options: Vec<(String, String)>,
}

struct Inner {
    name: String,
    cwd: PathBuf,
    stdin: Mutex<Option<ChildStdin>>,
    child: Mutex<Child>,
    pid: u32,
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, Sender<Reply>>>,
    asks: Mutex<HashMap<String, Ask>>,
    /// toolCallId -> what the agent said about it, because a permission request may
    /// carry only the id.
    tools: Mutex<HashMap<String, Value>>,
    text: Mutex<String>,
    session: Mutex<String>,
    queue: Mutex<VecDeque<String>>,
    busy: AtomicBool,
    stopping: AtomicBool,
    alive: AtomicBool,
    turns: AtomicU64,
    sink: Sink,
}

#[derive(Clone)]
pub struct Acp {
    inner: Arc<Inner>,
}

/// `%NAME%` replaced by the environment variable. Unknown names stay as they are.
pub fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%').map(|b| (&after[..b], &after[b + 1..])) {
            Some((name, tail)) if !name.is_empty() && std::env::var(name).is_ok() => {
                out.push_str(&std::env::var(name).unwrap_or_default());
                rest = tail;
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A command line split on spaces; double quotes keep a part together.
pub fn split_command(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The program's full path: as given, or searched on PATH plus the folders where
/// winget, npm and the installers put things (a running app has a stale PATH).
pub fn find_program(program: &str) -> Option<PathBuf> {
    let p = expand(program);
    let exts: &[&str] = if cfg!(windows) { &["", ".exe", ".cmd", ".bat"] } else { &[""] };
    let hit = |base: PathBuf| {
        exts.iter().find_map(|e| {
            // On Windows a file with no extension is a shell script npm leaves behind.
            if e.is_empty() && cfg!(windows) && base.extension().is_none() {
                return None;
            }
            let f = PathBuf::from(format!("{}{e}", base.display()));
            f.is_file().then_some(f)
        })
    };
    if p.contains('/') || p.contains('\\') {
        return hit(PathBuf::from(p));
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    for d in ["%LOCALAPPDATA%\\Microsoft\\WinGet\\Links", "%APPDATA%\\npm", "%USERPROFILE%\\.local\\bin", "%USERPROFILE%\\.opencode\\bin"] {
        dirs.push(PathBuf::from(expand(d)));
    }
    dirs.into_iter().filter(|d| d.is_absolute()).find_map(|d| hit(d.join(&p)))
}

/// An agent gets a project folder, never the whole home folder or a drive.
pub fn check_cwd(cwd: &Path, home: &Path) -> Result<(), String> {
    if !cwd.is_absolute() || !cwd.is_dir() {
        return Err(format!("This folder does not exist: {}", cwd.display()));
    }
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (c, h) = (real(cwd), real(home));
    if c.parent().is_none() || h.starts_with(&c) {
        return Err(format!("{} is too wide for an agent. Pick a project folder inside it.", cwd.display()));
    }
    Ok(())
}

fn text_of(content: &Value) -> String {
    match content["type"].as_str().unwrap_or("") {
        "text" => content["text"].as_str().unwrap_or("").to_string(),
        "" => String::new(),
        other => format!("[{other}]"),
    }
}

/// Everything the tool will do, so a card never hides part of it.
fn tool_detail(call: &Value) -> String {
    let mut parts: Vec<String> = vec![];
    let raw = &call["rawInput"];
    let command = raw["command"].as_str().or_else(|| raw["cmd"].as_str());
    if let Some(c) = command {
        parts.push(c.to_string());
    }
    match raw {
        Value::Object(m) => {
            let rest: serde_json::Map<String, Value> = m.iter().filter(|(k, v)| !(command.is_some() && matches!(k.as_str(), "command" | "cmd") && v.is_string())).map(|(k, v)| (k.clone(), v.clone())).collect();
            for (k, v) in rest {
                match v {
                    Value::Null => {}
                    Value::String(s) => parts.push(format!("{k}: {s}")),
                    v => parts.push(format!("{k}: {v}")),
                }
            }
        }
        Value::Null => {}
        Value::String(s) => parts.push(s.clone()),
        v => parts.push(v.to_string()),
    }
    for l in call["locations"].as_array().into_iter().flatten() {
        if let Some(p) = l["path"].as_str() {
            if !parts.iter().any(|x| x.contains(p)) {
                parts.push(p.to_string());
            }
        }
    }
    for c in call["content"].as_array().into_iter().flatten() {
        if c["type"] == "diff" {
            parts.push(format!("{}\n--- before\n{}\n+++ after\n{}", c["path"].as_str().unwrap_or(""), c["oldText"].as_str().unwrap_or("(new file)"), c["newText"].as_str().unwrap_or("")));
        }
    }
    parts.join("\n")
}

/// The later message wins, field by field.
fn merge(old: Option<&Value>, new: &Value) -> Value {
    let mut out = old.cloned().unwrap_or_else(|| json!({}));
    if let (Some(o), Some(n)) = (out.as_object_mut(), new.as_object()) {
        for (k, v) in n {
            if !v.is_null() {
                o.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

fn ask_title(name: &str, call: &Value) -> String {
    let what = match call["kind"].as_str().unwrap_or("") {
        "execute" => "run a command",
        "edit" => "change a file",
        "delete" => "delete something",
        "move" => "move a file",
        "read" => "read a file",
        "search" => "search",
        "fetch" => "open a web address",
        _ => return format!("{name} asks: {}", call["title"].as_str().unwrap_or("permission to continue")),
    };
    format!("{name} wants to {what}")
}

impl Acp {
    pub fn spawn(o: AcpOpts, sink: Sink) -> Result<Acp, String> {
        let mut cmd = Command::new(&o.program);
        cmd.current_dir(&o.cwd).args(&o.args).envs(o.env.iter().map(|(k, v)| (k, v)));
        // This variable makes Copilot approve everything on its own.
        cmd.env_remove("COPILOT_ALLOW_ALL");
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Could not start {}: {e}", o.name))?;
        let stdin = child.stdin.take();
        let (Some(stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            return Err(format!("{} started without output pipes.", o.name));
        };
        let inner = Arc::new(Inner {
            name: o.name,
            cwd: o.cwd,
            pid: child.id(),
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            next: AtomicU64::new(1),
            waiting: Mutex::new(HashMap::new()),
            asks: Mutex::new(HashMap::new()),
            tools: Mutex::new(HashMap::new()),
            text: Mutex::new(String::new()),
            session: Mutex::new(String::new()),
            queue: Mutex::new(VecDeque::new()),
            busy: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            turns: AtomicU64::new(0),
            sink,
        });
        let me = Acp { inner };

        let err = Arc::new(Mutex::new(String::new()));
        let err2 = err.clone();
        let err_thread = std::thread::spawn(move || {
            // Keep the end: that is where the reason is.
            let mut buf = [0u8; 4096];
            while let Ok(n) = stderr.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut s = err2.lock().unwrap();
                s.push_str(&String::from_utf8_lossy(&buf[..n]));
                let extra = s.chars().count().saturating_sub(4000);
                if extra > 0 {
                    *s = s.chars().skip(extra).collect();
                }
            }
        });

        let reader = me.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n') {
                let Ok(line) = line else { break };
                if let Ok(v) = serde_json::from_str::<Value>(String::from_utf8_lossy(&line).trim()) {
                    reader.incoming(&v);
                }
            }
            let _ = err_thread.join();
            let code = reader.inner.child.lock().ok().and_then(|mut c| c.wait().ok()).and_then(|s| s.code());
            reader.flush();
            let during_turn = reader.inner.busy.load(Ordering::SeqCst);
            reader.inner.alive.store(false, Ordering::SeqCst);
            reader.inner.queue.lock().unwrap().clear();
            reader.inner.asks.lock().unwrap().clear();
            (reader.inner.sink)(Event::Exited { code, stderr: clip(&err.lock().unwrap(), 2000), during_turn });
            // Dropping the senders wakes whoever is still waiting for a reply.
            reader.inner.waiting.lock().unwrap().clear();
        });
        Ok(me)
    }

    fn write(&self, v: &Value) -> Result<(), String> {
        let mut g = self.inner.stdin.lock().unwrap();
        let gone = || format!("{} is not running.", self.inner.name);
        let w = g.as_mut().ok_or_else(gone)?;
        w.write_all(format!("{v}\n").as_bytes()).and_then(|_| w.flush()).map_err(|_| gone())
    }

    fn request(&self, method: &str, params: Value, timeout: Option<Duration>) -> Reply {
        let fail = |text: String| Fail { text, auth: false };
        let id = self.inner.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        self.inner.waiting.lock().unwrap().insert(id, tx);
        if !self.is_alive() {
            self.inner.waiting.lock().unwrap().remove(&id);
            return Err(fail(format!("{} is not running.", self.inner.name)));
        }
        if let Err(e) = self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})) {
            self.inner.waiting.lock().unwrap().remove(&id);
            return Err(fail(e));
        }
        let got = match timeout {
            Some(t) => rx.recv_timeout(t).map_err(|e| match e {
                std::sync::mpsc::RecvTimeoutError::Timeout => format!("{} did not answer in {} seconds.", self.inner.name, t.as_secs()),
                _ => format!("{} stopped.", self.inner.name),
            }),
            None => rx.recv().map_err(|_| format!("{} stopped.", self.inner.name)),
        };
        self.inner.waiting.lock().unwrap().remove(&id);
        got.map_err(fail)?
    }

    fn flush(&self) {
        let t = std::mem::take(&mut *self.inner.text.lock().unwrap());
        if !t.trim().is_empty() {
            (self.inner.sink)(Event::Text { text: t.trim().to_string(), sub: false });
        }
    }

    fn incoming(&self, v: &Value) {
        let method = v["method"].as_str().unwrap_or("");
        if method.is_empty() {
            let Some(tx) = v["id"].as_u64().and_then(|id| self.inner.waiting.lock().unwrap().remove(&id)) else { return };
            let reply = match v.get("error").filter(|e| !e.is_null()) {
                Some(e) => {
                    let more = e["data"]["details"].as_str().or_else(|| e["data"]["message"].as_str()).or_else(|| e["data"].as_str()).unwrap_or("");
                    let msg = e["message"].as_str().unwrap_or("Unknown error");
                    let text = if more.is_empty() || more == msg { msg.to_string() } else { format!("{msg}: {more}") };
                    Err(Fail { text: clip(&text, 800), auth: e["code"].as_i64() == Some(AUTH_REQUIRED) })
                }
                None => Ok(v["result"].clone()),
            };
            let _ = tx.send(reply);
            return;
        }
        if method == "session/update" {
            return self.update(&v["params"]["update"]);
        }
        let Some(id) = v.get("id").cloned() else { return };
        if method == "session/request_permission" {
            return self.asked(id, &v["params"]);
        }
        // File and terminal calls: HQ said it has none, so an agent that tries is told no.
        let _ = self.write(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "HQ does not offer this."}}));
    }

    fn update(&self, u: &Value) {
        let i = &self.inner;
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" => {
                let t = text_of(&u["content"]);
                if !t.is_empty() {
                    i.text.lock().unwrap().push_str(&t);
                    (i.sink)(Event::TextDelta { text: t });
                }
            }
            k @ ("tool_call" | "tool_call_update") => {
                let id = u["toolCallId"].as_str().unwrap_or("").to_string();
                let (call, first) = {
                    let mut tools = i.tools.lock().unwrap();
                    let old = tools.get(&id);
                    let first = old.is_none();
                    let call = merge(old, u);
                    tools.insert(id.clone(), call.clone());
                    (call, first)
                };
                if k == "tool_call" || first {
                    self.flush();
                    (i.sink)(Event::Tool {
                        id: id.clone(),
                        name: call["kind"].as_str().unwrap_or("tool").into(),
                        summary: clip(call["title"].as_str().unwrap_or("Tool"), 200),
                        detail: clip(&tool_detail(&call), 4000),
                        sub: false,
                    });
                }
                let status = u["status"].as_str().unwrap_or("");
                if matches!(status, "completed" | "failed") {
                    let out: Vec<String> = call["content"].as_array().into_iter().flatten().map(|c| if c["type"] == "content" { text_of(&c["content"]) } else { c["path"].as_str().unwrap_or("").to_string() }).filter(|t| !t.is_empty()).collect();
                    (i.sink)(Event::ToolDone { id, is_error: status == "failed", preview: clip(&out.join("\n"), 2000) });
                }
            }
            _ => {}
        }
    }

    fn asked(&self, id: Value, p: &Value) {
        let i = &self.inner;
        if i.stopping.load(Ordering::SeqCst) {
            let _ = self.write(&json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "cancelled"}}}));
            return;
        }
        self.flush();
        let call = merge(i.tools.lock().unwrap().get(p["toolCall"]["toolCallId"].as_str().unwrap_or("")), &p["toolCall"]);
        let options: Vec<(String, String)> = p["options"].as_array().into_iter().flatten().map(|o| (o["kind"].as_str().unwrap_or("").to_string(), o["optionId"].as_str().unwrap_or("").to_string())).collect();
        let has = |k: &str| options.iter().any(|(kind, _)| kind == k);
        let offers = json!({"once": has("allow_once"), "always": has("allow_always")});
        let key = format!("acp-{}", i.next.fetch_add(1, Ordering::SeqCst));
        let title = ask_title(&i.name, &call);
        let said = call["title"].as_str().unwrap_or("");
        let mut detail = tool_detail(&call);
        if !said.is_empty() && !detail.contains(said) && !title.contains(said) {
            detail = if detail.is_empty() { said.into() } else { format!("{said}\n{detail}") };
        }
        i.asks.lock().unwrap().insert(key.clone(), Ask { id, options });
        (i.sink)(Event::Permission { request_id: key, tool: call["kind"].as_str().unwrap_or("").into(), title, detail, kind: "acp".into(), questions: offers });
    }

    /// `allow` (this once), `always` (only if the agent offered it) or `deny`.
    pub fn answer(&self, key: &str, decision: &str) -> Result<(), String> {
        let mut asks = self.inner.asks.lock().unwrap();
        let ask = asks.get(key).ok_or("That request is already settled.")?;
        let pick = |kinds: &[&str]| kinds.iter().find_map(|k| ask.options.iter().find(|(kind, _)| kind == k)).map(|(_, id)| id.clone());
        let outcome = match decision {
            "allow" => json!({"outcome": "selected", "optionId": pick(&["allow_once"]).ok_or("This agent does not offer a one time yes.")?}),
            "always" => json!({"outcome": "selected", "optionId": pick(&["allow_always"]).ok_or("This agent does not offer that.")?}),
            // Only the one time no: "reject always" would silently outlive this card.
            "deny" => pick(&["reject_once"]).map(|o| json!({"outcome": "selected", "optionId": o})).unwrap_or(json!({"outcome": "cancelled"})),
            x => return Err(format!("Unknown decision {x}.")),
        };
        self.write(&json!({"jsonrpc": "2.0", "id": ask.id, "result": {"outcome": outcome}}))?;
        asks.remove(key);
        Ok(())
    }

    /// Handshake and session. Costs nothing: no message is sent to a model.
    pub fn open(&self) -> Result<(), Fail> {
        if !self.inner.session.lock().unwrap().is_empty() {
            return Ok(());
        }
        let init = self.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false}, "clientInfo": {"name": "hq", "title": "HQ", "version": env!("CARGO_PKG_VERSION")}}),
            Some(Duration::from_secs(45)),
        )?;
        if init["protocolVersion"].as_i64() != Some(1) {
            return Err(Fail { text: format!("{} speaks version {} of the agent protocol. HQ knows version 1.", self.inner.name, init["protocolVersion"]), auth: false });
        }
        let s = self.request("session/new", json!({"cwd": self.inner.cwd.display().to_string(), "mcpServers": []}), Some(Duration::from_secs(60)))?;
        let id = s["sessionId"].as_str().filter(|x| !x.is_empty()).ok_or_else(|| Fail { text: format!("{} did not open a session.", self.inner.name), auth: false })?.to_string();
        // An "approve everything" switch that starts on gets turned off before any work.
        for o in s["configOptions"].as_array().into_iter().flatten() {
            if o["category"] == "permissions" && o["currentValue"] != "off" && o.to_string().contains("\"value\":\"off\"") {
                self.request("session/set_config_option", json!({"sessionId": id, "configId": o["id"], "value": "off"}), Some(Duration::from_secs(20)))
                    .map_err(|e| Fail { text: format!("{} is set to approve everything and HQ could not turn that off: {}", self.inner.name, e.text), auth: false })?;
            }
        }
        *self.inner.session.lock().unwrap() = id;
        Ok(())
    }

    /// Takes a message any time. One that arrives mid-turn runs right after it.
    pub fn prompt(&self, text: &str) -> Result<(), String> {
        if !self.is_alive() {
            return Err(format!("{} is not running.", self.inner.name));
        }
        let mut q = self.inner.queue.lock().unwrap();
        q.push_back(text.to_string());
        if !self.inner.busy.swap(true, Ordering::SeqCst) {
            self.inner.stopping.store(false, Ordering::SeqCst);
            let me = self.clone();
            std::thread::spawn(move || me.work());
        }
        Ok(())
    }

    fn work(&self) {
        for n in 0.. {
            let text = {
                let mut q = self.inner.queue.lock().unwrap();
                match q.pop_front() {
                    Some(t) => {
                        if n > 0 {
                            self.inner.stopping.store(false, Ordering::SeqCst);
                        }
                        t
                    }
                    None => {
                        self.inner.busy.store(false, Ordering::SeqCst);
                        return;
                    }
                }
            };
            if n > 0 {
                // A queued message: the turn before it already reported its end.
                (self.inner.sink)(Event::Init { session_id: self.inner.session.lock().unwrap().clone(), model: String::new(), cwd: String::new(), permission_mode: String::new() });
            }
            let got = self.open().and_then(|_| {
                if self.inner.stopping.load(Ordering::SeqCst) {
                    return Ok(json!({"stopReason": "cancelled"}));
                }
                let sid = self.inner.session.lock().unwrap().clone();
                self.request("session/prompt", json!({"sessionId": sid, "prompt": [{"type": "text", "text": text}]}), None)
            });
            if !self.is_alive() {
                self.inner.busy.store(false, Ordering::SeqCst);
                return; // the reader thread already reported it
            }
            self.flush();
            let left: Vec<String> = self.inner.asks.lock().unwrap().drain().map(|(k, _)| k).collect();
            for k in left {
                (self.inner.sink)(Event::PermissionGone { request_id: k });
            }
            let name = &self.inner.name;
            let (subtype, is_error, text, auth) = match got {
                Ok(r) => match r["stopReason"].as_str().unwrap_or("") {
                    "end_turn" => ("success", false, String::new(), false),
                    "cancelled" => ("interrupted", true, String::new(), false),
                    "max_tokens" => ("max_tokens", true, format!("{name} hit its length limit."), false),
                    "max_turn_requests" => ("max_turns", true, format!("{name} hit its step limit."), false),
                    "refusal" => ("refusal", true, format!("{name} refused this one."), false),
                    x => ("error", true, format!("{name} stopped: {x}"), false),
                },
                Err(f) => ("error", true, f.text, f.auth),
            };
            self.inner.turns.fetch_add(1, Ordering::SeqCst);
            (self.inner.sink)(Event::Result {
                subtype: subtype.into(),
                is_error,
                text,
                session_id: self.inner.session.lock().unwrap().clone(),
                duration_ms: 0,
                cost_usd: 0.0,
                num_turns: 1,
                windows: Default::default(),
                bookkeeping: false,
                auth_problem: auth,
            });
        }
    }

    /// Stop this turn and drop what was queued. An agent that ignores it for 8 seconds
    /// gets its process killed.
    pub fn stop(&self) -> bool {
        self.inner.queue.lock().unwrap().clear();
        if !self.is_busy() {
            return false;
        }
        self.inner.stopping.store(true, Ordering::SeqCst);
        let sid = self.inner.session.lock().unwrap().clone();
        if !sid.is_empty() {
            let _ = self.write(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": sid}}));
        }
        let asks: Vec<(String, Ask)> = self.inner.asks.lock().unwrap().drain().collect();
        for (key, a) in asks {
            let _ = self.write(&json!({"jsonrpc": "2.0", "id": a.id, "result": {"outcome": {"outcome": "cancelled"}}}));
            (self.inner.sink)(Event::PermissionGone { request_id: key });
        }
        let (me, turn) = (self.clone(), self.inner.turns.load(Ordering::SeqCst));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            if me.is_busy() && me.inner.turns.load(Ordering::SeqCst) == turn {
                me.kill();
            }
        });
        true
    }

    pub fn is_busy(&self) -> bool {
        self.is_alive() && self.inner.busy.load(Ordering::SeqCst)
    }
    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }
    pub fn kill(&self) {
        if self.is_alive() {
            kill_tree(self.inner.pid);
        }
        self.inner.stdin.lock().unwrap().take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines() {
        assert_eq!(split_command(r#""C:\a b\x.exe" --acp  --cap 20"#), ["C:\\a b\\x.exe", "--acp", "--cap", "20"]);
        assert_eq!(split_command("  "), Vec::<String>::new());
        assert_eq!(split_command(r#"x "" y"#), ["x", "", "y"]);
        std::env::set_var("HQ_ACP_T", "C:\\x y");
        assert_eq!(expand("%HQ_ACP_T%\\b 50% %NOPE_X%"), "C:\\x y\\b 50% %NOPE_X%");
    }

    #[test]
    fn wide_folders_are_refused() {
        let home = std::env::temp_dir().join(format!("hq-acp-{}", std::process::id()));
        let proj = home.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        assert!(check_cwd(&home, &home).is_err());
        assert!(check_cwd(home.parent().unwrap(), &home).is_err());
        assert!(check_cwd(home.ancestors().last().unwrap(), &home).is_err());
        assert!(check_cwd(Path::new("proj"), &home).is_err());
        assert!(check_cwd(&proj, &home).is_ok());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn cards_show_everything() {
        let c = json!({"kind": "execute", "title": "Do it", "rawInput": {"command": "rm a\nrm b", "description": "Tidy", "sudo": true}});
        assert_eq!(ask_title("Copilot", &c), "Copilot wants to run a command");
        let d = tool_detail(&c);
        assert!(d.contains("rm a\nrm b") && d.contains("description: Tidy") && d.contains("sudo: true"), "{d}");
        let e = json!({"kind": "edit", "content": [{"type": "diff", "path": "a.txt", "oldText": null, "newText": "hi"}]});
        assert!(tool_detail(&e).contains("a.txt") && tool_detail(&e).contains("hi"));
        assert_eq!(merge(Some(&c), &json!({"toolCallId": "1", "title": null}))["title"], "Do it");
    }
}
