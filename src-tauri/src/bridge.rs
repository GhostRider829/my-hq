//! Claude Code CLI bridge.
//!
//! One long-lived `claude -p` process per conversation, driven with the SDK
//! stream-json protocol: user messages and control requests go in on stdin as
//! JSON lines, every event comes back on stdout as JSON lines. Same protocol the
//! Cursor extension and the Agent SDK use, so the user's own settings, hooks,
//! skills, CLAUDE.md files and memory all load exactly as they do there.
//!
//! Nothing here depends on Tauri, so the integration tests drive it directly.

use crate::gemini;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What to start.
#[derive(Clone, Debug, Default)]
pub struct SpawnOpts {
    pub exe: PathBuf,
    pub cwd: PathBuf,
    /// Session id to continue (`--resume`).
    pub resume: Option<String>,
    /// Model alias or full name (`--model`). None = the user's default.
    pub model: Option<String>,
    /// `--permission-mode`. "auto" = what Cursor runs: routine work is approved,
    /// risky actions still get stopped. None = Claude Code's own default.
    pub permission_mode: Option<String>,
    /// `--effort`. None = the user's default.
    pub effort: Option<String>,
    /// HQ's standing note plus project instructions (`--append-system-prompt`).
    pub append_prompt: Option<String>,
    /// Extra settings JSON for this run only (`--settings`).
    pub settings: Option<String>,
    /// Extra folders Claude may read without asking (`--add-dir`).
    pub add_dirs: Vec<String>,
    /// Extra environment for the child (tests point NOTCH_DIR at a temp folder).
    pub env: Vec<(String, String)>,
}

/// Something still running after the main thread handed back: a background
/// subagent, or a background shell command.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TaskInfo {
    pub id: String,
    /// "agent" or "command".
    pub kind: String,
    pub label: String,
}

/// Everything the UI needs, already boiled down from the raw CLI stream.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Init { session_id: String, model: String, cwd: String, permission_mode: String },
    /// A streamed piece of assistant text (main thread only).
    TextDelta { text: String },
    /// A finished assistant text block. `sub` = written inside a subagent.
    Text { text: String, sub: bool },
    Tool { id: String, name: String, summary: String, detail: String, sub: bool },
    ToolDone { id: String, is_error: bool, preview: String },
    /// Claude Code wants a yes/no (or an answer to AskUserQuestion) from the host.
    Permission { request_id: String, tool: String, title: String, detail: String, kind: String, questions: Value },
    /// The request was settled somewhere else (the notch, a hook) or withdrawn.
    PermissionGone { request_id: String },
    /// The full list of background tasks, sent every time it changes.
    Tasks { tasks: Vec<TaskInfo> },
    /// What one of them is doing right now.
    TaskStep { id: String, text: String },
    /// What the main thread's last request put in the prompt cache: its size, and
    /// how long the cache lives from now (0 = same as before).
    Cache { tokens: u64, ttl_ms: u64 },
    /// The CLI switched permission mode (a plan got approved, for one).
    Mode { mode: String },
    /// Slash commands and models, from the handshake.
    Caps { commands: Value, models: Value },
    Usage { five_hour: Option<f64>, seven_day: Option<f64> },
    Result {
        subtype: String,
        is_error: bool,
        text: String,
        session_id: String,
        duration_ms: u64,
        cost_usd: f64,
        num_turns: u64,
        /// Context window size per model used so far.
        windows: BTreeMap<String, u64>,
        /// An empty result Claude Code emits while filing a background task's
        /// notification. Nothing was said, and it does not answer the user.
        bookkeeping: bool,
        auth_problem: bool,
    },
    /// A stdout line that was not JSON (rare; kept so nothing is silently lost).
    Log { text: String },
    /// The process is gone. `during_turn` = it died before finishing a reply.
    Exited { code: Option<i32>, stderr: String, during_turn: bool },
}

pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

/// The user's answer to a permission request.
#[derive(Clone, Debug)]
pub enum Decision {
    Allow { answers: Option<HashMap<String, String>> },
    Deny { message: String, interrupt: bool },
}

struct Inner {
    stdin: Mutex<Option<ChildStdin>>,
    child: Mutex<Child>,
    pid: u32,
    /// request_id -> (tool name, original input), kept so Allow can echo the input back.
    pending: Mutex<HashMap<String, (String, Value)>>,
    busy: AtomicBool,
    /// Finished turns. Lets Stop tell "still the turn I stopped" from a newer one.
    turns: AtomicU64,
    tasks: Mutex<Vec<TaskInfo>>,
    alive: AtomicBool,
    session_id: Mutex<Option<String>>,
    counter: AtomicU64,
    /// Set for a Gemini process: where its protocol stands.
    gemini: Option<Mutex<gemini::Acp>>,
    /// Stop was pressed on a Gemini turn.
    stopped: AtomicBool,
    /// Replaced by another process: nothing from this one reaches the UI.
    muted: AtomicBool,
}

fn write_line(inner: &Inner, v: &Value) -> Result<(), String> {
    let mut guard = inner.stdin.lock().unwrap();
    let Some(stdin) = guard.as_mut() else {
        return Err("Claude Code is not running.".into());
    };
    let mut line = v.to_string();
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .and_then(|_| stdin.flush())
        .map_err(|e| format!("Claude Code is not running ({e})."))
}

/// A live conversation with one `claude` process.
#[derive(Clone)]
pub struct Conversation {
    inner: Arc<Inner>,
}

pub fn clip(s: &str, n: usize) -> String {
    let t = s.trim();
    if t.chars().count() <= n {
        return t.to_string();
    }
    let mut out: String = t.chars().take(n.saturating_sub(1)).collect();
    out = out.trim_end().to_string();
    out.push('…');
    out
}

fn base_name(p: &str) -> String {
    p.rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or(p).to_string()
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

fn sget<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// Compact one-line label for a tool call ("Read notes.md", "Bash: list files").
pub fn tool_summary(name: &str, input: &Value) -> (String, String) {
    let path = [sget(input, "file_path"), sget(input, "notebook_path"), sget(input, "path")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("");
    let cmd = sget(input, "command");
    match name {
        "Bash" | "PowerShell" => {
            let d = sget(input, "description");
            let label = if d.is_empty() { clip(first_line(cmd), 80) } else { clip(d, 80) };
            (format!("{name}: {label}"), clip(cmd, 600))
        }
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" if !path.is_empty() => {
            let verb = if name == "MultiEdit" || name == "NotebookEdit" { "Edit" } else { name };
            (format!("{verb} {}", base_name(path)), path.to_string())
        }
        "Grep" | "Glob" => {
            let pat = sget(input, "pattern");
            let where_ = if path.is_empty() { String::new() } else { format!(" in {}", base_name(path)) };
            (format!("{name}: {}{where_}", clip(pat, 60)), pat.to_string())
        }
        "WebFetch" => (format!("Fetch {}", clip(sget(input, "url"), 70)), sget(input, "url").to_string()),
        "WebSearch" => (format!("Search: {}", clip(sget(input, "query"), 70)), sget(input, "query").to_string()),
        "Task" | "Agent" => {
            let d = sget(input, "description");
            (format!("Agent: {}", clip(d, 70)), clip(sget(input, "prompt"), 600))
        }
        "Skill" => (format!("Skill: {}", sget(input, "skill")), clip(sget(input, "args"), 300)),
        "TodoWrite" => ("Update the todo list".into(), String::new()),
        "AskUserQuestion" => ("Asks you a question".into(), String::new()),
        "ExitPlanMode" => ("Plan ready for review".into(), clip(sget(input, "plan"), 600)),
        _ => {
            let label = if let Some(rest) = name.strip_prefix("mcp__") {
                let parts: Vec<&str> = rest.split("__").collect();
                if parts.len() >= 2 {
                    format!("{}: {}", parts[0].trim_start_matches("claude_ai_"), parts[parts.len() - 1])
                } else {
                    name.to_string()
                }
            } else if !path.is_empty() {
                format!("{name} {}", base_name(path))
            } else {
                name.to_string()
            };
            (label, clip(&input.to_string(), 600))
        }
    }
}

/// (title, detail, kind) for a permission card. Mirrors notch-permission.py's wording.
pub fn describe_permission(tool: &str, input: &Value) -> (String, String, String) {
    let path = [sget(input, "file_path"), sget(input, "notebook_path"), sget(input, "path")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("");
    let kind = match tool {
        "AskUserQuestion" => "question",
        "ExitPlanMode" => "plan",
        _ => "tool",
    }
    .to_string();
    let (title, detail) = match tool {
        "Bash" | "PowerShell" => {
            let d = sget(input, "description");
            let t = if d.is_empty() { format!("Run {tool}") } else { format!("{tool}: {d}") };
            (t, clip(sget(input, "command"), 1200))
        }
        "Edit" if !path.is_empty() => (
            format!("Edit {}", base_name(path)),
            format!("{path}\n- {}\n+ {}", clip(sget(input, "old_string"), 400), clip(sget(input, "new_string"), 400)),
        ),
        "Write" if !path.is_empty() => {
            (format!("Write {}", base_name(path)), format!("{path}\n{}", clip(sget(input, "content"), 600)))
        }
        "ExitPlanMode" => ("Approve the plan?".into(), clip(sget(input, "plan"), 3000)),
        "AskUserQuestion" => ("Claude has a question".into(), String::new()),
        _ => {
            let (s, d) = tool_summary(tool, input);
            (s, d)
        }
    };
    (title, detail, kind)
}

fn questions_of(input: &Value) -> Value {
    let mut out = vec![];
    if let Some(qs) = input.get("questions").and_then(Value::as_array) {
        for q in qs.iter().take(4) {
            let opts: Vec<Value> = q
                .get("options")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .take(6)
                        .map(|o| json!({"label": sget(o, "label"), "description": sget(o, "description")}))
                        .collect()
                })
                .unwrap_or_default();
            out.push(json!({
                "question": sget(q, "question"),
                "header": sget(q, "header"),
                "multiSelect": q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false),
                "options": opts,
            }));
        }
    }
    Value::Array(out)
}

fn result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub fn looks_like_auth_problem(text: &str) -> bool {
    let t = text.to_lowercase();
    ["/login", "not logged in", "invalid api key", "please run claude auth", "oauth token", "authentication_error"]
        .iter()
        .any(|k| t.contains(k))
}

/// (prompt tokens, cache lifetime) of one API reply. None for replies that never
/// reached the API, like the output of /context.
pub fn cache_of(u: &Value) -> Option<(u64, u64)> {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let tokens = n(&u["input_tokens"]) + n(&u["cache_read_input_tokens"]) + n(&u["cache_creation_input_tokens"]);
    let made = &u["cache_creation"];
    let ttl = if n(&made["ephemeral_1h_input_tokens"]) > 0 {
        3_600_000
    } else if n(&made["ephemeral_5m_input_tokens"]) > 0 {
        300_000
    } else {
        0
    };
    (tokens > 0).then_some((tokens, ttl))
}

fn caps_of(r: &Value) -> Option<Event> {
    let commands = r["commands"]
        .as_array()?
        .iter()
        .map(|c| json!({"name": sget(c, "name"), "description": clip(sget(c, "description"), 200), "hint": sget(c, "argumentHint")}))
        .collect();
    let models = r["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| json!({"value": sget(m, "value"), "name": sget(m, "displayName"), "description": sget(m, "description"), "resolved": sget(m, "resolvedModel"), "efforts": m["supportedEffortLevels"]}))
                .collect()
        })
        .unwrap_or_default();
    Some(Event::Caps { commands: Value::Array(commands), models: Value::Array(models) })
}

fn task_info(t: &Value) -> TaskInfo {
    let agent = sget(t, "task_type").contains("agent");
    let label = clip(sget(t, "description"), 80);
    TaskInfo {
        id: sget(t, "task_id").into(),
        kind: if agent { "agent" } else { "command" }.into(),
        label: if label.is_empty() { "Background task".into() } else { label },
    }
}

/// Turn one stdout line into zero or more UI events. Control requests are
/// returned as `Permission` events; the caller remembers their input.
pub fn parse_line(line: &str) -> (Vec<Event>, Option<(String, String, Value)>) {
    let mut out = vec![];
    let v: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => {
            out.push(Event::Log { text: clip(line, 500) });
            return (out, None);
        }
    };
    let sub = v.get("parent_tool_use_id").map(|p| !p.is_null()).unwrap_or(false);
    match sget(&v, "type") {
        "system" if sget(&v, "subtype") == "init" => out.push(Event::Init {
            session_id: sget(&v, "session_id").into(),
            model: sget(&v, "model").into(),
            cwd: sget(&v, "cwd").into(),
            permission_mode: sget(&v, "permissionMode").into(),
        }),
        "control_response" => out.extend(caps_of(&v["response"]["response"])),
        "system" if sget(&v, "subtype") == "status" && !sget(&v, "permissionMode").is_empty() => {
            out.push(Event::Mode { mode: sget(&v, "permissionMode").into() });
        }
        "system" if sget(&v, "subtype") == "background_tasks_changed" => {
            let tasks = v["tasks"].as_array().map(|a| a.iter().map(task_info).collect()).unwrap_or_default();
            out.push(Event::Tasks { tasks });
        }
        "system" if sget(&v, "subtype") == "task_progress" => {
            let text = clip(sget(&v, "description"), 100);
            out.push(Event::TaskStep { id: sget(&v, "task_id").into(), text });
        }
        "stream_event" if !sub => {
            let e = &v["event"];
            if sget(e, "type") == "content_block_delta" && sget(&e["delta"], "type") == "text_delta" {
                let t = sget(&e["delta"], "text");
                if !t.is_empty() {
                    out.push(Event::TextDelta { text: t.into() });
                }
            }
        }
        "assistant" => {
            if !sub {
                if let Some((tokens, ttl_ms)) = cache_of(&v["message"]["usage"]) {
                    out.push(Event::Cache { tokens, ttl_ms });
                }
            }
            if let Some(blocks) = v["message"]["content"].as_array() {
                for b in blocks {
                    match sget(b, "type") {
                        "text" => {
                            let t = sget(b, "text");
                            if !t.trim().is_empty() {
                                out.push(Event::Text { text: t.into(), sub });
                            }
                        }
                        "tool_use" => {
                            let name = sget(b, "name");
                            let (summary, detail) = tool_summary(name, &b["input"]);
                            out.push(Event::Tool { id: sget(b, "id").into(), name: name.into(), summary, detail, sub });
                        }
                        _ => {}
                    }
                }
            }
        }
        "user" => {
            if let Some(blocks) = v["message"]["content"].as_array() {
                for b in blocks {
                    if sget(b, "type") == "tool_result" {
                        out.push(Event::ToolDone {
                            id: sget(b, "tool_use_id").into(),
                            is_error: b.get("is_error").and_then(Value::as_bool).unwrap_or(false),
                            preview: clip(&result_text(&b["content"]), 300),
                        });
                    }
                }
            }
        }
        "result" => {
            let text = sget(&v, "result").to_string();
            let is_error = v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
            let errors = v.get("errors").map(|e| e.to_string()).unwrap_or_default();
            let num_turns = v.get("num_turns").and_then(Value::as_u64).unwrap_or(0);
            out.push(Event::Result {
                bookkeeping: !is_error && num_turns == 0 && sget(&v["origin"], "kind") == "task-notification",
                subtype: sget(&v, "subtype").into(),
                is_error,
                auth_problem: is_error && (looks_like_auth_problem(&text) || looks_like_auth_problem(&errors)),
                text,
                session_id: sget(&v, "session_id").into(),
                duration_ms: v.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
                cost_usd: v.get("total_cost_usd").and_then(Value::as_f64).unwrap_or(0.0),
                num_turns,
                windows: v["modelUsage"]
                    .as_object()
                    .map(|m| m.iter().filter_map(|(k, u)| u["contextWindow"].as_u64().map(|w| (k.clone(), w))).collect())
                    .unwrap_or_default(),
            });
        }
        "rate_limit_event" => {
            let w = &v["rate_limit_info"]["unifiedWindows"];
            let pct = |k: &str| w[k]["utilization"].as_f64().map(|u| (u * 1000.0).round() / 10.0);
            out.push(Event::Usage { five_hour: pct("five_hour"), seven_day: pct("seven_day") });
        }
        "control_request" => {
            let req = &v["request"];
            if sget(req, "subtype") == "can_use_tool" {
                let id = sget(&v, "request_id").to_string();
                let tool = sget(req, "tool_name").to_string();
                let input = req.get("input").cloned().unwrap_or(json!({}));
                let (title, detail, kind) = describe_permission(&tool, &input);
                let questions = if tool == "AskUserQuestion" { questions_of(&input) } else { json!([]) };
                out.push(Event::Permission { request_id: id.clone(), tool: tool.clone(), title, detail, kind, questions });
                return (out, Some((id, tool, input)));
            }
        }
        "control_cancel_request" => out.push(Event::PermissionGone { request_id: sget(&v, "request_id").into() }),
        _ => {}
    }
    (out, None)
}

/// The control_response line that answers a can_use_tool request.
pub fn permission_response(request_id: &str, tool: &str, input: &Value, d: &Decision) -> Result<Value, String> {
    let inner = match d {
        Decision::Allow { answers } => {
            let mut updated = input.clone();
            if tool == "AskUserQuestion" {
                let a = answers.clone().unwrap_or_default();
                let clean: serde_json::Map<String, Value> = a
                    .into_iter()
                    .filter(|(_, v)| !v.trim().is_empty())
                    .map(|(k, v)| (k, Value::String(v)))
                    .collect();
                if clean.is_empty() {
                    return Err("Pick an answer first.".into());
                }
                updated["answers"] = Value::Object(clean);
            }
            json!({"behavior": "allow", "updatedInput": updated})
        }
        Decision::Deny { message, interrupt } => json!({"behavior": "deny", "message": message, "interrupt": interrupt}),
    };
    Ok(json!({
        "type": "control_response",
        "response": {"subtype": "success", "request_id": request_id, "response": inner}
    }))
}

/// Kill a process and everything it started (shells, MCP servers).
pub fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
    }
}

/// A value for a flag. One that starts with a dash would be read as a flag of its own.
fn flag_value(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|v| !v.is_empty() && !v.starts_with('-'))
}

/// Say so instead of quietly starting something else than what was asked for.
fn check_flags(opts: &SpawnOpts) -> Result<(), String> {
    for (what, v) in [("model", &opts.model), ("effort", &opts.effort), ("permission mode", &opts.permission_mode), ("chat id", &opts.resume)] {
        if v.as_deref().is_some_and(|v| v.trim().starts_with('-')) {
            return Err(format!("That {what} is not valid."));
        }
    }
    Ok(())
}

pub fn build_command(opts: &SpawnOpts) -> Command {
    let mut cmd = Command::new(&opts.exe);
    cmd.current_dir(&opts.cwd)
        .args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"])
        .arg("--include-partial-messages")
        // Permission prompts come to us as can_use_tool control requests. The
        // user's PermissionRequest hook (the notch) still runs first and races us.
        .args(["--permission-prompt-tool", "stdio"]);
    if let Some(m) = flag_value(&opts.model) {
        cmd.args(["--model", m]);
    }
    if let Some(e) = flag_value(&opts.effort) {
        cmd.args(["--effort", e]);
    }
    if let Some(m) = flag_value(&opts.permission_mode) {
        cmd.args(["--permission-mode", m]);
    }
    if let Some(r) = flag_value(&opts.resume) {
        cmd.args(["--resume", r]);
    }
    if let Some(p) = opts.append_prompt.as_deref().filter(|p| !p.trim().is_empty()) {
        cmd.args(["--append-system-prompt", p]);
    }
    if let Some(s) = opts.settings.as_deref().filter(|s| !s.is_empty()) {
        cmd.args(["--settings", s]);
    }
    if !opts.add_dirs.is_empty() {
        cmd.arg("--add-dir");
        cmd.args(&opts.add_dirs);
    }
    // HQ runs on the Claude subscription. A stray API key in the environment
    // would silently switch billing to per-token.
    cmd.env_remove("ANTHROPIC_API_KEY");
    cmd.env_remove("ANTHROPIC_AUTH_TOKEN");
    for (k, v) in &opts.env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

pub fn check_exe(exe: &Path) -> Result<(), String> {
    if exe.as_os_str().is_empty() {
        return Err("No Claude Code path set.".into());
    }
    if !exe.is_file() {
        return Err(format!(
            "Claude Code is not installed at {}. Install it with: {}",
            exe.display(),
            if cfg!(windows) { "irm https://claude.ai/install.ps1 | iex" } else { "curl -fsSL https://claude.ai/install.sh | bash" }
        ));
    }
    Ok(())
}

impl Conversation {
    pub fn spawn(opts: SpawnOpts, sink: Sink) -> Result<Conversation, String> {
        let is_gemini = gemini::is_gemini(opts.model.as_deref());
        if !is_gemini {
            check_exe(&opts.exe)?;
        } else if !gemini::exe().is_file() {
            return Err("Antigravity CLI is not installed. Install it with: winget install Google.AntigravityCLI".into());
        }
        if !opts.cwd.is_dir() {
            return Err(format!("The working folder does not exist: {}", opts.cwd.display()));
        }
        if !is_gemini {
            check_flags(&opts)?;
        }
        let mut cmd = if is_gemini { gemini::build_command(&opts) } else { build_command(&opts) };
        let name = if is_gemini { "Antigravity CLI" } else { "Claude Code" };
        let mut child = cmd.spawn().map_err(|e| format!("Could not start {name}: {e}"))?;
        let stdin = child.stdin.take();
        let (Some(stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            return Err("Claude Code started without output pipes.".into());
        };
        let pid = child.id();
        let inner = Arc::new(Inner {
            stdin: Mutex::new(stdin),
            child: Mutex::new(child),
            pid,
            pending: Mutex::new(HashMap::new()),
            busy: AtomicBool::new(false),
            turns: AtomicU64::new(0),
            tasks: Mutex::new(vec![]),
            alive: AtomicBool::new(true),
            session_id: Mutex::new(opts.resume.clone()),
            counter: AtomicU64::new(0),
            gemini: is_gemini.then(|| Mutex::new(gemini::Acp::new(&opts))),
            stopped: AtomicBool::new(false),
            muted: AtomicBool::new(false),
        });
        let conv = Conversation { inner: inner.clone() };

        let err_buf = Arc::new(Mutex::new(String::new()));
        let err_buf2 = err_buf.clone();
        let err_thread = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            *err_buf2.lock().unwrap() = s;
        });

        let inner2 = inner.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let mut fatal = false;
                let (events, pending) = match &inner2.gemini {
                    Some(g) => {
                        let o = g.lock().unwrap().handle(&line);
                        // A write that fails means the process is gone; the exit says why.
                        for v in &o.send {
                            let _ = write_line(&inner2, v);
                        }
                        fatal = o.fatal;
                        (o.events, o.permission)
                    }
                    None => parse_line(&line),
                };
                if let Some((id, tool, input)) = pending {
                    inner2.pending.lock().unwrap().insert(id, (tool, input));
                }
                for ev in events {
                    match &ev {
                        // Every turn opens with an init, including the ones Claude
                        // starts by itself when a background subagent reports back.
                        Event::Init { session_id, .. } => {
                            inner2.busy.store(true, Ordering::SeqCst);
                            if !session_id.is_empty() {
                                *inner2.session_id.lock().unwrap() = Some(session_id.clone());
                            }
                        }
                        Event::Tasks { tasks } => *inner2.tasks.lock().unwrap() = tasks.clone(),
                        Event::Result { session_id, .. } => {
                            inner2.busy.store(false, Ordering::SeqCst);
                            inner2.turns.fetch_add(1, Ordering::SeqCst);
                            // A background subagent can still be waiting on an answer.
                            if inner2.tasks.lock().unwrap().is_empty() {
                                inner2.pending.lock().unwrap().clear();
                            }
                            if !session_id.is_empty() {
                                *inner2.session_id.lock().unwrap() = Some(session_id.clone());
                            }
                        }
                        Event::PermissionGone { request_id } => {
                            inner2.pending.lock().unwrap().remove(request_id);
                        }
                        _ => {}
                    }
                    if !inner2.muted.load(Ordering::SeqCst) {
                        sink(ev);
                    }
                }
                if fatal {
                    inner2.stdin.lock().unwrap().take();
                    kill_tree(inner2.pid);
                }
            }
            let _ = err_thread.join();
            let code = loop {
                let st = match inner2.child.lock() {
                    Ok(mut c) => c.try_wait(),
                    Err(_) => break None,
                };
                match st {
                    Ok(Some(s)) => break s.code(),
                    Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => break None,
                }
            };
            inner2.alive.store(false, Ordering::SeqCst);
            inner2.tasks.lock().unwrap().clear();
            let mut during_turn = inner2.busy.swap(false, Ordering::SeqCst);
            let stderr = err_buf.lock().unwrap().clone();
            if inner2.muted.load(Ordering::SeqCst) {
                return;
            }
            // A stopped Gemini turn ends like a stopped Claude turn, not a crash.
            if during_turn && inner2.stopped.load(Ordering::SeqCst) {
                during_turn = false;
                inner2.turns.fetch_add(1, Ordering::SeqCst);
                sink(Event::Result {
                    subtype: "interrupted".into(), is_error: true, text: String::new(),
                    session_id: inner2.session_id.lock().unwrap().clone().unwrap_or_default(),
                    duration_ms: 0, cost_usd: 0.0, num_turns: 1, windows: BTreeMap::new(),
                    bookkeeping: false, auth_problem: false,
                });
            }
            sink(Event::Exited { code, stderr: clip(&stderr, 2000), during_turn });
        });

        // The SDK handshake. Claude Code answers with its command list; we only
        // need it so the CLI knows a host is listening for control requests.
        // If the process already died, the write fails and the reader thread
        // reports the exit (with stderr), which says more than a pipe error.
        let hello = match &conv.inner.gemini {
            Some(g) => g.lock().unwrap().start(),
            None => json!({"type": "control_request", "request_id": "hq-init", "request": {"subtype": "initialize", "hooks": null}}),
        };
        let _ = conv.write_json(&hello);
        Ok(conv)
    }

    fn write_json(&self, v: &Value) -> Result<(), String> {
        write_line(&self.inner, v)
    }

    fn write_all(&self, lines: &[Value]) -> Result<(), String> {
        lines.iter().try_for_each(|v| self.write_json(v))
    }

    /// Works mid-turn too: Claude Code queues the message and picks it up at the
    /// next step, so adding something never needs a Stop.
    pub fn send_user(&self, text: &str) -> Result<(), String> {
        self.send_content(vec![json!({"type": "text", "text": text})])
    }

    pub fn send_content(&self, content: Vec<Value>) -> Result<(), String> {
        if !self.is_alive() {
            return Err("Claude Code is not running.".into());
        }
        let sid = self.session_id().unwrap_or_default();
        self.inner.busy.store(true, Ordering::SeqCst);
        let r = match &self.inner.gemini {
            Some(g) => {
                self.inner.stopped.store(false, Ordering::SeqCst);
                let line = g.lock().unwrap().prompt(&content);
                line.map_or(Ok(()), |v| self.write_json(&v))
            }
            None => self.write_json(&json!({
                "type": "user",
                "message": {"role": "user", "content": content},
                "parent_tool_use_id": null,
                "session_id": sid,
            })),
        };
        if r.is_err() {
            self.inner.busy.store(false, Ordering::SeqCst);
        }
        r
    }

    /// Ask Claude Code to stop the current turn. It answers with a result line.
    pub fn interrupt(&self) -> Result<(), String> {
        if let Some(g) = &self.inner.gemini {
            self.inner.stopped.store(true, Ordering::SeqCst);
            let lines = g.lock().unwrap().cancel();
            return match lines {
                Some(lines) => self.write_all(&lines),
                None => {
                    self.kill(); // still opening: nothing to cancel
                    Ok(())
                }
            };
        }
        let n = self.inner.counter.fetch_add(1, Ordering::SeqCst);
        self.write_json(&json!({"type": "control_request", "request_id": format!("hq-int-{n}"), "request": {"subtype": "interrupt"}}))
    }

    /// Change the running session: model, effort or permission mode. "" = default.
    pub fn set(&self, what: &str, value: &str) -> Result<(), String> {
        if let Some(g) = &self.inner.gemini {
            let line = g.lock().unwrap().set(what, value);
            return line.map_or(Ok(()), |v| self.write_json(&v));
        }
        let req = match what {
            "model" if value.is_empty() => json!({"subtype": "set_model"}),
            "model" => json!({"subtype": "set_model", "model": value}),
            "effort" if value.is_empty() => json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": null}}),
            "effort" => json!({"subtype": "apply_flag_settings", "settings": {"effortLevel": value}}),
            "mode" => json!({"subtype": "set_permission_mode", "mode": if value == "manual" { "default" } else { value }}),
            _ => return Err(format!("Unknown setting {what}.")),
        };
        let n = self.inner.counter.fetch_add(1, Ordering::SeqCst);
        self.write_json(&json!({"type": "control_request", "request_id": format!("hq-set-{n}"), "request": req}))
    }

    /// Stop one background task (subagent or shell command).
    pub fn stop_task(&self, task_id: &str) -> Result<(), String> {
        let n = self.inner.counter.fetch_add(1, Ordering::SeqCst);
        self.write_json(&json!({"type": "control_request", "request_id": format!("hq-task-{n}"), "request": {"subtype": "stop_task", "task_id": task_id}}))
    }

    pub fn answer(&self, request_id: &str, d: Decision) -> Result<(), String> {
        let entry = self.inner.pending.lock().unwrap().get(request_id).cloned();
        let Some((tool, input)) = entry else {
            return Err("That request is already settled.".into());
        };
        match &self.inner.gemini {
            Some(g) => {
                let lines = g.lock().unwrap().answer(&input, &d)?;
                self.write_all(&lines)?;
            }
            None => self.write_json(&permission_response(request_id, &tool, &input, &d)?)?,
        }
        self.inner.pending.lock().unwrap().remove(request_id);
        Ok(())
    }

    pub fn is_gemini(&self) -> bool {
        self.inner.gemini.is_some()
    }

    /// Kill without telling the UI: another process takes this chat over.
    pub fn retire(&self) {
        self.inner.muted.store(true, Ordering::SeqCst);
        self.kill();
    }

    pub fn kill(&self) {
        self.inner.stdin.lock().unwrap().take();
        if self.is_alive() {
            kill_tree(self.inner.pid);
            if let Ok(mut c) = self.inner.child.lock() {
                let _ = c.kill();
            }
        }
    }

    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }
    pub fn is_busy(&self) -> bool {
        self.inner.busy.load(Ordering::SeqCst)
    }
    pub fn turns(&self) -> u64 {
        self.inner.turns.load(Ordering::SeqCst)
    }
    pub fn tasks(&self) -> Vec<TaskInfo> {
        self.inner.tasks.lock().unwrap().clone()
    }
    pub fn pid(&self) -> u32 {
        self.inner.pid
    }
    pub fn session_id(&self) -> Option<String> {
        self.inner.session_id.lock().unwrap().clone()
    }
    pub fn pending_ids(&self) -> Vec<String> {
        self.inner.pending.lock().unwrap().keys().cloned().collect()
    }
}

/// `claude --version` and `claude auth status --json`, for the status line and
/// the "not logged in" banner.
#[derive(Clone, Debug, Serialize, Default)]
pub struct ClaudeStatus {
    pub installed: bool,
    pub path: String,
    pub version: String,
    pub logged_in: bool,
    pub auth_method: String,
    pub subscription: String,
    pub detail: String,
}

fn capture(exe: &Path, args: &[&str], config_dir: Option<&Path>) -> Result<(bool, String), String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).env_remove("ANTHROPIC_API_KEY").env_remove("ANTHROPIC_AUTH_TOKEN");
    if let Some(d) = config_dir {
        cmd.env("CLAUDE_CONFIG_DIR", d);
    }
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let o = cmd.output().map_err(|e| e.to_string())?;
    let mut s = String::from_utf8_lossy(&o.stdout).to_string();
    let e = String::from_utf8_lossy(&o.stderr);
    if !e.trim().is_empty() {
        s.push_str(&e);
    }
    Ok((o.status.success(), s))
}

pub fn claude_status(exe: &Path, config_dir: Option<&Path>) -> ClaudeStatus {
    let mut st = ClaudeStatus { path: exe.display().to_string(), ..Default::default() };
    if let Err(e) = check_exe(exe) {
        st.detail = e;
        return st;
    }
    st.installed = true;
    match capture(exe, &["--version"], config_dir) {
        Ok((true, v)) => st.version = v.trim().to_string(),
        Ok((false, v)) => st.detail = clip(&v, 300),
        Err(e) => {
            st.installed = false;
            st.detail = format!("Claude Code would not start: {e}");
            return st;
        }
    }
    match capture(exe, &["auth", "status", "--json"], config_dir) {
        Ok((_, out)) => match serde_json::from_str::<Value>(out.trim()) {
            Ok(j) => {
                st.logged_in = j["loggedIn"].as_bool().unwrap_or(false);
                st.auth_method = sget(&j, "authMethod").into();
                st.subscription = sget(&j, "subscriptionType").into();
                if !st.logged_in {
                    st.detail = "Claude Code is not logged in. Run `claude auth login` in a terminal.".into();
                }
            }
            Err(_) => st.detail = clip(&out, 300),
        },
        Err(e) => st.detail = e,
    }
    st
}

/// Where claude.exe usually lives. HQ_CLAUDE overrides (tests use it).
pub fn default_claude_path() -> PathBuf {
    if let Ok(p) = std::env::var("HQ_CLAUDE") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let home = crate::paths::home();
    let exe = if cfg!(windows) { "claude.exe" } else { "claude" };
    home.join(".local").join("bin").join(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_init_text_tool_result() {
        let (e, _) = parse_line(r#"{"type":"system","subtype":"init","cwd":"C:\\v","session_id":"s1","model":"claude-haiku","permissionMode":"default"}"#);
        assert_eq!(e, vec![Event::Init { session_id: "s1".into(), model: "claude-haiku".into(), cwd: "C:\\v".into(), permission_mode: "default".into() }]);

        let (e, _) = parse_line(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"po"}},"parent_tool_use_id":null}"#);
        assert_eq!(e, vec![Event::TextDelta { text: "po".into() }]);

        let (e, _) = parse_line(r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":""},{"type":"text","text":"pong"},{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"C:\\v\\GOALS.md"}}]},"parent_tool_use_id":null}"#);
        assert_eq!(e[0], Event::Text { text: "pong".into(), sub: false });
        match &e[1] {
            Event::Tool { summary, .. } => assert_eq!(summary, "Read GOALS.md"),
            x => panic!("{x:?}"),
        }

        let (e, _) = parse_line(r#"{"type":"user","message":{"content":[{"tool_use_id":"t1","type":"tool_result","content":"ok","is_error":true}]}}"#);
        assert_eq!(e, vec![Event::ToolDone { id: "t1".into(), is_error: true, preview: "ok".into() }]);

        let (e, _) = parse_line(r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":2281,"num_turns":1,"result":"pong","session_id":"s1","total_cost_usd":0.01}"#);
        match &e[0] {
            Event::Result { text, session_id, auth_problem, .. } => {
                assert_eq!(text, "pong");
                assert_eq!(session_id, "s1");
                assert!(!auth_problem);
            }
            x => panic!("{x:?}"),
        }
    }

    #[test]
    fn subagent_text_is_marked_and_not_streamed() {
        let (e, _) = parse_line(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}},"parent_tool_use_id":"t9"}"#);
        assert!(e.is_empty());
        let (e, _) = parse_line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"inner"}]},"parent_tool_use_id":"t9"}"#);
        assert_eq!(e, vec![Event::Text { text: "inner".into(), sub: true }]);
    }

    #[test]
    fn permission_request_round_trip() {
        let line = r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"C:\\w\\probe.txt","content":"hi"}}}"#;
        let (e, p) = parse_line(line);
        match &e[0] {
            Event::Permission { title, kind, .. } => {
                assert_eq!(title, "Write probe.txt");
                assert_eq!(kind, "tool");
            }
            x => panic!("{x:?}"),
        }
        let (id, tool, input) = p.unwrap();
        let ok = permission_response(&id, &tool, &input, &Decision::Allow { answers: None }).unwrap();
        assert_eq!(ok["response"]["request_id"], "r1");
        assert_eq!(ok["response"]["response"]["behavior"], "allow");
        assert_eq!(ok["response"]["response"]["updatedInput"]["content"], "hi");
        let no = permission_response(&id, &tool, &input, &Decision::Deny { message: "no".into(), interrupt: true }).unwrap();
        assert_eq!(no["response"]["response"]["behavior"], "deny");
        assert_eq!(no["response"]["response"]["interrupt"], true);
    }

    #[test]
    fn ask_user_question_needs_answers() {
        let input = json!({"questions":[{"question":"Color?","header":"C","options":[{"label":"Blue"},{"label":"Red"}]}]});
        let (_, _, kind) = describe_permission("AskUserQuestion", &input);
        assert_eq!(kind, "question");
        assert!(permission_response("r", "AskUserQuestion", &input, &Decision::Allow { answers: None }).is_err());
        let mut a = HashMap::new();
        a.insert("Color?".to_string(), "Blue".to_string());
        let r = permission_response("r", "AskUserQuestion", &input, &Decision::Allow { answers: Some(a) }).unwrap();
        assert_eq!(r["response"]["response"]["updatedInput"]["answers"]["Color?"], "Blue");
        let q = questions_of(&input);
        assert_eq!(q[0]["options"][1]["label"], "Red");
    }

    #[test]
    fn cancel_usage_auth_and_junk() {
        let (e, _) = parse_line(r#"{"type":"control_cancel_request","request_id":"r1"}"#);
        assert_eq!(e, vec![Event::PermissionGone { request_id: "r1".into() }]);
        let (e, _) = parse_line(r#"{"type":"rate_limit_event","rate_limit_info":{"unifiedWindows":{"five_hour":{"utilization":0.84},"seven_day":{"utilization":0.32}}}}"#);
        assert_eq!(e, vec![Event::Usage { five_hour: Some(84.0), seven_day: Some(32.0) }]);
        let (e, _) = parse_line(r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login","session_id":""}"#);
        match &e[0] {
            Event::Result { auth_problem, .. } => assert!(auth_problem),
            x => panic!("{x:?}"),
        }
        let (e, _) = parse_line("not json at all");
        assert_eq!(e, vec![Event::Log { text: "not json at all".into() }]);
    }

    #[test]
    fn background_tasks_are_reported() {
        let (e, _) = parse_line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a1","task_type":"local_agent","description":"Find files"},{"task_id":"b1","task_type":"local_bash","description":""}]}"#);
        assert_eq!(e, vec![Event::Tasks { tasks: vec![
            TaskInfo { id: "a1".into(), kind: "agent".into(), label: "Find files".into() },
            TaskInfo { id: "b1".into(), kind: "command".into(), label: "Background task".into() },
        ] }]);
        let (e, _) = parse_line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#);
        assert_eq!(e, vec![Event::Tasks { tasks: vec![] }]);
        let (e, _) = parse_line(r#"{"type":"system","subtype":"task_progress","task_id":"a1","description":"Running List files"}"#);
        assert_eq!(e, vec![Event::TaskStep { id: "a1".into(), text: "Running List files".into() }]);
    }

    #[test]
    fn cache_and_caps() {
        let (e, _) = parse_line(r#"{"type":"assistant","message":{"content":[],"usage":{"input_tokens":2,"cache_read_input_tokens":100,"cache_creation_input_tokens":10,"cache_creation":{"ephemeral_1h_input_tokens":10}}},"parent_tool_use_id":null}"#);
        assert_eq!(e, vec![Event::Cache { tokens: 112, ttl_ms: 3_600_000 }]);
        let (e, _) = parse_line(r#"{"type":"assistant","message":{"content":[],"usage":{"input_tokens":0}},"parent_tool_use_id":null}"#);
        assert!(e.is_empty());
        let (e, _) = parse_line(r#"{"type":"assistant","message":{"content":[],"usage":{"input_tokens":5}},"parent_tool_use_id":"t"}"#);
        assert!(e.is_empty());
        let (e, _) = parse_line(r#"{"type":"control_response","response":{"request_id":"hq-init","response":{"commands":[{"name":"compact","description":"d"}],"models":[{"value":"opus","displayName":"Opus 5.5","supportedEffortLevels":["low"]}]}}}"#);
        match &e[0] {
            Event::Caps { commands, models } => {
                assert_eq!(commands[0]["name"], "compact");
                assert_eq!(models[0]["efforts"][0], "low");
            }
            x => panic!("{x:?}"),
        }
        assert!(parse_line(r#"{"type":"control_response","response":{"request_id":"x"}}"#).0.is_empty());
    }

    #[test]
    fn bookkeeping_results_are_marked() {
        let b = |l: &str| match &parse_line(l).0[0] { Event::Result { bookkeeping, .. } => *bookkeeping, x => panic!("{x:?}") };
        assert!(b(r#"{"type":"result","subtype":"success","is_error":false,"num_turns":0,"origin":{"kind":"task-notification"}}"#));
        assert!(!b(r#"{"type":"result","subtype":"success","is_error":false,"num_turns":2,"origin":{"kind":"task-notification"}}"#));
        assert!(!b(r#"{"type":"result","subtype":"success","is_error":false,"num_turns":0}"#));
    }

    #[test]
    fn permission_mode_reaches_the_cli() {
        let args = |m: Option<&str>| -> Vec<String> {
            let o = SpawnOpts { exe: "claude".into(), cwd: ".".into(), permission_mode: m.map(String::from), ..Default::default() };
            build_command(&o).get_args().map(|a| a.to_string_lossy().to_string()).collect()
        };
        assert!(args(Some("auto")).windows(2).any(|w| w == ["--permission-mode", "auto"]));
        assert!(!args(None).iter().any(|a| a == "--permission-mode"));
    }

    #[test]
    fn values_cannot_smuggle_flags() {
        let evil = || Some("--dangerously-skip-permissions".to_string());
        let o = SpawnOpts { exe: "claude".into(), cwd: ".".into(), model: evil(), effort: evil(), permission_mode: evil(), resume: evil(), ..Default::default() };
        assert!(!build_command(&o).get_args().any(|a| a.to_string_lossy().contains("dangerously")));
        assert!(check_flags(&o).is_err());
        assert!(check_flags(&SpawnOpts { model: Some("opus".into()), ..Default::default() }).is_ok());
    }

    #[test]
    fn tool_summaries() {
        let s = |n: &str, v: Value| tool_summary(n, &v).0;
        assert_eq!(s("Bash", json!({"command":"ls -la\npwd","description":"List files"})), "Bash: List files");
        assert_eq!(s("Bash", json!({"command":"ls -la\npwd"})), "Bash: ls -la");
        assert_eq!(s("Edit", json!({"file_path":"/a/b/c.rs"})), "Edit c.rs");
        assert_eq!(s("Grep", json!({"pattern":"fn main"})), "Grep: fn main");
        assert_eq!(s("mcp__claude_ai_Notion__notion-search", json!({})), "Notion: notion-search");
        assert_eq!(s("Task", json!({"description":"Find files"})), "Agent: Find files");
    }

    #[test]
    fn missing_exe_is_a_clear_error() {
        let opts = SpawnOpts { exe: PathBuf::from("C:\\nope\\claude.exe"), cwd: std::env::temp_dir(), ..Default::default() };
        let sink: Sink = Arc::new(|_| {});
        let err = Conversation::spawn(opts, sink).err().unwrap();
        assert!(err.contains("not installed"), "{err}");
        let st = claude_status(Path::new("C:\\nope\\claude.exe"), None);
        assert!(!st.installed);
    }
}
