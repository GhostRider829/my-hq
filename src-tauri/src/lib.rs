pub mod acp;
pub mod agents;
pub mod attach;
pub mod bridge;
pub mod channels;
pub mod core;
pub mod devprojects;
pub mod dictate;
pub mod fitness;
pub mod gemini;
pub mod notch;
pub mod paths;
pub mod phone;
pub mod profiles;
pub mod projects;
pub mod sessions;
pub mod usage;
pub mod usage_more;
pub mod ustabs;
pub mod util;
pub mod web;
pub mod winstate;

use serde_json::{json, Value};
use std::io::Write;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// Tried in order; the first one the system lets us register wins.
pub const HOTKEY_CANDIDATES: [&str; 5] = ["ctrl+alt+space", "ctrl+alt+q", "ctrl+shift+alt+h", "alt+shift+space", "ctrl+alt+backquote"];

fn log(app: &AppHandle, msg: &str) {
    if let Ok(dir) = app.path().app_log_dir() {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("hq.log")) {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(f, "{secs} {msg}");
        }
    }
}

fn toggle(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) {
            let _ = w.hide();
        } else {
            show(app);
        }
    }
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
async fn call(hq: State<'_, Arc<core::Hq>>, cmd: String, args: Option<Value>) -> Result<Value, String> {
    let hq = hq.inner().clone();
    let args = args.unwrap_or(json!({}));
    // Status shells out to `claude --version`; keep it off the UI thread.
    tauri::async_runtime::spawn_blocking(move || hq.call(&cmd, &args)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pick_folder(app: AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file();
    if let Some(s) = start.filter(|s| std::path::Path::new(s).is_dir()) {
        d = d.set_directory(s);
    }
    d.blocking_pick_folder().map(|p| p.to_string())
}

#[tauri::command]
async fn pick_files(app: AppHandle, start: Option<String>) -> Vec<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file();
    if let Some(s) = start.filter(|s| std::path::Path::new(s).is_dir()) {
        d = d.set_directory(s);
    }
    d.blocking_pick_files().unwrap_or_default().into_iter().map(|p| p.to_string()).collect()
}

#[tauri::command]
fn window_action(app: AppHandle, action: String) -> Result<(), String> {
    let w = app.get_webview_window("main").ok_or("no window")?;
    match action.as_str() {
        "hide" => w.hide().map_err(|e| e.to_string()),
        "minimize" => w.minimize().map_err(|e| e.to_string()),
        _ => Err(format!("unknown action {action}")),
    }
}

/// Start with the computer, hidden in the tray. No argument reads it, true or false sets it.
#[tauri::command]
fn autostart(app: AppHandle, on: Option<bool>) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let a = app.autolaunch();
    match on {
        Some(true) => a.enable().map_err(|e| e.to_string())?,
        // Turning it off when it is already off is not an error.
        Some(false) if a.is_enabled().unwrap_or(false) => a.disable().map_err(|e| e.to_string())?,
        _ => {}
    }
    a.is_enabled().map_err(|e| e.to_string())
}

/// The UI files built into the app, for phones. Tauri answers a missing file with index.html,
/// so anything that comes back as a page without being asked for is a miss.
fn assets(app: &AppHandle) -> web::Assets {
    let r = app.asset_resolver();
    Box::new(move |rel: &str| {
        let a = r.get(rel.to_string())?;
        (rel.ends_with(".html") || !a.mime_type.starts_with("text/html")).then_some(a.bytes)
    })
}

/// The local server behind custom tabs and phones. HQ still works without it.
fn serve(app: &AppHandle, hq: &Arc<core::Hq>, events: Arc<web::Events>, cfg: &std::path::Path) {
    match web::listen(cfg, None) {
        Ok((server, port)) => {
            let w = Arc::new(web::Web { hq: hq.clone(), events, assets: assets(app), auth: true, phone: true, port });
            std::thread::spawn(move || web::run(server, w));
            phone::started(cfg.to_path_buf(), port);
            hq.extra_status.lock().unwrap().insert("port".into(), json!(port));
            log(app, &format!("listening on 127.0.0.1:{port}"));
        }
        Err(e) => log(app, &format!("no local server, so no custom tabs or phones: {e}")),
    }
}

fn register_hotkey(app: &AppHandle, hq: &core::Hq) -> Option<String> {
    let preferred = hq.config().hotkey;
    let mut list: Vec<String> = vec![];
    if !preferred.trim().is_empty() {
        list.push(preferred.trim().to_lowercase());
    }
    list.extend(HOTKEY_CANDIDATES.iter().map(|s| s.to_string()));
    for combo in list {
        let Ok(sc) = combo.parse::<Shortcut>() else {
            log(app, &format!("hotkey {combo}: not a valid shortcut"));
            continue;
        };
        match app.global_shortcut().register(sc) {
            Ok(()) => {
                log(app, &format!("hotkey {combo}: registered"));
                return Some(combo);
            }
            Err(e) => log(app, &format!("hotkey {combo}: taken ({e})")),
        }
    }
    None
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    let app = tauri::Builder::default()
        // A second launch shows the window; with --open it also tells the page to
        // pick up queued "open a new chat with this prompt" requests.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|a| a == "--hidden") {
                show(app);
            }
            if args.iter().any(|a| a == "--open") {
                let _ = app.emit("hq-event", json!({"conv": "", "event": {"type": "open_requests"}}));
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _sc, ev| {
                    if ev.state() == ShortcutState::Pressed {
                        toggle(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();
            let cfg_dir = app.path().app_config_dir()?;
            let h2 = handle.clone();
            // Every event goes to the window and to any phone that is listening.
            let events = web::Events::new();
            let ev2 = events.clone();
            let emit: core::Emit = Arc::new(move |name: &str, payload: Value| {
                ev2.push(name, &payload);
                let _ = h2.emit(name, payload);
            });
            let hq = core::Hq::new(cfg_dir.clone(), emit);
            log(&handle, &format!("start v{} {} hidden={start_hidden}", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH));

            let hotkey = register_hotkey(&handle, &hq);
            hq.extra_status.lock().unwrap().insert("hotkey".into(), json!(hotkey));
            serve(&handle, &hq, events, &cfg_dir);
            hq.allow_agents();
            app.manage(hq);

            // Tray: left click shows/hides, menu has Show and Quit.
            let show_i = MenuItem::with_id(app, "show", "Show / hide My HQ", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit My HQ", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;
            let mut tray = TrayIconBuilder::with_id("hq-tray")
                .tooltip(match &hotkey {
                    Some(k) => format!("My HQ ({})", k.replace('+', " + ")),
                    None => "My HQ".to_string(),
                })
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "show" => toggle(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        toggle(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            if let Some(w) = app.get_webview_window("main") {
                winstate::restore(&w, &cfg_dir);
                if !start_hidden {
                    let _ = w.show();
                }
            }
            Ok(())
        })
        .on_window_event(|window, ev| match ev {
            // Closing hides to the tray so running sessions keep going.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                if let Ok(dir) = window.app_handle().path().app_config_dir() {
                    winstate::save(window, &dir);
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![call, pick_folder, pick_files, window_action, autostart])
        .build(tauri::generate_context!())
        .expect("error while building My HQ");

    app.run(|handle, ev| {
        if let RunEvent::Exit = ev {
            if let Some(hq) = handle.try_state::<Arc<core::Hq>>() {
                hq.shutdown();
            }
            log(handle, "exit");
        }
    });
}
