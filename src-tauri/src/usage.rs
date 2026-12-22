//! Plan usage for the Usage pane. Starts Claude Code just for its control channel
//! (no message, so no tokens) and asks it `get_usage` and `get_settings`. Claude Code
//! does its own sign-in; HQ never sees a token. Only the fields below leave this file:
//! `get_settings` also returns env and hooks, and those are dropped here.

use crate::bridge::{self, SpawnOpts};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Reads inside this window reuse the last answer, so the laptop and the phone
/// polling together still cost one process.
const FRESH: Duration = Duration::from_secs(45);
const FRESH_FORCED: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(25);

static LAST: Mutex<Option<(Instant, Value)>> = Mutex::new(None);

fn window(w: &Value) -> Value {
    match w["utilization"].as_f64() {
        Some(p) => json!({"pct": p, "resets_at": w["resets_at"]}),
        None => Value::Null,
    }
}

/// Null in, null out: a number Claude Code did not send is never filled in.
pub fn shape(usage: &Value, settings: &Value) -> Value {
    let r = &usage["rate_limits"];
    let x = &r["extra_usage"];
    let credits = if x.is_object() {
        json!({
            "enabled": x["is_enabled"], "used": x["used_credits"], "limit": x["monthly_limit"],
            "decimals": x["decimal_places"], "currency": x["currency"], "reason": x["disabled_reason"],
            "balance": r["spend"]["balance"],
        })
    } else {
        Value::Null
    };
    let other: Vec<Value> = r["limits"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|l| !matches!(l["kind"].as_str(), Some("session" | "weekly_all")))
                .map(|l| json!({"kind": l["kind"], "scope": l["scope"], "pct": l["percent"], "resets_at": l["resets_at"]}))
                .collect()
        })
        .unwrap_or_default();
    json!({
        "plan": usage["subscription_type"],
        "available": usage["rate_limits_available"].as_bool().unwrap_or(false) && r.is_object(),
        "session": window(&r["five_hour"]),
        "week": window(&r["seven_day"]),
        "other": other,
        "warn": r["meter"]["warning"],
        "critical": r["meter"]["critical"],
        "credits": credits,
        "promo": r["promo_credits"],
        "model": settings["applied"]["model"],
        "effort": settings["applied"]["effort"],
    })
}

/// (request id, Ok(body) or Err(message)) of a control_response line.
fn reply(line: &str) -> Option<(String, Result<Value, String>)> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v["type"] != "control_response" {
        return None;
    }
    let r = &v["response"];
    let id = r["request_id"].as_str()?.to_string();
    Some((id, if r["subtype"] == "success" { Ok(r["response"].clone()) } else { Err(r["error"].as_str().unwrap_or("refused").to_string()) }))
}

fn ask(opts: &SpawnOpts) -> Result<Value, String> {
    bridge::check_exe(&opts.exe)?;
    let mut cmd = bridge::build_command(opts);
    // Hooks and MCP servers off: this is a read, not a session.
    cmd.args(["--no-session-persistence", "--strict-mcp-config", "--settings", r#"{"disableAllHooks":true}"#]);
    cmd.stderr(std::process::Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("Could not start Claude Code: {e}"))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err("Claude Code started without pipes.".into());
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(r) = reply(&line) {
                if tx.send(r).is_err() {
                    break;
                }
            }
        }
    });
    let mut wrote = Ok(());
    for (id, req) in [
        ("init", json!({"subtype": "initialize", "hooks": null})),
        ("usage", json!({"subtype": "get_usage"})),
        ("settings", json!({"subtype": "get_settings"})),
    ] {
        wrote = wrote.and_then(|_| writeln!(stdin, "{}", json!({"type": "control_request", "request_id": id, "request": req})));
    }
    let _ = stdin.flush();
    let end = Instant::now() + TIMEOUT;
    let (mut usage, mut settings) = (None, None);
    while usage.is_none() || settings.is_none() {
        match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok((id, r)) if id == "usage" => usage = Some(r),
            Ok((id, r)) if id == "settings" => settings = Some(r),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    drop(stdin);
    bridge::kill_tree(child.id());
    let _ = child.kill();
    let _ = child.wait();
    wrote.map_err(|e| format!("Claude Code closed early ({e})."))?;
    let usage = usage.ok_or("Claude Code did not answer the usage request.")?.map_err(|e| format!("This Claude Code version can't report usage: {e}"))?;
    // Settings are the lesser half: show usage even when they fail.
    Ok(shape(&usage, &settings.and_then(Result::ok).unwrap_or(Value::Null)))
}

pub fn get(opts: &SpawnOpts, force: bool) -> Result<Value, String> {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = last.as_ref() {
        if at.elapsed() < if force { FRESH_FORCED } else { FRESH } {
            return Ok(v.clone());
        }
    }
    let mut v = ask(opts)?;
    v["at_ms"] = json!(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0));
    *last = Some((Instant::now(), v.clone()));
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_real_reply_and_drops_the_rest() {
        let u = json!({"subscription_type": "pro", "rate_limits_available": true, "rate_limits": {
            "five_hour": {"utilization": 16, "resets_at": "2026-12-22T09:00:00+00:00"},
            "seven_day": {"utilization": 12, "resets_at": "2026-12-27T20:00:00+00:00"},
            "promo_credits": null,
            "extra_usage": {"is_enabled": false, "monthly_limit": 7851, "used_credits": 0, "currency": "USD", "decimal_places": 2, "disabled_reason": "out_of_credits"},
            "limits": [{"kind": "session", "percent": 16}, {"kind": "weekly_all", "percent": 12}, {"kind": "weekly_x", "percent": 3}],
            "meter": {"warning": 75, "critical": 90}, "spend": {"balance": null}}});
        let s = json!({"applied": {"model": "claude-opus-5-6", "effort": "medium"}, "effective": {"env": {"SECRET": "abc"}}});
        let v = shape(&u, &s);
        assert_eq!(v["session"], json!({"pct": 16.0, "resets_at": "2026-12-22T09:00:00+00:00"}));
        assert_eq!(v["week"]["pct"], 12.0);
        assert_eq!(v["other"].as_array().unwrap().len(), 1);
        assert_eq!(v["credits"]["limit"], 7851);
        assert_eq!(v["model"], "claude-opus-5-6");
        assert!(v["promo"].is_null() && v["available"] == true);
        assert!(!v.to_string().contains("SECRET"));
    }

    #[test]
    fn missing_numbers_stay_missing() {
        let v = shape(&json!({"rate_limits_available": false, "rate_limits": null}), &Value::Null);
        assert_eq!(v["available"], false);
        for k in ["session", "week", "credits", "promo", "model", "effort"] {
            assert!(v[k].is_null(), "{k}");
        }
    }

    #[test]
    fn reads_only_control_responses() {
        assert!(reply(r#"{"type":"system"}"#).is_none() && reply("junk").is_none());
        let (id, r) = reply(r#"{"type":"control_response","response":{"subtype":"error","request_id":"usage","error":"Unsupported"}}"#).unwrap();
        assert_eq!((id.as_str(), r), ("usage", Err("Unsupported".into())));
    }
}
