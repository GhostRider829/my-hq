//! HQ over HTTP, on 127.0.0.1 only. Three users:
//!   - the desktop window, which loads custom tabs from it (/tabs/<key>/, no cookie: the key is
//!     random and new on every start);
//!   - phones, through Tailscale, which get the whole UI once they are paired;
//!   - hq-dev, the browser build used for testing.
//!
//! Rules every request passes: the Host must be one of ours (stops DNS rebinding), an Origin that
//! is present must match it (stops other websites), and everything except the pairing pages, the
//! icon and the tab frames needs a paired phone's cookie.

use crate::core::{Emit, Hq};
use crate::util::{now_ms, query};
use crate::{paths, phone, ustabs};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

const TAB_JS: &[u8] = include_bytes!("../../templates/kit/hq-tab.js");
const TAB_CSS: &[u8] = include_bytes!("../../templates/kit/hq-tab.css");
const COOKIE: &str = "myhq";
const MAX_BODY: usize = 40 * 1024 * 1024;
const MAX_IMG: u64 = 25 * 1024 * 1024;
/// First choice for the port. Any free one works; a stable one keeps the phone setup unchanged.
const PORT: u16 = 4777;

type Resp = Response<Cursor<Vec<u8>>>;

// ---------------------------------------------------------------- events

/// Recent events for browsers, which long-poll them. Numbers start at the boot time in ms, so a
/// page left open across a restart keeps getting events instead of waiting for old numbers.
pub struct Events {
    log: Mutex<(u64, VecDeque<(u64, String)>)>,
    cv: Condvar,
}

impl Events {
    pub fn new() -> Arc<Events> {
        Arc::new(Events { log: Mutex::new((now_ms(), VecDeque::new())), cv: Condvar::new() })
    }
    pub fn push(&self, name: &str, payload: &Value) {
        let mut g = self.log.lock().unwrap();
        g.0 += 1;
        let n = g.0;
        g.1.push_back((n, json!({"name": name, "payload": payload}).to_string()));
        if g.1.len() > 5000 {
            g.1.pop_front();
        }
        self.cv.notify_all();
    }
    pub fn emitter(self: &Arc<Self>) -> Emit {
        let me = self.clone();
        Arc::new(move |name: &str, payload: Value| me.push(name, &payload))
    }
    fn poll(&self, since: &str) -> String {
        let mut g = self.log.lock().unwrap();
        // "now": a page that just opened wants what happens next, not the whole backlog.
        let since: u64 = if since == "now" { return format!("{{\"seq\":{},\"items\":[]}}", g.0) } else { since.parse().unwrap_or(0) };
        if g.0 <= since {
            g = self.cv.wait_timeout_while(g, Duration::from_secs(20), |x| x.0 <= since).unwrap().0;
        }
        let items: Vec<String> = g.1.iter().filter(|(n, _)| *n > since).map(|(n, s)| format!("{{\"seq\":{n},\"data\":{s}}}")).collect();
        format!("{{\"seq\":{},\"items\":[{}]}}", g.0, items.join(","))
    }
}

// ---------------------------------------------------------------- server

pub type Assets = Box<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

pub struct Web {
    pub hq: Arc<Hq>,
    pub events: Arc<Events>,
    pub assets: Assets,
    /// Off only in hq-dev, for tests on this machine.
    pub auth: bool,
    /// Serve the phone version of the page (always on when auth is).
    pub phone: bool,
    pub port: u16,
}

/// Listen on `want`, or the last port used, or the usual one, or any free one.
pub fn listen(cfg: &Path, want: Option<u16>) -> Result<(Server, u16), String> {
    let f = cfg.join("web.json");
    if let Some(p) = want {
        return Server::http(("127.0.0.1", p)).map(|s| (s, p)).map_err(|e| format!("port {p}: {e}"));
    }
    let last = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["port"].as_u64()).and_then(|p| u16::try_from(p).ok());
    for p in [last.unwrap_or(PORT), PORT, 0] {
        if let Ok(s) = Server::http(("127.0.0.1", p)) {
            let p = s.server_addr().to_ip().map(|a| a.port()).ok_or("no port")?;
            let _ = crate::util::write_atomic(&f, &json!({"port": p}).to_string());
            return Ok((s, p));
        }
    }
    Err("no free port on 127.0.0.1".into())
}

/// Handle requests until the process ends. One thread each: polls hold theirs for 20 s.
pub fn run(server: Server, web: Arc<Web>) {
    for req in server.incoming_requests() {
        let web = web.clone();
        std::thread::spawn(move || web.handle(req));
    }
}

fn header(k: &str, v: &str) -> Header {
    // A value that is not plain ASCII is dropped instead of taking the thread down.
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap_or_else(|_| Header::from_bytes(&b"X-HQ"[..], &b"1"[..]).unwrap())
}
fn body(b: Vec<u8>, ctype: &str) -> Resp {
    Response::from_data(b).with_header(header("Content-Type", ctype))
}
fn json_resp(v: Value) -> Resp {
    body(v.to_string().into_bytes(), "application/json")
}
fn text(code: u16, t: &str) -> Resp {
    body(t.as_bytes().to_vec(), "text/plain; charset=utf-8").with_status_code(code)
}
fn get<'a>(req: &'a Request, k: &'static str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.equiv(k)).map(|h| h.value.as_str())
}

fn mime(p: &str) -> &'static str {
    match p.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "json" => "application/json",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

const PAGE_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; font-src 'self'; connect-src 'self'; frame-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'";

fn head_inject(build: &str) -> String {
    format!(
        "<link rel=\"manifest\" href=\"/manifest.webmanifest\" crossorigin=\"use-credentials\">\
<link rel=\"apple-touch-icon\" href=\"/icon.png\">\
<meta name=\"apple-mobile-web-app-capable\" content=\"yes\"><meta name=\"mobile-web-app-capable\" content=\"yes\">\
<meta name=\"apple-mobile-web-app-status-bar-style\" content=\"black\"><meta name=\"apple-mobile-web-app-title\" content=\"HQ\">\
<meta name=\"theme-color\" content=\"#161412\"><meta name=\"hq-build\" content=\"{build}\">\
<link rel=\"stylesheet\" href=\"/phone.css\">"
    )
}

/// The pages a phone sees before it is paired. No script, no data.
/// Referrer-Policy must not be "no-referrer": browsers then post the form with "Origin: null", which `base` refuses.
fn page(title: &str, inner: &str) -> Resp {
    let html = format!(
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>{title}</title>\
<style>body{{background:#161412;color:#ece6da;font:16px/1.5 system-ui,sans-serif;margin:0;padding:max(40px,env(safe-area-inset-top)) 24px;max-width:420px;margin:auto}}h1{{font-size:24px;margin:0 0 8px}}p{{color:#a8a194}}\
input{{width:100%;box-sizing:border-box;font:600 24px ui-monospace,monospace;letter-spacing:.15em;text-align:center;text-transform:uppercase;padding:12px;border:1px solid #35312b;border-radius:6px;background:#211f1b;color:#ece6da}}\
button{{width:100%;margin-top:12px;padding:14px;border:0;border-radius:6px;background:#ece6da;color:#161412;font:600 17px system-ui}}.e{{color:#e5574b}}</style>\
<h1>{title}</h1>{inner}"
    );
    body(html.into_bytes(), "text/html; charset=utf-8")
        .with_header(header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'"))
        .with_header(header("Referrer-Policy", "same-origin"))
}

fn pair_page(code: &str, err: &str) -> Resp {
    let code: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect();
    let err = if err.is_empty() { String::new() } else { format!("<p class=e>{err}</p>") };
    let what = if code.is_empty() {
        "<p>On your computer, open HQ, go to System, then Phone, and press \"Add a phone\". Type the code here.</p>"
    } else {
        "<p>This phone will be able to use HQ on your computer, with everything Claude can do there.</p>"
    };
    page("Connect this phone", &format!("{what}{err}<form method=post action=/pair><input name=c value=\"{code}\" autocomplete=off autocapitalize=characters aria-label=Code required><button>Connect this phone</button></form>"))
}

fn sign_in(token: &str) -> Resp {
    text(303, "")
        .with_header(header("Location", "/"))
        .with_header(header("Set-Cookie", &format!("{COOKIE}={token}; Path=/; Max-Age=31536000; HttpOnly; Secure; SameSite=Lax")))
        .with_header(header("Referrer-Policy", "same-origin"))
}

/// /file?p=<path>: pictures Claude links in a reply. Only image files whose real path is inside
/// the home folder. No SVG: it can carry script.
fn image(raw: &str) -> Option<(PathBuf, &'static str)> {
    if crate::util::network_path(raw) {
        return None;
    }
    let real = Path::new(raw).canonicalize().ok()?;
    let home = paths::home().canonicalize().ok()?;
    let ext = real.extension()?.to_str()?.to_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp") || !real.starts_with(&home) {
        return None;
    }
    let m = std::fs::metadata(&real).ok()?;
    (m.is_file() && m.len() <= MAX_IMG).then(|| (real, mime(&ext)))
}

/// Commands a phone or browser may not run: they change who this computer's HQ belongs to, which
/// program it starts, how approvals work, or what a tab may reach.
fn local_only(cmd: &str) -> bool {
    let c = cmd.trim().to_lowercase();
    c.starts_with("profile.set") || c.starts_with("phone.") || c.starts_with("config.set") || c.starts_with("ustabs.grant") || c.starts_with("chan.") || (c.starts_with("agents.") && c != "agents.ready")
}

impl Web {
    fn hosts(&self) -> Vec<String> {
        let mut h = vec![format!("127.0.0.1:{}", self.port), format!("localhost:{}", self.port)];
        h.extend(phone::public_host());
        h
    }

    /// Our own base address for this request, or None when the Host or Origin is not ours.
    fn base(&self, req: &Request, frame: bool) -> Option<String> {
        let host = get(req, "Host")?.to_lowercase();
        let known = self.hosts();
        if !known.contains(&host) {
            return None;
        }
        let local = host.starts_with("127.0.0.1:") || host.starts_with("localhost:");
        let base = format!("{}://{host}", if local { "http" } else { "https" });
        match get(req, "Origin") {
            // A sandboxed tab has no origin of its own ("null") and may only load its own files.
            Some(o) if !(o.eq_ignore_ascii_case(&base) || (frame && req.method() != &Method::Post)) => None,
            _ => Some(base),
        }
    }

    fn cookie(req: &Request) -> Option<String> {
        get(req, "Cookie")?.split(';').filter_map(|c| c.trim().split_once('=')).find(|(k, _)| *k == COOKIE).map(|(_, v)| v.to_string())
    }

    pub fn handle(&self, mut req: Request) {
        let r = self.route(&mut req);
        let r = r
            .with_header(header("Cache-Control", "no-store"))
            .with_header(header("X-Content-Type-Options", "nosniff"))
            .with_header(header("Connection", "close"));
        let _ = req.respond(r);
    }

    fn route(&self, req: &mut Request) -> Resp {
        let url = req.url().to_string();
        let (path, q) = url.split_once('?').unwrap_or((url.as_str(), ""));
        let frame = path.starts_with("/tabs/");
        let Some(base) = self.base(req, frame) else { return text(403, "wrong address") };
        if frame {
            return self.tab(&path[6..], q, &base);
        }
        let post = req.method() == &Method::Post;
        let mut token = String::new();
        if self.auth {
            match (path, post) {
                ("/pair", false) => return pair_page(&query(q, "c").unwrap_or_default(), ""),
                ("/pair", true) => {
                    let mut b = String::new();
                    let _ = req.as_reader().take(1000).read_to_string(&mut b);
                    let ua = get(req, "User-Agent").unwrap_or("").to_string();
                    return match phone::redeem_code(self.hq.config_dir(), &query(&b, "c").unwrap_or_default(), &ua) {
                        Ok(t) => sign_in(&t),
                        Err(e) => pair_page("", &e).with_status_code(403),
                    };
                }
                ("/icon.png", false) => return self.asset("icon.png"),
                _ => {}
            }
            token = Self::cookie(req).unwrap_or_default();
            let ok = phone::check(self.hq.config_dir(), &token);
            if path == "/start" {
                if ok {
                    return text(303, "").with_header(header("Location", "/"));
                }
                if let Some(t) = phone::redeem_install(self.hq.config_dir(), &query(q, "k").unwrap_or_default()) {
                    return sign_in(&t);
                }
            }
            if !ok {
                return if path.starts_with("/api/") { text(401, "not paired") } else { pair_page("", "").with_status_code(401) };
            }
        }
        match path {
            "/api/call" if post => self.api(req),
            "/api/poll" => body(self.events.poll(&query(q, "since").unwrap_or_default()).into_bytes(), "application/json"),
            "/api/version" => json_resp(json!({"version": env!("CARGO_PKG_VERSION")})),
            "/file" => match query(q, "p").and_then(|p| image(&p)).and_then(|(f, m)| std::fs::read(f).ok().map(|b| (b, m))) {
                Some((b, m)) => body(b, m).with_header(header("Content-Security-Policy", "default-src 'none'")),
                None => text(403, "forbidden"),
            },
            "/manifest.webmanifest" => {
                let start = if self.auth { format!("/start?k={}", phone::install_key(&token)) } else { "/".into() };
                let m = json!({"name": "My HQ", "short_name": "HQ", "id": "/", "start_url": start, "scope": "/", "display": "standalone",
                    "background_color": "#161412", "theme_color": "#161412",
                    "icons": [{"src": "/icon.png", "sizes": "256x256", "type": "image/png", "purpose": "any"}]});
                body(m.to_string().into_bytes(), "application/manifest+json")
            }
            "/" | "/index.html" => self.index(),
            _ => self.asset(path.trim_start_matches('/')),
        }
    }

    fn index(&self) -> Resp {
        let Some(b) = (self.assets)("index.html") else { return text(404, "not found") };
        let mut h = String::from_utf8_lossy(&b).into_owned();
        if self.auth || self.phone {
            h = h.replacen("</head>", &format!("{}</head>", head_inject(env!("CARGO_PKG_VERSION"))), 1);
            h = h.replacen("</body>", "<script src=\"/phone.js\"></script></body>", 1);
        }
        body(h.into_bytes(), "text/html; charset=utf-8").with_header(header("Content-Security-Policy", PAGE_CSP))
    }

    fn asset(&self, rel: &str) -> Resp {
        let rel = crate::util::url_decode(rel);
        if rel.contains("..") || rel.contains(':') || rel.contains('\\') || rel.starts_with('/') {
            return text(400, "bad path");
        }
        match (self.assets)(&rel) {
            Some(b) => body(b, mime(&rel)),
            None => text(404, "not found"),
        }
    }

    fn api(&self, req: &mut Request) -> Resp {
        if req.body_length().unwrap_or(0) > MAX_BODY {
            return text(413, "too big");
        }
        let mut b = String::new();
        if req.as_reader().take(MAX_BODY as u64 + 1).read_to_string(&mut b).is_err() || b.len() > MAX_BODY {
            return text(400, "bad body");
        }
        let v: Value = serde_json::from_str(&b).unwrap_or_default();
        let cmd = v["cmd"].as_str().unwrap_or("");
        let mut args = v.get("args").cloned().unwrap_or(json!({}));
        if self.auth {
            if local_only(cmd) {
                return json_resp(json!({"ok": false, "error": "Only on the computer itself."}));
            }
            // Handoffs from scripts belong to the desktop window.
            if cmd == "open.take" {
                return json_resp(json!({"ok": true, "value": []}));
            }
            if args.is_object() {
                args["client"] = json!("phone");
            }
        }
        json_resp(match self.hq.call(cmd, &args) {
            Ok(x) => json!({"ok": true, "value": x}),
            Err(e) => json!({"ok": false, "error": e}),
        })
    }

    /// /tabs/<key>/<file>: a custom tab's own files, plus the kit HQ adds to every page.
    fn tab(&self, rest: &str, q: &str, base: &str) -> Resp {
        let (key, file) = rest.split_once('/').unwrap_or((rest, ""));
        let Some(dir) = ustabs::dir_for_key(key) else { return text(404, "This tab was restarted. Reload it.") };
        let file = crate::util::url_decode(file);
        let r = match file.as_str() {
            "hq-tab.js" => body(TAB_JS.to_vec(), "text/javascript; charset=utf-8"),
            "hq-tab.css" => body(TAB_CSS.to_vec(), "text/css; charset=utf-8"),
            _ => {
                let Some(b) = ustabs::frame_file(&dir, &file).and_then(|p| std::fs::read(p).ok()) else { return text(404, "not found") };
                let name = if file.is_empty() { "index.html" } else { &file };
                if mime(name).starts_with("text/html") {
                    let theme = if query(q, "theme").as_deref() == Some("light") { "light" } else { "dark" };
                    body(kit(&String::from_utf8_lossy(&b), theme).into_bytes(), "text/html; charset=utf-8")
                } else {
                    body(b, mime(name))
                }
            }
        };
        let own = format!("{base}/tabs/{key}/");
        // No network at all, only its own files. Everything else goes through HQ, which checks it.
        let csp = format!(
            "default-src 'none'; script-src {own} 'unsafe-inline' 'unsafe-eval'; style-src {own} 'unsafe-inline'; img-src {own} data: blob:; media-src {own} data: blob:; font-src {own} data:; connect-src 'none'; form-action 'none'; base-uri 'none'; frame-src 'none'; object-src 'none'; \
frame-ancestors {base} http://tauri.localhost https://tauri.localhost tauri://localhost"
        );
        r.with_header(header("Content-Security-Policy", &csp))
            .with_header(header("Referrer-Policy", "same-origin"))
            // The frame has no origin, so fonts and scripts count as cross-origin. The key guards them.
            .with_header(header("Access-Control-Allow-Origin", "*"))
    }
}

/// Put the theme on <html> and the kit first in <head>, so a tab's own styles win.
fn kit(html: &str, theme: &str) -> String {
    const TAGS: &str = "<link rel=\"stylesheet\" href=\"hq-tab.css\"><script src=\"hq-tab.js\"></script>";
    let low = html.to_ascii_lowercase();
    let after = |tag: &str| {
        let i = low.find(tag)?;
        // "<head" must not match "<header".
        if !low[i + tag.len()..].starts_with(['>', ' ', '\n', '\r', '\t']) {
            return None;
        }
        low[i..].find('>').map(|e| i + e + 1)
    };
    let tags = format!("<script>document.documentElement.dataset.theme=\"{theme}\"</script>{TAGS}");
    match after("<head").or_else(|| after("<html")).or_else(|| after("<!doctype")) {
        Some(i) => format!("{}{tags}{}", &html[..i], &html[i..]),
        None => format!("<!doctype html>{tags}{html}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_goes_first_in_head() {
        let h = kit("<!DOCTYPE html><html><head lang=x><style></style></head><body><header>", "light");
        assert!(h.starts_with("<!DOCTYPE html><html><head lang=x><script>document.documentElement.dataset.theme=\"light\""));
        assert!(h.find("hq-tab.js").unwrap() < h.find("<style>").unwrap());
        assert!(kit("<header>x", "dark").starts_with("<!doctype html><script>"));
        assert!(kit("<!doctype html>\n<p>x", "dark").starts_with("<!doctype html><script>"));
    }

    #[test]
    fn events_wait_and_skip_the_backlog() {
        let e = Events::new();
        e.push("a", &json!({"x": 1}));
        let now: Value = serde_json::from_str(&e.poll("now")).unwrap();
        assert_eq!(now["items"].as_array().unwrap().len(), 0);
        e.push("b", &json!(2));
        let r: Value = serde_json::from_str(&e.poll(&now["seq"].to_string())).unwrap();
        assert_eq!(r["items"][0]["data"]["name"], "b");
        assert_eq!(r["items"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn phones_cannot_manage_phones() {
        assert!(local_only("phone.pair") && local_only(" Phone.off") && local_only("profile.set") && !local_only("profile.list") && !local_only("talk.send"));
        assert!(local_only("chan.send") && local_only("agents.add") && !local_only("agents.ready"));
        assert!(local_only("config.set") && local_only("ustabs.grant") && !local_only("ustabs.list") && !local_only("status"));
    }

    #[test]
    fn only_pictures_in_home() {
        assert!(image("C:/Windows/System32/drivers/etc/hosts").is_none());
        assert!(image("/etc/passwd").is_none());
        assert!(image("").is_none());
        assert!(image("//host.invalid/share/a.png").is_none());
    }
}
