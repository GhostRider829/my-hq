//! Projects (like the Claude desktop app) and the open tab strip, both saved as
//! JSON next to config.json so they survive a restart.
//!
//! A project = a name, a working folder, standing instructions and reference
//! files. A tab opened inside a project starts claude in that folder with the
//! instructions appended to the system prompt and the files' folders added
//! with `--add-dir`, so nothing has to be re-explained.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub instructions: String,
    /// Reference files or folders, absolute paths.
    pub files: Vec<String>,
    /// One of the UI's swatch names.
    pub color: String,
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(p: &Path) -> T {
    std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_json(dir: &Path, name: &str, v: &impl Serialize) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{name}.tmp"));
    std::fs::write(&tmp, serde_json::to_string_pretty(v).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| e.to_string())
}

pub fn list(dir: &Path) -> Vec<Project> {
    read_json(&dir.join("projects.json"))
}

pub fn get(dir: &Path, id: &str) -> Option<Project> {
    if id.is_empty() {
        return None;
    }
    list(dir).into_iter().find(|p| p.id == id)
}

/// Insert or replace by id. Returns the saved project (with an id if it had none).
pub fn save(dir: &Path, mut p: Project) -> Result<Project, String> {
    p.name = p.name.trim().to_string();
    if p.name.is_empty() {
        return Err("Give the project a name.".into());
    }
    if !PathBuf::from(&p.cwd).is_dir() {
        return Err(format!("The project folder does not exist: {}", p.cwd));
    }
    p.files = p.files.iter().map(|f| f.trim().trim_matches('"').to_string()).filter(|f| !f.is_empty()).collect();
    if let Some(bad) = p.files.iter().find(|f| !PathBuf::from(f).exists()) {
        return Err(format!("This reference file does not exist: {bad}"));
    }
    let mut all = list(dir);
    if p.id.is_empty() {
        p.id = format!("p{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    }
    match all.iter_mut().find(|x| x.id == p.id) {
        Some(x) => *x = p.clone(),
        None => all.push(p.clone()),
    }
    write_json(dir, "projects.json", &all)?;
    Ok(p)
}

pub fn delete(dir: &Path, id: &str) -> Result<(), String> {
    let mut all = list(dir);
    all.retain(|p| p.id != id);
    write_json(dir, "projects.json", &all)
}

/// What a project adds to a claude launch: the appended prompt and extra dirs.
pub fn launch_extras(p: &Project) -> (Option<String>, Vec<String>) {
    let mut prompt = String::new();
    if !p.instructions.trim().is_empty() || !p.files.is_empty() {
        prompt.push_str(&format!("You are working inside the user's HQ project \"{}\".\n", p.name));
    }
    if !p.instructions.trim().is_empty() {
        prompt.push_str("\nProject instructions (follow these for every message in this conversation):\n");
        prompt.push_str(p.instructions.trim());
        prompt.push('\n');
    }
    let mut dirs: Vec<String> = vec![];
    if !p.files.is_empty() {
        prompt.push_str("\nProject reference files. Read the ones that matter before answering questions they cover:\n");
        for f in &p.files {
            prompt.push_str(&format!("- {f}\n"));
            let path = PathBuf::from(f);
            let d = if path.is_dir() { path } else { path.parent().map(Path::to_path_buf).unwrap_or(path) };
            let d = d.display().to_string();
            if !d.eq_ignore_ascii_case(&p.cwd) && !dirs.iter().any(|x| x.eq_ignore_ascii_case(&d)) {
                dirs.push(d);
            }
        }
    }
    ((!prompt.is_empty()).then_some(prompt), dirs)
}

/// The tab strip is owned by the UI; the core only stores it.
pub fn tabs_get(dir: &Path) -> Value {
    let v: Value = read_json(&dir.join("tabs.json"));
    if v.is_object() { v } else { serde_json::json!({"tabs": [], "active": ""}) }
}

pub fn tabs_set(dir: &Path, v: &Value) -> Result<(), String> {
    write_json(dir, "tabs.json", v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hq-proj-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn save_list_delete_and_extras() {
        let d = tmp("crud");
        let work = d.join("work");
        let refs = d.join("refs");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&refs).unwrap();
        std::fs::write(refs.join("a.md"), "x").unwrap();
        let cfg = d.join("cfg");
        assert!(save(&cfg, Project { name: " ".into(), cwd: work.display().to_string(), ..Default::default() }).is_err());
        assert!(save(&cfg, Project { name: "X".into(), cwd: "C:\\nope\\nope".into(), ..Default::default() }).is_err());
        let p = save(&cfg, Project {
            name: "Notes".into(),
            cwd: work.display().to_string(),
            instructions: "Product rule: the app does the work.".into(),
            files: vec![format!("\"{}\"", refs.join("a.md").display()), "".into()],
            color: "blue".into(),
            ..Default::default()
        })
        .unwrap();
        assert!(p.id.starts_with('p'));
        assert_eq!(p.files.len(), 1);
        assert_eq!(list(&cfg).len(), 1);
        let (prompt, dirs) = launch_extras(&p);
        let prompt = prompt.unwrap();
        assert!(prompt.contains("the app does the work"));
        assert!(prompt.contains("a.md"));
        assert_eq!(dirs, vec![refs.display().to_string()]);
        let mut p2 = p.clone();
        p2.name = "Notes app".into();
        save(&cfg, p2).unwrap();
        assert_eq!(list(&cfg).len(), 1);
        assert_eq!(get(&cfg, &p.id).unwrap().name, "Notes app");
        delete(&cfg, &p.id).unwrap();
        assert!(list(&cfg).is_empty());
        let empty = Project { name: "Bare".into(), cwd: work.display().to_string(), ..Default::default() };
        assert_eq!(launch_extras(&empty), (None, vec![]));
    }

    #[test]
    fn tabs_roundtrip() {
        let d = tmp("tabs");
        assert_eq!(tabs_get(&d)["tabs"].as_array().unwrap().len(), 0);
        tabs_set(&d, &serde_json::json!({"tabs": [{"id": "t1"}], "active": "t1"})).unwrap();
        assert_eq!(tabs_get(&d)["active"], "t1");
    }
}
