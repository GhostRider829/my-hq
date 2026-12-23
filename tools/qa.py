"""Site QA. Prints one PASS line, or only the failures. Exit 0 pass, 1 failures, 2 could not run.

  python -X utf8 qa.py <folder | page.html | URL> [--widths 1280,400] [--file] [--links] [--shots DIR] [--no-click] [--all]

A folder checks every .html in its top level. Checks, at each width:
  console errors, script errors, failed or 4xx/5xx requests, sideways overflow while scrolling, broken images,
  text that never fades in, every button/tab/toggle/select does something and isn't covered.
Once per page: title, description, lang, duplicate ids, alt text, dead links and anchors, leftover {{PLACEHOLDERS}}, long dashes,
  and a load with reduced motion.

Uses playwright, NOT patchright: patchright hides console.error and script errors (tested 2026-12-22).
Safe on live sites: anything but GET/HEAD is blocked, and so are cross-site background calls while clicking."""
import argparse, functools, http.server, re, sys, threading
from pathlib import Path
from urllib.parse import urldefrag, urljoin, urlparse
from playwright.sync_api import sync_playwright, Error as PWError

CONTROLS = "button,[role=button],[role=tab],[role=switch],summary,select,input[type=checkbox],input[type=radio]"
WATCH = r"""() => {
  if (window.__qa) return;
  const q = window.__qa = { idle: new Map(), learn: true, hits: 0 };
  const key = (m) => m.type + ':' + (m.attributeName || '');
  new MutationObserver((ms) => ms.forEach((m) => {
    if (m.attributeName && m.attributeName.startsWith('data-qa')) return;
    let s = q.idle.get(m.target);
    if (q.learn) { if (!s) q.idle.set(m.target, s = new Set()); s.add(key(m)); }
    else if (!s || !s.has(key(m))) q.hits++;
  })).observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  ['input', 'change', 'toggle'].forEach((k) => document.addEventListener(k, () => { q.hits++; }, true));
}"""
# [page state, focus, selection]. Focus landing on the pressed control itself, or text being deselected, is not an effect.
STATE = "e => { const a = document.activeElement; return [[location.href, Math.round(scrollY), __qa.hits].join('|'), !a || a === e || a === document.body ? '' : a.tagName + a.id + (a.dataset.qaN || ''), String(getSelection())] }"
ONCE = r"""() => {
  const out = [], t = document.body.innerText, name = (e) => e.outerHTML.slice(0, 90).replace(/\s+/g, ' ');
  if (!document.title.trim()) out.push('no <title>');
  if (!(document.querySelector('meta[name=description]') || {}).content) out.push('no meta description');
  if (!document.documentElement.lang) out.push('no lang on <html>');
  const n = {}; document.querySelectorAll('[id]').forEach((e) => { n[e.id] = (n[e.id] || 0) + 1; });
  Object.keys(n).filter((k) => n[k] > 1).forEach((k) => out.push('id used ' + n[k] + ' times: ' + k));
  document.querySelectorAll('img:not([alt])').forEach((e) => out.push('image without alt: ' + name(e)));
  const left = document.documentElement.outerHTML.match(/\{\{[A-Z_]+\}\}/); if (left) out.push('placeholder left in: ' + left[0]);
  const dash = '[' + String.fromCharCode(8211, 8212) + ']', re = new RegExp('.{0,30}' + dash + '.{0,30}', 'g');
  ((document.title + '\n' + t).match(re) || []).forEach((x) => out.push('long dash in text: ' + x.trim()));
  return out;
}"""
IMGS = r"""() => [...document.images].filter((i) => (i.currentSrc || i.src) && i.complete && !i.naturalWidth).map((i) => i.currentSrc || i.src)"""
WIDE = r"""() => { const w = document.documentElement.clientWidth, o = Math.max(document.documentElement.scrollWidth, document.body.scrollWidth) - w;
  if (o <= 1) return null;
  const clipped = (e) => { for (let p = e.parentElement; p && p !== document.body; p = p.parentElement) if (getComputedStyle(p).overflowX !== 'visible') return true; return false; };
  let worst = null, by = w + 1;
  document.querySelectorAll('body *').forEach((e) => { const r = e.getBoundingClientRect(); if (r.width && r.right > by && !clipped(e)) { by = r.right; worst = e; } });
  return worst ? [Math.round(by - w), worst.tagName.toLowerCase() + (worst.id ? '#' + worst.id : '') + (worst.classList[0] ? '.' + worst.classList[0] : '')] : null; }"""
UNSEEN = r"""() => [...document.querySelectorAll('[data-reveal],.reveal,[data-in]')].filter((e) => e.checkVisibility() && e.textContent.trim() && +getComputedStyle(e).opacity < .1).map((e) => e.textContent.trim().replace(/\s+/g, ' ').slice(0, 50))"""
ON = "e => e.disabled || (e.getAttribute('role') === 'tab' && ['aria-selected', 'aria-current'].some(k => (e.getAttribute(k) || 'false') !== 'false')) || (e.type === 'radio' && e.checked)"
NAME = r"e => (e.getAttribute('aria-label') || e.innerText || e.name || e.id || e.outerHTML.slice(0, 60)).trim().replace(/\s+/g, ' ').slice(0, 50)"


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass


def serve(root):
    s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=str(root)))
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return "http://127.0.0.1:%d/" % s.server_port


class Run:
    def __init__(self, browser, args):
        self.b, self.a, self.fails, self.count, self.unclicked, self.pressed, self.links = browser, args, {}, 0, 0, 0, {}

    def check(self, page, where, bad):
        """bad: list of messages, empty means the check passed"""
        self.count += 1
        for m in bad:
            w = self.fails.setdefault((page, m), [])
            if where not in w: w.append(where)

    def open(self, url, width, reduced=False):
        ctx = self.b.new_context(viewport={"width": width, "height": 900 if width >= 900 else 820}, service_workers="block",
                                 reduced_motion="reduce" if reduced else "no-preference", accept_downloads=False)
        log = {"err": [], "clicking": False, "blocked": set(), "effects": 0}
        home = urlparse(url).netloc

        def gate(route):
            r = route.request
            away = log["clicking"] and urlparse(r.url).netloc != home and r.resource_type not in ("image", "font", "media", "stylesheet")
            if r.method not in ("GET", "HEAD") or away:
                log["blocked"].add(r.url); log["effects"] += 1
                route.abort()
            else: route.continue_()
        ctx.route("**/*", gate)
        pg = ctx.new_page()

        def effect(*_): log["effects"] += 1
        def console(m):
            if m.type != "error": return
            if log["blocked"] and re.search(r"ERR_FAILED|Failed to fetch|CORS", m.text): return
            if m.text.startswith("Failed to load resource"): return  # reported with its URL below
            log["err"].append("console error: " + m.text[:200])
        pg.on("console", console)
        # the serviceWorker message comes from playwright's own service_workers="block" inside sandboxed iframes
        pg.on("pageerror", lambda e: None if (log["blocked"] and "Failed to fetch" in str(e)) or "Service worker is disabled because the context is sandboxed" in str(e) else log["err"].append("script error: " + str(e)[:200]))
        # ERR_ABORTED is a request the page itself dropped, such as a video that was swapped or left behind
        pg.on("requestfailed", lambda r: None if r.url in log["blocked"] or r.failure == "net::ERR_ABORTED" else log["err"].append("request failed: %s (%s)" % (r.url[:160], r.failure)))
        pg.on("response", lambda r: log["err"].append("HTTP %d: %s" % (r.status, r.url[:160])) if r.status >= 400 else None)
        pg.on("dialog", lambda d: (effect(), d.dismiss()))
        pg.on("download", effect)
        ctx.on("page", lambda p: (effect(), p.close()) if p != pg else None)
        pg.goto(url, wait_until="load", timeout=45000)
        pg.wait_for_timeout(700)
        return ctx, pg, log

    def scroll(self, pg):
        """Walk the page. Returns the worst sideways overflow."""
        worst, y = None, 0
        while y < 60000:
            o = pg.evaluate(WIDE)
            if o and (not worst or o[0] > worst[0]): worst = o
            end = pg.evaluate("() => document.documentElement.scrollHeight - innerHeight")
            if y >= end: break
            y = min(end, y + 450)
            pg.evaluate("y => scrollTo({top: y, behavior: 'instant'})", y)
            pg.wait_for_timeout(90)
        pg.wait_for_timeout(1300)
        return worst

    def press(self, pg, el):
        kind = el.evaluate("e => e.tagName")
        if kind == "SELECT":
            el.evaluate("e => { const n = e.options.length; if (n > 1) { e.selectedIndex = (e.selectedIndex + 1) % n; e.dispatchEvent(new Event('change', {bubbles: true})) } else __qa.hits++ }")
        elif kind == "INPUT" and el.evaluate("e => e.labels.length > 0"):
            # a styled toggle hides its input, so press the label like a person would
            el.evaluate("e => { document.querySelectorAll('[data-qa-label]').forEach(x => x.removeAttribute('data-qa-label')); e.labels[0].setAttribute('data-qa-label', '') }")
            pg.locator("[data-qa-label]").first.click(timeout=8000)
        else: el.click(timeout=8000)

    def click_all(self, url, pg, log):
        bad, here = [], urldefrag(pg.url)[0]

        def arm():
            pg.evaluate("() => scrollTo({top: 0, behavior: 'instant'})")
            pg.evaluate(WATCH); pg.evaluate("() => { __qa.learn = true }")
            pg.evaluate("s => [...document.querySelectorAll(s)].filter(e => !e.closest('[data-qa-skip]')).forEach((e, i) => { e.dataset.qaN = i })", CONTROLS)
            pg.wait_for_timeout(900)
            pg.evaluate("() => { __qa.learn = false }")
            return pg.locator("[data-qa-n]").count()

        def reload():
            pg.goto(url, wait_until="load"); pg.wait_for_timeout(500); arm()

        def shown(el): return el.count() and (el.is_visible() or el.evaluate("e => e.tagName === 'INPUT' && [...e.labels].some(l => l.checkVisibility())"))
        log["clicking"] = True
        total, dirty = arm(), False
        for i in range(min(total, self.a.max)):
            el = pg.locator('[data-qa-n="%d"]' % i).first
            if not shown(el):
                if dirty: reload(); dirty = False
                if not shown(el): self.unclicked += 1; continue
            if el.evaluate(ON): continue
            name = el.evaluate(NAME)
            try:
                if el.is_visible(): el.scroll_into_view_if_needed(timeout=2500)
                pg.wait_for_timeout(60)
                before, fx = el.evaluate(STATE), log["effects"]
                self.press(pg, el); dirty = True; self.pressed += 1
            except PWError as e:
                m = re.search(r"(<[^\n]{0,100}) intercepts pointer events", str(e))
                stuck = "performing click action" in str(e)
                bad.append("can't click '%s'%s" % (name, ": covered by " + m.group(1) if m else ": the page froze for over 8 s" if stuck else ""))
                continue
            changed = False
            for _ in range(8):
                pg.wait_for_timeout(90)
                try:
                    now = el.evaluate(STATE, timeout=1500) if el.count() else None  # gone means it did something
                    changed = log["effects"] > fx or not now or now[0] != before[0] or any(now[k] and now[k] != before[k] for k in (1, 2))
                except PWError: changed = True  # the page is navigating
                if changed: break
            if not changed: bad.append("does nothing: '%s'" % name)
            if urldefrag(pg.url)[0] != here: reload(); dirty = False
        self.unclicked += max(0, total - self.a.max)
        return bad

    def dead_links(self, url, pg):
        bad = []
        for href in dict.fromkeys(pg.evaluate("() => [...document.querySelectorAll('a')].map(a => a.getAttribute('href'))")):
            if href is None or href.strip() in ("", "#"): bad.append("link goes nowhere: href=%r" % href); continue
            full, frag = urldefrag(urljoin(pg.url, href))
            if not full.startswith(("http", "file")): continue
            if full == urldefrag(pg.url)[0]:
                if frag and frag != "top" and not pg.evaluate("i => !!document.getElementById(decodeURIComponent(i))", frag): bad.append("no such section: #" + frag)
                continue
            if urlparse(full).netloc != urlparse(url).netloc and not self.a.links: continue
            if full not in self.links:
                if full.startswith("file"): self.links[full] = 200 if Path(re.sub(r"^/(\w:)", r"\1", urlparse(full).path).replace("%20", " ")).exists() else 404
                else:
                    try: self.links[full] = pg.context.request.get(full, timeout=15000).status
                    except PWError: self.links[full] = 0
            s = self.links[full]
            # 401, 403, 429 and 999 are sites refusing robots, not dead pages
            if s == 0 or (s >= 400 and s not in (401, 403, 429, 999)): bad.append("dead link (%s): %s" % (s or "no answer", href))
        return bad

    def page(self, url, label):
        for i, w in enumerate(self.a.widths):
            at, n = "%dpx" % w, len(self.fails)
            ctx, pg, log = self.open(url, w)
            wide = self.scroll(pg)
            self.check(label, at, ["sideways overflow %dpx, widest: %s" % tuple(wide)] if wide else [])
            self.check(label, at, ["broken image: " + s[:160] for s in pg.evaluate(IMGS)])
            self.check(label, at, ["never fades in: '%s'" % s for s in pg.evaluate(UNSEEN)])
            if i == 0:
                self.check(label, "page", pg.evaluate(ONCE))
                self.check(label, "page", self.dead_links(url, pg))
            if not self.a.no_click: self.check(label, at, self.click_all(url, pg, log))
            self.check(label, at, list(dict.fromkeys(log["err"])))
            if self.a.shots and len(self.fails) > n:
                Path(self.a.shots).mkdir(parents=True, exist_ok=True)
                pg.screenshot(path=str(Path(self.a.shots) / ("%s-%d.png" % (re.sub(r"\W+", "_", label), w))), full_page=True)
            ctx.close()
        ctx, pg, log = self.open(url, self.a.widths[0], reduced=True)
        self.scroll(pg)
        self.check(label, "reduced motion", list(dict.fromkeys(log["err"])) + ["never fades in: '%s'" % s for s in pg.evaluate(UNSEEN)])
        ctx.close()


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("target")
    ap.add_argument("--widths", default="1280,400", type=lambda s: [int(x) for x in s.split(",")])
    ap.add_argument("--file", action="store_true", help="open pages as file:// instead of through a local server")
    ap.add_argument("--links", action="store_true", help="also check links to other sites")
    ap.add_argument("--shots", help="folder for a screenshot of each page and width that failed")
    ap.add_argument("--no-click", action="store_true")
    ap.add_argument("--max", type=int, default=80, help="most controls to press per page and width")
    ap.add_argument("--all", action="store_true", help="print every failure, not the first 40")
    a = ap.parse_args()
    if re.match(r"https?://", a.target): pages = [(a.target, urlparse(a.target).path.strip("/") or urlparse(a.target).netloc)]
    else:
        t = Path(a.target).resolve()
        files = sorted(t.glob("*.html")) if t.is_dir() else [t]
        if not files or not files[0].is_file(): print("No page found: %s" % t); return 2
        base = None if a.file else serve(files[0].parent)
        pages = [((f.as_uri() if a.file else base + f.name), f.name) for f in files]
    with sync_playwright() as p:
        b = p.chromium.launch(args=["--autoplay-policy=no-user-gesture-required", "--ignore-gpu-blocklist", "--use-angle=d3d11"])
        run = Run(b, a)
        for url, label in pages:
            try: run.page(url, label)
            except PWError as e: run.check(label, "run", ["QA stopped here: " + str(e).split("\n")[0][:200]])
        b.close()
    note = ", %d hidden or extra controls not pressed" % run.unclicked if run.unclicked else ""
    size = "%d page%s, %d checks and %d control presses at %s px%s" % (len(pages), "" if len(pages) == 1 else "s", run.count, run.pressed, "/".join(map(str, a.widths)), note)
    if not run.fails: print("PASS " + size); return 0
    print("FAIL %d (%s)" % (len(run.fails), size))
    items = list(run.fails.items())
    for (label, m), where in items if a.all else items[:40]: print("%s [%s] %s" % (label, ", ".join(where), m))
    if len(items) > 40 and not a.all: print("%d more, add --all" % (len(items) - 40))
    return 1


if __name__ == "__main__":
    try: sys.exit(main())
    except PWError as e: print("QA could not run: " + str(e).split("\n")[0]); sys.exit(2)
