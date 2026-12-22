//! HQ on the phone. The computer publishes HQ's own local web server inside the user's Tailscale
//! network (`tailscale serve`, https, never the public internet), and a phone has to be paired
//! with a code from the screen before it sees anything.
//!
//! Only hashes of the phones' sign-in keys are stored, in <config>/phone.json.

use crate::util::{now_ms, quiet, rand_code, rand_hex, same, sha_hex, write_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Port of the local web server, set once it is listening.
static PORT: AtomicU16 = AtomicU16::new(0);
/// Host (and port, when not 443) phones use, cached for the Host check on every request.
static HOST: Mutex<Option<String>> = Mutex::new(None);
/// The pairing code on screen, if any.
static CODE: Mutex<Option<Code>> = Mutex::new(None);
static FILE: Mutex<()> = Mutex::new(());

const CODE_MS: u64 = 10 * 60 * 1000;
const TRIES: u32 = 5;
/// The https ports Tailscale can serve on, best first.
const HTTPS_PORTS: [u16; 3] = [443, 8443, 10000];

struct Code {
    code: String,
    until: u64,
    wrong: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub added: u64,
    pub last: u64,
    /// sha256 of every sign-in key this phone holds (browser and Home Screen app keep separate ones).
    pub keys: Vec<String>,
    /// sha256 of the key in the Home Screen app's start address.
    pub install: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    on: bool,
    https_port: u16,
    host: String,
    /// The local address HQ told Tailscale to serve, so it only ever undoes its own setup.
    target: String,
    devices: Vec<Device>,
}

fn file(cfg: &Path) -> PathBuf {
    cfg.join("phone.json")
}
fn read(cfg: &Path) -> State {
    std::fs::read_to_string(file(cfg)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
/// Read, change, write, one caller at a time.
fn update<T>(cfg: &Path, f: impl FnOnce(&mut State) -> T) -> Result<T, String> {
    let _g = FILE.lock().unwrap();
    let mut s = read(cfg);
    let r = f(&mut s);
    write_atomic(&file(cfg), &serde_json::to_string_pretty(&s).unwrap())?;
    *HOST.lock().unwrap() = (s.on && !s.host.is_empty()).then(|| public(&s.host, s.https_port));
    Ok(r)
}

fn public(host: &str, port: u16) -> String {
    if port == 443 { host.to_string() } else { format!("{host}:{port}") }
}

/// The address phones use, when phone access is on. Lower case, no scheme.
pub fn public_host() -> Option<String> {
    HOST.lock().unwrap().clone()
}

// ---------------------------------------------------------------- tailscale

fn exe() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = vec![];
    if let Some(p) = std::env::var_os("HQ_TAILSCALE") {
        c.push(p.into());
    }
    if cfg!(windows) {
        c.push(r"C:\Program Files\Tailscale\tailscale.exe".into());
    }
    if cfg!(target_os = "macos") {
        c.push("/Applications/Tailscale.app/Contents/MacOS/Tailscale".into());
        c.push("/opt/homebrew/bin/tailscale".into());
    }
    let name = if cfg!(windows) { "tailscale.exe" } else { "tailscale" };
    c.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths).map(|d| d.join(name)));
    c.push("/usr/local/bin/tailscale".into());
    c.push("/usr/bin/tailscale".into());
    c.into_iter().find(|p| p.is_file())
}

/// Runs tailscale and returns everything it printed. It stops early when the answer is a link the
/// user has to open first: the command would wait for that forever.
fn run(args: &[&str], secs: u64) -> Result<(bool, String), String> {
    let exe = exe().ok_or("Tailscale is not installed.")?;
    let mut p = quiet(&exe)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run Tailscale: {e}"))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut readers = vec![];
    for r in [Box::new(p.stdout.take().unwrap()) as Box<dyn std::io::Read + Send>, Box::new(p.stderr.take().unwrap())] {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            for l in BufReader::new(r).lines().map_while(Result::ok) {
                let _ = tx.send(l);
            }
        }));
    }
    drop(tx);
    let (t0, mut out) = (Instant::now(), String::new());
    loop {
        while let Ok(l) = rx.try_recv() {
            out.push_str(&l);
            out.push('\n');
        }
        if let Ok(Some(st)) = p.try_wait() {
            for r in readers {
                let _ = r.join();
            }
            for l in rx.try_iter() {
                out.push_str(&l);
                out.push('\n');
            }
            return Ok((st.success(), out));
        }
        if link(&out).is_some() || t0.elapsed() > Duration::from_secs(secs) {
            let _ = p.kill();
            let _ = p.wait();
            return Ok((false, out));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The page Tailscale wants opened to allow serving, if that is what it printed.
fn link(out: &str) -> Option<String> {
    out.split_whitespace().find(|w| w.starts_with("https://login.tailscale.com/")).map(|w| w.trim_end_matches(['.', ',', ')']).to_string())
}

struct Net {
    running: bool,
    state: String,
    dns: String,
}

fn net() -> Result<Net, String> {
    let (_, out) = run(&["status", "--json"], 10)?;
    let v: Value = serde_json::from_str(out.trim()).map_err(|_| "Tailscale is installed but not answering. Open it once.".to_string())?;
    let state = v["BackendState"].as_str().unwrap_or("").to_string();
    Ok(Net { running: state == "Running", state, dns: v["Self"]["DNSName"].as_str().unwrap_or("").trim_end_matches('.').to_lowercase() })
}

/// What is already served on an https port: None = free, Some(target) = in use.
fn served(v: &Value, dns: &str, port: u16) -> Option<String> {
    let web = &v["Web"][format!("{dns}:{port}")]["Handlers"];
    if let Some(h) = web.as_object().filter(|h| !h.is_empty()) {
        // Anything besides one proxy on "/" is somebody else's setup.
        return Some(if h.len() == 1 { h.get("/").and_then(|x| x["Proxy"].as_str()).unwrap_or("other").to_string() } else { "other".into() });
    }
    (!v["TCP"][port.to_string()].is_null()).then(|| "other".to_string())
}

fn serve_status() -> Result<Value, String> {
    let (_, out) = run(&["serve", "status", "--json"], 10)?;
    Ok(serde_json::from_str(out.trim()).unwrap_or_default())
}

fn turn_on(cfg: &Path) -> Result<Value, String> {
    let port = PORT.load(Ordering::SeqCst);
    if port == 0 {
        return Err("HQ's local server is not running. Restart HQ and try again.".into());
    }
    let n = net()?;
    if !n.running {
        return Err("Tailscale is installed but not connected. Open it, sign in, then try again.".into());
    }
    if n.dns.is_empty() {
        return Err("This computer has no Tailscale name. Turn on MagicDNS in the Tailscale admin page (DNS), then try again.".into());
    }
    let target = format!("http://127.0.0.1:{port}");
    let (old, st) = (read(cfg), serve_status()?);
    // Reuse a port HQ already owns, else the first free one. Never touch another app's.
    let pick = HTTPS_PORTS
        .iter()
        .copied()
        .find(|p| served(&st, &n.dns, *p).is_some_and(|t| t == target || (!old.target.is_empty() && t == old.target)))
        .or_else(|| HTTPS_PORTS.iter().copied().find(|p| served(&st, &n.dns, *p).is_none()));
    let https = pick.ok_or("Tailscale is already serving other apps on ports 443, 8443 and 10000, so there is no free one for HQ.")?;
    let (ok, out) = run(&["serve", "--bg", &format!("--https={https}"), &target], 25)?;
    if let Some(l) = link(&out) {
        return Ok(json!({"on": false, "link": l}));
    }
    // Trust the setup itself over the exit code.
    if served(&serve_status()?, &n.dns, https).as_deref() != Some(target.as_str()) {
        let why: String = out.trim().chars().take(300).collect();
        return Err(format!("Tailscale did not start serving{}", if why.is_empty() { format!(" (exit ok: {ok}).") } else { format!(": {why}") }));
    }
    update(cfg, |s| {
        s.on = true;
        s.https_port = https;
        s.host = n.dns.clone();
        s.target = target.clone();
    })?;
    Ok(status(cfg))
}

fn turn_off(cfg: &Path) -> Result<Value, String> {
    let s = read(cfg);
    *CODE.lock().unwrap() = None;
    if s.on && exe().is_some() {
        let mine = served(&serve_status()?, &s.host, s.https_port).is_some_and(|t| t == s.target);
        if mine {
            run(&["serve", &format!("--https={}", s.https_port), "off"], 15)?;
            if served(&serve_status()?, &s.host, s.https_port).is_some_and(|t| t == s.target) {
                return Err("Tailscale is still serving HQ. Try again, or run: tailscale serve reset".into());
            }
        }
    }
    update(cfg, |s| s.on = false)?;
    Ok(status(cfg))
}

fn status(cfg: &Path) -> Value {
    let s = read(cfg);
    let mut v = json!({
        "port": PORT.load(Ordering::SeqCst),
        "on": s.on,
        "url": if s.on { format!("https://{}", public(&s.host, s.https_port)) } else { String::new() },
        "installed": exe().is_some(),
        "running": false,
        "devices": s.devices.iter().map(|d| json!({"id": d.id, "name": d.name, "added": d.added, "last": d.last})).collect::<Vec<_>>(),
    });
    if v["installed"] == true {
        match net() {
            Ok(n) => {
                v["running"] = json!(n.running);
                v["state"] = json!(n.state);
                v["dns"] = json!(n.dns);
                if s.on && n.running {
                    // The name changes when the user renames the machine, and another tool can reset serving.
                    v["serving"] = json!(n.dns == s.host && serve_status().ok().and_then(|st| served(&st, &s.host, s.https_port)).is_some_and(|t| t == s.target));
                }
            }
            Err(e) => v["error"] = json!(e),
        }
    }
    v
}

/// Called once the local server listens. If phone access is on and the port moved, or Tailscale
/// lost the setup, put it back.
pub fn started(cfg: PathBuf, port: u16) {
    PORT.store(port, Ordering::SeqCst);
    let s = read(&cfg);
    if !s.on {
        return;
    }
    *HOST.lock().unwrap() = Some(public(&s.host, s.https_port));
    std::thread::spawn(move || {
        // At sign-in HQ can be up before Tailscale is.
        for wait in [0, 10, 30, 60, 120] {
            std::thread::sleep(Duration::from_secs(wait));
            if turn_on(&cfg).is_ok() {
                return;
            }
        }
    });
}

// ---------------------------------------------------------------- pairing

fn new_code() -> Code {
    Code { code: rand_code(8), until: now_ms() + CODE_MS, wrong: 0 }
}

fn pair(cfg: &Path) -> Result<Value, String> {
    let host = read(cfg).on.then(public_host).flatten().ok_or("Turn on phone access first.")?;
    let c = new_code();
    let url = format!("https://{host}/pair?c={}", c.code);
    let svg = qrcode::QrCode::new(url.as_bytes())
        .map_err(|e| e.to_string())?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .build();
    let v = json!({"url": url, "code": c.code, "until": c.until, "svg": svg});
    *CODE.lock().unwrap() = Some(c);
    Ok(v)
}

/// Check a code from a phone. One use; five wrong guesses throw it away.
fn redeem(code: &str) -> Result<(), String> {
    let mut g = CODE.lock().unwrap();
    let Some(c) = g.as_mut().filter(|c| c.until > now_ms()) else {
        *g = None;
        return Err("There is no active code. Press \"Add a phone\" in HQ on your computer to get one.".into());
    };
    let typed: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
    if same(&typed, &c.code) {
        *g = None;
        return Ok(());
    }
    c.wrong += 1;
    if c.wrong >= TRIES {
        *g = None;
        return Err("Too many wrong tries. Get a new code on your computer.".into());
    }
    Err("That code is not right. Check it on your computer.".into())
}

fn device_name(ua: &str) -> &'static str {
    [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android phone"), ("Macintosh", "Mac"), ("Windows", "Windows PC"), ("Linux", "Linux")]
        .iter()
        .find(|(k, _)| ua.contains(k))
        .map(|(_, n)| *n)
        .unwrap_or("Browser")
}

/// The Home Screen app's own key, derived from the browser key that installed it.
pub fn install_key(token: &str) -> String {
    sha_hex(&format!("install:{token}"))
}

/// Pair: a good code becomes a sign-in key for this phone.
pub fn redeem_code(cfg: &Path, code: &str, ua: &str) -> Result<String, String> {
    redeem(code)?;
    let token = rand_hex(32);
    let d = Device { id: rand_hex(6), name: device_name(ua).into(), added: now_ms(), last: now_ms(), keys: vec![sha_hex(&token)], install: sha_hex(&install_key(&token)) };
    update(cfg, |s| s.devices.push(d))?;
    Ok(token)
}

/// An iPhone's Home Screen app keeps its cookies apart from Safari's, so it opens on an address
/// with its own key and gets a sign-in key from that.
pub fn redeem_install(cfg: &Path, key: &str) -> Option<String> {
    let h = sha_hex(key);
    let token = rand_hex(32);
    update(cfg, |s| {
        let d = s.devices.iter_mut().find(|d| !d.install.is_empty() && same(&d.install, &h))?;
        // The first is the browser's; keep it and the newest few.
        if d.keys.len() >= 6 {
            d.keys.remove(1);
        }
        d.keys.push(sha_hex(&token));
        d.last = now_ms();
        Some(())
    })
    .ok()
    .flatten()?;
    Some(token)
}

/// Is this sign-in key one of ours?
pub fn check(cfg: &Path, token: &str) -> bool {
    if token.len() != 64 {
        return false;
    }
    let h = sha_hex(token);
    let s = read(cfg);
    let Some(d) = s.devices.iter().find(|d| d.keys.iter().any(|k| same(k, &h))) else { return false };
    if now_ms().saturating_sub(d.last) > 60_000 {
        let id = d.id.clone();
        let _ = update(cfg, |s| s.devices.iter_mut().filter(|d| d.id == id).for_each(|d| d.last = now_ms()));
    }
    true
}

pub fn call(cfg: &Path, op: &str, args: &Value) -> Result<Value, String> {
    match op {
        "status" => Ok(status(cfg)),
        "on" => turn_on(cfg),
        "off" => turn_off(cfg),
        "pair" => pair(cfg),
        "forget" => {
            let id = args["id"].as_str().unwrap_or("");
            update(cfg, |s| s.devices.retain(|d| d.id != id))?;
            Ok(status(cfg))
        }
        _ => Err(format!("Unknown phone call {op}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pairing code is one global slot, so the tests that use it take turns.
    static ONE: Mutex<()> = Mutex::new(());

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("hq-phone-{}", rand_hex(6)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn set(code: &str, until: u64) {
        *CODE.lock().unwrap() = Some(Code { code: code.into(), until, wrong: 0 });
    }

    #[test]
    fn pairing_is_single_use_and_revocable() {
        let _g = ONE.lock().unwrap();
        let d = dir();
        assert!(redeem_code(&d, "ABCD2345", "").is_err());
        set("ABCD2345", now_ms() + 1000);
        let t = redeem_code(&d, "abcd-2345", "Mozilla (iPhone; x)").unwrap();
        assert!(redeem_code(&d, "ABCD2345", "").is_err(), "one use only");
        assert!(check(&d, &t));
        assert!(!check(&d, "") && !check(&d, &rand_hex(32)));
        assert!(!std::fs::read_to_string(file(&d)).unwrap().contains(&t), "the key itself is never stored");
        let app = redeem_install(&d, &install_key(&t)).unwrap();
        assert!(app != t && check(&d, &app) && check(&d, &t));
        assert!(redeem_install(&d, "nope").is_none());
        let s = read(&d);
        assert_eq!(s.devices[0].name, "iPhone");
        for _ in 0..8 {
            redeem_install(&d, &install_key(&t)).unwrap();
        }
        assert!(check(&d, &t) && read(&d).devices[0].keys.len() <= 6);
        update(&d, |x| x.devices.retain(|y| y.id != s.devices[0].id)).unwrap();
        assert!(!check(&d, &t) && !check(&d, &app));
        assert!(redeem_install(&d, &install_key(&t)).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn codes_expire_and_die_after_five_wrong() {
        let _g = ONE.lock().unwrap();
        let d = dir();
        set("ABCD2345", now_ms() - 1);
        assert!(redeem_code(&d, "ABCD2345", "").is_err());
        set("ABCD2345", now_ms() + 1000);
        for _ in 0..5 {
            assert!(redeem_code(&d, "WRONG", "").is_err());
        }
        assert!(redeem_code(&d, "ABCD2345", "").is_err(), "gone after five wrong tries");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reads_tailscale_answers() {
        let v = json!({"TCP": {"443": {"HTTPS": true}, "10000": {"TCPForward": "x"}}, "Web": {"pc.t.ts.net:443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:4777"}}}}});
        assert_eq!(served(&v, "pc.t.ts.net", 443).unwrap(), "http://127.0.0.1:4777");
        assert_eq!(served(&v, "pc.t.ts.net", 8443), None);
        assert_eq!(served(&v, "pc.t.ts.net", 10000).unwrap(), "other");
        assert_eq!(served(&json!({}), "x", 443), None);
        assert_eq!(link("Serve is not enabled on your tailnet.\nTo enable, visit:\n\n   https://login.tailscale.com/f/serve?node=abc\n").unwrap(), "https://login.tailscale.com/f/serve?node=abc");
        assert_eq!(link("fine"), None);
        assert_eq!(public("a.ts.net", 443), "a.ts.net");
        assert_eq!(public("a.ts.net", 8443), "a.ts.net:8443");
    }
}
