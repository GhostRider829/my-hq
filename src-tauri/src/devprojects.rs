//! The things you are BUILDING, shown as status cards in the Projects pane. Not the chat
//! projects in projects.rs.
//!
//! The list lives in `devprojects.json` next to config.json. You add a folder, and edit five
//! fields per card (state, status, next, blocker, notes). Everything else is read live and
//! read-only: git facts (branch, last commit, uncommitted files, unpushed commits), the unmerged
//! branches against main (ahead/behind), the version in the checkout and on main, the installed
//! version (Windows uninstall key), the newest installer folder in Downloads, and the last
//! activity. HQ never runs a git command that changes a repo.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const STATES: [&str; 4] = ["active", "blocked", "parked", "done"];

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Dev {
    pub id: String,
    pub name: String,
    /// Folder; `~` means the home folder.
    pub repo: String,
    /// One of STATES.
    pub state: String,
    /// One or two sentences.
    pub status: String,
    pub next: String,
    /// What is in the way. Empty = nothing known.
    pub blocker: String,
    pub notes: String,
    /// Optional, set by hand in devprojects.json: Windows uninstall key name (HKCU) that holds
    /// the installed DisplayVersion.
    pub uninstall: String,
    /// Optional, set by hand: Downloads folder prefix for built installers ("App-" finds App-0.7.1).
    pub dl_prefix: String,
}

fn file(dir: &Path) -> PathBuf {
    dir.join("devprojects.json")
}

pub fn load_list(dir: &Path) -> Vec<Dev> {
    std::fs::read_to_string(file(dir)).ok().and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or_default()
}

fn write(dir: &Path, all: &[Dev]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("devprojects.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(all).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, file(dir)).map_err(|e| e.to_string())
}

/// The saved list for a change. A file that exists but can't be read is never overwritten.
fn load_for_write(dir: &Path) -> Result<Vec<Dev>, String> {
    let all = load_list(dir);
    if all.is_empty() && std::fs::read_to_string(file(dir)).is_ok_and(|t| !t.trim().is_empty() && serde_json::from_str::<Vec<Dev>>(t.trim_start_matches('\u{feff}')).is_err()) {
        return Err("devprojects.json is not valid, so nothing was changed. Fix or delete that file first.".into());
    }
    Ok(all)
}

pub fn add(dir: &Path, home: &Path, name: &str, repo: &str) -> Result<Dev, String> {
    let repo = repo.trim().trim_matches('"');
    let path = resolve(home, repo);
    if repo.is_empty() || !path.is_dir() {
        return Err(format!("That folder does not exist: {repo}"));
    }
    let name = match name.trim() {
        "" => path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Project".into()),
        n => n.chars().take(60).collect(),
    };
    let mut all = load_for_write(dir)?;
    if all.iter().any(|d| resolve(home, &d.repo) == path) {
        return Err("That folder is already in the list.".into());
    }
    let base: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let base = base.trim_matches('-').to_string();
    let base = if base.is_empty() { "project".to_string() } else { base };
    let mut id = base.clone();
    let mut n = 2;
    while all.iter().any(|d| d.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    let d = Dev { id, name, repo: repo.to_string(), state: "active".into(), ..Default::default() };
    all.push(d.clone());
    write(dir, &all)?;
    Ok(d)
}

/// Takes the card off the list. The folder itself is never touched.
pub fn remove(dir: &Path, id: &str) -> Result<(), String> {
    let mut all = load_for_write(dir)?;
    let n = all.len();
    all.retain(|d| d.id != id);
    if all.len() == n {
        return Err(format!("No such project: {id}"));
    }
    write(dir, &all)
}

/// What the pane sends back for one card.
pub struct Edit<'a> {
    pub state: &'a str,
    pub status: &'a str,
    pub next: &'a str,
    pub blocker: &'a str,
    pub notes: &'a str,
}

/// Save the five editable fields for one project. An empty state keeps the old one.
pub fn save(dir: &Path, id: &str, e: &Edit) -> Result<Dev, String> {
    let mut all = load_for_write(dir)?;
    let Some(x) = all.iter_mut().find(|x| x.id == id) else { return Err(format!("No such project: {id}")) };
    let (status, next, blocker) = (e.status.trim(), e.next.trim(), e.blocker.trim());
    let state = e.state.trim();
    if !state.is_empty() && !STATES.contains(&state) {
        return Err(format!("State must be one of: {}.", STATES.join(", ")));
    }
    if status.chars().count() > 400 {
        return Err("Keep the status to 400 characters.".into());
    }
    if next.chars().count() > 300 || blocker.chars().count() > 300 {
        return Err("Next step and blocker are limited to 300 characters.".into());
    }
    if e.notes.chars().count() > 4000 {
        return Err("Notes are limited to 4000 characters.".into());
    }
    if !state.is_empty() {
        x.state = state.into();
    }
    x.status = status.into();
    x.next = next.into();
    x.blocker = blocker.into();
    x.notes = e.notes.into();
    let out = x.clone();
    write(dir, &all)?;
    Ok(out)
}

fn resolve(home: &Path, repo: &str) -> PathBuf {
    match repo.strip_prefix("~/").or_else(|| repo.strip_prefix("~\\")) {
        Some(rest) => home.join(rest),
        None => PathBuf::from(repo),
    }
}

/// The clean and smudge filters a repo defines in its own config. `git status` would run them.
fn repo_filters(repo: &Path) -> Vec<String> {
    let out = raw_git(repo, &["config", "-z", "--show-scope", "--name-only", "--get-regexp", r"^filter\."], &[]).unwrap_or_default();
    let mut it = out.split('\0');
    let mut names = vec![];
    while let (Some(scope), Some(key)) = (it.next(), it.next()) {
        if matches!(scope.trim(), "local" | "worktree") {
            if let Some((name, _)) = key.strip_prefix("filter.").and_then(|k| k.rsplit_once('.')) {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    let filters = if args.first() == Some(&"status") { repo_filters(repo) } else { vec![] };
    raw_git(repo, args, &filters)
}

/// Read-only git. A repo's own config can name programs for git to start (fsmonitor, filters,
/// signature checks), and a folder from somebody else can carry such a config, so they are off.
fn raw_git(repo: &Path, args: &[&str], filters: &[String]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.args(["-c", "core.fsmonitor=false", "-c", "log.showSignature=false"]);
    // By environment, not -c: a filter's name may hold any character, "=" too.
    let mut n = 0;
    for f in filters {
        for (k, v) in [("clean", ""), ("process", ""), ("required", "false")] {
            cmd.env(format!("GIT_CONFIG_KEY_{n}"), format!("filter.{f}.{k}")).env(format!("GIT_CONFIG_VALUE_{n}"), v);
            n += 1;
        }
    }
    if n > 0 {
        cmd.env("GIT_CONFIG_COUNT", n.to_string());
    }
    cmd.arg("-C").arg(repo).args(args).env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn secs_of(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Newest file change under a folder that is not a git repo: bounded depth and count, and the
/// folders that only hold build output or backups are skipped.
fn newest_file(root: &Path) -> u64 {
    const SKIP: &[&str] = &["node_modules", "target", ".git", "bin", "obj", "__pycache__", ".venv", "dist"];
    let mut best = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![(root.to_path_buf(), 0u8)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 4000 {
                return best;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(md) = e.metadata() else { continue };
            if md.is_dir() {
                if depth < 3 && !SKIP.contains(&name.as_str()) && !name.starts_with("backup") {
                    stack.push((e.path(), depth + 1));
                }
            } else if let Ok(m) = md.modified() {
                best = best.max(secs_of(m));
            }
        }
    }
    best
}

const VERSION_FILES: [&str; 5] = ["src-tauri/tauri.conf.json", "app/src-tauri/tauri.conf.json", "package.json", "app/package.json", "src-tauri/Cargo.toml"];

/// "0.7.2" out of the first version file `read` can return (tauri.conf.json, package.json,
/// Cargo.toml, in that order).
fn version_from(read: impl Fn(&str) -> Option<String>) -> Option<String> {
    for rel in VERSION_FILES {
        let Some(t) = read(rel) else { continue };
        if rel.ends_with(".toml") {
            if let Some(l) = t.lines().find(|l| l.trim_start().starts_with("version")) {
                if let Some(v) = l.split('"').nth(1) {
                    return Some(v.to_string());
                }
            }
        } else if let Ok(v) = serde_json::from_str::<Value>(&t) {
            if let Some(s) = v["version"].as_str() {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// The version in the checkout on disk.
pub fn built_version(repo: &Path) -> Option<String> {
    version_from(|rel| std::fs::read_to_string(repo.join(rel)).ok())
}

/// The version on a ref (main), read with `git show`, so a checked-out feature branch does not
/// hide what main says.
fn version_at(repo: &Path, rf: &str) -> Option<String> {
    version_from(|rel| git(repo, &["show", "--no-textconv", "--no-ext-diff", &format!("{rf}:{rel}")]))
}

/// The branch everything is compared against: origin/main when it exists, else main, master.
fn base_ref(repo: &Path) -> Option<String> {
    ["origin/main", "origin/master", "main", "master"]
        .iter()
        .find(|r| git(repo, &["rev-parse", "--verify", "--quiet", &format!("{r}^{{commit}}")]).is_some())
        .map(|r| r.to_string())
}

/// Branches (local and origin) that are not merged into `base`, newest first: name, commits
/// ahead of base, commits behind base, last commit time, whether a local copy exists and
/// whether origin has it. At most `cap` are measured; the second value is the full count.
fn unmerged(repo: &Path, base: &str, cap: usize) -> (Vec<Value>, usize) {
    let fmt = "%(refname)%09%(committerdate:unix)";
    let Some(out) = git(repo, &["for-each-ref", &format!("--no-merged={base}"), &format!("--format={fmt}"), "--sort=-committerdate", "refs/heads", "refs/remotes/origin"]) else {
        return (vec![], 0);
    };
    let mut names: Vec<(String, u64, bool, bool)> = vec![];
    for line in out.lines() {
        let mut p = line.splitn(2, '\t');
        let (full, ts) = (p.next().unwrap_or(""), p.next().unwrap_or("0").parse::<u64>().unwrap_or(0));
        let (name, local) = match (full.strip_prefix("refs/heads/"), full.strip_prefix("refs/remotes/origin/")) {
            (Some(n), _) => (n, true),
            (_, Some(n)) if n != "HEAD" => (n, false),
            _ => continue,
        };
        match names.iter_mut().find(|x| x.0 == name) {
            Some(x) => {
                x.2 |= local;
                x.3 |= !local;
            }
            None => names.push((name.to_string(), ts, local, !local)),
        }
    }
    let total = names.len();
    let rows = names
        .into_iter()
        .take(cap)
        .map(|(name, ts, local, remote)| {
            let rf = if local { name.clone() } else { format!("origin/{name}") };
            let counts = git(repo, &["rev-list", "--left-right", "--count", &format!("{base}...{rf}")]).unwrap_or_default();
            let mut c = counts.split_whitespace();
            let behind = c.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let ahead = c.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            json!({ "name": name, "ahead": ahead, "behind": behind, "last_ms": ts * 1000, "local": local, "remote": remote })
        })
        .collect();
    (rows, total)
}

#[cfg(windows)]
fn installed_version(key: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    if key.is_empty() || key.contains('"') {
        return None;
    }
    let out = Command::new("reg")
        .args(["query", &format!("HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{key}"), "/v", "DisplayVersion"])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text.lines().find(|l| l.contains("DisplayVersion"))?;
    line.split_whitespace().last().map(String::from)
}
#[cfg(not(windows))]
fn installed_version(_key: &str) -> Option<String> {
    None
}

fn ver_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// Highest x.y.z among Downloads folders named `<prefix>x.y.z`.
fn installer_version(downloads: &Path, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        return None;
    }
    let mut best: Option<String> = None;
    for e in std::fs::read_dir(downloads).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(v) = name.strip_prefix(prefix) else { continue };
        let ok = v.split('.').count() == 3 && v.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
        if ok && best.as_ref().map(|b| ver_key(v) > ver_key(b)).unwrap_or(true) {
            best = Some(v.to_string());
        }
    }
    best
}

fn info(dev: &Dev, home: &Path, downloads: &Path) -> Value {
    let repo = resolve(home, &dev.repo);
    let exists = repo.is_dir();
    let mut git_v = json!({ "ok": false });
    let mut last = 0u64;
    let mut branches: Vec<Value> = vec![];
    let mut branches_total = 0usize;
    let mut base = String::new();
    let mut main_version: Option<String> = None;
    if exists && repo.join(".git").exists() {
        let branch = git(&repo, &["branch", "--show-current"]).unwrap_or_default();
        let lastc = git(&repo, &["log", "-1", "--format=%h%x09%ct%x09%s"]).unwrap_or_default();
        let mut p = lastc.splitn(3, '\t');
        let (hash, ct, subject) = (p.next().unwrap_or(""), p.next().unwrap_or("0"), p.next().unwrap_or(""));
        last = ct.parse().unwrap_or(0);
        let status = git(&repo, &["status", "--porcelain", "--ignore-submodules=dirty"]).unwrap_or_default();
        let untracked = status.lines().filter(|l| l.starts_with("??")).count();
        let dirty = status.lines().count() - untracked;
        let ahead = git(&repo, &["rev-list", "--count", "@{u}..HEAD"]).and_then(|s| s.parse::<u64>().ok());
        let mut vs_main = Value::Null;
        if let Some(b) = base_ref(&repo) {
            main_version = version_at(&repo, &b);
            (branches, branches_total) = unmerged(&repo, &b, 12);
            if let Some(c) = git(&repo, &["rev-list", "--left-right", "--count", &format!("{b}...HEAD")]) {
                let mut c = c.split_whitespace();
                vs_main = json!({ "behind": c.next().and_then(|v| v.parse::<u64>().ok()), "ahead": c.next().and_then(|v| v.parse::<u64>().ok()) });
            }
            base = b;
        }
        git_v = json!({ "ok": !hash.is_empty(), "branch": branch, "hash": hash, "subject": subject, "dirty": dirty, "untracked": untracked, "ahead": ahead, "vs_main": vs_main });
    } else if exists {
        last = newest_file(&repo);
    }
    json!({
        "id": dev.id, "name": dev.name, "repo": repo.display().to_string(), "exists": exists,
        "state": dev.state, "status": dev.status, "next": dev.next, "blocker": dev.blocker, "notes": dev.notes,
        "git": git_v, "base": base, "main_version": main_version, "branches": branches, "branches_total": branches_total,
        "repo_version": if exists { built_version(&repo) } else { None },
        "installed": installed_version(&dev.uninstall),
        "installer": installer_version(downloads, &dev.dl_prefix),
        "last_ms": last * 1000,
    })
}

/// Everything the pane shows, one entry per project, git read in parallel.
pub fn list(dir: &Path, home: &Path) -> Value {
    let all = load_list(dir);
    let downloads = home.join("Downloads");
    let rows: Vec<Value> = std::thread::scope(|s| {
        let hs: Vec<_> = all.iter().map(|dev| s.spawn(|| info(dev, home, &downloads))).collect();
        hs.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    json!(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hq-dev-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn edit<'a>(status: &'a str, notes: &'a str) -> Edit<'a> {
        Edit { state: "", status, next: "", blocker: "", notes }
    }

    fn run(repo: &Path, args: &[&str]) {
        let out = Command::new("git").arg("-C").arg(repo).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn save_checks_and_persists() {
        let dir = tmp("save");
        let work = tmp("hq");
        write(&dir, &[Dev { id: "hq".into(), repo: work.display().to_string(), state: "active".into(), ..Default::default() }]).unwrap();
        assert!(save(&dir, "nope", &edit("x", "")).is_err());
        assert!(save(&dir, "hq", &edit(&"x".repeat(401), "")).is_err());
        assert!(save(&dir, "hq", &Edit { state: "weird", status: "x", next: "", blocker: "", notes: "" }).is_err());
        assert!(save(&dir, "hq", &Edit { state: "", status: "x", next: &"n".repeat(301), blocker: "", notes: "" }).is_err());
        let s = save(&dir, "hq", &edit("  shipping 0.7.3  ", "notes here")).unwrap();
        assert_eq!(s.status, "shipping 0.7.3");
        assert_eq!(load_list(&dir).iter().find(|x| x.id == "hq").unwrap().notes, "notes here");
    }

    #[test]
    fn versions_and_installers() {
        let dir = tmp("ver");
        std::fs::create_dir_all(dir.join("src-tauri")).unwrap();
        std::fs::write(dir.join("src-tauri").join("tauri.conf.json"), r#"{"version":"1.2.3"}"#).unwrap();
        assert_eq!(built_version(&dir).unwrap(), "1.2.3");
        let dl = tmp("dl");
        for n in ["HQ-0.7.1", "HQ-0.10.0", "HQ-0.6.1", "HQ-latest", "Other-9.9.9"] {
            std::fs::create_dir_all(dl.join(n)).unwrap();
        }
        assert_eq!(installer_version(&dl, "HQ-").unwrap(), "0.10.0");
        assert!(installer_version(&dl, "").is_none());
    }

    #[test]
    fn a_repos_config_cannot_start_programs() {
        let repo = tmp("evil");
        run(&repo, &["init", "-q", "-b", "main"]);
        run(&repo, &["config", "user.email", "t@t"]);
        run(&repo, &["config", "user.name", "t"]);
        std::fs::write(repo.join("a.txt"), "one").unwrap();
        std::fs::write(repo.join(".gitattributes"), "* filter=ev=il").unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "one"]);
        let mark = |n: &str| repo.join(".git").join(n);
        let touch = |n: &str| format!("echo x > \"{}\"; cat", mark(n).display().to_string().replace('\\', "/"));
        run(&repo, &["config", "core.fsmonitor", &touch("ran-monitor")]);
        run(&repo, &["config", "filter.ev=il.clean", &touch("ran-filter")]);
        // Same size, newer time: git has to read the file again, through the filter.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(repo.join("a.txt"), "two").unwrap();
        assert!(git(&repo, &["status", "--porcelain", "--ignore-submodules=dirty"]).unwrap().contains("a.txt"));
        assert!(!mark("ran-monitor").exists() && !mark("ran-filter").exists());
        // The trap is real: plain git does walk into it.
        let _ = Command::new("git").arg("-C").arg(&repo).args(["status", "--porcelain"]).output().unwrap();
        assert!(mark("ran-monitor").exists() && mark("ran-filter").exists());
    }

    #[test]
    fn unmerged_branches_and_main_version() {
        let repo = tmp("git");
        run(&repo, &["init", "-q", "-b", "main"]);
        run(&repo, &["config", "user.email", "t@t"]);
        run(&repo, &["config", "user.name", "t"]);
        std::fs::write(repo.join("package.json"), r#"{"version":"1.0.0"}"#).unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "one"]);
        run(&repo, &["checkout", "-qb", "feat/a"]);
        std::fs::write(repo.join("package.json"), r#"{"version":"1.1.0"}"#).unwrap();
        run(&repo, &["commit", "-qam", "a1"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "a2"]);
        run(&repo, &["checkout", "-qb", "feat/merged", "main"]);
        run(&repo, &["checkout", "-q", "main"]);
        std::fs::write(repo.join("m.txt"), "x").unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "main moves"]);
        run(&repo, &["checkout", "-q", "feat/a"]);
        assert_eq!(base_ref(&repo).as_deref(), Some("main"));
        assert_eq!(version_at(&repo, "main").as_deref(), Some("1.0.0"));
        assert_eq!(built_version(&repo).as_deref(), Some("1.1.0"));
        let (rows, total) = unmerged(&repo, "main", 12);
        assert_eq!(total, 1, "feat/merged is merged and main itself is excluded: {rows:?}");
        assert_eq!(rows[0]["name"], "feat/a");
        assert_eq!((rows[0]["ahead"].as_u64(), rows[0]["behind"].as_u64()), (Some(2), Some(1)));
        assert_eq!(rows[0]["local"], true);
    }

    #[test]
    fn add_list_and_remove() {
        let home = tmp("home");
        let plain = home.join("Projects").join("My Plain App");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("a.txt"), "x").unwrap();
        let dir = tmp("cfg");
        assert!(list(&dir, &home).as_array().unwrap().is_empty());
        assert!(add(&dir, &home, "x", "~/nope").is_err());
        let d = add(&dir, &home, "", "~/Projects/My Plain App").unwrap();
        assert_eq!((d.id.as_str(), d.name.as_str()), ("my-plain-app", "My Plain App"));
        assert!(add(&dir, &home, "again", &plain.display().to_string()).is_err(), "the same folder twice");
        let rows = list(&dir, &home);
        assert_eq!(rows[0]["exists"], true);
        assert_eq!(rows[0]["git"]["ok"], false);
        assert!(rows[0]["last_ms"].as_u64().unwrap() > 0);
        assert!(remove(&dir, "nope").is_err());
        remove(&dir, "my-plain-app").unwrap();
        assert!(plain.is_dir(), "removing a card keeps the folder");
        assert!(load_list(&dir).is_empty());
        // A broken file is reported, not overwritten.
        std::fs::write(file(&dir), "[{broken").unwrap();
        assert!(add(&dir, &home, "", "~/Projects/My Plain App").is_err());
        assert_eq!(std::fs::read_to_string(file(&dir)).unwrap(), "[{broken");
    }
}
