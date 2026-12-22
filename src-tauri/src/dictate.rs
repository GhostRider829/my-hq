//! Dictation: a WAV from the window in, text out. Same local whisper.cpp and the
//! same tuning as the notch (Dictation.cs), so nothing leaves the laptop.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

fn root() -> PathBuf {
    std::env::var("HQ_WHISPER").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("whisper.cpp")
    })
}

fn files() -> Result<(PathBuf, PathBuf), String> {
    let (cli, model) = (root().join("Release").join("whisper-cli.exe"), root().join("ggml-base.en.bin"));
    for f in [&cli, &model] {
        if !f.is_file() {
            return Err(format!("Dictation needs whisper.cpp. Missing: {}", f.display()));
        }
    }
    Ok((cli, model))
}

/// Seconds of audio in a 16 kHz mono 16-bit WAV.
fn seconds(len: usize) -> f64 {
    len.saturating_sub(44) as f64 / 32000.0
}

/// Drop whisper's tags and its repeat loops, and cap the words to what a person
/// can say in that time.
pub fn clean(raw: &str, secs: f64) -> String {
    let mut s = String::new();
    let mut depth = 0;
    for c in raw.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            _ if depth == 0 => s.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    let (mut seen, mut kept, mut cur) = (HashSet::new(), vec![], vec![]);
    let mut flush = |cur: &mut Vec<String>| {
        let key: String = cur.join(" ").to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
        if !cur.is_empty() && (key.trim().is_empty() || seen.insert(key)) {
            kept.append(cur);
        }
        cur.clear();
    };
    for w in words {
        cur.push(w.to_string());
        if w.ends_with(['.', '!', '?']) {
            flush(&mut cur);
        }
    }
    flush(&mut cur);
    kept.truncate(((secs * 5.0).ceil() as usize).max(12));
    kept.join(" ")
}

pub fn transcribe(data: &str) -> Result<String, String> {
    let (cli, model) = files()?;
    let wav = B64.decode(data).map_err(|e| format!("Bad audio: {e}"))?;
    let secs = seconds(wav.len());
    if secs < 0.35 {
        return Ok(String::new());
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let path = std::env::temp_dir().join(format!("hq-dictation-{stamp}.wav"));
    std::fs::write(&path, &wav).map_err(|e| e.to_string())?;
    let ctx = if secs >= 28.0 { 0 } else { ((secs * 50.0).ceil() as i64 + 256).clamp(768, 1500) };
    let threads = std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(2).clamp(2, 4);
    let mut cmd = Command::new(cli);
    cmd.arg("-m").arg(model).arg("-f").arg(&path);
    cmd.args(["-nt", "-np", "-t", &threads.to_string(), "-bs", "1", "-bo", "1", "-nf", "-mc", "0", "-ac", &ctx.to_string()]);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output();
    let _ = std::fs::remove_file(&path);
    let out = out.map_err(|e| format!("Dictation could not start: {e}"))?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Dictation failed: {}", e.lines().last().unwrap_or("unknown error")));
    }
    Ok(clean(&String::from_utf8_lossy(&out.stdout), secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_tags_loops_and_runaways() {
        assert_eq!(clean(" [BLANK_AUDIO]\n", 3.0), "");
        assert_eq!(clean("Hello there.\n (music) How are you?", 5.0), "Hello there. How are you?");
        assert_eq!(clean("Send it. Send it. Send it. Done.", 5.0), "Send it. Done.");
        assert_eq!(clean(&"word ".repeat(100), 2.0).split(' ').count(), 12);
    }
}
