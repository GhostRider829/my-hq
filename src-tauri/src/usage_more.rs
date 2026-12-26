//! Plan usage of the other tools on the Usage pane: Codex and Gemini (Antigravity CLI).
//! HQ only runs each tool's own command and reads the answer. It never opens their
//! login files, and no model turn is spent. Each tool has its own cache and lock, so a
//! slow one holds up nothing else.

use crate::{acp, bridge, gemini};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FRESH: Duration = Duration::from_secs(45);
/// Also used for "signed out", so signing in shows up on the next look.
const FRESH_FORCED: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(25);

type Slot = Mutex<Option<(Instant, Value)>>;
static CODEX: Slot = Mutex::new(None);
static GEMINI: Slot = Mutex::new(None);

fn state(s: &str) -> Value {
    json!({"state": s, "plan": null, "windows": [], "credits": null})
}

fn span(mins: Option<i64>) -> String {
    match mins {
        Some(10080) => "Week".into(),
        Some(m) if m > 0 && m % 1440 == 0 => format!("{} days", m / 1440),
        Some(m) if m > 0 && m % 60 == 0 => format!("{} hours", m / 60),
        Some(m) if m > 0 => format!("{m} minutes"),
        _ => "Limit".into(),
    }
}

/// The two app-server replies as one card. A number Codex did not send stays null.
pub fn shape_codex(account: &Result<Value, String>, limits: Result<Value, String>) -> Result<Value, String> {
    if let Ok(a) = account {
        match a["account"]["type"].as_str() {
            Some("apiKey") => return Ok(state("api_key")),
            None if a.get("account").is_some_and(Value::is_null) => return Ok(state("signed_out")),
            _ => {}
        }
    }
    let r = match limits {
        Ok(r) => r,
        Err(e) if e.contains("authentication required") => return Ok(state("signed_out")),
        Err(e) => return Err(format!("Codex could not report usage: {e}")),
    };
    let one = &r["rateLimits"];
    let many: Vec<&Value> = r["rateLimitsByLimitId"].as_object().map(|m| m.values().collect()).unwrap_or_default();
    let snaps = if many.is_empty() { vec![one] } else { many };
    let mut windows = vec![];
    for s in snaps {
        let name = s["limitName"].as_str().filter(|n| !n.eq_ignore_ascii_case("codex")).unwrap_or("");
        for w in [&s["primary"], &s["secondary"]] {
            if !w.is_object() {
                continue;
            }
            let label = span(w["windowDurationMins"].as_i64());
            windows.push(json!({
                "label": if name.is_empty() { label } else { format!("{name}, {}", label.to_lowercase()) },
                "pct": w["usedPercent"].as_f64(),
                "resets_at": w["resetsAt"].as_i64().map(|s| s * 1000),
            }));
        }
    }
    let c = &one["credits"];
    let mut v = state("ok");
    v["plan"] = one["planType"].as_str().filter(|p| *p != "unknown").map_or(Value::Null, |p| json!(p));
    v["windows"] = json!(windows);
    if c.is_object() {
        v["credits"] = json!({"has": c["hasCredits"], "unlimited": c["unlimited"], "balance": c["balance"]});
    }
    Ok(v)
}

fn find_groups(v: &Value) -> Option<&Vec<Value>> {
    match v {
        Value::Object(m) => m.get("groups").and_then(Value::as_array).or_else(|| m.values().find_map(find_groups)),
        Value::Array(a) => a.iter().find_map(find_groups),
        _ => None,
    }
}

/// `agy usage --json`. It reports what is LEFT, the page shows what is used.
pub fn shape_gemini(ok: bool, out: &str, err: &str) -> Result<Value, String> {
    let parsed = out.find('{').and_then(|i| serde_json::Deserializer::from_str(&out[i..]).into_iter::<Value>().next()?.ok());
    let Some(groups) = parsed.as_ref().and_then(find_groups) else {
        let all = format!("{err}\n{out}");
        if all.to_lowercase().contains("sign in") {
            return Ok(state("signed_out"));
        }
        if ok {
            return Err("Antigravity answered in a format HQ does not know.".into());
        }
        let line: String = all.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no message").chars().take(200).collect();
        return Err(format!("Antigravity could not report usage: {line}"));
    };
    let mut windows = vec![];
    for g in groups {
        let group = g["name"].as_str().unwrap_or("");
        for b in g["buckets"].as_array().into_iter().flatten() {
            let name = ["name", "window", "id"].iter().find_map(|k| b[*k].as_str().filter(|s| !s.is_empty())).unwrap_or("Limit");
            let left = b.get("remaining_fraction").or_else(|| b.get("remainingFraction")).and_then(Value::as_f64).filter(|f| (0.0..=1.0).contains(f));
            windows.push(json!({
                "label": if group.is_empty() { name.to_string() } else { format!("{group}, {name}") },
                "pct": left.map(|f| ((1.0 - f) * 1000.0).round() / 10.0),
                "resets_at": b.get("reset_time").or_else(|| b.get("resetTime")).and_then(Value::as_str),
            }));
        }
    }
    let mut v = state("ok");
    v["windows"] = json!(windows);
    Ok(v)
}

fn start(program: &Path, args: &[&str], stdin: Stdio) -> Result<Child, String> {
    let mut cmd = Command::new(program);
    // Not a project folder, so no project settings are picked up.
    cmd.args(args).current_dir(std::env::temp_dir());
    // Same rule as gemini.rs: the signed-in plan, never a per-token key.
    cmd.env_remove("GEMINI_API_KEY").env_remove("GOOGLE_API_KEY");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.spawn().map_err(|e| format!("Could not start {}: {e}", program.display()))
}

fn stop(mut child: Child) {
    bridge::kill_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

/// The reply with this id, or an error once `end` has passed.
fn wait_id(rx: &Receiver<Value>, id: i64, end: Instant) -> Result<Value, String> {
    loop {
        let v = rx.recv_timeout(end.saturating_duration_since(Instant::now())).map_err(|_| "Codex did not answer.".to_string())?;
        if v["id"].as_i64() == Some(id) {
            return match v.get("error") {
                Some(e) => Err(e["message"].as_str().unwrap_or("refused").chars().take(200).collect()),
                None => Ok(v["result"].clone()),
            };
        }
    }
}

fn ask_codex(program: &Path) -> Result<Value, String> {
    let mut child = start(program, &["app-server"], Stdio::piped())?;
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
        stop(child);
        return Err("Codex started without pipes.".into());
    };
    std::thread::spawn(move || std::io::copy(&mut stderr, &mut std::io::sink()));
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let end = Instant::now() + TIMEOUT;
    let mut talk = || -> Result<Value, String> {
        let mut say = |v: Value| writeln!(stdin, "{v}").and_then(|_| stdin.flush()).map_err(|e| format!("Codex closed early ({e})."));
        say(json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "hq", "title": "HQ", "version": env!("CARGO_PKG_VERSION")}}}))?;
        wait_id(&rx, 1, end)?;
        say(json!({"method": "initialized"}))?;
        say(json!({"id": 2, "method": "account/read", "params": {}}))?;
        let account = wait_id(&rx, 2, end);
        say(json!({"id": 3, "method": "account/rateLimits/read"}))?;
        shape_codex(&account, wait_id(&rx, 3, end))
    };
    let out = talk();
    stop(child);
    out
}

fn ask_gemini(program: &Path) -> Result<Value, String> {
    let mut child = start(program, &["usage", "--json"], Stdio::null())?;
    let slurp = |r: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut b = vec![];
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut b);
            }
            let _ = tx.send(String::from_utf8_lossy(&b).into_owned());
        });
        rx
    };
    let out = slurp(child.stdout.take().map(|s| Box::new(s) as _));
    let err = slurp(child.stderr.take().map(|s| Box::new(s) as _));
    let end = Instant::now() + TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                stop(child);
                return Err("Antigravity did not answer the usage request.".into());
            }
        }
    };
    let text = |rx: Receiver<String>| rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    shape_gemini(status.success(), &text(out), &text(err))
}

pub fn get(tool: &str, force: bool) -> Result<Value, String> {
    let slot = match tool {
        "codex" => &CODEX,
        "gemini" => &GEMINI,
        _ => return Err(format!("unknown tool {tool}")),
    };
    let mut last = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = last.as_ref() {
        if at.elapsed() < if force || v["state"] != "ok" { FRESH_FORCED } else { FRESH } {
            return Ok(v.clone());
        }
    }
    let mut v = if tool == "codex" {
        match acp::find_program("codex") {
            Some(p) => ask_codex(&p)?,
            None => state("not_installed"),
        }
    } else {
        let p = gemini::exe();
        if p.is_file() { ask_gemini(&p)? } else { state("not_installed") }
    };
    v["at_ms"] = json!(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0));
    *last = Some((Instant::now(), v.clone()));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chatgpt() -> Result<Value, String> {
        Ok(json!({"account": {"type": "chatgpt", "email": "someone@example.com", "planType": "plus"}, "requiresOpenaiAuth": true}))
    }

    #[test]
    fn codex_numbers() {
        let v = shape_codex(&chatgpt(), Ok(json!({"rateLimits": {"planType": "plus",
            "primary": {"usedPercent": 0, "windowDurationMins": 300, "resetsAt": 1798250000},
            "secondary": {"usedPercent": 41, "windowDurationMins": 10080, "resetsAt": null},
            "credits": {"hasCredits": false, "unlimited": false, "balance": "0"}}}))).unwrap();
        assert_eq!(v["windows"][0], json!({"label": "5 hours", "pct": 0.0, "resets_at": 1798250000000i64}));
        assert_eq!(v["windows"][1], json!({"label": "Week", "pct": 41.0, "resets_at": null}));
        assert_eq!((v["state"].as_str(), v["plan"].as_str()), (Some("ok"), Some("plus")));
        assert!(!v.to_string().contains("example.com"));
    }

    #[test]
    fn codex_named_limits_and_gaps() {
        let v = shape_codex(&chatgpt(), Ok(json!({"rateLimits": {}, "rateLimitsByLimitId": {
            "codex": {"limitName": "codex", "primary": {"usedPercent": 5, "windowDurationMins": 300}, "secondary": null},
            "x": {"limitName": "Big model", "primary": {"windowDurationMins": 10080}}}}))).unwrap();
        assert_eq!(v["windows"].as_array().unwrap().len(), 2);
        assert_eq!(v["windows"][1]["label"], "Big model, week");
        assert!(v["windows"][1]["pct"].is_null() && v["plan"].is_null() && v["credits"].is_null());
    }

    #[test]
    fn codex_without_a_plan_login() {
        let refused = || Err("codex account authentication required to read rate limits".to_string());
        let st = |a, l| shape_codex(&a, l).unwrap()["state"].clone();
        assert_eq!(st(Ok(json!({"account": null, "requiresOpenaiAuth": true})), refused()), "signed_out");
        assert_eq!(st(Err("old version".into()), refused()), "signed_out");
        assert_eq!(st(Ok(json!({"account": {"type": "apiKey"}})), refused()), "api_key");
        assert!(shape_codex(&chatgpt(), Err("boom".into())).unwrap_err().contains("boom"));
    }

    #[test]
    fn gemini_left_becomes_used() {
        let out = r#"{"command":{"name":"usage","data":{"groups":[{"name":"Gemini","buckets":[
            {"id":"gemini-weekly","name":"Weekly","window":"168h","remaining_fraction":0.84,"reset_time":"2026-12-30T00:00:00Z"},
            {"id":"gemini-5h","window":"5h"},{"name":"Odd","remaining_fraction":84}]}]}}}"#;
        let v = shape_gemini(true, &format!("notice\n{out}\n"), "").unwrap();
        assert_eq!(v["windows"][0], json!({"label": "Gemini, Weekly", "pct": 16.0, "resets_at": "2026-12-30T00:00:00Z"}));
        assert!(v["windows"][1]["pct"].is_null() && v["windows"][2]["pct"].is_null());
        assert_eq!(v["windows"][1]["label"], "Gemini, 5h");
    }

    #[test]
    fn gemini_without_numbers() {
        let msg = "Please sign in to view account usage. Launch the CLI without arguments to sign in.";
        assert_eq!(shape_gemini(false, "", msg).unwrap()["state"], "signed_out");
        assert_eq!(shape_gemini(false, &format!(r#"{{"error":"{msg}"}}"#), "").unwrap()["state"], "signed_out");
        assert!(shape_gemini(true, r#"{"new":"shape"}"#, "").is_err());
        assert!(shape_gemini(false, "", "network down").unwrap_err().contains("network down"));
    }
}
