// Ctrl+K command palette. One box over panes, your own tabs, open chats, recent sessions, chat
// projects, the building projects and a few actions. There is no text index: every entry is a
// name HQ already holds in memory, so it opens instantly. The only I/O is dev.list, read when
// the box opens (kept 30 s). Nothing here sends, writes or starts claude on its own.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const esc = (s) => String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const P = { open: false, rows: [], sel: 0, q: "", ret: null, dev: [], devAt: 0, items: [] };
  window.PaletteState = P; // QA reads this

  const PANES = [
    ["talk", "Talk", "Chat with Claude"], ["agents", "Agents", "Channels, Copilot and other agents"], ["projects", "Projects", "Building and chat projects"],
    ["fitness", "Fitness", "Session, progress, library"], ["usage", "Usage", "Plan limits, credits and settings"],
    ["system", "System", "Phone, tabs, approvals, theme"],
  ];
  const baseName = (p) => String(p || "").replace(/[\\/]+$/, "").split(/[\\/]/).pop() || "";
  const A = () => window.HQApp;
  const go = (pane) => A().showPane(pane);

  // ---- matching: every word must hit; substring beats subsequence, word starts beat the middle
  function score1(w, t) {
    const i = t.indexOf(w);
    if (i >= 0) return 100 - Math.min(i, 60) + (i === 0 ? 40 : /[\s\-_/\\.]/.test(t[i - 1]) ? 20 : 0);
    let j = 0, gaps = 0, last = -1;
    for (let k = 0; k < t.length && j < w.length; k++) if (t[k] === w[j]) { if (last >= 0 && k !== last + 1) gaps++; last = k; j++; }
    return j === w.length ? Math.max(1, 30 - gaps * 4) : -1;
  }
  function score(q, it) {
    const ws = q.toLowerCase().split(/\s+/).filter(Boolean);
    const t = (it.title + " " + it.kind + " " + (it.hint || "")).toLowerCase(), tt = it.title.toLowerCase();
    let s = 0;
    for (const w of ws) {
      const a = score1(w, tt), b = score1(w, t);
      const v = a >= 0 ? a + 25 : b;
      if (v < 0) return -1;
      s += v;
    }
    return s;
  }

  // ---- the entries
  function items() {
    const out = [];
    const add = (kind, title, hint, run, extra) => out.push(Object.assign({ kind, title, hint, run }, extra || {}));
    const app = A();
    if (!app) return out;
    add("Action", "New chat", "Ctrl+T", () => { go("talk"); app.newTab(); });
    add("Action", "Close finished chats", "Ctrl+Shift+W, they stay in Sessions", () => { go("talk"); app.closeFinished(); });
    const light = window.HQTheme && window.HQTheme.effective() === "light";
    add("Action", light ? "Switch to dark theme" : "Switch to light theme", "Theme", () => window.HQTheme.toggle());
    if (window.Intro) add("Action", "What HQ can do for you", "The first page again", () => window.Intro.open());
    const own = window.CustomTabs;
    if (own) {
      add("Action", "Make a new tab", "Describe it, Claude builds it", () => own.create());
      add("Action", "Edit tabs", "Order, hide, rename, remove", () => own.edit());
    }
    const off = (id) => { const b = document.querySelector('.nav[data-pane="' + id + '"]'); return !b || b.hidden; };
    for (const [id, name, hint] of PANES) if (!off(id)) add("Pane", name, hint, () => go(id), { pane: id });
    if (own) for (const t of own.list()) add("Pane", t.name, t.description || "Your tab", () => go("tab:" + t.id), { pane: "tab:" + t.id });
    const tabs = app.all.tabs.filter((t) => t.started || t.resume || t.sessionId);
    for (const t of tabs) add("Open chat", t.title || "New session", baseName(t.cwd) + (app.working(t) ? " . working" : ""), () => { go("talk"); app.showTab(t); });
    const seen = new Set(tabs.map((t) => t.sessionId).filter(Boolean));
    for (const s of app.all.sessions.slice(0, 60)) {
      if (seen.has(s.id)) continue;
      add("Chat", s.title || "Untitled", (s.project || baseName(s.cwd)) + (s.state === "needs_you" ? " . needs you" : s.state === "working" ? " . working" : ""), () => app.openSession(s));
    }
    for (const p of app.all.projects || []) add("Project", "New chat in " + p.name, baseName(p.cwd), () => { app.newTab({ cwd: p.cwd, project: p.id }); go("talk"); }, { alias: p.name });
    for (const x of P.dev) add("Building", x.name, (x.state || "") + (x.status ? " . " + String(x.status).slice(0, 60) : ""), () => { window.Projects.openDev(x.id); go("projects"); });
    return out;
  }

  const ORDER = { Action: 0, Pane: 1, "Open chat": 2, Project: 3, Building: 4, Chat: 5 };
  function filter(q) {
    q = q.trim();
    const all = P.items;
    if (!q) {
      const take = (k, n) => all.filter((x) => x.kind === k).slice(0, n);
      return [].concat(take("Pane", 20), take("Open chat", 6), take("Action", 3), take("Chat", 5));
    }
    return all.map((it) => [score(q, it), it]).filter((x) => x[0] >= 0)
      .sort((a, b) => b[0] - a[0] || ORDER[a[1].kind] - ORDER[b[1].kind]).slice(0, 40).map((x) => x[1]);
  }

  function paint() {
    const ul = $("pal-list");
    if (!P.rows.length) { ul.innerHTML = '<li class="pal-empty">Nothing matches "' + esc(P.q) + '". Try fewer letters.</li>'; $("pal-input").removeAttribute("aria-activedescendant"); $("pal-count").textContent = "0"; return; }
    ul.innerHTML = P.rows.map((r, i) =>
      '<li id="pal-o' + i + '" class="pal-row' + (i === P.sel ? " on" : "") + '" role="option" aria-selected="' + (i === P.sel) + '" data-i="' + i + '">'
      + '<span class="pal-kind">' + esc(r.kind) + '</span><span class="pal-t">' + esc(r.title) + '</span><span class="pal-h">' + esc(r.hint || "") + "</span></li>").join("");
    $("pal-input").setAttribute("aria-activedescendant", "pal-o" + P.sel);
    $("pal-count").textContent = String(P.rows.length);
    const on = ul.querySelector(".pal-row.on");
    if (on && on.scrollIntoView) on.scrollIntoView({ block: "nearest" });
  }
  function refilter() { P.q = $("pal-input").value; P.rows = filter(P.q); P.sel = 0; paint(); }

  async function loadDev() {
    if (Date.now() - P.devAt < 30000) return;
    P.devAt = Date.now();
    try { P.dev = await HQ.call("dev.list", {}); } catch (e) { P.dev = []; }
    if (P.open) { P.items = items(); refilter(); }
  }

  function openIt() {
    if (P.open) { $("pal-input").focus(); $("pal-input").select(); return; }
    P.open = true;
    P.ret = document.activeElement;
    P.items = items();
    $("pal").hidden = false;
    $("btn-palette").setAttribute("aria-expanded", "true");
    $("pal-input").value = "";
    refilter();
    $("pal-input").focus();
    loadDev();
  }
  function close(restore) {
    if (!P.open) return;
    P.open = false;
    $("pal").hidden = true;
    $("btn-palette").setAttribute("aria-expanded", "false");
    if (restore !== false && P.ret && P.ret.focus && document.contains(P.ret)) { try { P.ret.focus(); } catch (e) { /* gone */ } }
  }
  function choose(i) {
    const r = P.rows[i];
    if (!r) return;
    close(false);
    try { r.run(); } catch (e) { console.warn("palette action failed", e); }
  }

  // Rail dot on Talk: green while a chat works, amber diamond when one needs you.
  function live() {
    const a = A(), n = document.querySelector('.nav[data-pane="talk"]');
    if (!a || !n) return;
    let k = "";
    for (const t of a.all.tabs) { if (t.waiting > 0) { k = "wait"; break; } if (a.working(t)) k = "run"; }
    if (k) n.dataset.live = k; else delete n.dataset.live;
  }

  function build() {
    const d = document.createElement("div");
    d.id = "pal"; d.className = "pal"; d.hidden = true;
    d.innerHTML = '<div class="pal-box" role="dialog" aria-modal="true" aria-label="Search everything">'
      + '<div class="pal-top"><svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6"/><path d="M16 16l4.5 4.5"/></svg>'
      + '<input id="pal-input" type="text" role="combobox" aria-expanded="true" aria-controls="pal-list" aria-autocomplete="list" autocomplete="off" spellcheck="false" placeholder="Go to a pane, chat or project, or run an action" aria-label="Search everything">'
      + '<span class="pal-count n" id="pal-count"></span></div>'
      + '<ul class="pal-list" id="pal-list" role="listbox" aria-label="Results"></ul>'
      + '<div class="pal-foot"><span><kbd>Up</kbd><kbd>Down</kbd> move</span><span><kbd>Enter</kbd> open</span><span><kbd>Esc</kbd> close</span></div></div>';
    document.body.appendChild(d);
    d.addEventListener("mousedown", (e) => { if (e.target === d) { e.preventDefault(); close(); } });
    $("pal-list").addEventListener("click", (e) => { const r = e.target.closest(".pal-row"); if (r) choose(+r.dataset.i); });
    $("pal-list").addEventListener("mousemove", (e) => { const r = e.target.closest(".pal-row"); if (r && +r.dataset.i !== P.sel) { P.sel = +r.dataset.i; paint(); } });
    $("pal-input").addEventListener("input", refilter);
    $("pal-input").addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") { e.preventDefault(); P.sel = Math.min(P.rows.length - 1, P.sel + 1); paint(); }
      else if (e.key === "ArrowUp") { e.preventDefault(); P.sel = Math.max(0, P.sel - 1); paint(); }
      else if (e.key === "Home") { e.preventDefault(); P.sel = 0; paint(); }
      else if (e.key === "End") { e.preventDefault(); P.sel = Math.max(0, P.rows.length - 1); paint(); }
      else if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); choose(P.sel); }
      else if (e.key === "Tab") { e.preventDefault(); }
    });
    $("btn-palette").addEventListener("click", openIt);
    const ts = $("theme-mode");
    if (ts && window.HQTheme) { ts.value = window.HQTheme.get(); ts.addEventListener("change", () => window.HQTheme.set(ts.value)); }
    setInterval(live, 1500); live();
  }

  // Capture phase: runs before app.js, so Esc closes the palette instead of stopping a chat.
  document.addEventListener("keydown", (e) => {
    if (e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && e.key.toLowerCase() === "k") {
      e.preventDefault(); e.stopPropagation();
      if (P.open) close(); else openIt();
    } else if (e.key === "Escape" && P.open) { e.preventDefault(); e.stopPropagation(); close(); }
  }, true);

  document.addEventListener("hq-theme", () => { if (P.open) { P.items = items(); refilter(); } });
  document.addEventListener("DOMContentLoaded", build);
  window.Palette = { open: openIt, close, filter, score };
})();
