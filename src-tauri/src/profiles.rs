//! Profiles: whose Claude login and config folder HQ runs under (yours, plus anyone who shares this computer).
//!
//! Stored in `<HQ config dir>/profiles.json`, so another person is one more entry.
//! A profile is only a folder path (CLAUDE_CONFIG_DIR) plus a few UI hints. HQ never
//! opens, copies or shows the login file inside that folder; the Claude CLI does
//! its own auth.
//!
//! Safety rules enforced by the caller (core.rs):
//! - HQ always starts on the first non-guest profile. The active profile is never
//!   saved, so a restart, the phone or a scheduled start cannot land on a guest.
//! - Switching to a `guest` profile needs an explicit confirmation and is logged.
//! - Switching profile stops every running chat first (no run outlives its profile).

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// CLAUDE_CONFIG_DIR for this profile. A leading `~` means the home folder.
    pub config_dir: String,
    /// Someone who is not the owner of this machine: needs a confirmation to
    /// switch to, never the startup profile.
    #[serde(default)]
    pub guest: bool,
    /// Working folder for new chats under this profile ("" = HQ's default).
    #[serde(default)]
    pub default_cwd: String,
    /// Panes shown in the rail. Empty = all. Commands of a hidden pane are refused.
    #[serde(default)]
    pub panes: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct File {
    profiles: Vec<Profile>,
}

pub fn defaults() -> Vec<Profile> {
    vec![Profile { id: "me".into(), name: "Me".into(), config_dir: "~/.claude".into(), guest: false, default_cwd: String::new(), panes: vec![] }]
}

pub fn expand(p: &str) -> PathBuf {
    let home = crate::paths::home();
    match p.strip_prefix('~') {
        Some(rest) => home.join(rest.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(p),
    }
}

impl Profile {
    pub fn dir(&self) -> PathBuf {
        expand(&self.config_dir)
    }
    pub fn cwd(&self) -> Option<PathBuf> {
        Some(self.default_cwd.trim()).filter(|c| !c.is_empty()).map(expand)
    }
}

fn validate(list: &[Profile]) -> Result<(), String> {
    if list.is_empty() {
        return Err("profiles.json has no profiles.".into());
    }
    for (i, p) in list.iter().enumerate() {
        if p.id.trim().is_empty() || !p.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("Profile id \"{}\" must be letters, digits, - or _.", p.id));
        }
        if p.config_dir.trim().is_empty() {
            return Err(format!("Profile {} has no config_dir.", p.id));
        }
        if list[..i].iter().any(|q| q.id == p.id) {
            return Err(format!("Two profiles share the id {}.", p.id));
        }
    }
    if list.iter().all(|p| p.guest) {
        return Err("At least one profile must not be a guest (HQ starts on it).".into());
    }
    Ok(())
}

/// Reads profiles.json, writing the defaults the first time. A broken file falls
/// back to the defaults and says why.
pub fn load(config_dir: &Path) -> (Vec<Profile>, Option<String>) {
    let f = config_dir.join("profiles.json");
    match std::fs::read_to_string(&f) {
        Ok(t) => match serde_json::from_str::<File>(t.trim_start_matches('\u{feff}')).map_err(|e| e.to_string()).and_then(|f| validate(&f.profiles).map(|_| f.profiles)) {
            Ok(list) => (list, None),
            Err(e) => (defaults(), Some(format!("profiles.json ignored: {e}"))),
        },
        Err(_) => {
            let d = defaults();
            let _ = std::fs::create_dir_all(config_dir);
            let _ = std::fs::write(&f, serde_json::to_string_pretty(&File { profiles: d.clone() }).unwrap());
            (d, None)
        }
    }
}

/// The profile HQ starts on: the first one that is not a guest.
pub fn startup(list: &[Profile]) -> &Profile {
    list.iter().find(|p| !p.guest).unwrap_or(&list[0])
}

/// Appends one line to profile-log.jsonl. Who switched, to what, whether it was confirmed.
pub fn log_switch(config_dir: &Path, from: &str, to: &str, guest: bool, confirmed: bool, stopped_chats: usize) {
    let at_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let line = serde_json::json!({"at_ms": at_ms, "from": from, "to": to, "guest": guest, "confirmed": confirmed, "stopped_chats": stopped_chats});
    let _ = std::fs::create_dir_all(config_dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config_dir.join("profile-log.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Folder for per-profile HQ state (open tabs, projects) so one person's tabs and
/// project list never show up for the other. The startup profile keeps the old location.
pub fn state_dir(config_dir: &Path, startup_id: &str, active_id: &str) -> PathBuf {
    if active_id == startup_id {
        config_dir.to_path_buf()
    } else {
        config_dir.join("profiles").join(active_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hq-prof-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn first_load_writes_defaults() {
        let d = tmp("defaults");
        let (l, w) = load(&d);
        assert!(w.is_none());
        assert_eq!(l.len(), 1);
        assert!(d.join("profiles.json").is_file());
        assert!(!startup(&l).guest);
        assert_eq!(startup(&l).id, "me");
        let (again, _) = load(&d);
        assert_eq!(again, l);
    }

    #[test]
    fn third_profile_is_data_only() {
        let d = tmp("third");
        std::fs::write(d.join("profiles.json"), r#"{"profiles":[{"id":"owner","name":"Owner","config_dir":"~/.claude"},{"id":"guest2","name":"Guest","config_dir":"C:\\x\\.claude-guest2","guest":true}]}"#).unwrap();
        let (l, w) = load(&d);
        assert!(w.is_none(), "{w:?}");
        assert_eq!(l[1].id, "guest2");
        assert_eq!(l[1].dir(), PathBuf::from("C:\\x\\.claude-guest2"));
        assert!(l[1].panes.is_empty());
    }

    #[test]
    fn bad_file_falls_back_with_a_warning() {
        let d = tmp("bad");
        std::fs::write(d.join("profiles.json"), r#"{"profiles":[{"id":"a b","name":"X","config_dir":"c"}]}"#).unwrap();
        let (l, w) = load(&d);
        assert_eq!(l, defaults());
        assert!(w.unwrap().contains("profiles.json ignored"));
        std::fs::write(d.join("profiles.json"), r#"{"profiles":[{"id":"s","name":"S","config_dir":"c","guest":true}]}"#).unwrap();
        assert!(load(&d).1.unwrap().contains("must not be a guest"));
    }

    #[test]
    fn tilde_expands_and_state_dir_splits() {
        assert_eq!(expand("~/.claude-guest"), crate::paths::home().join(".claude-guest"));
        let c = Path::new("C:\\cfg");
        assert_eq!(state_dir(c, "owner", "owner"), c);
        assert_eq!(state_dir(c, "owner", "guest"), c.join("profiles").join("guest"));
    }

    #[test]
    fn log_appends_lines() {
        let d = tmp("log");
        log_switch(&d, "owner", "guest", true, true, 2);
        log_switch(&d, "guest", "owner", false, false, 0);
        let t = std::fs::read_to_string(d.join("profile-log.jsonl")).unwrap();
        assert_eq!(t.lines().count(), 2);
        assert!(t.contains("\"to\":\"guest\"") && t.contains("\"confirmed\":true"));
    }

    #[test]
    fn hq_source_never_touches_the_login_file() {
        // Built from pieces so this test does not match itself.
        let needle = format!("{}{}", ".cred", "entials");
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "rs") {
                let t = std::fs::read_to_string(e.path()).unwrap();
                let hits: Vec<_> = t.lines().filter(|l| l.contains(&needle) && !l.trim_start().starts_with("//")).collect();
                assert!(hits.is_empty(), "{} mentions the login file: {hits:?}", e.path().display());
            }
        }
    }
}
