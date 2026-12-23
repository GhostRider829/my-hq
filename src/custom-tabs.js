// Your own tabs. Each one is a folder with an index.html that runs in a sandboxed frame: no
// network, no access to HQ or your files. Everything it wants goes through a message to this
// file, which passes on a short list of calls, always with the id of the tab that sent it (the
// frame decides nothing about who it is). The Rust side (ustabs.rs) then checks what you
// approved for that tab.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const ME = Math.random().toString(36).slice(2); // tells our own saves from another device's
  const KEEP = 4; // tabs kept running in the background
  const S = { tabs: [], layout: { order: [], hidden: [] }, templates: [], dir: "", open: "", err: "", loaded: false, frames: new Map(), later: new Set(), access: false, crash: {} };
  window.CustomTabsState = S; // QA reads this

  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
  const btn = (cls, text, f, title) => { const b = el("button", cls, text); b.type = "button"; if (title) b.title = title; b.addEventListener("click", f); return b; };
  const msgOf = (e) => String((e && e.message) || e);
  const byId = (id) => S.tabs.find((t) => t.id === id);
  const app = () => window.HQApp;
  const BUILT = [["projects", "Projects"], ["fitness", "Fitness"]]; // can be moved, like your own
  const OPTIONAL = BUILT.concat([["usage", "Usage"]]);              // can be hidden
  const hidden = (pane) => S.layout.hidden.includes(pane) || (window.Profiles && window.Profiles.allows && !window.Profiles.allows(pane));

  // ---------------------------------------------------------------- the rail
  function order() {
    const all = BUILT.map((b) => b[0]).concat(S.tabs.map((t) => "tab:" + t.id));
    const known = S.layout.order.filter((x) => all.includes(x));
    return known.concat(all.filter((x) => !known.includes(x)));
  }
  const NS = "http://www.w3.org/2000/svg";
  function icon(d) {
    const s = document.createElementNS(NS, "svg");
    s.setAttribute("viewBox", "0 0 24 24");
    const p = document.createElementNS(NS, "path");
    p.setAttribute("d", d || "M5 5h14v14H5zM5 10h14");
    s.appendChild(p);
    return s;
  }
  function paintRail() {
    const rail = document.querySelector(".rail"), add = $("btn-tab-add");
    if (!rail || !add) return;
    const want = order();
    rail.querySelectorAll('.nav[data-pane^="tab:"]').forEach((b) => { if (!want.includes(b.dataset.pane)) b.remove(); });
    for (const pane of want) {
      let b = rail.querySelector('.nav[data-pane="' + CSS.escape(pane) + '"]');
      if (/^tab:/.test(pane)) {
        const t = byId(pane.slice(4));
        if (!b) { b = el("button", "nav"); b.type = "button"; b.dataset.pane = pane; }
        const key = t.name + "\n" + t.icon + "\n" + t.description;
        if (b.dataset.key !== key) {
          b.dataset.key = key;
          b.replaceChildren(icon(t.icon), el("span", "", t.name));
          b.title = t.description ? t.name + ": " + t.description : t.name;
        }
        const wants = !t.approved || t.error;
        if (wants) b.dataset.live = t.error ? "bad" : "wait"; else delete b.dataset.live;
        b.classList.toggle("on", !!app() && app().all.pane === pane);
      }
      if (b.nextElementSibling !== add || b.parentNode !== rail) rail.insertBefore(b, add);
    }
    rail.querySelectorAll(".nav[data-pane]").forEach((b) => { b.hidden = hidden(b.dataset.pane); });
    const cur = app() && app().all.pane;
    if (cur && cur !== "talk" && hidden(cur)) app().showPane("talk");
  }

  // ---------------------------------------------------------------- reading the list
  let reading = null;
  function refresh() {
    if (!reading) reading = (async () => {
      try {
        const r = await HQ.call("ustabs.list");
        S.tabs = r.tabs; S.layout = r.layout; S.templates = r.templates; S.dir = r.dir; S.err = ""; S.loaded = true;
      } catch (e) { S.err = msgOf(e); }
      for (const [id, f] of S.frames) if (!byId(id)) { f.el.remove(); S.frames.delete(id); }
      paintRail();
      if (S.open) paint();
    })().finally(() => { reading = null; });
    return reading;
  }

  // ---------------------------------------------------------------- the pane
  function build() {
    const s = el("section", "pane ctab");
    s.id = "pane-ctab"; s.hidden = true;
    const head = el("header", "ct-head");
    const hl = el("div", "ct-hl");
    hl.append(el("h1", "", ""), el("div", "ct-sub", ""));
    head.append(hl);
    const acts = el("div", "ct-acts");
    const access = btn("pill", "Access", () => { S.access = !S.access; paint(); }, "What this tab may use");
    access.id = "ct-access";
    const change = btn("pill", "Change it", () => change_(), "Tell Claude what to change in this tab");
    change.id = "ct-change";
    const more = btn("pill ghost", "Reload", () => load(S.open, true), "Start this tab again");
    more.id = "ct-reload";
    acts.append(more, access, change);
    head.append(acts);
    const bars = el("div", "ct-bars"); bars.id = "ct-bars";
    const box = el("div", "ct-frames"); box.id = "ct-frames";
    s.append(head, bars, box);
    document.querySelector("main").appendChild(s);
    $("btn-tab-add").addEventListener("click", create);
    $("btn-tabs-new").addEventListener("click", create);
    $("btn-tabs-edit").addEventListener("click", edit);
  }

  function base() {
    if (!HQ.isTauri) return "";
    const st = app() && app().all.status;
    return "http://127.0.0.1:" + ((st && st.port) || 0);
  }
  function load(id, force) {
    const t = byId(id);
    if (!t) return;
    let f = S.frames.get(id);
    if (f && !force && f.stamp === t.stamp && f.url === t.url) { f.used = Date.now(); return; }
    if (f) f.el.remove();
    delete S.crash[id];
    const fr = document.createElement("iframe");
    // Scripts, but no origin of its own: it can't reach HQ, its storage or the network.
    fr.setAttribute("sandbox", "allow-scripts allow-forms");
    fr.setAttribute("referrerpolicy", "no-referrer");
    fr.setAttribute("aria-label", t.name);
    fr.dataset.tab = id;
    fr.src = base() + t.url + "?theme=" + window.HQTheme.effective();
    f = { el: fr, stamp: t.stamp, url: t.url, used: Date.now() };
    S.frames.set(id, f);
    $("ct-frames").appendChild(fr);
    const old = [...S.frames].filter(([k]) => k !== S.open).sort((a, b) => a[1].used - b[1].used);
    while (S.frames.size > KEEP && old.length) { const [k, o] = old.shift(); o.el.remove(); S.frames.delete(k); }
  }

  function asksList(t) {
    const p = t.permissions || {}, out = [];
    if (p.claude) out.push(["Ask Claude questions", "Each one counts toward your Claude plan. No tools, no files."]);
    for (const f of p.folders || []) out.push([(f.write ? "Read and change files in " : "Read files in ") + (f.real || f.path), f.error ? "Refused: this folder " + f.error + ". It stays blocked." : (f.write ? "Including replacing what is there." : "")]);
    for (const h of p.hosts || []) out.push(["Send and get data from " + h, "Whatever this tab can see could be sent there."]);
    return out;
  }
  function accessCard(t) {
    const c = el("div", "ct-bar ct-perm");
    c.setAttribute("role", "group");
    c.append(el("b", "", t.approved ? t.name + " may:" : t.name + " asks for permission to:"));
    const ul = el("ul");
    asksList(t).forEach(([a, b]) => { const li = el("li", "", a); if (b) li.append(el("span", "ct-dim", " " + b)); ul.append(li); });
    c.append(ul);
    const row = el("div", "row wrap"), err = el("span", "hint err");
    const grant = async (allow) => {
      try { await HQ.call("ustabs.grant", { id: t.id, allow, asks: t.asks }); S.access = false; S.later.delete(t.id); await refresh(); load(t.id, true); paint(); }
      catch (e) { err.textContent = msgOf(e); refresh(); }
    };
    if (HQ.isPhone) row.append(el("span", "hint", "Allow or take away on the computer itself."), btn("pill ghost", "Close", () => { S.later.add(t.id); S.access = false; paint(); }));
    else if (t.approved) row.append(btn("pill no", "Take it away", () => grant(false)), btn("pill ghost", "Close", () => { S.access = false; paint(); }));
    else row.append(btn("pill primary", "Allow", () => grant(true)), btn("pill ghost", "Not now", () => { S.later.add(t.id); S.access = false; paint(); }));
    row.append(err);
    c.append(row);
    return c;
  }
  function paint() {
    const t = byId(S.open), pane = $("pane-ctab");
    if (!t) {
      if (!S.loaded) return;
      S.open = ""; pane.hidden = true;
      if (/^tab:/.test(app().all.pane)) app().showPane("talk");
      return;
    }
    if (!t.error) load(t.id);
    pane.querySelector("h1").textContent = t.name;
    pane.querySelector(".ct-sub").textContent = t.description;
    const asks = asksList(t);
    $("ct-access").hidden = !asks.length;
    $("ct-access").textContent = t.approved ? "Access" : "Access needed";
    $("ct-reload").hidden = !!t.error;
    for (const [id, f] of S.frames) f.el.hidden = id !== t.id || !!t.error;
    // The bars are rebuilt only when what they say changed, so a click never lands on a dead button.
    const c = S.crash[t.id], show = asks.length && (S.access || (!t.approved && !S.later.has(t.id)));
    const key = JSON.stringify([t.id, t.error, c && c.text, show && [t.asks, t.approved, asks], S.ask && S.ask.n]);
    const bars = $("ct-bars");
    if (bars.dataset.key === key) return;
    bars.dataset.key = key;
    bars.replaceChildren();
    if (S.ask) bars.append(S.ask.el);
    if (t.error) {
      const b = el("div", "ct-bar bad");
      b.append(el("b", "", "This tab can't open"), el("div", "ct-mono", t.error));
      b.append(fixRow(t, "The tab does not open: " + t.error));
      bars.append(b);
    } else if (c) {
      const b = el("div", "ct-bar bad");
      b.append(el("b", "", "This tab ran into an error"), el("div", "ct-mono", c.text));
      const r = fixRow(t, "The tab shows this error: " + c.text);
      r.append(btn("pill ghost", "Dismiss", () => { delete S.crash[t.id]; paint(); }));
      b.append(r);
      bars.append(b);
    }
    if (show) bars.append(accessCard(t));
  }
  function fixRow(t, what) {
    const r = el("div", "row wrap");
    r.append(btn("pill primary", "Fix it with Claude", () => work(t, what + "\n\nFind the cause in this folder and fix it.")));
    return r;
  }

  // Claude works in the tab's own folder. The guide (CLAUDE.md in the folder above) loads by itself.
  function work(t, text) {
    return window.HQTaskChat.start("tab:" + t.id, "Tab: " + t.name, 'Work on my HQ tab "' + t.name + '" (this folder).\n\n' + text + "\n\nKeep what already works and the data in data/. HQ reloads the tab by itself when you save.", t.dir);
  }
  function change_() {
    const t = byId(S.open);
    if (!t) return;
    const m = modal("Change " + t.name);
    const ta = el("textarea", "field"); ta.rows = 4; ta.placeholder = "What should be different? For example: add a notes column and sort by date"; ta.setAttribute("aria-label", "What to change"); ta.id = "ct-change-t";
    const err = el("p", "hint err");
    const row = el("div", "row end wrap");
    if (window.HQTaskChat.has("tab:" + t.id)) row.append(btn("pill ghost", "Open its last chat", () => { m.close(); window.HQTaskChat.open("tab:" + t.id); }));
    row.append(btn("pill ghost", "Cancel", m.close), btn("pill accent", "Send to Claude", () => {
      const v = ta.value.trim();
      if (!v) { err.textContent = "Say what to change first."; ta.focus(); return; }
      m.close(); work(t, v);
    }));
    m.box.append(el("p", "hint", "Opens a chat that works on this tab. The tab updates by itself while Claude saves."), ta, err, row);
    ta.focus();
  }

  // ---------------------------------------------------------------- messages from a tab
  const PASS = new Set(["load", "save", "ask", "fetch", "files.list", "files.read", "files.write"]);
  let asked = 0;
  function confirmOpen(t, url) {
    return new Promise((ok, no) => {
      let u;
      try { u = new URL(url); } catch (e) { return no("That is not a web address."); }
      if (!/^https?:$/.test(u.protocol)) return no("Only web addresses can be opened.");
      if (S.ask) S.ask.done(false);
      const b = el("div", "ct-bar"), r = el("div", "row wrap");
      b.append(el("b", "", "Open this website?"), el("div", "ct-mono", u.href.slice(0, 600)));
      const done = (yes) => { S.ask = null; paint(); if (yes) { HQ.openUrl(u.href); ok(true); } else no("Not opened."); };
      r.append(btn("pill primary", "Open", () => done(true)), btn("pill ghost", "Cancel", () => done(false)));
      b.append(r);
      S.ask = { el: b, done, n: ++asked };
      paint();
      r.firstChild.focus();
    });
  }
  async function serve(id, op, a) {
    const t = byId(id);
    if (!t) throw "This tab is gone.";
    if (PASS.has(op)) return HQ.call("ustabs." + op, Object.assign({}, a, { id, by: ME }));
    // These act on the screen, so only the tab you are looking at gets to do them.
    if (S.open !== id || $("pane-ctab").hidden) throw "Only the open tab can do that.";
    if (op === "chat") { window.HQTypeChat(String(a.text || "").slice(0, 20000)); return true; }
    if (op === "open") return confirmOpen(t, String(a.url || ""));
    throw "HQ has no \"" + op + "\".";
  }
  window.addEventListener("message", (e) => {
    const m = e.data;
    if (!m || m.hq !== 1 || !e.source) return;
    let id = "";
    for (const [k, f] of S.frames) if (f.el.contentWindow === e.source) { id = k; break; }
    if (!id) return;
    const op = String(m.op || "");
    if (m.id == null) {
      if (op === "crash") { S.crash[id] = { text: String(m.text || "").slice(0, 1500) }; if (S.open === id) paint(); }
      else if (op === "palette" && S.open === id) window.Palette.open();
      return;
    }
    const src = e.source, back = (r) => { try { src.postMessage(Object.assign({ hq: 1, id: m.id }, r), "*"); } catch (_) { /* closed */ } };
    const args = m.args && typeof m.args === "object" && !Array.isArray(m.args) ? m.args : {};
    serve(id, op, args).then((value) => back({ value: value === undefined ? null : value }), (err) => back({ error: msgOf(err) }));
  });
  const tell = (f, m) => { try { f.el.contentWindow.postMessage(Object.assign({ hq: 1 }, m), "*"); } catch (_) { /* closed */ } };
  document.addEventListener("hq-theme", (e) => { for (const f of S.frames.values()) tell(f, { event: "theme", theme: e.detail }); });
  // Another device saved something this tab shows.
  function onData(ev) { const f = ev.by !== ME && S.frames.get(ev.id); if (f) tell(f, { event: "data", key: ev.key }); }

  // ---------------------------------------------------------------- dialogs
  function modal(title) {
    const back = document.activeElement, w = el("div", "modal ct-modal"), box = el("div", "modal-box");
    w.setAttribute("role", "dialog"); w.setAttribute("aria-modal", "true"); w.setAttribute("aria-label", title);
    box.append(el("h2", "", title));
    w.append(box);
    const close = () => { document.removeEventListener("keydown", key, true); w.remove(); if (back && document.contains(back)) back.focus(); };
    const key = (e) => { if (e.key === "Escape") { e.stopPropagation(); e.preventDefault(); close(); } };
    document.addEventListener("keydown", key, true);
    // A stray click outside never throws away something typed.
    w.addEventListener("mousedown", (e) => { if (e.target === w && ![...box.querySelectorAll("input, textarea")].some((i) => i.value.trim())) close(); else if (e.target === w) e.preventDefault(); });
    document.body.append(w);
    return { el: w, box, close };
  }

  // `pre` fills the form in. As a click handler this gets the event, which has neither field.
  async function create(pre) {
    if (!S.templates.length) await refresh();
    const m = modal("New tab"), box = m.box;
    const lab = (f, t) => { const l = el("label", "lbl", t); l.htmlFor = f; return l; };
    const name = el("input", "field"); name.id = "ct-n"; name.maxLength = 40; name.placeholder = "Reading list";
    const pick = el("div", "ct-tpl"); pick.setAttribute("role", "radiogroup"); pick.setAttribute("aria-label", "Start from");
    let tpl = "blank";
    S.templates.forEach((x) => {
      const b = btn("ct-t", "", () => { tpl = x.id; pick.querySelectorAll(".ct-t").forEach((o) => { const on = o.dataset.id === tpl; o.classList.toggle("on", on); o.setAttribute("aria-checked", on); }); hint(); });
      b.dataset.id = x.id;
      b.setAttribute("role", "radio"); b.setAttribute("aria-checked", x.id === tpl);
      b.classList.toggle("on", x.id === tpl);
      b.append(el("b", "", x.name), el("span", "", x.description));
      pick.append(b);
    });
    const desc = el("textarea", "field"); desc.id = "ct-d"; desc.rows = 4;
    const note = el("p", "hint"), err = el("p", "hint err"); err.id = "ct-err"; err.setAttribute("role", "alert");
    const go = btn("pill accent", "Make it", make); go.id = "ct-go";
    function hint() {
      const blank = tpl === "blank";
      desc.placeholder = blank ? "What should it do? For example: a list of books with a rating, a status and a filter for what to read next" : "Anything to change in it? Leave empty to use it as it is";
      note.textContent = desc.value.trim() ? "Opens a chat where Claude builds it. That counts toward your Claude plan." : blank ? "With no description you get an empty tab." : "Ready to use right away.";
    }
    desc.addEventListener("input", hint);
    async function make() {
      err.textContent = "";
      if (!name.value.trim()) { err.textContent = "Give it a name."; name.focus(); return; }
      go.disabled = true;
      try {
        const r = await HQ.call("ustabs.create", { name: name.value.trim(), description: desc.value.trim(), template: tpl });
        await refresh();
        const t = byId(r.id);
        m.close();
        if (r.prompt) await window.HQTaskChat.start("tab:" + r.id, "Tab: " + (t ? t.name : name.value.trim()), r.prompt, r.dir);
        else app().showPane("tab:" + r.id);
      } catch (e) { err.textContent = msgOf(e); go.disabled = false; }
    }
    const row = el("div", "row end");
    row.append(btn("pill ghost", "Cancel", m.close), go);
    box.append(lab("ct-n", "Name"), name, el("div", "lbl", "Start from"), pick, lab("ct-d", "What should it do?"), desc, note, err, row);
    name.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); make(); } });
    if (pre && pre.description) { name.value = pre.name || ""; desc.value = pre.description; }
    hint();
    name.focus();
  }

  async function saveLayout(patch) {
    S.layout = Object.assign({}, S.layout, patch);
    paintRail();
    S.layout = await HQ.call("ustabs.layout", S.layout);
    paintRail();
  }
  async function edit() {
    await refresh();
    const m = modal("Edit tabs"), list = el("div", "ct-list"), err = el("p", "hint err");
    err.setAttribute("role", "alert");
    const say = (t) => { err.classList.add("said"); err.textContent = t; };
    const guard = async (f) => { err.textContent = ""; err.classList.remove("said"); try { await f(); } catch (e) { err.textContent = msgOf(e); } rows(); };
    let armed = "";
    function rows() {
      const o = order();
      list.replaceChildren();
      o.concat("usage").forEach((pane, i) => {
        const own = /^tab:/.test(pane), t = own && byId(pane.slice(4)), label = own ? t.name : OPTIONAL.find((b) => b[0] === pane)[1];
        const r = el("div", "ct-row"); r.dataset.pane = pane;
        const move = (d) => guard(async () => { const n = o.slice(); n.splice(i, 1); n.splice(i + d, 0, pane); await saveLayout({ order: n }); });
        const up = btn("icon", "", () => move(-1)), down = btn("icon", "", () => move(1));
        up.append(icon("M6 14l6-6 6 6")); down.append(icon("M6 10l6 6 6-6"));
        up.setAttribute("aria-label", "Move " + label + " up"); down.setAttribute("aria-label", "Move " + label + " down");
        up.disabled = i === 0 || pane === "usage"; down.disabled = i >= o.length - 1;
        r.append(up, down);
        if (own) {
          const n = el("input", "field grow"); n.value = t.name; n.maxLength = 40; n.setAttribute("aria-label", "Name of " + label);
          n.addEventListener("change", () => guard(async () => { if (n.value.trim() && n.value.trim() !== t.name) { await HQ.call("ustabs.rename", { id: t.id, name: n.value.trim() }); await refresh(); } }));
          r.append(n);
        } else r.append(el("span", "grow", label));
        const c = el("label", "check"), cb = el("input"); cb.type = "checkbox"; cb.checked = !S.layout.hidden.includes(pane);
        cb.addEventListener("change", () => guard(() => saveLayout({ hidden: S.layout.hidden.filter((x) => x !== pane).concat(cb.checked ? [] : [pane]) })));
        c.append(cb, " Show"); cb.setAttribute("aria-label", "Show " + label);
        r.append(c);
        if (own) {
          const b = btn("pill ghost", armed === pane ? "Really remove?" : "Remove", () => {
            if (armed !== pane) { armed = pane; rows(); const again = list.querySelector('[data-pane="' + CSS.escape(pane) + '"] .ct-del'); if (again) again.focus(); return; }
            armed = "";
            guard(async () => { const x = await HQ.call("ustabs.remove", { id: t.id }); await refresh(); say("Removed. Its folder is kept in " + x.trash); });
          });
          b.classList.add("ct-del"); b.classList.toggle("armed", armed === pane);
          r.append(b);
        }
        list.append(r);
      });
    }
    const imp = el("div", "row wrap"), path = el("input", "field grow"); path.placeholder = "Folder of a tab someone sent you"; path.setAttribute("aria-label", "Folder to add"); path.spellcheck = false; path.id = "ct-imp";
    if (HQ.isTauri) imp.append(path, btn("pill", "Browse", async () => { const p = await HQ.pickFolder(path.value); if (p) path.value = p; })); else imp.append(path);
    imp.append(btn("pill", "Add", () => guard(async () => {
      if (!path.value.trim()) throw "Type or pick a folder.";
      const r = await HQ.call("ustabs.import", { path: path.value.trim() });
      path.value = "";
      await refresh();
      const t = byId(r.id);
      say("Added " + (t ? t.name : r.id) + "." + (t && !t.approved ? " It asks for access: open it to see what." : ""));
    })));
    const row = el("div", "row end");
    row.append(btn("pill", "New tab", () => { m.close(); create(); }), btn("pill accent", "Done", m.close));
    m.box.append(list, el("div", "lbl", "Add a tab from a folder"), imp, el("p", "hint", "Your tabs live in " + S.dir + ". Copy a tab's folder to share it."), err, row);
    rows();
  }

  function paintSystem() {
    const n = S.tabs.length;
    $("sys-tabs-hint").textContent = S.err ? "Could not read your tabs: " + S.err : (n ? n + (n === 1 ? " tab" : " tabs") + " of your own" : "No tabs of your own yet") + (S.dir ? ", in " + S.dir + "." : ".");
  }

  // ---------------------------------------------------------------- show, hide, watch
  function show(id) {
    if (S.ask) S.ask.done(false);
    S.open = id; S.access = false;
    $("pane-ctab").hidden = false;
    paint();
    refresh();
  }
  function hide() {
    if (S.ask) S.ask.done(false);
    S.open = "";
    const p = $("pane-ctab");
    if (p) p.hidden = true;
  }
  let tick = 0;
  function watch() {
    tick += 1;
    // Fast while a tab is on screen (Claude may be saving it), slow otherwise.
    if (!document.hidden && (S.open || tick % 5 === 0)) refresh().then(() => { if (!$("pane-system").hidden) paintSystem(); });
  }
  build();
  refresh();
  setInterval(watch, 2500);
  document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });

  window.CustomTabs = { show, hide, create, edit, refresh, paintRail, paintSystem, onData, list: () => S.tabs.filter((t) => !hidden("tab:" + t.id)) };
})();
