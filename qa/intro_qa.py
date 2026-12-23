"""The first page ("What could you hand off?"), at computer and phone size, dark and light.

    python qa/intro_qa.py <hq-dev.exe> [folder for screenshots] [1280-dark | 1280-light | 400-dark | 400-light]

Without the last word it does all four, one after the other. Each run has its own server and home,
so the four can also run at the same time.

Same needs as ui_qa.py. Makes no Claude calls: "Try this one" only fills a box in.
"""
import os, pathlib, socket, subprocess, sys, tempfile, time, urllib.error, urllib.request
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else ROOT / "qa" / "shots").resolve(); OUT.mkdir(parents=True, exist_ok=True)
T = pathlib.Path(tempfile.mkdtemp(prefix="myhq-intro-"))
for d in ("sessions", "claude", "notch", "MyHQ"): (T / d).mkdir()
env = dict(os.environ, HQ_HOME=str(T / "MyHQ"), HQ_PROJECTS_DIR=str(T / "sessions"), CLAUDE_CONFIG_DIR=str(T / "claude"), NOTCH_DIR=str(T / "notch"), HQ_DEFAULT_CWD=str(T / "MyHQ"))
with socket.socket() as k: k.bind(("127.0.0.1", 0)); PORT = k.getsockname()[1]
URL = f"http://127.0.0.1:{PORT}/"
ok, bad, errs, sent = 0, 0, [], []
def check(what, cond, extra=""):
    global ok, bad
    if cond: ok += 1; print("  ok  ", what)
    else: bad += 1; print("  FAIL", what, extra)

ONLY = sys.argv[3] if len(sys.argv) > 3 else ""
IDS = ["notes", "tab", "folder", "fitness", "phone"]
srv = subprocess.Popen([str(pathlib.Path(sys.argv[1]).resolve()), "--port", str(PORT), "--root", str(ROOT / "src"), "--config-dir", str(T / "cfg")], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    for _ in range(50):
        try: urllib.request.urlopen(URL + "icon.png", timeout=2); break
        except urllib.error.HTTPError: break
        except Exception: time.sleep(.2)
    with sync_playwright() as pw:
        b = pw.chromium.launch()
        for w in (1280, 400):
            for theme in ("dark", "light"):
                tag = f"{w}-{theme}"
                if ONLY and ONLY != tag: continue
                print(tag)
                ctx = b.new_context(viewport={"width": w, "height": 800}, has_touch=w == 400, is_mobile=w == 400)
                pg = ctx.new_page(); calls = []
                pg.on("pageerror", lambda e, t=tag: errs.append(f"{t}: {e}"))
                pg.on("console", lambda m, t=tag: m.type == "error" and errs.append(f"{t}: {m.text}"))
                pg.on("request", lambda r: r.method == "POST" and calls.append(r))
                open_ = {}
                pg.on("request", lambda r, o=open_: o.update({id(r): r.url})); pg.on("requestfinished", lambda r, o=open_: o.pop(id(r), 0)); pg.on("requestfailed", lambda r, o=open_: o.pop(id(r), 0))
                try: pg.goto(URL, wait_until="domcontentloaded", timeout=15000)
                except Exception: print("  STUCK on", list(open_.values()), "server", srv.poll()); raise
                pg.wait_for_selector("#intro"); pg.wait_for_timeout(900)
                home = pg.evaluate("HQ.call('ustabs.list')")["dir"]
                if pathlib.Path(home).resolve() != (T / "MyHQ" / "tabs").resolve(): raise SystemExit("not my test server: " + home)
                pg.evaluate("t => HQTheme.set(t)", theme)
                check("opens by itself, first line picked and focused", pg.evaluate("document.activeElement.id") == "intro-notes" and pg.get_attribute("#intro-notes", "aria-selected") == "true", pg.evaluate("document.activeElement.id"))
                check("five lines", pg.evaluate("[...document.querySelectorAll('.in-item')].map(e => e.dataset.id)") == IDS)
                texts = set()
                for i in IDS:
                    pg.click("#intro-" + i); texts.add(pg.inner_text("#intro-view"))
                    s = pg.evaluate("[document.documentElement.scrollWidth, innerWidth, document.querySelector('.in-right').scrollWidth - document.querySelector('.in-right').clientWidth]")
                    check(f"{i}: no sideways scroll", s[0] <= s[1] and s[2] <= 0, s)
                    r = pg.evaluate("[...document.querySelectorAll('#intro button')].map(e => { const r = e.getBoundingClientRect(); return [e.id, r.top >= 0 && r.bottom <= innerHeight && r.right <= innerWidth, r.height] })")
                    check(f"{i}: every button on screen and thumb size", all(x[1] and x[2] >= 44 for x in r), r)
                    pg.screenshot(path=OUT / f"intro-{i}-{w}-{theme}.png")
                check("each line shows its own example", len(texts) == 5)
                pg.focus("#intro-phone"); pg.keyboard.press("ArrowDown"); check("arrow keys move and wrap", pg.evaluate("document.activeElement.id") == "intro-notes")
                n = pg.evaluate("HQApp.all.tabs.length"); pg.keyboard.press("Control+k"); pg.keyboard.press("Control+1"); pg.keyboard.press("Control+t")
                check("HQ's shortcuts wait", pg.evaluate("HQApp.all.tabs.length") == n and pg.locator(".pal:visible").count() == 0)
                for _ in range(12): pg.keyboard.press("Tab")
                check("Tab never reaches the page behind", pg.evaluate("!document.activeElement.closest('#app')"))
                pg.keyboard.press("Escape"); check("Escape closes it, the message box is ready", pg.locator("#intro").count() == 0 and pg.evaluate("document.activeElement.id") == "input", pg.evaluate("document.activeElement.id"))
                pg.reload(); pg.wait_for_timeout(1000); check("not shown twice", pg.locator("#intro").count() == 0)
                def again():
                    pg.click('.nav[data-pane="system"]'); pg.click("#btn-intro")
                again(); check("System opens it again, with Close", pg.inner_text("#intro-skip") == "Close")
                pg.click("#intro-skip"); check("focus goes back to the button", pg.evaluate("document.activeElement.id") == "btn-intro")
                def tryit(i): again(); pg.click("#intro-" + i); pg.click("#intro-go"); pg.wait_for_timeout(500); return pg.locator("#intro").count() == 0
                check("notes: waits in Talk", tryit("notes") and pg.is_visible("#pane-talk") and "study guide" in pg.input_value("#input")); pg.fill("#input", "")
                check("folder: waits in Talk", tryit("folder") and "until I say yes" in pg.input_value("#input")); pg.fill("#input", "")
                check("tab: New tab filled in", tryit("tab") and pg.input_value("#ct-n") == "Books" and "rating" in pg.input_value("#ct-d") and "Claude builds it" in pg.inner_text(".ct-modal")); pg.keyboard.press("Escape")
                pg.click("#btn-tabs-new" if pg.is_visible("#btn-tabs-new") else "#btn-tab-add"); check("a plain New tab is still empty", pg.input_value("#ct-n") == "" and pg.input_value("#ct-d") == ""); pg.keyboard.press("Escape")
                check("fitness: opens", tryit("fitness") and pg.is_visible("#pane-fitness"))
                check("phone: opens at its setup", tryit("phone") and pg.is_visible("#pane-system"))
                sent += [c.post_data for c in calls if "talk.send" in (c.post_data or "")]
                check("the calls were watched", len(calls) > 3, len(calls))
                ctx.close()
        # Hidden Fitness means no Fitness line.
        pg = b.new_page(); pg.goto(URL); pg.wait_for_selector("#intro"); pg.wait_for_timeout(600); pg.keyboard.press("Escape")
        pg.evaluate("HQ.call('ustabs.layout', {order: [], hidden: ['fitness']}).then(() => CustomTabs.refresh())"); pg.wait_for_timeout(500); pg.evaluate("Intro.open()")
        check("no Fitness line when that tab is hidden", pg.locator(".in-item").count() == 4 and pg.locator("#intro-fitness").count() == 0)
        b.close()
finally: srv.kill()
check("nothing was sent to Claude", not sent, sent)
check("zero console errors", not errs, "\n    " + "\n    ".join(errs[:20]))
print(f"\n{ok} ok, {bad} failed. Shots in {OUT}")
sys.exit(bool(bad))
