//! Profile switching through the real core. One test function: the active config
//! dir is process-wide, so the steps must run in order.

use hq_lib::{core::Hq, paths};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hq-prof-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn new_hq(cfg: &std::path::Path) -> Arc<Hq> {
    Hq::new(cfg.to_path_buf(), Arc::new(|_: &str, _: Value| {}))
}

#[test]
fn switching_follows_the_profile_and_guards_guests() {
    std::env::remove_var("HQ_PROJECTS_DIR");
    std::env::remove_var("CLAUDE_CONFIG_DIR");
    let root = tmp("root");
    let (owner, guest, cfg) = (root.join("owner"), root.join("guest"), root.join("hqcfg"));
    for d in [&owner, &guest] {
        std::fs::create_dir_all(d.join("projects")).unwrap();
    }
    std::fs::write(owner.join("settings.json"), r#"{"model":"opus-e"}"#).unwrap();
    std::fs::write(guest.join("settings.json"), r#"{"model":"sonnet-s"}"#).unwrap();
    std::fs::create_dir_all(&cfg).unwrap();
    let esc = |p: &PathBuf| p.display().to_string().replace('\\', "\\\\");
    std::fs::write(
        cfg.join("profiles.json"),
        format!(
            r#"{{"profiles":[{{"id":"owner","name":"Owner","config_dir":"{}"}},{{"id":"guest","name":"Guest","config_dir":"{}","guest":true,"panes":["talk","usage"]}}]}}"#,
            esc(&owner),
            esc(&guest)
        ),
    )
    .unwrap();

    let hq = new_hq(&cfg);
    assert_eq!(hq.call("profile.list", &json!({})).unwrap()["active"], "owner");
    assert_eq!(paths::projects_dir(), owner.join("projects"));
    assert_eq!(paths::settings_model(), "opus-e");

    // A guest needs the confirmation.
    let e = hq.call("profile.set", &json!({"id": "guest"})).unwrap_err();
    assert!(e.starts_with("confirm_required"), "{e}");
    assert_eq!(hq.call("profile.list", &json!({})).unwrap()["active"], "owner");
    assert!(!cfg.join("profile-log.jsonl").exists(), "a refused switch must not be logged as a switch");

    let v = hq.call("profile.set", &json!({"id": "guest", "confirm": true})).unwrap();
    assert_eq!(v["active"], "guest");
    assert_eq!(v["guest"], true);
    assert_eq!(paths::projects_dir(), guest.join("projects"));
    assert_eq!(paths::settings_model(), "sonnet-s");
    assert_eq!(hq.call("caps.get", &json!({})).unwrap()["default"], "sonnet-s");

    // Status carries the profile so the UI can always show it.
    assert_eq!(hq.call("status", &json!({})).unwrap()["profile"]["name"], "Guest");

    // Panes the profile does not list are refused.
    for c in ["fitness.stat", "fitness.log", "fitness.append"] {
        let e = hq.call(c, &json!({})).unwrap_err();
        assert!(e.contains("Not available in the Guest profile"), "{c}: {e}");
    }

    // Tabs are separate per profile.
    hq.call("tabs.set", &json!({"state": {"tabs": ["guest-tab"]}})).unwrap();
    assert!(cfg.join("profiles").join("guest").join("tabs.json").is_file());

    // A restart never comes back as the guest.
    let hq2 = new_hq(&cfg);
    assert_eq!(hq2.call("profile.list", &json!({})).unwrap()["active"], "owner");
    assert_eq!(paths::projects_dir(), owner.join("projects"));

    // Back on the owner through the first Hq: no confirmation needed, switch is logged.
    let v = hq.call("profile.set", &json!({"id": "owner"})).unwrap();
    assert_eq!(v["active"], "owner");
    let log = std::fs::read_to_string(cfg.join("profile-log.jsonl")).unwrap();
    assert_eq!(log.lines().count(), 2, "{log}");
    assert!(log.contains("\"to\":\"guest\"") && log.contains("\"confirmed\":true"), "{log}");
    assert!(hq.call("profile.set", &json!({"id": "nobody"})).unwrap_err().contains("No profile"));
}
