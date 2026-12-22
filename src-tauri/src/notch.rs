//! Optional: a tiny file protocol for tools that show Claude Code's permission prompts outside
//! the chat (a menu-bar or "notch" app, a phone widget, your own script).
//!
//! A PermissionRequest hook writes ~/.notch/pending/<id>.json and polls
//! ~/.notch/responses/<id>.json for the answer. HQ reads the same pending files and can answer
//! them in the same format, so a request from ANY session (an editor, a terminal, HQ itself) can
//! be settled from either place. Without such a tool the folder does not exist and all of this
//! stays quiet. HQ never writes the heartbeat file.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const HEARTBEAT_STALE_MS: u64 = 8000;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn alive(dir: &Path) -> bool {
    dir.join("notch.alive")
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| now_ms().saturating_sub(d.as_millis() as u64) < HEARTBEAT_STALE_MS)
        .unwrap_or(false)
}

#[derive(Clone, Debug, Serialize)]
pub struct Pending {
    pub id: String,
    pub session_id: String,
    pub name: String,
    pub tool: String,
    pub title: String,
    pub detail: String,
    pub kind: String,
    pub questions: Value,
    pub ts: u64,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Open requests, oldest first. Expired ones are skipped.
pub fn pending(dir: &Path) -> Vec<Pending> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(dir.join("pending")) else { return out };
    let now = now_ms();
    for f in rd.flatten() {
        let p = f.path();
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let id = s("id");
        if !valid_id(&id) {
            continue;
        }
        if v.get("expires").and_then(Value::as_u64).is_some_and(|e| e < now) {
            continue;
        }
        out.push(Pending {
            id,
            session_id: s("session_id"),
            name: s("name"),
            tool: s("tool"),
            title: s("title"),
            detail: s("detail"),
            kind: s("kind"),
            questions: v.get("questions").cloned().unwrap_or(json!([])),
            ts: v.get("ts").and_then(Value::as_u64).unwrap_or(0),
        });
    }
    out.sort_by_key(|p| p.ts);
    out
}

/// Answer a pending request exactly the way the notch does: decision is
/// "allow", "deny" or "pass" (hand it back to the editor's own dialog).
pub fn respond(dir: &Path, id: &str, decision: &str, answers: Option<HashMap<String, String>>) -> Result<(), String> {
    if !valid_id(id) {
        return Err("Bad request id.".into());
    }
    if !matches!(decision, "allow" | "deny" | "pass") {
        return Err(format!("Unknown decision {decision}."));
    }
    if !dir.join("pending").join(format!("{id}.json")).is_file() {
        return Err("That request is already settled.".into());
    }
    let rdir = dir.join("responses");
    std::fs::create_dir_all(&rdir).map_err(|e| e.to_string())?;
    let mut body = json!({"decision": decision, "from": "hq"});
    if let Some(a) = answers {
        body["answers"] = json!(a);
    }
    let path = rdir.join(format!("{id}.json"));
    let tmp = rdir.join(format!("{id}.json.hq.tmp"));
    std::fs::write(&tmp, body.to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

pub fn claude_state(dir: &Path) -> Option<Value> {
    let t = std::fs::read_to_string(dir.join("claude-state.json")).ok()?;
    serde_json::from_str(&t).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_and_respond() {
        let d = std::env::temp_dir().join(format!("hq-notch-{}", std::process::id()));
        std::fs::create_dir_all(d.join("pending")).unwrap();
        assert!(!alive(&d));
        std::fs::write(d.join("notch.alive"), "x").unwrap();
        assert!(alive(&d));
        let req = json!({"id":"171-42","session_id":"s","name":"notes","tool":"Bash","title":"Run Bash","detail":"ls","kind":"tool","questions":[],"ts":1,"expires": now_ms() + 60000});
        std::fs::write(d.join("pending").join("171-42.json"), req.to_string()).unwrap();
        let old = json!({"id":"170-1","expires": 5});
        std::fs::write(d.join("pending").join("170-1.json"), old.to_string()).unwrap();
        let p = pending(&d);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].title, "Run Bash");
        respond(&d, "171-42", "allow", None).unwrap();
        let r: Value = serde_json::from_str(&std::fs::read_to_string(d.join("responses").join("171-42.json")).unwrap()).unwrap();
        assert_eq!(r["decision"], "allow");
        assert!(respond(&d, "..\\x", "allow", None).is_err());
        assert!(respond(&d, "171-42", "maybe", None).is_err());
        assert!(respond(&d, "999-9", "allow", None).is_err());
        let _ = std::fs::remove_dir_all(d);
    }
}
