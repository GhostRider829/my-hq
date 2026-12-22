//! Window position and size, remembered PER MONITOR (keyed by monitor name).
//! With two screens that means HQ comes back on whichever screen it was last
//! on, at the size it had there, and falls back cleanly when a screen is gone.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use tauri::{Monitor, PhysicalPosition, PhysicalSize, Runtime};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Geom {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub maximized: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct WinState {
    pub last: String,
    pub monitors: HashMap<String, Geom>,
}

const FILE: &str = "window-state.json";

pub fn load(dir: &Path) -> WinState {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write(dir: &Path, st: &WinState) {
    let _ = std::fs::create_dir_all(dir);
    let tmp = dir.join("window-state.json.tmp");
    if std::fs::write(&tmp, serde_json::to_string_pretty(st).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(tmp, dir.join(FILE));
    }
}

fn mon_name(m: &Monitor) -> String {
    m.name().cloned().unwrap_or_else(|| format!("{}x{}@{},{}", m.size().width, m.size().height, m.position().x, m.position().y))
}

/// True when at least 100 x 60 px of the window would be on this monitor.
pub fn visible_on(g: &Geom, mx: i32, my: i32, mw: u32, mh: u32) -> bool {
    let (l, t) = (g.x.max(mx), g.y.max(my));
    let (r, b) = ((g.x + g.w as i32).min(mx + mw as i32), (g.y + g.h as i32).min(my + mh as i32));
    r - l >= 100 && b - t >= 60
}

pub fn save<R: Runtime>(w: &tauri::Window<R>, dir: &Path) {
    if w.is_minimized().unwrap_or(false) || !w.is_visible().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size), Ok(Some(mon))) = (w.outer_position(), w.outer_size(), w.current_monitor()) else { return };
    let mut st = load(dir);
    let name = mon_name(&mon);
    let maximized = w.is_maximized().unwrap_or(false);
    let prev = st.monitors.get(&name).copied();
    let g = if maximized {
        // Keep the restored size from before the maximize.
        Geom { maximized: true, ..prev.unwrap_or(Geom { x: pos.x, y: pos.y, w: size.width, h: size.height, maximized: true }) }
    } else {
        Geom { x: pos.x, y: pos.y, w: size.width, h: size.height, maximized: false }
    };
    if prev == Some(g) && st.last == name {
        return;
    }
    st.monitors.insert(name.clone(), g);
    st.last = name;
    write(dir, &st);
}

pub fn restore<R: Runtime>(w: &tauri::WebviewWindow<R>, dir: &Path) {
    let st = load(dir);
    let Ok(mons) = w.available_monitors() else { return };
    let pick = mons
        .iter()
        .find(|m| mon_name(m) == st.last)
        .or_else(|| mons.iter().find(|m| st.monitors.contains_key(&mon_name(m))));
    let Some(m) = pick else { return };
    let Some(g) = st.monitors.get(&mon_name(m)) else { return };
    if !visible_on(g, m.position().x, m.position().y, m.size().width, m.size().height) {
        return;
    }
    let _ = w.set_size(PhysicalSize::new(g.w.max(380), g.h.max(480)));
    let _ = w.set_position(PhysicalPosition::new(g.x, g.y));
    if g.maximized {
        let _ = w.maximize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visibility() {
        let g = Geom { x: 100, y: 100, w: 800, h: 600, maximized: false };
        assert!(visible_on(&g, 0, 0, 1920, 1080));
        assert!(!visible_on(&g, 1920, 0, 1920, 1080));
        let off = Geom { x: 1900, y: 100, w: 800, h: 600, maximized: false };
        assert!(!visible_on(&off, 0, 0, 1920, 1080)); // only 20 px on screen
    }
}
