"""Clicks through My HQ in a headless browser, against the real core in a throwaway home.

    python qa/ui_qa.py <hq-dev.exe> [folder for screenshots]
    (build it first: cargo build --release --features dev-server --bin hq-dev)

Needs: pip install playwright, playwright install chromium. Makes no Claude calls.
"""
import json, os, pathlib, socket, subprocess, sys, tempfile, time, urllib.request
from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
EXE = pathlib.Path(sys.argv[1]).resolve()
OUT = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else ROOT / "qa" / "shots").resolve()
OUT.mkdir(parents=True, exist_ok=True)
T = pathlib.Path(tempfile.mkdtemp(prefix="myhq-qa-"))
H = T / "MyHQ"
(T / "code" / "hello-site").mkdir(parents=True)
(T / "code" / "hello-site" / "index.html").write_text("<h1>hi</h1>")
(T / "shared-tab").mkdir()
(T / "shared-tab" / "tab.json").write_text(json.dumps({"name": "Shared", "icon": "M4 4h16v16H4z", "description": "From a friend", "permissions": {"claude": True, "folders": [{"path": str(ROOT / "templates"), "write": False}, {"path": "~/AppData", "write": False}], "hosts": ["api.open-meteo.com"]}}))
(T / "shared-tab" / "index.html").write_text("""<!doctype html><h1>Shared</h1><pre id=o></pre><script>
const r={}; const done=()=>{o.textContent=JSON.stringify(r)};
(async()=>{
 try{ await fetch('/api/call',{method:'POST',body:'{}'}); r.api='REACHED' }catch(e){ r.api='blocked' }
 try{ await fetch('https://example.com'); r.net='REACHED' }catch(e){ r.net='blocked' }
 try{ parent.document.title; r.parent='REACHED' }catch(e){ r.parent='blocked' }
 try{ localStorage.x=1; r.store='REACHED' }catch(e){ r.store='blocked' }
 try{ r.files=(await hq.files.list(%s)).length+' files' }catch(e){ r.files='no: '+(e.message||e) }
 try{ await hq.files.list('~'); r.home='REACHED' }catch(e){ r.home='blocked' }
 try{ await hq.fetch('https://example.com'); r.host='REACHED' }catch(e){ r.host='blocked' }
 r.rtc=typeof RTCPeerConnection==='undefined'?'blocked':'REACHED';
 done(); })();
</script>""" % json.dumps(str(ROOT / "templates")))
fake = T / "tailscale.cmd"
fake.write_text('@"%s" "%s" %%*\n' % (sys.executable, ROOT / "qa" / "fake_tailscale.py"))
env = dict(os.environ, HQ_HOME=str(H), HQ_PROJECTS_DIR=str(T / "sessions"), CLAUDE_CONFIG_DIR=str(T / "claude"), NOTCH_DIR=str(T / "notch"), HQ_DEFAULT_CWD=str(H), HQ_TAILSCALE=str(fake), FAKE_TS_STATE=str(T / "ts.json"))
for d in ("sessions", "claude", "notch"): (T / d).mkdir()

def free_port():
    with socket.socket() as k: k.bind(("127.0.0.1", 0)); return k.getsockname()[1]
A, B = free_port(), free_port()
def serve(port, *more):
    p = subprocess.Popen([str(EXE), "--port", str(port), "--root", str(ROOT / "src"), "--config-dir", str(T / "cfg"), *more], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(50):
        if p.poll() is not None: raise SystemExit("hq-dev stopped at once")
        try: urllib.request.urlopen(f"http://127.0.0.1:{port}/icon.png", timeout=2); return p
        except urllib.error.HTTPError: return p
        except Exception: time.sleep(.2)
    raise SystemExit("hq-dev did not start")

ok = bad = 0
def check(what, cond, extra=""):
    global ok, bad
    if cond: ok += 1; print("  ok  ", what)
    else: bad += 1; print("  FAIL", what, extra)

errs = []
def watch(pg, tag):
    pg.on("pageerror", lambda e: "boom" in str(e) or errs.append(f"{tag}: {e}"))  # boom: the broken tab, on purpose
    def con(m):
        if m.type != "error": return
        # The shared test tab tries forbidden things on purpose.
        if "example.com" in m.text or "/api/call" in m.text or "example.com" in str(m.location) or ("/api/call" in str(m.location) and "/tabs/" in m.text): return
        errs.append(f"{tag}: {m.text} {m.location.get('url', '')}")
    pg.on("console", con)
    pg.on("response", lambda r: r.status >= 400 and errs.append(f"{tag}: {r.status} {r.url}"))

def noscroll(pg, what):
    pages = [pg] + [f for f in pg.frames if f != pg.main_frame and f.frame_element().is_visible()]
    for f in pages:
        w = f.evaluate("[document.documentElement.scrollWidth, innerWidth]")
        check(f"no sideways scroll: {what}{'' if f is pg else ' (tab)'} at {pg.viewport_size['width']}", w[0] <= w[1], w)

def frame(pg, tab):
    e = pg.wait_for_selector(f'#ct-frames iframe[data-tab="{tab}"]:not([hidden])', timeout=8000)
    f = e.content_frame(); f.wait_for_load_state(); return f
def nav(pg, pane): pg.evaluate("p => window.HQApp.showPane(p)", pane); pg.wait_for_timeout(500)

procs = []
try:
    procs.append(serve(A, "--phone-port", str(B)))
    with sync_playwright() as pw:
        b = pw.chromium.launch()
        pg = b.new_page(viewport={"width": 1280, "height": 800}); watch(pg, "wide")
        pg.goto(f"http://127.0.0.1:{A}/"); pg.wait_for_timeout(1500)
        # Never test somebody's real HQ by accident.
        home = pg.evaluate("HQ.call('ustabs.list')")["dir"]
        if pathlib.Path(home).resolve() != (H / "tabs").resolve(): raise SystemExit("not my test server: " + home)
        check("the first page greets a new computer", pg.is_visible("#intro")); pg.click("#intro-skip"); check("Skip closes it", pg.locator("#intro").count() == 0)
        pg.screenshot(path=OUT / "talk-1280.png")
        for p in ("talk", "projects", "fitness", "usage", "system"):
            pg.click(f'.nav[data-pane="{p}"]'); pg.wait_for_timeout(700)
            check(f"{p} opens", pg.is_visible(f"#pane-{p}")); noscroll(pg, p)
            pg.screenshot(path=OUT / f"{p}-1280.png")

        print("links and pictures in a reply")
        act = lambda p: pg.evaluate("p => HQ.fileAction(p).act", p)
        for p in (r"C:\Users\me\a.pdf", "C:/x/notes.md", "/home/me/a.png"): check(f"opens {p}", act(p) == "open", act(p))
        for p in ("C:/x/a.exe", "C:/x/a.pdf.exe", "C:/x/a.exe.", "C:/x/a.bat ", "C:/x/a.js", "C:/x/a.lnk", "C:/x/a.docm", "C:/x/folder"): check(f"only shows {p!r}", act(p) == "show", act(p))
        for p in ("//h/s/a.pdf", r"\\h\s\a.pdf", r"/\h\s\a.pdf", "C:/x/a.exe:b.pdf", "a.pdf", ""): check(f"refuses {p!r}", act(p) == "refuse", act(p))
        asked = []
        pg.route("https://pics.example.org/**", lambda r: (asked.append(r.request.url), r.fulfill(path=str(ROOT / "app-icon.png"), content_type="image/png")))
        nav(pg, "talk")
        pg.evaluate("t => { const d = document.createElement('div'); d.className = 'md'; d.id = 'qa-md'; d.innerHTML = Markdown.render(t); document.querySelector('#log').append(d); }",
                    r'![a <b>cat</b>](https://pics.example.org/c.png?x=1&y="2) ![n](//h/s/a.png) ![m](/\h\s\a.png) [u](//h/s/a.exe)')
        pg.wait_for_timeout(400)
        check("a web picture waits for a click and names its host", not asked and "pics.example.org" in pg.inner_text("#qa-md .md-load"), asked)
        check("no picture or link to another computer", pg.locator("#qa-md img, #qa-md a, #qa-md b").count() == 0, pg.inner_html("#qa-md"))
        pg.evaluate("document.querySelector('#qa-md').scrollIntoView()"); pg.screenshot(path=OUT / "picture-1280.png")
        # A hidden log (no chat open) still gets the click through the same handler.
        pg.evaluate("document.querySelector('#qa-md .md-load').click()"); pg.wait_for_timeout(500)
        pg.evaluate("document.querySelector('#qa-md img').loading = 'eager'"); pg.wait_for_timeout(300)
        check("a click loads it", len(asked) == 1 and pg.evaluate("document.querySelector('#qa-md img').naturalWidth") > 0, asked)
        pg.evaluate("document.querySelector('#qa-md').remove()")

        print("new tab, every starting point")
        pg.click("#btn-tab-add")
        pg.wait_for_selector(".ct-t"); check("5 starting points", pg.locator(".ct-t").count() == 5)
        pg.fill("#ct-n", "Books"); pg.fill("#ct-d", "Books I want to read, with a star rating and a status."); pg.locator(".ct-modal").screenshot(path=OUT / "new-tab-1280.png")
        pg.mouse.click(1200, 700); check("a click outside keeps what was typed", pg.locator(".ct-modal").count() == 1 and pg.input_value("#ct-n") == "Books")
        pg.fill("#ct-n", ""); pg.fill("#ct-d", "")
        pg.click("#ct-go"); check("asks for a name", "name" in pg.inner_text("#ct-err").lower())
        pg.keyboard.press("Escape"); check("Escape closes it", pg.locator(".ct-modal").count() == 0)
        for t in ("Blank", "Planner", "Study", "Board", "Tracker"):
            pg.click("#btn-tab-add"); pg.fill("#ct-n", "My " + t); pg.click(f'.ct-t[data-id="{t.lower()}"]'); pg.click("#ct-go")
            f = frame(pg, "my-" + t.lower())
            check(f"{t} made and shown", f.title() == "My " + t and pg.inner_text("#pane-ctab h1") == "My " + t, f.title())
            noscroll(pg, t)

        print("planner")
        nav(pg, "tab:my-planner"); f = frame(pg, "my-planner")
        today = f.evaluate("hq.day()")
        for text, due in (("Lab report", f.evaluate("hq.day(-1)")), ("Read chapter 4", today), ("Email the landlord", f.evaluate("hq.day(3)"))):
            f.fill("#add-task [name=text]", text); f.fill("#add-task [name=due]", due); f.click("#add-task button")
        for s, e, x in (("09:00", "10:30", "Deep work"), ("13:00", "14:00", "Gym"), ("16:00", "17:00", "Call home")):
            f.fill("#add-block [name=start]", s); f.fill("#add-block [name=end]", e); f.fill("#add-block [name=text]", x); f.click("#add-block button")
        for x in ("Sleep 8 h", "Walk"): f.fill("#add-habit input", x); f.click("#add-habit button")
        f.locator(".tick[aria-pressed=false]").first.click(); f.locator("#tasks input[type=checkbox]").nth(2).check()
        pg.wait_for_timeout(500); pg.screenshot(path=OUT / "tab-planner-1280.png"); noscroll(pg, "planner with data")
        d = json.loads((H / "tabs/my-planner/data/planner.json").read_text("utf-8"))
        check("planner saved to its folder", len(d["tasks"]) == 3 and len(d["blocks"]) == 3 and len(d["habits"]) == 2 and any(t["done"] for t in d["tasks"]), d)

        print("study"); nav(pg, "tab:my-study"); f = frame(pg, "my-study")
        f.fill("#add-exam [name=name]", "Final"); f.fill("#add-exam [name=date]", f.evaluate("hq.day(9)")); f.click("#add-exam button")
        for x in ("Integrals", "Series"): f.fill("#add-topic [name=name]", x); f.fill("#add-topic [name=course]", "Math"); f.click("#add-topic button")
        f.fill("#add-miss [name=what]", "Forgot +C"); f.fill("#add-miss [name=why]", "Write it first"); f.click("#add-miss button"); pg.wait_for_timeout(400)
        check("study shows them", all(x in f.inner_text("body") for x in ("Final", "Integrals", "Forgot +C"))); pg.screenshot(path=OUT / "tab-study-1280.png")
        f.get_by_text("Quiz me").nth(1).click() if f.get_by_text("Quiz me").count() > 1 else f.get_by_role("button", name="Quiz me").first.click()
        pg.wait_for_timeout(500); check("Quiz me types into Talk, unsent", pg.is_visible("#pane-talk") and len(pg.input_value("#input")) > 10)
        pg.fill("#input", "")

        print("board"); nav(pg, "tab:my-board"); f = frame(pg, "my-board")
        f.locator("#board button", has_text="Add").first.click(); f.fill("#card [name=title]", "First post"); f.fill("#card [name=checks]", "x idea\ndraft"); f.click("#card button.primary"); pg.wait_for_timeout(300)
        check("card added", "First post" in f.inner_text("#board"))
        f.click("#add-col"); f.fill("#col [name=name]", "Later"); f.click("#col button.primary"); pg.wait_for_timeout(300); check("column added", "later" in f.inner_text("#board").lower())
        pg.screenshot(path=OUT / "tab-board-1280.png"); noscroll(pg, "board")
        print("tracker"); nav(pg, "tab:my-tracker"); f = frame(pg, "my-tracker")
        f.click("#add"); f.fill("#item [name=name]", "Summer internship"); f.fill("#item [name=due]", f.evaluate("hq.day(5)")); f.fill("#item [name=link]", "https://example.org/job"); f.click("#item button.primary"); pg.wait_for_timeout(300)
        check("entry added", "Summer internship" in f.inner_text("#list")); pg.screenshot(path=OUT / "tab-tracker-1280.png")
        f.click("#edit-stages"); check("stages dialog opens", f.is_visible("#stages")); f.click("#stage-x")
        a = f.locator("a[href^='https://example.org']")
        if a.count():
            a.first.click(); pg.wait_for_timeout(300); check("link asks before opening", "example.org/job" in pg.inner_text("#ct-bars")); pg.click("#ct-bars >> text=Cancel")
        else: check("tracker shows the link", False)

        print("theme"); pg.evaluate("HQTheme.set('light')"); pg.wait_for_timeout(200); check("open tab follows the theme", f.evaluate("document.documentElement.dataset.theme") == "light"); pg.screenshot(path=OUT / "tab-tracker-light-1280.png"); pg.evaluate("HQTheme.set('dark')")

        print("reload when a file changes")
        p = H / "tabs/my-blank/index.html"; nav(pg, "tab:my-blank"); frame(pg, "my-blank"); time.sleep(.1)
        p.write_text("<!doctype html><title>x</title><h1>Changed</h1>", "utf-8"); pg.wait_for_timeout(3500)
        check("tab reloads by itself", frame(pg, "my-blank").inner_text("h1") == "Changed")
        p.write_text("<!doctype html><title>x</title><h1>Broken</h1><script>boom()</script>", "utf-8"); pg.wait_for_timeout(3500)
        t = pg.inner_text("#ct-bars"); check("a crash is shown with a fix button", "boom" in t and "Fix it with Claude" in t, t); pg.screenshot(path=OUT / "tab-crash-1280.png")
        pg.click("#ct-bars >> text=Dismiss"); check("dismiss works", "boom" not in pg.inner_text("#ct-bars"))

        print("a tab from someone else, permissions, sandbox")
        pg.click('.nav[data-pane="system"]'); pg.click("#btn-tabs-edit"); pg.fill("#ct-imp", str(T / "shared-tab")); pg.click(".ct-modal button:text-is('Add')"); pg.wait_for_timeout(700)
        pg.screenshot(path=OUT / "edit-tabs-1280.png"); pg.click(".ct-modal >> text=Done")
        nav(pg, "tab:shared"); f = frame(pg, "shared"); pg.wait_for_timeout(1500); r = json.loads(f.inner_text("#o"))
        check("sandbox blocks HQ, internet, parent, storage", all(r[k] == "blocked" for k in ("api", "net", "parent", "store", "rtc")), r)
        check("nothing granted yet", r["files"].startswith("no") and r["home"] == "blocked" and r["host"] == "blocked", r)
        t = pg.inner_text("#ct-bars"); check("asks for all three", "Claude" in t and "open-meteo" in t and "Read files" in t and "Refused" in t, t); pg.screenshot(path=OUT / "tab-permission-1280.png")
        pg.click("#ct-bars >> text=Allow"); pg.wait_for_timeout(2500); r = json.loads(frame(pg, "shared").inner_text("#o"))
        check("allowed folder readable, the rest still not", r["files"].endswith("files") and r["home"] == "blocked" and r["host"] == "blocked", r)
        pg.click("#ct-access"); pg.click("#ct-bars >> text=Take it away"); pg.wait_for_timeout(2500); check("taken away", json.loads(frame(pg, "shared").inner_text("#o"))["files"].startswith("no"))

        print("edit tabs"); pg.click('.nav[data-pane="system"]'); pg.click("#btn-tabs-edit"); rail = lambda: pg.evaluate("[...document.querySelectorAll('.rail .nav[data-pane]')].filter(b=>!b.hidden).map(b=>b.dataset.pane)")
        before = rail(); row = lambda i: pg.locator(f'.ct-row[data-pane="{i}"]')
        row("tab:my-planner").get_by_label("up").click(); pg.wait_for_timeout(400); after = rail(); check("move up", after.index("tab:my-planner") == before.index("tab:my-planner") - 1, after)
        row("fitness").locator("input[type=checkbox]").uncheck(); pg.wait_for_timeout(400); check("hide Fitness", "fitness" not in rail())
        n = row("tab:my-board").locator("input.field"); n.fill("Posts"); n.press("Tab"); pg.wait_for_timeout(900); check("rename", "Posts" in pg.inner_text(".rail"))
        row("tab:my-tracker").locator(".ct-del").click(); check("remove asks twice", "Really" in row("tab:my-tracker").inner_text()); row("tab:my-tracker").locator(".ct-del").click(); pg.wait_for_timeout(900)
        check("removed and kept in the trash", "tab:my-tracker" not in rail() and any((H / "tabs/.trash").iterdir()))
        pg.reload(); pg.wait_for_timeout(1500); check("the first page stays away after a reload", pg.locator("#intro").count() == 0); check("order and hidden survive a reload", "fitness" not in rail() and rail().index("tab:my-planner") == after.index("tab:my-planner") - 1, rail())
        pg.click('.nav[data-pane="system"]'); pg.click("#btn-tabs-edit"); row("fitness").locator("input[type=checkbox]").check(); pg.wait_for_timeout(400); pg.click(".ct-modal >> text=Done")

        print("palette"); pg.keyboard.press("Control+k"); pg.keyboard.type("planner"); pg.wait_for_timeout(300); pg.keyboard.press("Enter"); pg.wait_for_timeout(700); check("Ctrl+K opens a tab of your own", pg.evaluate("HQApp.all.pane") == "tab:my-planner")

        print("projects"); nav(pg, "projects")
        r = pg.evaluate("r => HQ.call('dev.add', {repo: r, name: 'Hello site'})", str(T / "code" / "hello-site")); nav(pg, "talk"); nav(pg, "projects"); pg.wait_for_timeout(900); check("code folder listed", "Hello site" in pg.inner_text("#pane-projects")); pg.screenshot(path=OUT / "projects-1280.png")

        print("fitness"); nav(pg, "fitness"); pg.wait_for_timeout(600); check("starter program shown", len(pg.inner_text("#pane-fitness")) > 200); pg.screenshot(path=OUT / "fitness-1280.png")

        print("phone pairing"); pg.click('.nav[data-pane="system"]'); pg.wait_for_selector("#ph-box >> text=Turn on phone access", timeout=15000)
        pg.click("#ph-box >> text=Turn on phone access"); pg.wait_for_selector("#ph-box >> text=Add a phone", timeout=15000); check("turns on", "my-pc.tail0000.ts.net" in pg.inner_text("#ph-box"))
        pg.click("#ph-box >> text=Add a phone"); pg.wait_for_selector(".ph-code"); check("QR shown", pg.evaluate("document.querySelector('.ph-qr img').naturalWidth") > 0)
        pg.locator("#ph-sec").scroll_into_view_if_needed(); pg.screenshot(path=OUT / "phone-pair-1280.png"); noscroll(pg, "pairing")
        code, link = pg.inner_text(".ph-code").replace(" ", ""), pg.inner_text(".ph-url")
        check("the link carries the code", code in link.replace("-", ""), link)
        ctx = b.new_context(viewport={"width": 400, "height": 800}, has_touch=True, is_mobile=True, device_scale_factor=2)
        ph = ctx.new_page(); ph.goto(f"http://127.0.0.1:{B}/pair?c=WRONG"); ph.click("button"); check("a wrong code is refused, and says so", "not right" in ph.inner_text("body"), ph.inner_text("body"))
        ph.goto(f"http://127.0.0.1:{B}/pair?" + link.split("?")[1]); ph.screenshot(path=OUT / "pair-page-400.png"); ph.click("button"); ph.wait_for_timeout(2500)
        check("no first page on a paired phone", ph.locator("#intro").count() == 0); check("the phone gets the whole HQ", ph.locator(".rail").count() == 1 and "Planner" in ph.inner_text(".rail"), ph.url)
        watch(ph, "phone")
        nav(ph, "tab:my-planner"); check("tabs work on the paired phone", "Read chapter 4" in frame(ph, "my-planner").inner_text("body"))
        nav(ph, "system"); check("a phone cannot manage phones", not ph.is_visible("#ph-sec")); check("a phone cannot change approvals or paths", ph.is_disabled("#approvals-mode") and ph.is_disabled("#btn-save-path")); ph.screenshot(path=OUT / "system-phone-400.png")
        for c in ("phone.pair", "config.set", "ustabs.grant"):
            r = ph.evaluate("c => HQ.call(c, {}).then(() => 'allowed', (e) => String(e && e.message || e))", c); check(f"{c} refused from a paired phone", "Only on the computer" in r, r)
        pg.wait_for_timeout(3500); check("the QR closes by itself once paired", pg.locator(".ph-code").count() == 0); check("phone listed", pg.locator(".ph-dev").count() == 1); pg.screenshot(path=OUT / "phone-paired-1280.png")
        pg.click(".ph-dev button"); pg.click(".ph-dev button"); pg.wait_for_timeout(1500); check("forgotten", pg.locator(".ph-dev").count() == 0)
        errs[:] = [e for e in errs if not (e.startswith("phone:") and "401" in e)]
        ctx2 = ctx.new_page(); r = ctx2.goto(f"http://127.0.0.1:{B}/"); check("a forgotten phone is out", r.status == 401); ctx.close()
        pg.click("#ph-box >> text=Turn off"); pg.wait_for_selector("#ph-box >> text=Turn on phone access", timeout=15000); check("turns off", json.loads((T / "ts.json").read_text()) == {})

        print("phone, 400 wide")
        m = b.new_page(viewport={"width": 400, "height": 800}, has_touch=True, is_mobile=True, device_scale_factor=2); watch(m, "narrow")
        m.goto(f"http://127.0.0.1:{A}/"); m.wait_for_timeout(1500); m.click("#intro-skip")
        for p in ("talk", "projects", "fitness", "usage", "system", "tab:my-planner", "tab:my-study", "tab:my-board", "tab:my-blank"):
            nav(m, p); m.wait_for_timeout(600); noscroll(m, p); m.screenshot(path=OUT / (p.replace("tab:my-", "tab-") + "-400.png"))
        nav(m, "system"); m.click("#btn-tabs-new"); m.wait_for_selector(".ct-t"); noscroll(m, "new tab"); m.screenshot(path=OUT / "new-tab-400.png"); m.keyboard.press("Escape")
        m.click("#btn-tabs-edit"); m.wait_for_timeout(500); noscroll(m, "edit tabs"); m.screenshot(path=OUT / "edit-tabs-400.png"); m.keyboard.press("Escape")

        print("two devices"); nav(pg, "tab:my-planner"); nav(m, "tab:my-planner"); f = frame(m, "my-planner"); f.fill("#add-task [name=text]", "Added on the phone"); f.click("#add-task button"); pg.wait_for_timeout(2500)
        check("a change on one shows up on the other", "Added on the phone" in frame(pg, "my-planner").inner_text("#tasks"))

        print("sign-in"); c = b.new_context(viewport={"width": 400, "height": 800}); s = c.new_page(); r = s.goto(f"http://127.0.0.1:{B}/"); check("a stranger gets the pairing page only", r.status == 401 and "Connect this phone" in s.inner_text("body"), r.status); 
        r = c.request.post(f"http://127.0.0.1:{B}/api/call", data={"cmd": "status", "args": {}}); check("no calls without pairing", r.status in (401, 403), r.status)
        b.close()
finally:
    for p in procs: p.kill()
check("zero console errors", not errs, "\n    " + "\n    ".join(errs[:20]))
print(f"\n{ok} ok, {bad} failed. Shots in {OUT}. Temp home: {T}")
sys.exit(bool(bad))
