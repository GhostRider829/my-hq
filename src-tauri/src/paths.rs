//! Folders HQ reads. Every one can be overridden by an env var so tests never
//! touch the real ones.

use std::path::PathBuf;
use std::sync::RwLock;

/// The active profile's Claude config dir, set by HQ when a profile is chosen.
/// None = fall back to CLAUDE_CONFIG_DIR, then ~/.claude.
static ACTIVE_CONFIG: RwLock<Option<PathBuf>> = RwLock::new(None);

pub fn set_active_config_dir(dir: Option<PathBuf>) {
    *ACTIVE_CONFIG.write().unwrap() = dir;
}

/// Where Claude Code keeps settings, projects and memory for the profile in use.
/// Only folders under it are read (settings.json, projects/). HQ never opens the
/// login file in it.
pub fn claude_config_dir() -> PathBuf {
    if let Some(d) = ACTIVE_CONFIG.read().unwrap().clone() {
        return d;
    }
    env_dir("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home().join(".claude"))
}

/// The model in the Claude settings. Launching without --model uses it, but a live
/// switch to "default" makes the CLI use its own default (Haiku on 2.1.318), so HQ
/// has to name it. "" when none is set.
pub fn settings_model() -> String {
    std::fs::read_to_string(claude_config_dir().join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["model"].as_str().map(String::from))
        .unwrap_or_default()
}

pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// <profile config dir>/projects, where Claude Code keeps one .jsonl transcript per session.
pub fn projects_dir() -> PathBuf {
    env_dir("HQ_PROJECTS_DIR").unwrap_or_else(|| claude_config_dir().join("projects"))
}

/// ~/.notch, a small folder protocol other tools can use to show permission
/// prompts and session state (see notch.rs). Optional: nothing breaks when it is missing.
/// NOTCH_DIR is the same override the hooks honour.
pub fn notch_dir() -> PathBuf {
    env_dir("NOTCH_DIR").unwrap_or_else(|| home().join(".notch"))
}

/// CLAUDE_CONFIG_DIR for the claude processes HQ starts. Empty when the profile uses the normal
/// ~/.claude and nothing overrides it: naming the default folder explicitly makes Claude Code
/// look for its global config (and MCP servers, and the login on a Mac) somewhere else.
pub fn claude_env() -> Vec<(String, String)> {
    let d = claude_config_dir();
    if d == home().join(".claude") && env_dir("CLAUDE_CONFIG_DIR").is_none() {
        return vec![];
    }
    vec![("CLAUDE_CONFIG_DIR".to_string(), d.display().to_string())]
}

/// ~/MyHQ: custom tabs, training files, and the default working folder. HQ_HOME moves it.
pub fn hq_home() -> PathBuf {
    env_dir("HQ_HOME").unwrap_or_else(|| home().join("MyHQ"))
}

/// Custom tabs, one folder each.
pub fn tabs_dir() -> PathBuf {
    hq_home().join("tabs")
}

/// Where new chats start until another folder is picked.
pub fn default_cwd() -> PathBuf {
    env_dir("HQ_DEFAULT_CWD").unwrap_or_else(hq_home)
}

/// program.json (you or Claude edit it) and lift-log.jsonl (HQ appends to it).
pub fn training_dir() -> PathBuf {
    env_dir("HQ_TRAINING_DIR").unwrap_or_else(|| hq_home().join("training"))
}

/// My HQ's own config folder (what Tauri calls app_config_dir): %APPDATA%\app.myhq.desktop.
/// The hq-agent command line uses this to find the running app.
pub fn config_dir_default() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData").join("Roaming")).join("app.myhq.desktop")
}
