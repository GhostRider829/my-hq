//! Past sessions, read straight from Claude Code's own transcripts
//! (~/.claude/projects/<folder>/<session id>.jsonl), plus the live state the
//! notch hooks keep in ~/.notch/claude-state.json.
//!
//! Transcripts can be tens of MB, so the list only reads the head (cwd, first
//! prompt) and the tail (AI title) of each file.

use crate::bridge::{clip, tool_summary};
use serde::Serialize;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, Serialize)]
pub struct SessionInfo {
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub project: String,
    pub modified_ms: u64,
    pub size: u64,
    /// working / needs_you / done / idle, from the notch state file when known.
    pub state: String,
    pub last_message: String,
    /// Name of the outside agent that started it, "" for the user.
    pub agent: String,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct HistoryItem {
    pub role: String,
    pub text: String,
    /// Name of the outside agent that sent a user row, "" for the user.
    pub from: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct History {
    pub id: String,
    pub cwd: String,
    pub items: Vec<HistoryItem>,
    pub truncated: bool,
    /// Prompt size, cache lifetime and time of the last API reply, so a resumed
    /// chat knows whether its cache is still warm.
    pub tokens: u64,
    pub ttl_ms: u64,
    pub last_at: String,
    pub model: String,
}

fn read_range(path: &Path, from_end: bool, n: u64) -> std::io::Result<(String, bool)> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let cut = len > n;
    if from_end && cut {
        f.seek(SeekFrom::Start(len - n))?;
    }
    let mut buf = Vec::with_capacity(n.min(len) as usize);
    f.take(n).read_to_end(&mut buf)?;
    let mut s = String::from_utf8_lossy(&buf).to_string();
    if cut {
        // Drop the partial line at the cut edge.
        if from_end {
            if let Some(i) = s.find('\n') {
                s = s[i + 1..].to_string();
            }
        } else if let Some(i) = s.rfind('\n') {
            s.truncate(i);
        }
    }
    Ok((s, cut))
}

fn sget<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// The human text of a user line, or None for tool results, meta lines and
/// injected wrappers. Slash commands come back as "/name args".
pub fn user_text(v: &Value) -> Option<String> {
    if v.get("isMeta").and_then(Value::as_bool).unwrap_or(false)
        || v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false)
    {
        return None;
    }
    let c = &v["message"]["content"];
    let text = match c {
        Value::String(s) => s.clone(),
        Value::Array(a) => {
            if a.iter().any(|b| sget(b, "type") == "tool_result") {
                return None;
            }
            a.iter()
                .filter(|b| sget(b, "type") == "text")
                .map(|b| sget(b, "text"))
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => return None,
    };
    let t = text.trim();
    if t.is_empty() || t.starts_with("[Request interrupted") {
        return None;
    }
    if t.starts_with('<') {
        if let Some(start) = t.find("<command-name>") {
            let rest = &t[start + 14..];
            let name = rest.split("</command-name>").next().unwrap_or("").trim();
            let args = t
                .split("<command-args>")
                .nth(1)
                .and_then(|r| r.split("</command-args>").next())
                .unwrap_or("")
                .trim();
            if !name.is_empty() {
                return Some(if args.is_empty() { name.to_string() } else { format!("{name} {args}") });
            }
        }
        return None;
    }
    Some(t.to_string())
}

/// (agent name or "", the text it or the user wrote)
fn from_agent(t: String) -> (String, String) {
    match crate::agents::split_note(&t) {
        Some((n, body)) => (n.to_string(), body.to_string()),
        None => (String::new(), t),
    }
}

fn is_temp(cwd: &str) -> bool {
    let c = cwd.to_lowercase().replace('/', "\\") + "\\";
    // HQ's own QA suites run real Claude sessions in <worktree>\qa\work*\
    c.contains("\\appdata\\local\\temp\\") || c.starts_with("\\tmp") || c.contains("\\qa\\work")
}

fn project_name(cwd: &str) -> String {
    cwd.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(cwd).to_string()
}

fn mtime_ms(p: &Path) -> u64 {
    p.metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn transcripts(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = vec![];
    let Ok(projects) = std::fs::read_dir(dir) else { return out };
    for p in projects.flatten() {
        let pp = p.path();
        if !pp.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&pp) else { continue };
        for f in files.flatten() {
            let fp = f.path();
            if fp.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                let m = mtime_ms(&fp);
                out.push((fp, m));
            }
        }
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.1));
    out
}

pub fn summarize(path: &Path, modified_ms: u64) -> Option<SessionInfo> {
    let id = path.file_stem()?.to_str()?.to_string();
    let size = path.metadata().map(|m| m.len()).unwrap_or(0);
    let (head, _) = read_range(path, false, 256 * 1024).ok()?;
    let mut cwd = String::new();
    let mut first_prompt = None;
    for line in head.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if cwd.is_empty() {
            cwd = sget(&v, "cwd").to_string();
        }
        if first_prompt.is_none() && sget(&v, "type") == "user" {
            first_prompt = user_text(&v);
        }
        if !cwd.is_empty() && first_prompt.is_some() {
            break;
        }
    }
    let (agent, first_prompt) = match first_prompt.map(from_agent) {
        Some((a, t)) => (a, Some(t)),
        None => (String::new(), None),
    };
    let (tail, _) = read_range(path, true, 96 * 1024).ok()?;
    let (mut ai_title, mut custom, mut last_prompt) = (None, None, None);
    for line in tail.lines() {
        if !(line.contains("\"ai-title\"") || line.contains("\"custom-title\"") || line.contains("\"last-prompt\"")) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        match sget(&v, "type") {
            "ai-title" => ai_title = Some(sget(&v, "aiTitle").to_string()),
            "custom-title" => custom = Some(sget(&v, "customTitle").to_string()),
            "last-prompt" => last_prompt = Some(sget(&v, "lastPrompt").to_string()),
            _ => {}
        }
    }
    let title = [custom, ai_title, first_prompt, last_prompt]
        .into_iter()
        .flatten()
        .find(|t| !t.trim().is_empty())?;
    Some(SessionInfo {
        id,
        title: clip(&title, 120),
        project: project_name(&cwd),
        cwd,
        modified_ms,
        size,
        state: String::new(),
        last_message: String::new(),
        agent,
    })
}

/// Newest first. Sessions run in temp or QA folders (test runs, scratch probes) are
/// hidden unless `include_temp`.
pub fn list(dir: &Path, notch_state: Option<&Value>, limit: usize, include_temp: bool) -> Vec<SessionInfo> {
    let mut out = vec![];
    for (path, m) in transcripts(dir) {
        if out.len() >= limit {
            break;
        }
        let Some(mut s) = summarize(&path, m) else { continue };
        if !include_temp && is_temp(&s.cwd) {
            continue;
        }
        if let Some(st) = notch_state.and_then(|n| n["sessions"].get(&s.id)) {
            s.state = sget(st, "state").to_string();
            s.last_message = clip(sget(st, "message"), 200);
        }
        out.push(s);
    }
    out
}

pub fn find_transcript(dir: &Path, id: &str) -> Option<PathBuf> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    let name = format!("{id}.jsonl");
    for p in std::fs::read_dir(dir).ok()?.flatten() {
        let f = p.path().join(&name);
        if f.is_file() {
            return Some(f);
        }
    }
    None
}

/// The last part of a conversation as chat rows: user text, assistant text and
/// one compact row per tool call.
pub fn history(dir: &Path, id: &str, max_items: usize) -> Result<History, String> {
    let path = find_transcript(dir, id).ok_or_else(|| format!("No transcript for session {id}."))?;
    let (text, cut) = read_range(&path, true, 3 * 1024 * 1024).map_err(|e| e.to_string())?;
    let mut items = vec![];
    let mut cwd = String::new();
    let (mut tokens, mut ttl_ms, mut last_at, mut model) = (0, 0, String::new(), String::new());
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let c = sget(&v, "cwd");
        if !c.is_empty() {
            cwd = c.to_string();
        }
        match sget(&v, "type") {
            "user" => {
                if let Some(t) = user_text(&v) {
                    let (from, text) = from_agent(t);
                    items.push(HistoryItem { role: "user".into(), text, from });
                }
            }
            "assistant" => {
                if v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false) {
                    continue;
                }
                if let Some((n, ttl)) = crate::bridge::cache_of(&v["message"]["usage"]) {
                    tokens = n;
                    if ttl > 0 {
                        ttl_ms = ttl;
                    }
                    last_at = sget(&v, "timestamp").to_string();
                    model = sget(&v["message"], "model").to_string();
                }
                if let Some(blocks) = v["message"]["content"].as_array() {
                    for b in blocks {
                        match sget(b, "type") {
                            "text" if !sget(b, "text").trim().is_empty() => {
                                items.push(HistoryItem { role: "assistant".into(), text: sget(b, "text").into(), ..Default::default() })
                            }
                            "tool_use" => items.push(HistoryItem {
                                role: "tool".into(),
                                text: tool_summary(sget(b, "name"), &b["input"]).0,
                                ..Default::default()
                            }),
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let truncated = cut || items.len() > max_items;
    if items.len() > max_items {
        items.drain(..items.len() - max_items);
    }
    Ok(History { id: id.into(), cwd, items, truncated, tokens, ttl_ms, last_at, model })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn fixture() -> PathBuf {
        let d = std::env::temp_dir().join(format!("hq-sessions-{}", std::process::id()));
        let p = d.join("C--notes");
        std::fs::create_dir_all(&p).unwrap();
        let mut f = File::create(p.join("abc-123.jsonl")).unwrap();
        let lines = [
            r#"{"type":"session-owner","sessionId":"abc-123"}"#,
            r#"{"type":"user","cwd":"C:\\notes","isMeta":true,"message":{"role":"user","content":"meta"}}"#,
            r#"{"type":"user","cwd":"C:\\notes","message":{"role":"user","content":"<command-name>/tidy-up</command-name><command-args>now</command-args>"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"On it."},{"type":"tool_use","id":"t","name":"Read","input":{"file_path":"C:\\notes\\PLAN.md"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t","content":"x"}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"thanks"}]}}"#,
            r#"{"type":"ai-title","aiTitle":"Inbox run","sessionId":"abc-123"}"#,
        ];
        for l in lines {
            writeln!(f, "{l}").unwrap();
        }
        d
    }

    #[test]
    fn lists_and_reads_history() {
        let d = fixture();
        let state = serde_json::json!({"sessions":{"abc-123":{"state":"done","message":"All set"}}});
        let l = list(&d, Some(&state), 10, false);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].title, "Inbox run");
        assert_eq!(l[0].cwd, "C:\\notes");
        assert_eq!(l[0].project, "notes");
        assert_eq!(l[0].state, "done");
        let h = history(&d, "abc-123", 100).unwrap();
        let roles: Vec<&str> = h.items.iter().map(|i| i.role.as_str()).collect();
        assert_eq!(roles, ["user", "assistant", "tool", "user"]);
        assert_eq!(h.items[0].text, "/tidy-up now");
        assert_eq!(h.items[2].text, "Read PLAN.md");
        assert!(history(&d, "../etc", 10).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn agent_threads_are_labelled() {
        let d = std::env::temp_dir().join(format!("hq-sess-agent-{}", std::process::id()));
        let p = d.join("C--vault");
        std::fs::create_dir_all(&p).unwrap();
        let row = |t: &str| serde_json::json!({"type": "user", "cwd": "C:\\vault", "message": {"role": "user", "content": [{"type": "text", "text": t}]}}).to_string();
        std::fs::write(p.join("a-1.jsonl"), [row(&crate::agents::sender_note("Codex", "check the build")), row("looks good")].join("\n")).unwrap();
        let l = list(&d, None, 10, false);
        assert_eq!((l[0].agent.as_str(), l[0].title.as_str()), ("Codex", "check the build"));
        let h = history(&d, "a-1", 10).unwrap();
        assert_eq!((h.items[0].from.as_str(), h.items[0].text.as_str()), ("Codex", "check the build"));
        assert_eq!((h.items[1].from.as_str(), h.items[1].text.as_str()), ("", "looks good"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn temp_filter() {
        assert!(is_temp("C:\\Users\\a\\AppData\\Local\\Temp\\claude\\x"));
        assert!(!is_temp("C:\\Users\\a\\Documents\\notes"));
        assert!(is_temp("C:\\Users\\a\\AppData\\Local\\Temp"));
        assert!(is_temp("C:/Users/a/Projects/hq/qa/work/vault"));
    }
}
