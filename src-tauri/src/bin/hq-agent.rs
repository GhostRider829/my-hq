//! hq-agent: how an outside agent talks to a running HQ. Add the agent in HQ first
//! (System, Agents); that gives you its key.
//!
//!   hq-agent mcp                         MCP server over stdio
//!   hq-agent list | whoami
//!   hq-agent start "<prompt>" [--cwd DIR] [--title T] [--model M] [--request-id ID] [--wait]
//!   hq-agent send <thread> "<text>" [--wait]
//!   hq-agent read <thread> [--limit N]
//!   hq-agent wait <thread> [--timeout SECONDS]
//!   hq-agent stop <thread>
//!
//! Key: --key or HQ_AGENT_KEY. "-" as the text reads it from stdin. --json prints raw JSON.
//! Exit codes: 0 done, 1 error, failed or stopped, 2 waiting for the user, 3 still working.

use hq_lib::{agents, paths};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const VALUE_FLAGS: [&str; 8] = ["--key", "--config-dir", "--cwd", "--title", "--model", "--request-id", "--limit", "--timeout"];

struct Gate {
    cfg: PathBuf,
    key: String,
    http: reqwest::blocking::Client,
}

impl Gate {
    fn call(&self, op: &str, args: Value) -> Result<Value, String> {
        const OFF: &str = "HQ is not running, or no agent has been added in it yet (HQ, System, Agents).";
        let port = std::fs::read_to_string(agents::gate_file(&self.cfg))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v["port"].as_u64())
            .ok_or(OFF)?;
        let t = self
            .http
            .post(format!("http://127.0.0.1:{port}/agent"))
            .header("Authorization", format!("Bearer {}", self.key))
            .body(json!({"op": op, "args": args}).to_string())
            .send()
            .map_err(|_| OFF.to_string())?
            .text()
            .map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&t).map_err(|_| OFF.to_string())?;
        if v["ok"].as_bool() == Some(true) {
            Ok(v["value"].clone())
        } else {
            Err(v["error"].as_str().unwrap_or("HQ refused.").to_string())
        }
    }

    /// `wait` in the gate returns after at most 45 s; keep asking until it settles.
    fn wait(&self, thread: &str, total: Duration) -> Result<Value, String> {
        let end = Instant::now() + total;
        loop {
            let left = end.saturating_duration_since(Instant::now()).as_secs().min(45);
            let v = self.call("wait", json!({"thread": thread, "timeout": left}))?;
            if v["state"] != "working" || Instant::now() >= end {
                return Ok(v);
            }
        }
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let flag = |n: &str| argv.iter().position(|a| a == n).and_then(|i| argv.get(i + 1).cloned());
    let has = |n: &str| argv.iter().any(|a| a == n);
    let mut pos: Vec<String> = vec![];
    let mut i = 0;
    while i < argv.len() {
        if VALUE_FLAGS.contains(&argv[i].as_str()) {
            i += 2;
            continue;
        }
        if !["--json", "--wait", "--help"].contains(&argv[i].as_str()) {
            pos.push(argv[i].clone());
        }
        i += 1;
    }
    let cmd = pos.first().cloned().unwrap_or_default();
    if cmd.is_empty() || has("--help") {
        println!("{}", HELP);
        return;
    }
    let gate = Gate {
        cfg: flag("--config-dir").or_else(|| std::env::var("HQ_AGENT_DIR").ok()).map(PathBuf::from).unwrap_or_else(paths::config_dir_default),
        key: flag("--key").or_else(|| std::env::var("HQ_AGENT_KEY").ok()).unwrap_or_default(),
        http: reqwest::blocking::Client::builder().no_proxy().timeout(Duration::from_secs(120)).build().expect("http client"),
    };
    if cmd == "mcp" {
        return mcp(Arc::new(gate));
    }
    let r = cli(&gate, &cmd, &pos, &flag, has("--wait"));
    match r {
        Ok(v) => {
            println!("{}", if has("--json") { v.to_string() } else { plain(&v) });
            std::process::exit(match v["state"].as_str() {
                Some("failed" | "stopped") if cmd != "stop" => 1,
                Some("needs_user") => 2,
                Some("working") if cmd == "wait" || has("--wait") => 3,
                _ => 0,
            });
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

const HELP: &str = "hq-agent: start, message, read and follow HQ threads.\n\n  mcp | whoami | list\n  start \"<prompt>\" [--cwd DIR] [--title T] [--model M] [--request-id ID] [--wait]\n  send <thread> \"<text>\" [--wait]\n  read <thread> [--limit N]\n  wait <thread> [--timeout SECONDS]\n  stop <thread>\n\nKey: --key or HQ_AGENT_KEY. \"-\" reads the text from stdin. --json prints raw JSON.\nExit: 0 done, 1 error/failed/stopped, 2 waiting for the user, 3 still working.";

fn cli(g: &Gate, cmd: &str, pos: &[String], flag: &dyn Fn(&str) -> Option<String>, wait: bool) -> Result<Value, String> {
    let need = |i: usize, what: &str| pos.get(i).cloned().ok_or_else(|| format!("Missing {what}. See hq-agent --help."));
    let text = |i: usize| -> Result<String, String> {
        let t = need(i, "text")?;
        if t != "-" {
            return Ok(t);
        }
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
        Ok(s)
    };
    let total = Duration::from_secs(flag("--timeout").and_then(|t| t.parse().ok()).unwrap_or(1800));
    let v = match cmd {
        "whoami" | "list" => return g.call(cmd, json!({})),
        "start" => g.call(
            "start",
            json!({"text": text(1)?, "cwd": flag("--cwd"), "title": flag("--title"), "model": flag("--model"), "request_id": flag("--request-id")}),
        )?,
        "send" => g.call("send", json!({"thread": need(1, "thread id")?, "text": text(2)?}))?,
        "read" => return g.call("read", json!({"thread": need(1, "thread id")?, "limit": flag("--limit").and_then(|l| l.parse::<u64>().ok())})),
        "wait" => return g.wait(&need(1, "thread id")?, total),
        "stop" => return g.call("stop", json!({"thread": need(1, "thread id")?})),
        _ => return Err(format!("Unknown command {cmd}. See hq-agent --help.")),
    };
    if wait {
        return g.wait(v["thread"].as_str().unwrap_or(""), total);
    }
    Ok(v)
}

fn plain(v: &Value) -> String {
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let mut out = String::new();
    if let Some(list) = v["threads"].as_array() {
        for t in list {
            out += &format!("{}  {:<11}  {:<14}  {}\n", s(t, "thread"), s(t, "state"), s(t, "started_by"), s(t, "title"));
        }
        return if out.is_empty() { "No threads.".into() } else { out.trim_end().into() };
    }
    if v.get("thread").is_none() {
        return serde_json::to_string_pretty(v).unwrap_or_default();
    }
    out += &format!("thread {}  {}", s(v, "thread"), s(v, "state"));
    for w in v["waiting_for"].as_array().into_iter().flatten() {
        out += &format!("\nThe user has to decide: {}", w.as_str().unwrap_or(""));
    }
    if let Some(m) = v["messages"].as_array() {
        for m in m {
            out += &format!("\n\n{}: {}", s(m, "from"), s(m, "text"));
        }
    } else if !s(v, "reply").is_empty() {
        out += &format!("\n\n{}", s(v, "reply"));
    }
    out
}

// ------------------------------------------------------------------ MCP over stdio

fn tools(scope: &str) -> Value {
    let th = json!({"type": "string", "description": "Thread id from thread_start or thread_list."});
    let ro = json!({"readOnlyHint": true, "openWorldHint": false});
    let mut t = vec![
        json!({"name": "thread_list", "description": "List the HQ threads you may see, newest first, with who started each one and its state: working, needs_user, done, failed, stopped or idle.",
            "inputSchema": {"type": "object", "properties": {}}, "annotations": ro}),
        json!({"name": "thread_read", "description": "Read the latest messages of a thread. Every message says who sent it.",
            "inputSchema": {"type": "object", "properties": {"thread": th, "limit": {"type": "integer", "minimum": 1, "maximum": 100, "description": "Default 20."}}, "required": ["thread"]}, "annotations": ro}),
        json!({"name": "thread_wait", "description": "Wait until a thread finishes or needs the user. Returns after at most 45 seconds; state \"working\" means call it again. \"needs_user\" means an approval or question is on the user's screen: only they can answer it, so tell your user and wait.",
            "inputSchema": {"type": "object", "properties": {"thread": th, "timeout": {"type": "integer", "minimum": 0, "maximum": 45, "description": "Seconds, default 45."}}, "required": ["thread"]}, "annotations": ro}),
    ];
    if scope != "read" {
        t.push(json!({"name": "thread_start", "description": "Start a new Claude thread in HQ with a prompt. It shows up in the user's app under your name. Give it everything it needs: it cannot see your conversation. Returns right away; follow it with thread_wait.",
            "inputSchema": {"type": "object", "properties": {
                "text": {"type": "string", "description": "The prompt."},
                "title": {"type": "string", "description": "Short tab title."},
                "cwd": {"type": "string", "description": "Full path of the folder to work in. Default: HQ's own."},
                "model": {"type": "string", "description": "haiku, sonnet, opus or a full model id. Default: the user's own choice."},
                "request_id": {"type": "string", "description": "Any id of yours. Repeating it returns the same thread instead of starting a second one."}}, "required": ["text"]}}));
        t.push(json!({"name": "thread_send", "description": "Send a message to a thread you started. Works while it is running: Claude picks it up at its next step.",
            "inputSchema": {"type": "object", "properties": {"thread": th, "text": {"type": "string"}}, "required": ["thread", "text"]}}));
        t.push(json!({"name": "thread_stop", "description": "Stop the current turn of a thread you started. The thread itself stays.",
            "inputSchema": {"type": "object", "properties": {"thread": th}, "required": ["thread"]}}));
    }
    json!(t)
}

fn mcp(g: Arc<Gate>) {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let say = move |v: Value| {
        let mut o = out.lock().unwrap();
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    };
    let mut jobs = vec![];
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&line) else {
            say(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Not JSON"}}));
            continue;
        };
        let Some(id) = m.get("id").cloned() else { continue }; // a notification
        if m.get("method").is_none() {
            continue; // a reply to something we never ask
        }
        let (g, say) = (g.clone(), say.clone());
        // Own thread per request: a wait must not hold up a ping or a second call.
        jobs.push(std::thread::spawn(move || {
            let r = match m["method"].as_str().unwrap_or("") {
                "initialize" => {
                    let asked = m["params"]["protocolVersion"].as_str().unwrap_or("");
                    let v = if ["2024-11-05", "2025-03-26", "2025-06-18"].contains(&asked) { asked } else { "2025-06-18" };
                    Ok(json!({"protocolVersion": v, "capabilities": {"tools": {}}, "serverInfo": {"name": "hq", "version": env!("CARGO_PKG_VERSION")},
                        "instructions": "Threads in HQ, the user's desktop app for Claude. What you send is labelled with your agent name. Approvals always go to the user."}))
                }
                "ping" => Ok(json!({})),
                "tools/list" => {
                    // HQ closed right now: list everything, the call itself will say so.
                    let scope = g.call("whoami", json!({})).ok().and_then(|v| v["scope"].as_str().map(String::from)).unwrap_or("ask".into());
                    Ok(json!({"tools": tools(&scope)}))
                }
                "tools/call" => {
                    let name = m["params"]["name"].as_str().unwrap_or("");
                    let args = m["params"].get("arguments").cloned().unwrap_or(json!({}));
                    match name.strip_prefix("thread_").filter(|o| ["list", "read", "wait", "start", "send", "stop"].contains(o)) {
                        Some(op) => Ok(match g.call(op, args) {
                            Ok(v) => json!({"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v}),
                            Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
                        }),
                        None => Err((-32602, format!("Unknown tool {name}"))),
                    }
                }
                x => Err((-32601, format!("Unknown method {x}"))),
            };
            say(match r {
                Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
                Err((c, e)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": c, "message": e}}),
            });
        }));
        jobs.retain(|j| !j.is_finished());
    }
    for j in jobs {
        let _ = j.join();
    }
}
