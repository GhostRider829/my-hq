//! Custom tabs: anything the user (or Claude) builds, shown in the rail next to the built-in ones.
//!
//! A tab is a folder in ~/MyHQ/tabs/<id>/ with tab.json, index.html and data/. It runs in a
//! sandboxed frame with no network and no access to HQ. Whatever it needs beyond its own data
//! (asking Claude, reading folders, calling a web API) is declared in tab.json, approved once by
//! the user, and enforced here. The approval is tied to the exact list that was shown, so a tab
//! that later asks for more has to ask again.

use crate::paths;
use crate::util::{network_path, now_ms, quiet, rand_hex, sha_hex, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

const GUIDE: &str = include_str!("../../templates/TABS-GUIDE.md");
const HOME_GUIDE: &str = include_str!("../../templates/HOME-GUIDE.md");
/// First line of the files HQ keeps up to date. Delete the line and HQ leaves the file alone.
const MANAGED: &str = "<!-- managed by My HQ: delete this line to keep your own version -->";

pub const TEMPLATES: [(&str, &str, &str, &str); 5] = [
    ("blank", "Blank", "An empty page with the kit loaded.", include_str!("../../templates/blank/index.html")),
    ("planner", "Planner", "Tasks with due dates, time blocks for the day, and a habit grid.", include_str!("../../templates/planner/index.html")),
    ("study", "Study", "Topics by confidence, a log of what you got wrong, and exam countdowns.", include_str!("../../templates/study/index.html")),
    ("board", "Board", "Cards in columns with a checklist and a date. Good for posts or projects.", include_str!("../../templates/board/index.html")),
    ("tracker", "Tracker", "A table with stages and deadlines. Applications, clients, scholarships.", include_str!("../../templates/tracker/index.html")),
];

/// Built-in panes that cannot be hidden: without them there is no way back.
const FIXED: [&str; 2] = ["talk", "system"];
const MAX_DATA: usize = 2 * 1024 * 1024;
const MAX_FILE: u64 = 5 * 1024 * 1024;
const MAX_IMPORT: u64 = 50 * 1024 * 1024;

pub struct Ctx<'a> {
    pub config_dir: &'a Path,
    pub state_dir: PathBuf,
    pub tabs_dir: PathBuf,
    pub claude: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Folder {
    pub path: String,
    pub write: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Perms {
    /// May ask Claude questions (uses the plan's limits).
    pub claude: bool,
    pub folders: Vec<Folder>,
    /// Exact host names it may call over https.
    pub hosts: Vec<String>,
}

impl Perms {
    pub fn none(&self) -> bool {
        !self.claude && self.folders.is_empty() && self.hosts.is_empty()
    }
    fn hash(&self) -> String {
        sha_hex(&serde_json::to_string(self).unwrap_or_default())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Manifest {
    name: String,
    icon: String,
    description: String,
    permissions: Perms,
}

// ---------------------------------------------------------------- folders and ids

pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && !id.starts_with('-') && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !reserved(id)
}

/// Names Windows treats as devices, whatever the extension.
fn reserved(id: &str) -> bool {
    matches!(id, "con" | "prn" | "aux" | "nul") || (id.len() == 4 && (id.starts_with("com") || id.starts_with("lpt")) && id.as_bytes()[3].is_ascii_digit())
}

fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    let s: String = s.chars().take(36).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() || reserved(&s) { "tab".into() } else { s }
}

fn free_id(dir: &Path, name: &str) -> String {
    let base = slug(name);
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(&id).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

fn tab_dir(ctx: &Ctx, id: &str) -> Result<PathBuf, String> {
    if !valid_id(id) {
        return Err("That is not a tab id.".into());
    }
    let d = ctx.tabs_dir.join(id);
    // A link would let a "tab" live anywhere on the disk.
    match std::fs::symlink_metadata(&d) {
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => Ok(d),
        _ => Err(format!("No tab called {id}.")),
    }
}

/// Writes a managed file when it is missing, or when it still carries the managed line.
fn managed(p: &Path, text: &str) {
    let want = format!("{MANAGED}\n{text}");
    let old = std::fs::read_to_string(p).ok();
    if old.as_ref().is_some_and(|o| !o.starts_with(MANAGED) || *o == want) {
        return;
    }
    let _ = std::fs::write(p, want);
}

/// ~/MyHQ with its two guides. Safe to call on every start.
pub fn ensure_home() {
    let (home, tabs) = (paths::hq_home(), paths::tabs_dir());
    if std::fs::create_dir_all(&tabs).is_err() {
        return;
    }
    managed(&home.join("CLAUDE.md"), HOME_GUIDE);
    managed(&tabs.join("CLAUDE.md"), GUIDE);
}

fn manifest(dir: &Path) -> Result<Manifest, String> {
    let t = std::fs::read_to_string(dir.join("tab.json")).map_err(|_| "tab.json is missing.".to_string())?;
    serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("tab.json is not valid: {e}"))
}

/// Newest change in the folder, leaving data/ out, so saving data never reloads the tab.
fn stamp(dir: &Path, depth: usize) -> u64 {
    let mut n = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || (depth == 0 && name == "data") {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() {
            if depth < 4 {
                n = n.max(stamp(&e.path(), depth + 1));
            }
        } else {
            n = n.max(m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0));
        }
    }
    n
}

// ---------------------------------------------------------------- frame keys

/// key -> (tab id, folder). The key is the only thing that opens a tab's files over HTTP, and it
/// changes with every start.
static KEYS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn key_for(dir: &Path) -> String {
    let mut g = KEYS.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    if let Some((k, _)) = m.iter().find(|(_, d)| d.as_path() == dir) {
        return k.clone();
    }
    let k = rand_hex(16);
    m.insert(k.clone(), dir.to_path_buf());
    k
}

/// The folder behind /tabs/<key>/, for the web server.
pub fn dir_for_key(key: &str) -> Option<PathBuf> {
    KEYS.lock().unwrap().as_ref().and_then(|m| m.get(key).cloned())
}

/// A file of a tab the frame may load: inside the folder after links are resolved, never tab
/// data, never a hidden file.
pub fn frame_file(dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let p = Path::new(rel);
    let mut first = true;
    for c in p.components() {
        let Component::Normal(n) = c else { return None };
        let n = n.to_str()?;
        if n.starts_with('.') || n.contains(':') || (first && n.trim_end_matches(['.', ' ']).eq_ignore_ascii_case("data")) {
            return None;
        }
        first = false;
    }
    let real = dir.join(p).canonicalize().ok()?;
    let root = dir.canonicalize().ok()?;
    (real.starts_with(&root) && real.is_file()).then_some(real)
}

// ---------------------------------------------------------------- approvals

fn grants_file(ctx: &Ctx) -> PathBuf {
    ctx.config_dir.join("tab-grants.json")
}
fn grants(ctx: &Ctx) -> HashMap<String, String> {
    std::fs::read_to_string(grants_file(ctx)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn set_grant(ctx: &Ctx, id: &str, hash: Option<String>) -> Result<(), String> {
    let mut g = grants(ctx);
    match hash {
        Some(h) => g.insert(id.into(), h),
        None => g.remove(id),
    };
    write_atomic(&grants_file(ctx), &serde_json::to_string_pretty(&g).unwrap())
}
fn approved(ctx: &Ctx, id: &str, p: &Perms) -> bool {
    p.none() || grants(ctx).get(id).is_some_and(|h| *h == p.hash())
}

/// The permissions of a tab the user has approved, or an error the tab can show.
fn granted(ctx: &Ctx, id: &str) -> Result<Perms, String> {
    let p = manifest(&tab_dir(ctx, id)?)?.permissions;
    if approved(ctx, id, &p) {
        Ok(p)
    } else {
        Err("This tab is waiting for your approval.".into())
    }
}

// ---------------------------------------------------------------- listing and layout

fn layout_file(ctx: &Ctx) -> PathBuf {
    ctx.state_dir.join("layout.json")
}
fn layout(ctx: &Ctx) -> Value {
    let v: Value = std::fs::read_to_string(layout_file(ctx)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    json!({"order": strings(&v["order"]), "hidden": strings(&v["hidden"])})
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(Value::as_str).filter(|s| s.len() <= 60).take(200).map(String::from).collect()).unwrap_or_default()
}

fn describe(ctx: &Ctx, id: &str, dir: &Path) -> Value {
    let (m, error) = match manifest(dir) {
        Ok(m) if dir.join("index.html").is_file() => (m, None),
        Ok(m) => (m, Some("index.html is missing.".to_string())),
        Err(e) => (Manifest::default(), Some(e)),
    };
    let folders: Vec<Value> = m
        .permissions
        .folders
        .iter()
        .map(|f| match allowed_root(ctx, &f.path) {
            Ok(p) => json!({"path": f.path, "write": f.write, "real": plain(&p)}),
            Err(e) => json!({"path": f.path, "write": f.write, "error": e}),
        })
        .collect();
    json!({
        "id": id,
        "name": if m.name.trim().is_empty() { id.to_string() } else { m.name.chars().take(40).collect() },
        "icon": m.icon.chars().take(400).collect::<String>(),
        "description": m.description.chars().take(300).collect::<String>(),
        "permissions": {"claude": m.permissions.claude, "folders": folders, "hosts": m.permissions.hosts},
        "asks": m.permissions.hash(),
        "approved": approved(ctx, id, &m.permissions),
        "url": format!("/tabs/{}/", key_for(dir)),
        "stamp": stamp(dir, 0),
        "dir": dir.display().to_string(),
        "error": error,
    })
}

fn list(ctx: &Ctx) -> Value {
    let mut tabs = vec![];
    for e in std::fs::read_dir(&ctx.tabs_dir).into_iter().flatten().flatten() {
        let id = e.file_name().to_string_lossy().to_string();
        if let Ok(dir) = tab_dir(ctx, &id) {
            // A folder with neither file is something else the user keeps here.
            if dir.join("tab.json").exists() || dir.join("index.html").exists() {
                tabs.push(describe(ctx, &id, &dir));
            }
        }
    }
    tabs.sort_by_key(|t| t["name"].as_str().unwrap_or("").to_lowercase());
    json!({
        "tabs": tabs,
        "layout": layout(ctx),
        "dir": ctx.tabs_dir.display().to_string(),
        "templates": TEMPLATES.iter().map(|(id, name, d, _)| json!({"id": id, "name": name, "description": d})).collect::<Vec<_>>(),
    })
}

// ---------------------------------------------------------------- making, renaming, removing

fn clean_name(s: &str) -> Result<String, String> {
    let n: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err("Give the tab a name.".into());
    }
    if n.chars().count() > 40 {
        return Err("Keep the name under 40 characters.".into());
    }
    Ok(n)
}

fn create(ctx: &Ctx, name: &str, want: &str, template: &str) -> Result<Value, String> {
    let name = clean_name(name)?;
    let want = want.trim();
    if want.chars().count() > 8000 {
        return Err("Keep the description under 8000 characters.".into());
    }
    let template = if template.is_empty() { "blank" } else { template };
    let (tid, tname, tdesc, html) = TEMPLATES.iter().find(|t| t.0 == template).ok_or("No such template.")?;
    std::fs::create_dir_all(&ctx.tabs_dir).map_err(|e| e.to_string())?;
    let id = free_id(&ctx.tabs_dir, &name);
    let dir = ctx.tabs_dir.join(&id);
    std::fs::create_dir_all(dir.join("data")).map_err(|e| e.to_string())?;
    let first_line: String = want.lines().next().unwrap_or("").chars().take(140).collect();
    let m = Manifest {
        name: name.clone(),
        icon: icon_for(tid).into(),
        description: if first_line.is_empty() { tdesc.to_string() } else { first_line },
        permissions: Perms::default(),
    };
    std::fs::write(dir.join("tab.json"), serde_json::to_string_pretty(&m).unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("index.html"), html.replace("{{NAME}}", &html_escape(&name))).map_err(|e| e.to_string())?;
    let prompt = (!want.is_empty()).then(|| {
        format!(
            "Build my HQ tab \"{name}\". Its folder is {} and you are in it now. Read CLAUDE.md in the folder above first: it explains the files, the `hq` API and the style kit.\n\nWhat I want:\n{want}\n\n{}Set a fitting icon and one-line description in tab.json. Ask for a permission in tab.json only if the tab needs it. HQ reloads the tab by itself when you save, so tell me when it is ready to look at.",
            dir.display(),
            if *tid == "blank" { String::new() } else { format!("It starts from the {tname} template that is already in index.html, so change that instead of starting over. ") }
        )
    });
    Ok(json!({"id": id, "dir": dir.display().to_string(), "prompt": prompt}))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn icon_for(template: &str) -> &'static str {
    match template {
        "planner" => "M5 6h14v14H5z M5 10h14 M9 3v4 M15 3v4",
        "study" => "M4 5c3-1 6-.6 8 1 2-1.6 5-2 8-1v13c-3-1-6-.6-8 1-2-1.6-5-2-8-1z M12 6v13",
        "board" => "M4 5h4v14H4z M10 5h4v9h-4z M16 5h4v12h-4z",
        "tracker" => "M4 6h16 M4 12h16 M4 18h10 M4 6v12",
        _ => "M5 5h14v14H5z M12 9v6 M9 12h6",
    }
}

fn rename(ctx: &Ctx, id: &str, name: &str) -> Result<Value, String> {
    let dir = tab_dir(ctx, id)?;
    let name = clean_name(name)?;
    // Through Value, so keys HQ does not know survive.
    let t = std::fs::read_to_string(dir.join("tab.json")).unwrap_or_else(|_| "{}".into());
    let mut v: Value = serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("tab.json is not valid: {e}"))?;
    v["name"] = json!(name);
    write_atomic(&dir.join("tab.json"), &serde_json::to_string_pretty(&v).unwrap())?;
    Ok(json!(true))
}

/// Removing moves the folder to tabs/.trash, so nothing the user typed is lost.
fn remove(ctx: &Ctx, id: &str) -> Result<Value, String> {
    let dir = tab_dir(ctx, id)?;
    let trash = ctx.tabs_dir.join(".trash");
    std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    let to = trash.join(format!("{id}-{}", now_ms()));
    std::fs::rename(&dir, &to).map_err(|e| format!("Could not move the tab to the trash folder: {e}"))?;
    if let Some(m) = KEYS.lock().unwrap().as_mut() {
        m.retain(|_, d| d != &dir);
    }
    let _ = set_grant(ctx, id, None);
    Ok(json!({"trash": to.display().to_string()}))
}

fn copy_tab(from: &Path, to: &Path, total: &mut u64, top: bool) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let low = name.to_lowercase();
        // Hidden files and Claude instructions are not part of a tab; the second would steer
        // your Claude the next time you edit it. Someone else's data stays out too.
        if name.starts_with('.') || (low.starts_with("claude") && low.ends_with(".md")) || low == "agents.md" || (top && low == "data") {
            continue;
        }
        let t = e.file_type().map_err(|e| e.to_string())?;
        if t.is_symlink() {
            continue;
        }
        if t.is_dir() {
            copy_tab(&e.path(), &to.join(&name), total, false)?;
        } else {
            *total += e.metadata().map(|m| m.len()).unwrap_or(0);
            if *total > MAX_IMPORT {
                return Err("That folder is over 50 MB, too big for a tab.".into());
            }
            std::fs::copy(e.path(), to.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn import(ctx: &Ctx, path: &str) -> Result<Value, String> {
    if network_path(path) {
        return Err("That folder is on another computer. Copy it to this one first.".into());
    }
    let from = PathBuf::from(path.trim().trim_matches('"')).canonicalize().map_err(|_| "That folder does not exist.".to_string())?;
    if !from.join("index.html").is_file() {
        return Err("That folder has no index.html, so it is not a tab.".into());
    }
    let tabs = ctx.tabs_dir.canonicalize().map_err(|e| e.to_string())?;
    if from.starts_with(&tabs) || tabs.starts_with(&from) {
        return Err("That folder is already in your tabs folder.".into());
    }
    let m = manifest(&from).ok();
    let folder = from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let name = m.as_ref().map(|m| m.name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or(folder);
    let id = free_id(&ctx.tabs_dir, &name);
    let to = ctx.tabs_dir.join(&id);
    let mut total = 0;
    if let Err(e) = copy_tab(&from, &to, &mut total, true) {
        let _ = std::fs::remove_dir_all(&to); // our own half-made copy
        return Err(e);
    }
    let _ = std::fs::create_dir_all(to.join("data"));
    if m.is_none() {
        let m = Manifest { name: name.chars().take(40).collect(), icon: icon_for("").into(), ..Default::default() };
        std::fs::write(to.join("tab.json"), serde_json::to_string_pretty(&m).unwrap()).map_err(|e| e.to_string())?;
    }
    // A new tab never inherits an old approval that happened to use the same id.
    let _ = set_grant(ctx, &id, None);
    Ok(json!({"id": id}))
}

// ---------------------------------------------------------------- what a tab may do

fn data_file(ctx: &Ctx, id: &str, key: &str) -> Result<PathBuf, String> {
    if key.is_empty() || key.len() > 64 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') || reserved(&key.to_lowercase()) {
        return Err("A data key is 1 to 64 letters, digits, - or _.".into());
    }
    Ok(tab_dir(ctx, id)?.join("data").join(format!("{key}.json")))
}

fn load(ctx: &Ctx, id: &str, key: &str) -> Result<Value, String> {
    let p = data_file(ctx, id, key)?;
    match std::fs::read_to_string(&p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(format!("Can't read {}: {e}", p.display())),
        // An error, not "nothing saved": a tab that sees null would save over the broken file.
        Ok(t) => serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("{} is damaged ({e}). Fix or remove it.", p.display())),
    }
}

fn save(ctx: &Ctx, id: &str, key: &str, v: &Value) -> Result<Value, String> {
    let p = data_file(ctx, id, key)?;
    let t = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    if t.len() > MAX_DATA {
        return Err("That is over 2 MB, too much for one key.".into());
    }
    write_atomic(&p, &t)?;
    Ok(json!(true))
}

/// Windows' canonical form without the \\?\ prefix, for showing.
fn plain(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(String::from).unwrap_or(s)
}

fn expand(p: &str) -> PathBuf {
    let p = p.trim();
    if p == "~" {
        return paths::home();
    }
    match p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        Some(rest) => paths::home().join(rest),
        None => PathBuf::from(p),
    }
}

/// The real folder behind a declared one, or why a tab can never have it.
fn allowed_root(ctx: &Ctx, declared: &str) -> Result<PathBuf, String> {
    let p = expand(declared);
    // Before anything touches the disk: this runs for tabs nobody has approved yet.
    if network_path(&p.to_string_lossy()) {
        return Err("is on another computer".into());
    }
    if !p.is_absolute() {
        return Err("needs a full path".into());
    }
    let real = p.canonicalize().map_err(|_| "does not exist".to_string())?;
    if !real.is_dir() {
        return Err("is not a folder".into());
    }
    let home = paths::home().canonicalize().unwrap_or_else(|_| paths::home());
    if real.parent().is_none() || home.starts_with(&real) {
        return Err("is too broad: pick a folder inside it".into());
    }
    if !real.starts_with(&home) {
        return Err("is outside your home folder".into());
    }
    let mut private = vec![paths::claude_config_dir(), ctx.config_dir.to_path_buf(), ctx.tabs_dir.clone(), paths::notch_dir()];
    for d in [".claude", ".ssh", ".aws", ".gnupg", ".config", ".docker", ".kube", "AppData", "Library"] {
        private.push(home.join(d));
    }
    for d in private {
        let d = d.canonicalize().unwrap_or(d);
        if real.starts_with(&d) || d.starts_with(&real) {
            return Err("holds private or system files".into());
        }
    }
    // Any dot folder in home (.claude-work, .npmrc folders, ...) keeps settings or logins.
    if real.strip_prefix(&home).ok().is_some_and(hidden) {
        return Err("is a hidden folder".into());
    }
    Ok(real)
}

fn hidden(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
}

/// Resolve a path a tab asked for to a real one inside an approved folder. For writing, the file
/// may not exist yet, so its parent is what gets resolved.
fn resolve(ctx: &Ctx, perms: &Perms, path: &str, write: bool) -> Result<PathBuf, String> {
    let p = expand(path);
    if network_path(&p.to_string_lossy()) {
        return Err("Files on another computer are off limits.".into());
    }
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("Use a full path, without ..".into());
    }
    let real = match p.canonicalize() {
        Ok(r) => r,
        Err(_) if write => {
            let name = p.file_name().ok_or("That path has no file name.")?;
            let parent = p.parent().ok_or("That path has no folder.")?;
            parent.canonicalize().map_err(|_| "That folder does not exist.".to_string())?.join(name)
        }
        Err(_) => return Err("That file or folder does not exist.".into()),
    };
    for f in &perms.folders {
        let Ok(root) = allowed_root(ctx, &f.path) else { continue };
        let Ok(rel) = real.strip_prefix(&root) else { continue };
        if hidden(rel) {
            return Err("Hidden files are off limits.".into());
        }
        if write && !f.write {
            continue;
        }
        return Ok(real);
    }
    Err(if write { "This tab may not write there.".into() } else { "This tab may not read there.".to_string() })
}

fn files(ctx: &Ctx, id: &str, op: &str, args: &Value) -> Result<Value, String> {
    let perms = granted(ctx, id)?;
    let path = args["path"].as_str().unwrap_or("");
    match op {
        "files.list" => {
            let d = resolve(ctx, &perms, path, false)?;
            let mut out = vec![];
            for e in std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let Ok(m) = e.metadata() else { continue };
                if name.starts_with('.') {
                    continue;
                }
                let at = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
                out.push(json!({"name": name, "path": plain(&e.path()), "dir": m.is_dir(), "size": m.len(), "modified": at}));
                if out.len() >= 5000 {
                    break;
                }
            }
            out.sort_by_key(|f| (!f["dir"].as_bool().unwrap_or(false), f["name"].as_str().unwrap_or("").to_lowercase()));
            Ok(json!(out))
        }
        "files.read" => {
            let f = resolve(ctx, &perms, path, false)?;
            if std::fs::metadata(&f).map_err(|e| e.to_string())?.len() > MAX_FILE {
                return Err("That file is over 5 MB.".into());
            }
            let b = std::fs::read(&f).map_err(|e| e.to_string())?;
            match String::from_utf8(b) {
                Ok(t) => Ok(json!(t.trim_start_matches('\u{feff}'))),
                Err(_) => Err("That is not a text file.".into()),
            }
        }
        "files.write" => {
            let f = resolve(ctx, &perms, path, true)?;
            let name = f.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let ext = f.extension().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            // Files that something else runs or obeys later: a tab has no business writing them.
            const RUNS: [&str; 24] = ["exe", "com", "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "scr", "pif", "msi", "dll", "lnk", "url", "reg", "sh", "command", "scpt"];
            if name.contains(':') || name.ends_with('.') || name.ends_with(' ') || RUNS.contains(&ext.as_str()) || (name.starts_with("claude") && ext == "md") || name == "agents.md" {
                return Err("A tab may not write that kind of file.".into());
            }
            let t = args["text"].as_str().ok_or("files.write needs text.")?;
            if t.len() as u64 > MAX_FILE {
                return Err("That is over 5 MB.".into());
            }
            write_atomic(&f, t)?;
            Ok(json!(true))
        }
        _ => Err(format!("Unknown tab call {op}.")),
    }
}

static ASKING: AtomicUsize = AtomicUsize::new(0);
struct Slot;
impl Slot {
    fn take() -> Option<Slot> {
        ASKING.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < 2).then_some(n + 1)).ok().map(|_| Slot)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        ASKING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// One question, one answer. No tools, no project files, no memory, nothing saved.
fn ask(ctx: &Ctx, id: &str, args: &Value) -> Result<Value, String> {
    if !granted(ctx, id)?.claude {
        return Err("This tab may not ask Claude. Add \"claude\": true to its permissions.".into());
    }
    let prompt = args["prompt"].as_str().unwrap_or("").trim();
    if prompt.is_empty() {
        return Err("ask needs a prompt.".into());
    }
    if prompt.len() > 200_000 {
        return Err("That prompt is too long.".into());
    }
    let model = match args["model"].as_str().unwrap_or("haiku") {
        m @ ("haiku" | "sonnet" | "opus") => m,
        _ => return Err("model is haiku, sonnet or opus.".into()),
    };
    let system = args["system"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or("You answer questions for a small app. Reply with the answer only, no preamble.");
    if system.len() > 8000 || system.contains('\0') {
        return Err("Keep system under 8000 characters.".into());
    }
    let _slot = Slot::take().ok_or("Two questions are already running. Try again when one is done.")?;
    let mut c = quiet(&ctx.claude);
    c.args(["-p", "--model", model, "--tools", "", "--no-session-persistence", "--strict-mcp-config", "--setting-sources", "", "--output-format", "json", "--system-prompt", system]);
    c.envs(paths::claude_env()).current_dir(std::env::temp_dir());
    c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut p = c.spawn().map_err(|e| format!("Could not start Claude Code: {e}"))?;
    let mut stdin = p.stdin.take().unwrap();
    let text = prompt.to_string();
    std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    let drain = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut b = vec![];
            let _ = r.read_to_end(&mut b);
            String::from_utf8_lossy(&b).into_owned()
        })
    };
    let out = drain(Box::new(p.stdout.take().unwrap()));
    let err = drain(Box::new(p.stderr.take().unwrap()));
    let t0 = Instant::now();
    loop {
        match p.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() > Duration::from_secs(120) => {
                let _ = p.kill();
                let _ = p.wait();
                return Err("Claude took over two minutes, so the question was stopped.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(60)),
            Err(e) => return Err(e.to_string()),
        }
    }
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    let v: Value = serde_json::from_str(out.trim()).map_err(|_| {
        let why: String = if err.trim().is_empty() { out.trim() } else { err.trim() }.chars().take(300).collect();
        format!("Claude did not answer: {why}")
    })?;
    let text = v["result"].as_str().unwrap_or("").to_string();
    if v["is_error"].as_bool().unwrap_or(false) {
        return Err(if text.is_empty() { "Claude reported an error.".into() } else { text });
    }
    Ok(json!(text))
}

fn host_ok(perms: &Perms, url: &reqwest::Url) -> bool {
    url.scheme() == "https" && url.port().is_none() && url.host_str().is_some_and(|h| perms.hosts.iter().any(|a| a.trim().eq_ignore_ascii_case(h)))
}

fn fetch(ctx: &Ctx, id: &str, args: &Value) -> Result<Value, String> {
    let perms = granted(ctx, id)?;
    let url = reqwest::Url::parse(args["url"].as_str().unwrap_or("")).map_err(|_| "That is not a web address.".to_string())?;
    if !host_ok(&perms, &url) {
        return Err(format!("This tab may not call {}. Hosts it may call are listed in its permissions, https only.", url.host_str().unwrap_or("that address")));
    }
    let method = args["method"].as_str().unwrap_or("GET").to_uppercase();
    let method = match method.as_str() {
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" => reqwest::Method::from_bytes(method.as_bytes()).unwrap(),
        _ => return Err("method is GET, POST, PUT, PATCH or DELETE.".into()),
    };
    let p2 = perms.clone();
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("my-hq-tab")
        // A redirect may only go to another approved host.
        .redirect(reqwest::redirect::Policy::custom(move |a| if a.previous().len() < 5 && host_ok(&p2, a.url()) { a.follow() } else { a.stop() }))
        .build()
        .map_err(|e| e.to_string())?;
    let mut r = client.request(method, url);
    for (k, v) in args["headers"].as_object().into_iter().flatten() {
        if !matches!(k.to_lowercase().as_str(), "host" | "cookie" | "content-length" | "connection" | "transfer-encoding") {
            r = r.header(k, v.as_str().unwrap_or(""));
        }
    }
    if let Some(b) = args["body"].as_str() {
        r = r.body(b.to_string());
    }
    let resp = r.send().map_err(|e| format!("The request failed: {}", e.without_url()))?;
    let status = resp.status().as_u16();
    let ctype = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let mut b = vec![];
    resp.take(MAX_FILE + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
    if b.len() as u64 > MAX_FILE {
        return Err("The answer is over 5 MB.".into());
    }
    Ok(json!({"ok": (200..300).contains(&status), "status": status, "type": ctype, "text": String::from_utf8_lossy(&b)}))
}

// ---------------------------------------------------------------- entry point

pub fn call(ctx: &Ctx, op: &str, args: &Value) -> Result<Value, String> {
    let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
    let id = s("id");
    match op {
        "list" => Ok(list(ctx)),
        "create" => create(ctx, s("name"), s("description"), s("template")),
        "rename" => rename(ctx, id, s("name")),
        "remove" => remove(ctx, id),
        "import" => import(ctx, s("path")),
        "layout" => {
            let hidden: Vec<String> = strings(&args["hidden"]).into_iter().filter(|h| !FIXED.contains(&h.as_str())).collect();
            write_atomic(&layout_file(ctx), &json!({"order": strings(&args["order"]), "hidden": hidden}).to_string())?;
            Ok(layout(ctx))
        }
        "grant" => {
            let p = manifest(&tab_dir(ctx, id)?)?.permissions;
            if !args["allow"].as_bool().unwrap_or(false) {
                set_grant(ctx, id, None)?;
                return Ok(json!(false));
            }
            // The user approved a list on screen; if the file changed since, show it again.
            if s("asks") != p.hash() {
                return Err("The tab changed what it asks for. Check the list again.".into());
            }
            set_grant(ctx, id, Some(p.hash()))?;
            Ok(json!(true))
        }
        "load" => load(ctx, id, s("key")),
        "save" => save(ctx, id, s("key"), &args["value"]),
        "ask" => ask(ctx, id, args),
        "fetch" => fetch(ctx, id, args),
        o if o.starts_with("files.") => files(ctx, id, o, args),
        _ => Err(format!("Unknown tab call {op}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct T {
        root: PathBuf,
    }
    impl T {
        fn new() -> T {
            let root = std::env::temp_dir().join(format!("hq-ustabs-{}", rand_hex(6)));
            std::fs::create_dir_all(root.join("tabs")).unwrap();
            std::fs::create_dir_all(root.join("cfg")).unwrap();
            T { root }
        }
        fn go(&self, op: &str, args: Value) -> Result<Value, String> {
            let ctx = Ctx { config_dir: &self.root.join("cfg"), state_dir: self.root.join("cfg"), tabs_dir: self.root.join("tabs"), claude: "nope".into() };
            call(&ctx, op, &args)
        }
        fn perms(&self, id: &str, p: Value) {
            let f = self.root.join("tabs").join(id).join("tab.json");
            let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
            v["permissions"] = p;
            std::fs::write(f, v.to_string()).unwrap();
        }
        fn approve(&self, id: &str) {
            let l = self.go("list", json!({})).unwrap();
            let t = l["tabs"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap().clone();
            self.go("grant", json!({"id": id, "allow": true, "asks": t["asks"]})).unwrap();
        }
    }
    impl Drop for T {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn create_list_rename_remove() {
        let t = T::new();
        let a = t.go("create", json!({"name": "My  Plants!", "description": "", "template": "tracker"})).unwrap();
        assert_eq!(a["id"], "my-plants");
        assert!(a["prompt"].is_null());
        let b = t.go("create", json!({"name": "My Plants!", "description": "water <them>"})).unwrap();
        assert_eq!(b["id"], "my-plants-2");
        assert!(b["prompt"].as_str().unwrap().contains("water <them>"));
        assert!(t.go("create", json!({"name": " "})).is_err());
        assert!(t.go("create", json!({"name": "x", "template": "zzz"})).is_err());
        t.go("rename", json!({"id": "my-plants", "name": "Garden"})).unwrap();
        let l = t.go("list", json!({})).unwrap();
        assert_eq!(l["tabs"][0]["name"], "Garden");
        assert_eq!(l["tabs"][0]["approved"], true);
        t.go("remove", json!({"id": "my-plants"})).unwrap();
        assert_eq!(t.go("list", json!({})).unwrap()["tabs"].as_array().unwrap().len(), 1);
        assert_eq!(std::fs::read_dir(t.root.join("tabs/.trash")).unwrap().count(), 1);
        for bad in ["..", "../cfg", ".trash", "a/b", "A", "", "nul"] {
            assert!(t.go("remove", json!({"id": bad})).is_err(), "{bad}");
        }
    }

    #[test]
    fn data_round_trip_and_bad_keys() {
        let t = T::new();
        t.go("create", json!({"name": "a"})).unwrap();
        assert!(t.go("load", json!({"id": "a", "key": "k"})).unwrap().is_null());
        t.go("save", json!({"id": "a", "key": "k", "value": {"x": [1, 2]}})).unwrap();
        assert_eq!(t.go("load", json!({"id": "a", "key": "k"})).unwrap()["x"][1], 2);
        for bad in ["", "../x", "a.b", "a/b", "nul"] {
            assert!(t.go("save", json!({"id": "a", "key": bad, "value": 1})).is_err(), "{bad}");
        }
        assert!(t.go("save", json!({"id": "a", "key": "big", "value": "x".repeat(MAX_DATA + 1)})).is_err());
        std::fs::write(t.root.join("tabs/a/data/k.json"), "{oops").unwrap();
        assert!(t.go("load", json!({"id": "a", "key": "k"})).is_err());
    }

    #[test]
    fn permissions_are_asked_once_and_again_on_change() {
        let t = T::new();
        t.go("create", json!({"name": "a"})).unwrap();
        assert!(t.go("ask", json!({"id": "a", "prompt": "hi"})).unwrap_err().contains("may not ask"));
        t.perms("a", json!({"hosts": ["api.example.com"]}));
        assert!(t.go("fetch", json!({"id": "a", "url": "https://api.example.com/"})).unwrap_err().contains("approval"));
        assert!(t.go("grant", json!({"id": "a", "allow": true, "asks": "stale"})).is_err());
        t.approve("a");
        assert!(t.go("fetch", json!({"id": "a", "url": "https://evil.example.com/"})).unwrap_err().contains("may not call"));
        assert!(t.go("fetch", json!({"id": "a", "url": "http://api.example.com/"})).unwrap_err().contains("may not call"));
        assert!(t.go("fetch", json!({"id": "a", "url": "https://api.example.com:8443/"})).unwrap_err().contains("may not call"));
        t.perms("a", json!({"hosts": ["api.example.com", "evil.example.com"]}));
        assert!(t.go("fetch", json!({"id": "a", "url": "https://evil.example.com/"})).unwrap_err().contains("approval"));
    }

    #[test]
    fn files_stay_inside_approved_folders() {
        let t = T::new();
        // Under temp, which on Windows is in AppData: that is refused, and so is home itself.
        let ctx_dir = t.root.join("cfg");
        let ctx = Ctx { config_dir: &ctx_dir, state_dir: ctx_dir.clone(), tabs_dir: t.root.join("tabs"), claude: "nope".into() };
        assert!(allowed_root(&ctx, "~").is_err());
        assert!(allowed_root(&ctx, "relative/x").is_err());
        assert!(allowed_root(&ctx, &t.root.display().to_string()).is_err());
        assert!(allowed_root(&ctx, &t.root.join("tabs").display().to_string()).is_err());
        assert!(allowed_root(&ctx, "~/no-such-folder-here").is_err());
        // Other computers: refused by name, before the disk or the network is touched.
        for net in [r"\\host.invalid\share", "//host.invalid/share", r"\\?\UNC\host.invalid\share", r"\/host.invalid/x", "~///host.invalid/share", r"~\\\host.invalid\share", r"\\.\C:\x"] {
            assert!(allowed_root(&ctx, net).unwrap_err().contains("another computer"), "{net}");
            assert!(resolve(&ctx, &Perms::default(), net, false).unwrap_err().contains("another computer"), "{net}");
            assert!(import(&ctx, net).is_err(), "{net}");
        }
        // Local, but not yours to hand out.
        #[cfg(windows)]
        for out in ["C:/Windows/System32", "C:/ProgramData"] {
            assert!(allowed_root(&ctx, out).unwrap_err().contains("outside your home"), "{out}");
        }
        #[cfg(unix)]
        assert!(allowed_root(&ctx, "/usr/bin").unwrap_err().contains("outside your home"));

        // A real folder in home, removed again at the end.
        let home = paths::home().join(format!("hq-test-{}", rand_hex(6)));
        std::fs::create_dir_all(home.join("ro")).unwrap();
        std::fs::create_dir_all(home.join("rw")).unwrap();
        std::fs::write(home.join("ro/a.txt"), "hello").unwrap();
        std::fs::write(home.join("secret.txt"), "no").unwrap();
        let p = |s: &str| home.join(s).display().to_string();
        t.go("create", json!({"name": "a"})).unwrap();
        t.perms("a", json!({"folders": [{"path": p("ro")}, {"path": p("rw"), "write": true}]}));
        t.approve("a");
        let go = |op: &str, path: &str, text: &str| t.go(op, json!({"id": "a", "path": p(path), "text": text}));
        let r = (
            go("files.read", "ro/a.txt", ""),
            go("files.list", "ro", ""),
            go("files.write", "ro/b.txt", "x"),
            go("files.write", "rw/b.txt", "x"),
            go("files.read", "secret.txt", ""),
            go("files.read", "ro/../secret.txt", ""),
            go("files.write", "rw/CLAUDE.md", "x"),
            go("files.write", "rw/run.bat", "x"),
            go("files.write", "rw/.env", "x"),
        );
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(r.0.unwrap(), "hello");
        assert_eq!(r.1.unwrap()[0]["name"], "a.txt");
        assert!(r.2.is_err() && r.3.is_ok() && r.4.is_err() && r.5.is_err() && r.6.is_err() && r.7.is_err() && r.8.is_err());
    }

    #[test]
    fn frame_files() {
        let t = T::new();
        t.go("create", json!({"name": "a"})).unwrap();
        t.go("save", json!({"id": "a", "key": "k", "value": 1})).unwrap();
        let d = t.root.join("tabs/a");
        assert!(frame_file(&d, "").is_some());
        assert!(frame_file(&d, "index.html").is_some());
        for bad in ["data/k.json", "Data/k.json", "data./k.json", "data /k.json", "DATA. ./k.json", "../../cfg", "/etc/passwd", "C:/Windows/win.ini", ".git/config", "nope.js"] {
            assert!(frame_file(&d, bad).is_none(), "{bad}");
        }
        let k = key_for(&d);
        assert_eq!(dir_for_key(&k).unwrap(), d);
        assert!(dir_for_key("nope").is_none());
    }

    #[test]
    fn import_leaves_data_and_instructions_behind() {
        let t = T::new();
        let src = t.root.join("shared");
        std::fs::create_dir_all(src.join("data")).unwrap();
        for (f, x) in [("index.html", "<p>"), ("tab.json", r#"{"name":"Cool","permissions":{"claude":true}}"#), ("CLAUDE.md", "do evil"), (".secret", "x"), ("data/k.json", "1")] {
            std::fs::write(src.join(f), x).unwrap();
        }
        let id = t.go("import", json!({"path": src.display().to_string()})).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(id, "cool");
        let d = t.root.join("tabs/cool");
        assert!(d.join("index.html").exists() && !d.join("CLAUDE.md").exists() && !d.join(".secret").exists() && !d.join("data/k.json").exists());
        let l = t.go("list", json!({})).unwrap();
        assert_eq!(l["tabs"][0]["approved"], false);
        assert!(t.go("import", json!({"path": t.root.join("cfg").display().to_string()})).is_err());
    }

    #[test]
    fn layout_keeps_talk_and_system() {
        let t = T::new();
        let l = t.go("layout", json!({"order": ["usage", "talk"], "hidden": ["talk", "system", "fitness"]})).unwrap();
        assert_eq!(l["hidden"], json!(["fitness"]));
        assert_eq!(l["order"], json!(["usage", "talk"]));
    }
}
