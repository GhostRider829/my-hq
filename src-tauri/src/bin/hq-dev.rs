//! hq-dev: the UI in a normal browser with the real core behind it, for tests.
//!
//!   hq-dev --port 1430 --root ../src --config-dir <folder> [--phone] [--auth] [--phone-port 1431]
//!
//! --phone serves the phone version of the page. --auth also asks for pairing, like the app.
//! --phone-port adds a second server in the same process that always asks for pairing, which is what
//! System > Phone hands to Tailscale. Listens on 127.0.0.1 only. Without --auth any program on this machine can use it, so stop it
//! when you are done.

use hq_lib::{core::Hq, phone, web};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn main() {
    let port: u16 = arg("--port").and_then(|p| p.parse().ok()).unwrap_or(1430);
    let root = PathBuf::from(arg("--root").unwrap_or_else(|| "../src".into()));
    let cfg = PathBuf::from(arg("--config-dir").unwrap_or_else(|| std::env::temp_dir().join("hq-dev-config").display().to_string()));
    let flag = |n: &str| std::env::args().any(|a| a == n);
    let events = web::Events::new();
    let hq = Hq::new(cfg.clone(), events.emitter());
    let (server, port) = web::listen(&cfg, Some(port)).expect("can't listen");
    {
        let mut st = hq.extra_status.lock().unwrap();
        st.insert("hotkey".into(), json!(null));
        st.insert("shell".into(), json!("hq-dev"));
        st.insert("port".into(), json!(port));
    }
    // Off by default: the phone gateway runs this too and must not take agents.
    if flag("--agents") {
        hq.allow_agents();
    }
    println!("hq-dev on http://127.0.0.1:{port} serving {}", root.display());
    let assets = |root: PathBuf| -> web::Assets { Box::new(move |rel: &str| std::fs::read(root.join(rel)).ok()) };
    if let Some(p) = arg("--phone-port").and_then(|p| p.parse().ok()) {
        let (s2, p2) = web::listen(&cfg, Some(p)).expect("can't listen for phones");
        let w = Arc::new(web::Web { hq: hq.clone(), events: events.clone(), assets: assets(root.clone()), auth: true, phone: true, port: p2 });
        std::thread::spawn(move || web::run(s2, w));
        phone::started(cfg.clone(), p2);
        hq.extra_status.lock().unwrap().insert("phone_port".into(), json!(p2));
    }
    web::run(server, Arc::new(web::Web { hq, events, assets: assets(root), auth: flag("--auth"), phone: flag("--phone"), port }));
}
