//! Fitness pane: the program (JSON that you or Claude edit) and the set log (append-only
//! JSONL, HQ writes it). Both live in ~/MyHQ/training. The first run writes a starter program.

use crate::paths;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

pub const PROGRAM_FILE: &str = "program.json";
pub const LOG_FILE: &str = "lift-log.jsonl";
const STARTER: &str = include_str!("../../templates/starter-program.json");

static LOG_LOCK: Mutex<()> = Mutex::new(());

fn mtime_ms(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn program_path() -> PathBuf {
    paths::training_dir().join(PROGRAM_FILE)
}
pub fn log_path() -> PathBuf {
    paths::training_dir().join(LOG_FILE)
}

/// Change stamps, so the pane can poll cheaply and re-read only what changed.
pub fn stat() -> Value {
    json!({"program": mtime_ms(&program_path()), "log": mtime_ms(&log_path())})
}

/// Writes the starter program when there is none. Never replaces an existing file.
pub fn seed(p: &Path) {
    if p.exists() {
        return;
    }
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(p) {
        let _ = f.write_all(STARTER.as_bytes());
    }
}

/// The program as JSON. A missing or broken file is reported, not thrown: the pane
/// shows the problem instead of going blank.
pub fn program(p: &Path) -> Value {
    match std::fs::read_to_string(p) {
        Err(e) => json!({"program": null, "error": format!("Can't read {}: {e}", p.display()), "path": p.display().to_string()}),
        Ok(t) => match serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')) {
            Ok(v) if v.is_object() => json!({"program": v, "error": null, "path": p.display().to_string(), "mtime": mtime_ms(p)}),
            Ok(_) => json!({"program": null, "error": "program.json is not a JSON object.", "path": p.display().to_string()}),
            Err(e) => json!({"program": null, "error": format!("program.json is not valid JSON: {e}"), "path": p.display().to_string()}),
        },
    }
}

/// Every parseable line of the log, in file order. Bad lines are counted, not fatal.
pub fn read_log(p: &Path) -> Value {
    let text = std::fs::read_to_string(p).unwrap_or_default();
    let mut entries = vec![];
    let mut bad = 0;
    for line in text.lines() {
        let l = line.trim().trim_start_matches('\u{feff}');
        if l.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(l) {
            Ok(v) if v.is_object() => entries.push(v),
            _ => bad += 1,
        }
    }
    json!({"entries": entries, "bad": bad, "exists": p.exists(), "path": p.display().to_string(), "mtime": mtime_ms(p)})
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && s.chars().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Checks one log line before it is written. Returns it with the keys normalised.
pub fn validate(entry: &Value) -> Result<Value, String> {
    let o = entry.as_object().ok_or("A log entry must be an object.")?;
    let date = o.get("date").and_then(Value::as_str).unwrap_or("");
    if !is_date(date) {
        return Err("Log entry needs a date (YYYY-MM-DD).".into());
    }
    let session = o.get("session").and_then(Value::as_str).unwrap_or("");
    if session.is_empty() {
        return Err("Log entry needs a session.".into());
    }
    let ts = o.get("ts").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("Log entry needs a ts.")?;
    let num = |k: &str| o.get(k).filter(|v| !v.is_null()).map(|v| v.as_f64().ok_or(format!("{k} must be a number"))).transpose();
    let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").replace(['\r', '\n'], " ");
    if o.get("type").and_then(Value::as_str) == Some("session_done") {
        let feel = num("feel")?;
        if let Some(f) = feel {
            if !(1.0..=5.0).contains(&f) {
                return Err("feel must be 1 to 5.".into());
            }
        }
        return Ok(json!({"ts": ts, "date": date, "session": session, "type": "session_done", "feel": feel.map(|f| f.round() as i64), "note": text("note")}));
    }
    // An accessory swapped for another one from its pool; the latest swap per
    // session + slot wins in the pane.
    if o.get("type").and_then(Value::as_str) == Some("swap") {
        let (from, to, slot) = (text("from"), text("to"), text("slot"));
        if to.trim().is_empty() {
            return Err("A swap needs the exercise it swaps to.".into());
        }
        return Ok(json!({"ts": ts, "date": date, "session": session, "type": "swap", "slot": if slot.is_empty() { from.clone() } else { slot }, "from": from, "to": to}));
    }
    let exercise = text("exercise");
    if exercise.trim().is_empty() {
        return Err("Log entry needs an exercise.".into());
    }
    let set = num("set")?.ok_or("Log entry needs a set number.")?;
    let weight = num("weight")?;
    let reps = num("reps")?.ok_or("Log entry needs reps.")?;
    if reps < 0.0 || weight.is_some_and(|w| w < 0.0) {
        return Err("Weight and reps can't be negative.".into());
    }
    let lift = o.get("lift").and_then(Value::as_str).filter(|s| !s.is_empty());
    let int_or = |x: f64| if x.fract() == 0.0 { json!(x as i64) } else { json!(x) };
    Ok(json!({
        "ts": ts, "date": date, "session": session, "exercise": exercise, "lift": lift,
        "set": set as i64, "weight": weight.map(int_or), "reps": int_or(reps), "rpe": num("rpe")?.map(int_or), "note": text("note"),
    }))
}

/// Appends one line. Creates the file (and folder) if missing, and starts on a new
/// line if the last write was cut off.
pub fn append(p: &Path, entry: &Value) -> Result<Value, String> {
    let v = validate(entry)?;
    let _one = LOG_LOCK.lock().unwrap();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let needs_nl = std::fs::read(p).map(|b| !b.is_empty() && !b.ends_with(b"\n")).unwrap_or(false);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(p).map_err(|e| format!("Can't write the lift log: {e}"))?;
    let line = format!("{}{}\n", if needs_nl { "\n" } else { "" }, v);
    f.write_all(line.as_bytes()).map_err(|e| format!("Can't write the lift log: {e}"))?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hq-fit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn append_creates_and_reads_back() {
        let d = tmp("log");
        let p = d.join("sub").join(LOG_FILE);
        let e = json!({"ts":"2026-12-14T16:00:00-05:00","date":"2026-12-14","session":"L1","exercise":"Back squat","lift":"squat","set":1,"weight":285,"reps":3,"rpe":8,"note":"a\nb"});
        let v = append(&p, &e).unwrap();
        assert_eq!(v["note"], "a b");
        append(&p, &json!({"ts":"t","date":"2026-12-14","session":"L1","type":"session_done","feel":4,"note":""})).unwrap();
        let r = read_log(&p);
        assert_eq!(r["entries"].as_array().unwrap().len(), 2);
        assert_eq!(r["entries"][0]["weight"], 285);
        assert_eq!(r["entries"][1]["type"], "session_done");
        assert_eq!(r["bad"], 0);
        // A cut-off last line is skipped and the next append starts a fresh line.
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"{\"broken").unwrap();
        append(&p, &e).unwrap();
        let r = read_log(&p);
        assert_eq!(r["entries"].as_array().unwrap().len(), 3);
        assert_eq!(r["bad"], 1);
    }

    #[test]
    fn swap_lines() {
        let v = validate(&json!({"ts":"t","date":"2026-12-14","session":"L1","type":"swap","slot":"Bulgarian split squat","from":"Bulgarian split squat","to":"Reverse lunge"})).unwrap();
        assert_eq!(v["to"], "Reverse lunge");
        assert_eq!(v["slot"], "Bulgarian split squat");
        let v = validate(&json!({"ts":"t","date":"2026-12-14","session":"L1","type":"swap","from":"A","to":"B"})).unwrap();
        assert_eq!(v["slot"], "A");
        assert!(validate(&json!({"ts":"t","date":"2026-12-14","session":"L1","type":"swap","from":"A","to":""})).is_err());
    }

    #[test]
    fn validate_rejects_bad_entries() {
        let ok = json!({"ts":"t","date":"2026-12-14","session":"L1","exercise":"Box jump","set":1,"weight":null,"reps":3});
        assert!(validate(&ok).is_ok());
        assert_eq!(validate(&ok).unwrap()["lift"], Value::Null);
        for bad in [
            json!({"ts":"t","date":"12/14","session":"L1","exercise":"x","set":1,"reps":3}),
            json!({"ts":"t","date":"2026-12-14","session":"","exercise":"x","set":1,"reps":3}),
            json!({"ts":"t","date":"2026-12-14","session":"L1","exercise":"","set":1,"reps":3}),
            json!({"ts":"t","date":"2026-12-14","session":"L1","exercise":"x","set":1}),
            json!({"ts":"t","date":"2026-12-14","session":"L1","exercise":"x","set":1,"reps":"3"}),
            json!({"ts":"t","date":"2026-12-14","session":"L1","exercise":"x","set":1,"reps":3,"weight":-5}),
            json!({"ts":"t","date":"2026-12-14","session":"L1","type":"session_done","feel":9}),
            json!({"date":"2026-12-14","session":"L1","exercise":"x","set":1,"reps":3}),
            json!([1]),
        ] {
            assert!(validate(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn program_errors_are_reported() {
        let d = tmp("prog");
        let p = d.join(PROGRAM_FILE);
        assert!(program(&p)["error"].as_str().unwrap().contains("Can't read"));
        std::fs::write(&p, "{nope").unwrap();
        assert!(program(&p)["error"].as_str().unwrap().contains("not valid JSON"));
        std::fs::write(&p, "\u{feff}{\"sessions\":[]}").unwrap();
        assert_eq!(program(&p)["program"]["sessions"], json!([]));
    }

    #[test]
    fn starter_program_is_valid_and_never_overwrites() {
        let p = tmp("seed").join("sub").join(PROGRAM_FILE);
        seed(&p);
        let v = program(&p);
        assert!(v["error"].is_null(), "{v}");
        let ids: Vec<&str> = v["program"]["sessions"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
        for (_, id) in v["program"]["schedule"].as_object().unwrap() {
            assert!(ids.contains(&id.as_str().unwrap()), "schedule names a session that does not exist: {id}");
        }
        std::fs::write(&p, "{}").unwrap();
        seed(&p);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{}");
    }
}
