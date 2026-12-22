# Loads index.html, injects a program, opens the Fitness library and expands diagram cards.
import pathlib
from playwright.sync_api import sync_playwright
src = pathlib.Path(__file__).resolve().parent.parent / "src"
errs = []
with sync_playwright() as p:
    b = p.chromium.launch(); pg = b.new_page(viewport={"width": 1280, "height": 900})
    pg.on("pageerror", lambda e: errs.append(str(e)))
    pg.goto((src / "index.html").as_uri()); pg.wait_for_timeout(500)
    res = pg.evaluate("""() => {
      const F = window.FitnessState;
      F.program = {library: {Core: [
        {name:'Dead bug', pattern:'Core', quality:'Stability', cues:'x', equipment:[]},
        {name:'Trap bar deadlift', pattern:'Hinge', quality:'Strength', cues:'y', equipment:['Trap bar']},
        {name:'Plain curl', pattern:'Pull', quality:'Strength', cues:'z', equipment:[]}]}, sessions: []};
      document.querySelector('#pane-fitness').hidden = false;
      document.querySelector('button[data-view="library"]').click();
      const cards = [...document.querySelectorAll('#fit-lib-list .lcard')];
      return {cards: cards.length, withDiagram: cards.filter(c => c.querySelector('.dg')).length,
              imgs: document.querySelectorAll('#fit-lib-list img.dgimg').length,
              overflowX: document.documentElement.scrollWidth > innerWidth};
    }""")
    print(res, "errors", errs)
    pg.evaluate("document.querySelectorAll('#fit-lib-list .lcard').forEach(c=>c.open=true)")
    pg.locator("#fit-lib-list").screenshot(path=str(pathlib.Path(__file__).parent / "shots" / "lib_diagrams.png"))
    for w in (1280, 400):
        pg.set_viewport_size({"width": w, "height": 900}); pg.wait_for_timeout(100)
        print(w, "sideways scroll:", pg.evaluate("document.documentElement.scrollWidth > innerWidth"))
    b.close()

# Session path: pick a session, click the Diagram button, check it toggles and survives a re-render.
with sync_playwright() as p:
    b = p.chromium.launch(); pg = b.new_page(viewport={"width": 1280, "height": 900})
    errs2 = []; pg.on("pageerror", lambda e: errs2.append(str(e)))
    pg.goto((src / "index.html").as_uri()); pg.wait_for_timeout(500)
    out = pg.evaluate("""() => {
      const F = window.FitnessState; const d = new Date(); const ymd = d.getFullYear()+'-'+String(d.getMonth()+1).padStart(2,'0')+'-'+String(d.getDate()).padStart(2,'0');
      F.program = {sessions:[{id:'L2', name:'Lower 2', exercises:[{name:'Trap bar deadlift', kind:'main', sets:2, reps:'3'},{name:'Dead bug', sets:2, reps:'8'},{name:'Plain curl', sets:1, reps:'8'}]}], library:{}};
      F.sel = ymd; F.pick[ymd] = 'L2';
      document.querySelector('#pane-fitness').hidden = false;
      window.Fitness._.render();
      return ymd;
    }""")
    n_btn = pg.locator("#fit-session .dgbtn").count()
    pg.locator("#fit-session .dgbtn").first.click()
    opened = pg.locator("#fit-session .dg").count()
    pg.locator("#fit-session .dgbtn").first.click()
    closed = pg.locator("#fit-session .dg").count()
    print("buttons", n_btn, "(expect 2) open->", opened, "(expect 1) closed->", closed, "(expect 0) errors", errs2)
    b.close()
