"""Agents pane QA (2026-12-25): real UI in headless Chromium, real core (hq-dev).

    python qa/channels_qa.py <path to hq-dev.exe>           pretend agents only (fixtures/fake_acp.py)
    python qa/channels_qa.py <path to hq-dev.exe> --real    one real Copilot job (approve, deny) and one real Claude (haiku) turn

Own port, config, notch, vault and business folder. Exits 1 if any check failed.
"""
import json
import os
import pathlib
import shutil
import subprocess
import sys
import time
import urllib.request

from playwright.sync_api import sync_playwright

ROOT = pathlib.Path(__file__).resolve().parent.parent
REAL = "--real" in sys.argv
WORK = ROOT / "qa" / ("work-channels-real" if REAL else "work-channels")
SHOTS = ROOT / "qa" / "shots"
PORT = int(os.environ.get("HQ_QA_PORT", "1463" if REAL else "1462"))
URL = f"http://127.0.0.1:{PORT}/"
results, errors = [], []


def check(name, ok, detail=""):
    results.append((name, bool(ok)))
    print(("PASS " if ok else "FAIL ") + name + (f"  ({detail})" if detail else ""), flush=True)


def main():
    dev = pathlib.Path(sys.argv[1]).resolve()
    if WORK.exists():
        shutil.rmtree(WORK)
    vault, notch, cfg, biz, job = WORK / "vault", WORK / "notch", WORK / "config", WORK / "business", WORK / "job"
    for d in (vault, notch / "pending", cfg / "channels", biz, job):
        d.mkdir(parents=True)
    SHOTS.mkdir(parents=True, exist_ok=True)
    if not REAL:
        fake = f'"{sys.executable}" "{ROOT / "qa" / "fixtures" / "fake_acp.py"}"'
        (cfg / "channels" / "agents.json").write_text(json.dumps([
            {"id": "claude", "name": "Claude", "kind": "claude"},
            {"id": "copilot", "name": "Copilot", "kind": "acp", "command": fake + " {cap}", "cap": 20},
            {"id": "antigravity", "name": "Antigravity", "kind": "acp", "command": fake + " --signin", "setup": "Run agy once."},
            {"id": "opencode", "name": "OpenCode", "kind": "acp", "command": "no-such-program-here acp", "setup": "Install it."},
            {"id": "mailbox", "name": "Mailbox", "kind": "mailbox", "url": "https://example.com/", "prompt": "{text}"},
        ]), encoding="utf-8")
    env = dict(os.environ, NOTCH_DIR=str(notch), HQ_DEFAULT_CWD=str(vault), HQ_BUSINESS_DIR=str(biz))
    srv = subprocess.Popen([str(dev), "--port", str(PORT), "--root", str(ROOT / "src"), "--config-dir", str(cfg)],
                           env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, creationflags=0x08000000)
    try:
        time.sleep(1.0)
        with sync_playwright() as p:
            b = p.chromium.launch()
            try:
                page = opened(b, 1280, 800)
                (real if REAL else fakes)(b, page, cfg, job)
            finally:
                b.close()
    except Exception as e:  # noqa: BLE001  a crash is a failed check, with the rest still reported
        check("the run finished", False, f"{type(e).__name__}: {str(e)[:600]}")
    finally:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(srv.pid)], capture_output=True)
    check("zero console errors", not errors, "; ".join(errors)[:400])
    failed = [n for n, ok in results if not ok]
    print(f"\n{len(results) - len(failed)}/{len(results)} passed" + ("  FAILED: " + "; ".join(failed) if failed else ""))
    sys.exit(1 if failed else 0)


def opened(b, w, h):
    # bypass_csp: wait_for_function evaluates strings, which the page CSP (script-src self) refuses.
    ctx = b.new_context(viewport={"width": w, "height": h}, bypass_csp=True)
    ctx.add_init_script("try { localStorage.setItem('hq.intro', '1'); } catch (e) {}")  # skip the first-run page
    page = ctx.new_page()
    page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(URL)
    page.wait_for_function("window.HQApp && HQApp.all.ready", timeout=20000)
    page.click('.nav[data-pane="agents"]')
    page.wait_for_selector("#ch-side .sess", state="attached")
    return page


def pick(page, ch):
    page.click(f'#ch-side .sess[data-channel="{ch}"]')
    page.wait_for_function("(c) => document.querySelector(`#ch-side .sess.on`).dataset.channel === c", arg=ch)


def say(page, text):
    page.fill("#ch-in", text)
    page.press("#ch-in", "Escape") if page.is_visible("#ch-pop") else None
    page.press("#ch-in", "Enter")


def has(page, text, sel="#ch-items", t=8000):
    try:
        page.wait_for_function("([s, t]) => document.querySelector(s).innerText.includes(t)", arg=[sel, text], timeout=t)
        return True
    except Exception:  # noqa: BLE001
        return False


def until(page, js, t=8000):
    """Polls a promise. wait_for_function takes the promise itself for a yes."""
    end = time.time() + t / 1000
    while not page.evaluate(js):
        if time.time() > end:
            raise TimeoutError(js)
        page.wait_for_timeout(100)


def quiet(page, t=8000):
    until(page, "HQ.call('chan.list').then(d => d.channels.every(c => !c.busy.length && !c.waiting.length))", t)
    page.wait_for_timeout(300)


def flat(page):
    return page.evaluate("document.documentElement.scrollWidth - innerWidth")


def fakes(b, page, cfg, job):
    # ---- first look
    names = page.eval_on_selector_all("#ch-side .sess", "e => e.map(x => x.dataset.channel)")
    check("Everything is first, then the three channels", names == ["all", "build", "ideas", "writing"], str(names))
    page.wait_for_function("document.querySelector('[data-agent=antigravity] .ch-st').textContent === 'Sign in needed'", timeout=8000)
    page.wait_for_function("document.querySelector('[data-agent=copilot] .ch-st').textContent === '20 credits a job'", timeout=8000)
    st = page.eval_on_selector_all("#ch-side .ch-agent", "e => e.map(x => x.querySelector('.ch-st').textContent)")
    check("agents say how they are connected", st[1:] == ["20 credits a job", "Sign in needed", "Not installed", "Not connected"], str(st))
    check("Everything lists the other channels", page.locator("#ch-over .ch-row").count() == 3)

    # ---- the @ picker, and a plain answer
    page.click('#ch-over .ch-row[data-channel="build"]')
    check("a channel row opens that channel", page.inner_text("#ch-name") == "Build")
    page.click("#ch-in")
    page.keyboard.type("@co")
    check("typing @ offers the agents of the channel", page.is_visible("#ch-pop") and page.locator("#ch-pop button").count() == 1)
    page.keyboard.press("Enter")
    check("Enter picks one", page.input_value("#ch-in") == "@Copilot ", repr(page.input_value("#ch-in")))
    page.keyboard.type("say hello")
    page.keyboard.press("Enter")
    check("the agent answers in the channel", has(page, "Hello from the pretend agent."))
    check("its name is on the reply", page.inner_text("#ch-items .msg.assistant .ch-by") == "Copilot")
    check("the box is empty after sending", page.input_value("#ch-in") == "")
    quiet(page)

    # ---- approve and deny, in a real folder
    page.click("#ch-set")
    page.fill("#ch-f-folder", str(job))
    page.click("#ch-box .pill.accent")
    page.wait_for_selector("#ch-modal", state="hidden")
    check("changing the folder starts a new job", has(page, "Folder changed, new job"))
    say(page, "@Copilot write the file")
    page.wait_for_selector("#ch-cards .card")
    check("a request becomes a card", "echo hi > made.txt" in page.inner_text("#ch-cards .card"))
    check("no lasting yes when the agent offers none", page.locator("#ch-cards .card .pill").count() == 2)
    check("nothing ran before the answer", not (job / "made.txt").exists())
    check("the rail shows something needs him", page.get_attribute('.nav[data-pane="agents"]', "data-live") == "wait")
    page.screenshot(path=str(SHOTS / "channels-card-1280.png"))
    pick(page, "all")
    page.wait_for_selector("#ch-cards .card")
    check("Everything shows the card, and from where", "Copilot in Build" in page.inner_text("#ch-cards .card") and "1 thing needs you" in page.inner_text("#ch-sub"))
    page.screenshot(path=str(SHOTS / "channels-everything-1280.png"))
    page.click("#ch-cards .card .pill.no")
    page.wait_for_selector("#ch-cards .card", state="detached")
    pick(page, "build")
    check("no means no", has(page, "Left it alone.") and not (job / "made.txt").exists())
    check("the answer is on record", has(page, "You said no"))
    say(page, "@Copilot write it again")
    page.click("#ch-cards .card .pill.ok")
    check("yes lets it run", has(page, "Made it.") and (job / "made.txt").exists())
    quiet(page)
    say(page, "@Copilot twice")
    page.click('#ch-cards .card .pill:has-text("Allow for this job")')
    check("the lasting yes shows only when offered, and works", has(page, "First pick was a."))
    page.click("#ch-items .tool >> nth=0")
    check("a step opens to its details", page.locator("#ch-items .tool-detail").count() == 1)
    quiet(page)

    # ---- stop, leave a draft, die
    say(page, "@Copilot slow one")
    has(page, "Starting the long job.", "#ch-live")
    check("a reply shows while it is written", "Starting the long job." in page.inner_text("#ch-live"))
    page.wait_for_function("document.querySelector('#ch-send').dataset.mode === 'stop'")
    page.press("#ch-in", "Escape")
    check("Esc stops the agent", has(page, "Copilot stopped."))
    quiet(page)
    page.fill("#ch-in", "half a thought")
    pick(page, "writing")
    check("a draft stays with its channel", page.input_value("#ch-in") == "")
    pick(page, "build")
    check("and is there when he comes back", page.input_value("#ch-in") == "half a thought")
    say(page, "@Copilot die")
    check("an agent that crashes says why", has(page, "the pretend agent fell over"))
    quiet(page)
    say(page, "@Copilot hello again")
    page.wait_for_function("[...document.querySelectorAll('#ch-items .msg.assistant')].filter(m => m.innerText.includes('Hello from')).length === 2", timeout=8000)
    check("the next message starts it again", True)
    quiet(page)

    # ---- agents that can't answer
    say(page, "@Antigravity hello")
    check("a signed out agent says how to sign in", has(page, "needs you to sign in. Run agy once.", t=8000), page.inner_text("#ch-items")[-160:])
    quiet(page)
    say(page, "@OpenCode hello")
    page.wait_for_function("document.querySelector('#ch-hint').classList.contains('bad')")
    check("an agent that is not in the channel is refused, words kept", "not in this channel" in page.inner_text("#ch-hint") and page.input_value("#ch-in") == "@OpenCode hello")
    page.fill("#ch-in", "")

    # ---- shared context reaches every channel, and only what he wrote
    page.click("#ch-share")
    page.fill("#ch-f-shared", "The laptop is called Alpha.")
    page.click("#ch-box .pill.accent")
    page.wait_for_selector("#ch-modal", state="hidden")
    pick(page, "writing")
    say(page, "@Copilot show the context")
    check("a channel gets the shared context", has(page, "The laptop is called Alpha."))
    check("and knows where it is", "\"Writing\" channel in HQ" in page.inner_text("#ch-items"))
    check("but not what other channels said", "write the file" not in page.inner_text("#ch-items"))
    quiet(page)
    pick(page, "all")
    say(page, "@Copilot show the context")
    check("Everything also gets the other channels", has(page, "@Copilot write the file") or has(page, "Copilot stopped", t=500) or "# Build" in page.inner_text("#ch-items"))
    quiet(page)

    # ---- channels: add, refuse a bad one, rename, delete
    page.click('.ch-grp button:has-text("Add")')
    page.fill("#ch-f-name", "build")
    page.click("#ch-box .pill.accent")
    page.wait_for_function("document.querySelector('#ch-box .err').textContent")
    check("two channels can't share a name", "already a channel" in page.inner_text("#ch-box .err"))
    page.fill("#ch-f-name", "Lab spot")
    page.fill("#ch-f-folder", str(pathlib.Path.home()))
    page.click("#ch-box .pill.accent")
    page.wait_for_function("!/already/.test(document.querySelector('#ch-box .err').textContent) && document.querySelector('#ch-box .err').textContent")
    check("the home folder is refused", page.is_visible("#ch-modal"), page.inner_text("#ch-box .err"))
    page.fill("#ch-f-folder", "")
    page.click("#ch-box .pill.accent")
    page.wait_for_selector("#ch-modal", state="hidden")
    check("a new channel opens", page.inner_text("#ch-name") == "Lab spot" and has(page, "Nothing here yet", "#ch-over"))
    page.click("#ch-set")
    page.fill("#ch-f-name", "Research")
    page.click("#ch-box .pill.accent")
    page.wait_for_selector("#ch-modal", state="hidden")
    check("rename", page.inner_text("#ch-name") == "Research" and "Research" in page.inner_text("#ch-side"))
    page.click("#ch-who")
    page.click('#ch-pop button:has-text("Copilot")')
    page.wait_for_function("document.querySelector('#ch-who').textContent === 'Copilot answers'")
    say(page, "no name in this one")
    check("the chosen default answers", has(page, "Hello from the pretend agent."))
    quiet(page)
    page.click("#ch-new")
    check("New job draws a line and keeps the past", has(page, "New job") and "Hello from" in page.inner_text("#ch-items"))
    page.click("#ch-set")
    page.screenshot(path=str(SHOTS / "channels-settings-1280.png"))
    page.click('#ch-box button:has-text("Delete")')
    check("delete asks first", page.locator('#ch-side .sess[data-channel="lab-spot"]').count() == 1)
    page.click('#ch-box button:has-text("Delete Research?")')
    page.wait_for_selector('#ch-side .sess[data-channel="lab-spot"]', state="detached")
    kept = list((cfg / "channels" / "deleted").glob("lab-spot-*.jsonl"))
    check("deleting leaves him on Everything and keeps the log on disk", page.inner_text("#ch-name") == "Everything" and len(kept) == 1)
    page.click("#ch-set")
    check("Everything can't be renamed or deleted", page.locator("#ch-f-name").count() == 0 and page.locator('#ch-box button:has-text("Delete")').count() == 0)
    page.keyboard.press("Escape")
    check("Esc closes a dialog", not page.is_visible("#ch-modal"))

    # ---- agents: add with a command, edit, remove
    page.click('.ch-grp button:has-text("Manage")')
    page.screenshot(path=str(SHOTS / "channels-agents-1280.png"))
    page.click('#ch-box button:has-text("Add agent")')
    page.fill("#ch-f-name", "Robo")
    page.fill("#ch-f-command", f'"{sys.executable}" "{ROOT / "qa" / "fixtures" / "fake_acp.py"}"')
    page.click("#ch-box .pill.accent")
    page.wait_for_selector('#ch-box [data-agent="robo"]')
    check("an agent is added with one command and checked", "Connected" in page.inner_text('#ch-box [data-agent="robo"]'))
    page.click('#ch-box [data-agent="copilot"] button:has-text("Edit")')
    page.fill("#ch-f-credits-one-job-may-use", "15")
    page.click("#ch-box .pill.accent")
    page.wait_for_selector('#ch-box [data-agent="copilot"]')
    check("the credit cap can be changed", "15 credits a job" in page.inner_text('#ch-box [data-agent="copilot"]'))
    page.click('#ch-box [data-agent="robo"] button:has-text("Remove")')
    page.click('#ch-box [data-agent="robo"] button:has-text("Remove Robo?")')
    page.wait_for_selector('#ch-box [data-agent="robo"]', state="detached")
    check("and removed", page.locator('#ch-side [data-agent="robo"]').count() == 0)
    page.click('#ch-box button:has-text("Done")')

    # ---- it stays out of Talk, survives a reload, fits a phone width
    page.click('.nav[data-pane="talk"]')
    check("Talk has no channel tabs", page.evaluate("HQApp.all.tabs.every(t => !String(t.conv).startsWith('ch:'))"))
    body = json.dumps({"cmd": "chan.answer", "args": {"conv": "ch:build:copilot:1", "request_id": "x", "decision": "allow"}}).encode()
    r = json.load(urllib.request.urlopen(urllib.request.Request(URL + "api/call", body, {"Content-Type": "application/json"})))
    check("an answer to a request that does not exist is refused", r["ok"] is False, str(r.get("error")))
    page.reload()
    page.wait_for_function("window.HQApp && HQApp.all.ready", timeout=20000)
    page.click('.nav[data-pane="agents"]')
    pick(page, "build")
    check("the conversation survives a reload", has(page, "Made it."))
    check("nothing scrolls sideways at 1280", flat(page) <= 0)
    page.screenshot(path=str(SHOTS / "channels-build-1280.png"))
    page.close()

    ph = opened(b, 400, 800)
    check("nothing scrolls sideways at 400", flat(ph) <= 0)
    ph.screenshot(path=str(SHOTS / "channels-build-400.png"))
    ph.click("#ch-menu")
    ph.wait_for_timeout(400)
    ph.screenshot(path=str(SHOTS / "channels-drawer-400.png"))
    pick(ph, "all")
    ph.wait_for_timeout(400)
    check("picking a channel closes the drawer", not ph.evaluate("document.querySelector('#ch-aside').classList.contains('open')"))
    ph.screenshot(path=str(SHOTS / "channels-everything-400.png"))
    for sel in ("#ch-set", "#ch-share", "#ch-new"):
        r = ph.locator(sel).bounding_box()
        check(f"{sel} is on screen at 400", r is None or (r["x"] >= 0 and r["x"] + r["width"] <= 400), str(r))
    check("the channel name is readable at 400", ph.evaluate("(() => { const n = document.querySelector('#ch-name'), a = n.getBoundingClientRect(), b = document.querySelector('#ch-set').getBoundingClientRect(); return n.scrollWidth <= n.clientWidth && (a.bottom <= b.top || a.right <= b.left); })()"))
    ph.click("#ch-set")
    check("the settings fit at 400", flat(ph) <= 0 and ph.locator("#ch-box").bounding_box()["width"] <= 400)
    ph.screenshot(path=str(SHOTS / "channels-settings-400.png"))
    ph.close()


def real(b, page, cfg, job):
    page.evaluate("HQ.call('config.set', {patch: {approvals: 'auto', model: 'haiku'}})")
    until(page, "HQ.call('chan.list').then(d => d.agents.filter(a => ['copilot','antigravity'].includes(a.id)).every(a => a.state !== 'new'))", 120000)
    print("agents:", page.evaluate("HQ.call('chan.list').then(d => d.agents.map(a => a.name + ': ' + a.label + (a.problem ? ' (' + a.problem.slice(0, 160) + ')' : '')))"))
    check("the real Copilot connects", page.evaluate("HQ.call('chan.list').then(d => d.agents.find(a => a.id === 'copilot').state)") == "ok")
    pick(page, "build")
    page.click("#ch-set")
    page.fill("#ch-f-folder", str(job))
    page.click("#ch-box .pill.accent")
    page.wait_for_selector("#ch-modal", state="hidden")
    for word, cls, there in (("deny", ".pill.no", False), ("approve", ".pill.ok", True)):
        say(page, f"@Copilot Create a file named {word}.txt in this folder containing the word hello. Do nothing else. If you are refused, stop and do not try another way.")
        page.wait_for_selector("#ch-cards .card", timeout=120000)
        page.screenshot(path=str(SHOTS / f"channels-real-{word}-1280.png"))
        print(word, "card:", page.inner_text("#ch-cards .card").replace("\n", " | ")[:300])
        page.click("#ch-cards .card " + cls)
        for _ in range(4):  # it may ask for a second step: same answer
            try:
                page.wait_for_selector("#ch-cards .card", timeout=12000)
                page.click("#ch-cards .card " + cls)
            except Exception:  # noqa: BLE001
                break
        quiet(page, 120000)
        check(f"real Copilot, {word}", (job / f"{word}.txt").exists() is there, str([x.name for x in job.iterdir()]))
    pick(page, "all")
    say(page, "In one sentence: which file did Copilot create in Build?")
    ok = has(page, "approve.txt", t=120000)
    check("real Claude in Everything knows what Copilot did in Build", ok, page.inner_text("#ch-items")[-300:])
    quiet(page, 60000)
    page.screenshot(path=str(SHOTS / "channels-real-everything-1280.png"))
    print((cfg / "channels" / "logs" / "build.jsonl").read_text(encoding="utf-8")[-1800:])


main()
