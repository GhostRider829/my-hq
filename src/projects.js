// HQ Projects pane: every project as a card, and one project opened with its instructions,
// reference files and recent chats. It never edits a project itself: Edit and New project open
// the same editor the Talk menu uses (app.js), so there is one editor, not two.
(function () {
  const $ = (id) => document.getElementById(id);
  const SW = { yellow: "#FFD60A", blue: "#4A9EFF", green: "#34C759", red: "#FF453A", purple: "#AF82FF", gray: "#8E8E93" };
  const S = { open: "", visible: false, tab: "dev", dev: [], devOpen: "", filter: "all", sort: "attention", loaded: false };
  window.ProjectsState = S; // QA reads this
  const host = () => window.HQProjectsHost;
  const norm = (p) => String(p || "").replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const el = (cls, text, tag) => { const e = document.createElement(tag || "div"); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };

  // Chats that ran in the project's folder, newest first. Sessions only carry the folder (not
  // the project id), and a chat started in a project always runs in that folder.
  function chatsFor(p) {
    const c = norm(p.cwd);
    return host().sessions().filter((s) => norm(s.cwd) === c).sort((a, b) => b.modified_ms - a.modified_ms);
  }
  const dot = (color) => { const d = el("pdot"); d.style.background = SW[color] || SW.gray; return d; };

  function paintList() {
    const grid = $("pj-grid");
    grid.innerHTML = "";
    const ps = host().list();
    if (!ps.length) { grid.appendChild(el("pj-empty", "No projects yet. Make one for a folder you keep coming back to.")); return; }
    ps.forEach((p) => {
      const card = el("pj-card", null, "button");
      card.dataset.id = p.id;
      const t = el("pj-card-t");
      t.appendChild(dot(p.color));
      t.appendChild(el("pn", p.name));
      card.appendChild(t);
      card.appendChild(el("pj-card-c", p.cwd));
      const chats = chatsFor(p);
      const m = el("pj-card-m");
      m.appendChild(el("pj-nfiles", p.files.length + (p.files.length === 1 ? " file" : " files")));
      m.appendChild(el("pj-nchats", chats.length + (chats.length === 1 ? " chat" : " chats")));
      card.appendChild(m);
      card.appendChild(el("pj-card-last", chats.length ? "Last chat: " + chats[0].title + " (" + host().ago(chats[0].modified_ms) + ")" : "No chats yet"));
      card.addEventListener("click", () => openOne(p.id));
      grid.appendChild(card);
    });
  }

  function paintOne() {
    const p = host().list().find((x) => x.id === S.open);
    if (!p) { S.open = ""; return paintAll(); }
    $("pj-d-name").textContent = p.name;
    $("pj-d-cwd").textContent = p.cwd;
    const ins = $("pj-d-ins");
    ins.textContent = p.instructions.trim() || "No instructions yet. Click to add some.";
    ins.classList.toggle("none", !p.instructions.trim());
    const files = $("pj-d-files");
    files.innerHTML = "";
    if (!p.files.length) files.appendChild(el("pj-empty", "No reference files."));
    p.files.forEach((f) => files.appendChild(el("pj-file", f)));
    const chats = $("pj-d-chats");
    chats.innerHTML = "";
    const rows = chatsFor(p).slice(0, 12);
    if (!rows.length) chats.appendChild(el("pj-empty", "No chats in this folder yet."));
    rows.forEach((s) => {
      const b = el("pj-chat", null, "button");
      b.appendChild(el("t", s.title));
      b.appendChild(el("a", host().ago(s.modified_ms)));
      b.title = s.id;
      b.addEventListener("click", () => host().openSession(s));
      chats.appendChild(b);
    });
  }

  // ---- Building tab: status of the things you are building (Rust: dev.list / dev.save)
  const STATES = ["active", "blocked", "parked", "done"];
  const STATE_COLOR = { active: "green", blocked: "red", parked: "gray", done: "blue" };
  const STATE_LABEL = { active: "Active", blocked: "Blocked", parked: "Parked", done: "Done" };
  const RECENT_MS = 14 * 24 * 3600 * 1000;
  const tsAgo = (ms) => (ms ? host().ago(ms) : "no activity found");
  const fact = (k, v) => { const f = el("pj-fact"); f.appendChild(el("k", k)); f.appendChild(el("v", v)); return f; };
  const vkey = (v) => String(v || "").split(".").map((p) => parseInt(p, 10) || 0);
  function vcmp(a, b) {
    const x = vkey(a), y = vkey(b);
    for (let i = 0; i < Math.max(x.length, y.length); i++) { const d = (x[i] || 0) - (y[i] || 0); if (d) return d < 0 ? -1 : 1; }
    return 0;
  }
  const plural = (n, w) => n + " " + w + (n === 1 ? "" : "s");
  function versions(x) {
    const bits = [];
    if (x.repo_version) bits.push("checkout " + x.repo_version);
    if (x.main_version && x.main_version !== x.repo_version) bits.push("main " + x.main_version);
    if (x.installer) bits.push("built " + x.installer);
    if (x.installed) bits.push("installed " + x.installed);
    return bits.join(" / ");
  }
  function gitLine(x) {
    if (!x.exists) return "Folder not found";
    if (!x.git.ok) return "Not a git repo";
    const g = x.git;
    let s = g.branch + " @ " + g.hash;
    if (g.dirty) s += ", " + g.dirty + " uncommitted";
    if (g.ahead) s += ", " + g.ahead + " unpushed";
    return s;
  }
  // Installed build against what main says. Compares version numbers only: a build can be
  // older than main without a version bump.
  function installBadge(x) {
    if (!x.installed) return null;
    const main = x.main_version || x.repo_version;
    if (!main) return { k: "ok", t: "installed " + x.installed };
    const c = vcmp(x.installed, main);
    if (c === 0) return { k: "ok", t: "installed = main " + main };
    if (c < 0) return { k: "warn", t: "installed " + x.installed + ", main " + main };
    return { k: "warn", t: "installed " + x.installed + " is newer than main " + main };
  }
  const recentBranches = (x) => x.branches.filter((b) => b.last_ms && Date.now() - b.last_ms <= RECENT_MS);
  // What makes a card "active right now": open work nobody has merged, uncommitted files,
  // unpushed commits, an install that trails main.
  function signals(x) {
    const out = [];
    const rb = recentBranches(x);
    if (rb.length) out.push({ k: "branch", t: rb.length + (rb.length === 1 ? " open branch" : " open branches") });
    if (x.git.ok && x.git.dirty) out.push({ k: "dirty", t: x.git.dirty + " uncommitted" });
    if (x.git.ok && x.git.ahead) out.push({ k: "unpushed", t: x.git.ahead + " unpushed" });
    const ib = installBadge(x);
    if (ib && ib.k === "warn") out.push({ k: "install", t: ib.t });
    const vm = x.git.ok && x.git.vs_main;
    if (vm && vm.ahead && !/^(main|master)$/.test(x.git.branch)) out.push({ k: "checkout", t: x.git.branch + " is " + vm.ahead + " ahead of main" });
    return out;
  }
  const inStrip = (x) => x.state !== "parked" && (x.state === "active" || x.state === "blocked" || signals(x).length > 0);
  const attention = (x) => signals(x).length + (x.state === "blocked" ? 3 : 0) + (x.state === "active" ? 1 : 0);
  const STATE_ORDER = { blocked: 0, active: 1, parked: 2, done: 3 };
  const SORTS = {
    attention: (a, b) => attention(b) - attention(a) || b.last_ms - a.last_ms,
    recent: (a, b) => b.last_ms - a.last_ms,
    state: (a, b) => (STATE_ORDER[a.state] ?? 9) - (STATE_ORDER[b.state] ?? 9) || b.last_ms - a.last_ms,
    name: (a, b) => a.name.localeCompare(b.name),
  };
  function openChat(x, ev) {
    if (ev) ev.stopPropagation();
    if (x.exists) host().chatIn(x.repo);
  }
  function chatBtn(x) {
    const b = el("pj-chatbtn", "Open chat", "button");
    b.type = "button";
    b.dataset.act = "chat";
    b.title = x.exists ? "New chat that runs in " + x.repo : "Folder not found";
    b.disabled = !x.exists;
    b.addEventListener("click", (ev) => openChat(x, ev));
    return b;
  }
  // ---- Run: work a next step in a chat that belongs to it (app.js HQTaskChat).
  // The key holds the text, so a new next step gets a new chat.
  const runKey = (x, text) => "proj:" + x.id + ":next:" + text;
  const hasNext = (x) => !!x.next && !/^none\b/i.test(x.next);
  function runPrompt(x, text) {
    return [
      'Project task: "' + text + '"',
      "",
      "I pressed Run on this in HQ's Projects tab, so work on it with me in this chat. It is the next step of " + x.name + ".",
      "Folder: " + x.repo,
      x.status ? "Status on the card: " + x.status : null,
      x.blocker ? "Blocker on the card: " + x.blocker : null,
      x.notes ? "My notes on the card: " + x.notes : null,
      "",
      "1. The card can be out of date. Check the real state first (this folder's CLAUDE.md or README, git log, branches) and read what the task needs, nothing more. Other chats may have uncommitted work here: never discard or overwrite it.",
      "2. Then talk to me before changing anything: what done looks like, what you can do yourself, what only I can decide or do. Keep it short and end with the first question or step.",
      "3. Once I answer, do your part and keep going with me until it is finished.",
      "Never message anyone, publish, merge, install or spend money without my OK. When I say it is done, give me the new Status and Next step to put on the card.",
    ].filter((l) => l !== null).join("\n");
  }
  async function runTask(x, text, fresh) {
    const key = runKey(x, text);
    if (!fresh && window.HQTaskChat.open(key)) return;
    if (!x.exists) return;
    const p = host().projectIn(x.repo);
    await window.HQTaskChat.start(key, text.slice(0, 80), runPrompt(x, text), x.repo, p && p.id);
  }
  function runBtn(x, text, label, go) {
    const again = window.HQTaskChat.has(runKey(x, text));
    const b = el("pj-run", again ? "Continue" : label, "button");
    b.type = "button";
    b.disabled = !x.exists && !again;
    b.title = b.disabled ? "Folder not found" : again ? "Back to this task's chat" : "Open a chat with Claude on this task";
    b.setAttribute("aria-label", b.textContent + ": " + text);
    b.addEventListener("click", (ev) => { ev.stopPropagation(); if (go) go(false); else runTask(x, text); });
    return b;
  }
  // Run, plus Start a new chat once the task has one.
  function runRow(x, text, label, go) {
    const r = el("pj-runs");
    r.appendChild(runBtn(x, text, label, go));
    if (x.exists && window.HQTaskChat.has(runKey(x, text))) {
      const n = el("pj-chatbtn pj-fresh", "New chat", "button");
      n.type = "button";
      n.title = "Start over in a new chat on this task";
      n.addEventListener("click", () => go(true));
      r.appendChild(n);
    }
    return r;
  }
  // The detail's Run works on what the fields say: unsaved edits are saved first.
  async function runNext(fresh) {
    const x = S.dev.find((y) => y.id === S.devOpen);
    if (!x) return;
    const now = { state: $("pj-dev-state").value, status: $("pj-dev-status").value, next: $("pj-dev-next").value, blocker: $("pj-dev-blocker").value, notes: $("pj-dev-notes").value };
    const dirty = Object.keys(now).some((k) => now[k].trim() !== String(x[k] || (k === "state" ? "active" : "")).trim());
    if (dirty && !(await saveDev())) return;
    if (!hasNext(x)) { $("pj-dev-msg").textContent = "Write a next step first, then press Run."; $("pj-dev-next").focus(); return; }
    await runTask(x, x.next, fresh);
  }

  // ---- the list itself: add a folder, take one off (the folder is never touched)
  async function addFolder(path) {
    const err = $("pj-add-err");
    err.textContent = "";
    if (!path) { err.textContent = "Type or pick a folder."; return; }
    try {
      const r = await window.HQ.call("dev.add", { repo: path, name: $("pj-add-name").value.trim() });
      $("pj-add").hidden = true;
      S.filter = "all";
      await loadDev();
      if (r && r.id) { S.devOpen = r.id; paintAll(); }
    } catch (e) { err.textContent = String(e && e.message || e); }
  }
  function buildAdd() {
    const m = el("modal");
    m.id = "pj-add"; m.hidden = true;
    m.setAttribute("role", "dialog"); m.setAttribute("aria-label", "Add a folder");
    m.innerHTML = '<div class="modal-box"><h2>Add a folder</h2>'
      + '<p class="hint">The folder of something you are building. HQ reads its git state and never changes it.</p>'
      + '<label class="lbl" for="pj-add-path">Folder</label><div class="row"><input class="field grow" id="pj-add-path" spellcheck="false" placeholder="Full path"><button class="pill" type="button" id="pj-add-browse">Browse</button></div>'
      + '<label class="lbl" for="pj-add-name">Name (optional)</label><input class="field" id="pj-add-name" maxlength="60" placeholder="Folder name">'
      + '<p class="hint err" id="pj-add-err" role="alert"></p>'
      + '<div class="row end"><button class="pill ghost" type="button" id="pj-add-cancel">Cancel</button><button class="pill accent" type="button" id="pj-add-ok">Add</button></div></div>';
    document.body.appendChild(m);
    const close = () => { m.hidden = true; $("pj-dev-add").focus(); };
    $("pj-add-browse").hidden = !window.HQ.isTauri;
    $("pj-add-browse").addEventListener("click", async () => { const p = await window.HQ.pickFolder($("pj-add-path").value); if (p) $("pj-add-path").value = p; });
    $("pj-add-cancel").addEventListener("click", close);
    $("pj-add-ok").addEventListener("click", () => addFolder($("pj-add-path").value.trim()));
    m.addEventListener("mousedown", (e) => { if (e.target === m) close(); });
    m.addEventListener("keydown", (e) => {
      if (e.key === "Escape") { e.stopPropagation(); close(); }
      if (e.key === "Enter" && e.target.tagName === "INPUT") { e.preventDefault(); addFolder($("pj-add-path").value.trim()); }
    });
  }
  function disarm() { const b = $("pj-dev-remove"); b.dataset.armed = ""; b.textContent = "Remove from this list"; }
  // Two clicks, so one stray click does not take a card away.
  async function removeDev() {
    const b = $("pj-dev-remove");
    if (!b.dataset.armed) { b.dataset.armed = "1"; b.textContent = "Really remove? The folder stays."; return; }
    try { await window.HQ.call("dev.remove", { id: S.devOpen }); S.devOpen = ""; await loadDev(); paintAll(); }
    catch (e) { $("pj-dev-msg").textContent = String(e && e.message || e); disarm(); }
  }

  function badge(kind, text) { return el("pj-badge " + kind, text, "span"); }
  function statePill(x) {
    const p = el("pj-state-pill", null, "span");
    p.dataset.state = x.state || "";
    p.appendChild(dot(STATE_COLOR[x.state]));
    p.appendChild(document.createTextNode(STATE_LABEL[x.state] || "No state"));
    return p;
  }
  function paintFilters() {
    const box = $("pj-filters");
    box.innerHTML = "";
    const n = (s) => S.dev.filter((x) => x.state === s).length;
    [["all", "All", S.dev.length]].concat(STATES.map((s) => [s, STATE_LABEL[s], n(s)])).forEach(([key, label, count]) => {
      const b = el("pj-fil" + (S.filter === key ? " on" : ""), label + " " + count, "button");
      b.type = "button";
      b.dataset.filter = key;
      b.setAttribute("aria-pressed", S.filter === key ? "true" : "false");
      b.addEventListener("click", () => { S.filter = key; paintAll(); });
      box.appendChild(b);
    });
  }
  function paintStrip() {
    const rows = S.dev.filter(inStrip).sort(SORTS.attention);
    const strip = $("pj-strip");
    strip.hidden = !rows.length;
    $("pj-strip-n").textContent = rows.length ? String(rows.length) : "";
    const box = $("pj-strip-row");
    box.innerHTML = "";
    rows.forEach((x) => {
      const c = el("pj-chip", null, "div");
      c.dataset.id = x.id;
      c.tabIndex = 0;
      c.setAttribute("role", "button");
      const top = el("pj-chip-top");
      top.appendChild(dot(STATE_COLOR[x.state]));
      top.appendChild(el("pn", x.name));
      c.appendChild(top);
      const sg = signals(x);
      const bs = el("pj-badges");
      if (x.state === "blocked") bs.appendChild(badge("bad", "blocked"));
      sg.forEach((s) => bs.appendChild(badge(s.k === "install" ? "warn" : "", s.t)));
      if (!bs.childNodes.length) bs.appendChild(badge("", "in progress"));
      c.appendChild(bs);
      c.appendChild(chatBtn(x));
      const open = () => { S.devOpen = x.id; paintAll(); };
      c.addEventListener("click", open);
      c.addEventListener("keydown", (e) => { if (e.target === c && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); open(); } });
      box.appendChild(c);
    });
  }
  function paintDevList() {
    paintFilters();
    paintStrip();
    const grid = $("pj-dev-grid");
    grid.innerHTML = "";
    if (!S.dev.length) { grid.appendChild(el("pj-empty", S.err || (S.loaded ? "Nothing here yet. Add the folder of something you are building: HQ shows its git state, status and next step, and can start Claude on that step." : "Loading..."))); return; }
    const rows = S.dev.filter((x) => S.filter === "all" || x.state === S.filter).sort(SORTS[S.sort] || SORTS.attention);
    if (!rows.length) grid.appendChild(el("pj-empty", "Nothing is " + STATE_LABEL[S.filter].toLowerCase() + " right now."));
    rows.forEach((x) => {
      const card = el("pj-card pj-dev", null, "div");
      card.dataset.id = x.id;
      card.dataset.state = x.state || "";
      card.tabIndex = 0;
      card.setAttribute("role", "button");
      const top = el("pj-card-top");
      top.appendChild(el("pj-card-t", x.name));
      top.appendChild(statePill(x));
      card.appendChild(top);
      card.appendChild(el("pj-status", x.status || "No status yet"));
      if (x.next) { const n = el("pj-next"); n.appendChild(el("k", "Next", "b")); n.appendChild(document.createTextNode(" " + x.next)); card.appendChild(n); }
      if (x.blocker) { const n = el("pj-block"); n.appendChild(el("k", "Blocker", "b")); n.appendChild(document.createTextNode(" " + x.blocker)); card.appendChild(n); }
      card.appendChild(el("pj-card-c", gitLine(x)));
      const bs = el("pj-badges");
      const ib = installBadge(x);
      if (ib) bs.appendChild(badge(ib.k, ib.t));
      if (x.branches_total) bs.appendChild(badge("", x.branches_total + (x.branches_total === 1 ? " unmerged branch" : " unmerged branches")));
      if (bs.childNodes.length) card.appendChild(bs);
      const v = versions(x);
      if (v) card.appendChild(el("pj-card-m", v));
      const m = el("pj-card-m");
      m.appendChild(el("pj-nlast", "Last activity: " + tsAgo(x.last_ms)));
      card.appendChild(m);
      const acts = el("pj-runs");
      if (hasNext(x)) acts.appendChild(runBtn(x, x.next, "Run next step"));
      acts.appendChild(chatBtn(x));
      card.appendChild(acts);
      const open = () => { S.devOpen = x.id; paintAll(); };
      card.addEventListener("click", open);
      card.addEventListener("keydown", (e) => { if (e.target === card && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); open(); } });
      grid.appendChild(card);
    });
  }
  function paintDevOne() {
    const x = S.dev.find((y) => y.id === S.devOpen);
    if (!x) { S.devOpen = ""; return paintAll(); }
    $("pj-dev-name").textContent = x.name;
    $("pj-dev-repo").textContent = x.repo;
    $("pj-dev-chat").disabled = !x.exists;
    const f = $("pj-dev-facts");
    f.innerHTML = "";
    f.appendChild(fact("Git", gitLine(x)));
    if (x.git.ok) f.appendChild(fact("Last commit", x.git.subject));
    if (x.git.ok && x.git.untracked) f.appendChild(fact("Untracked", plural(x.git.untracked, "file")));
    if (x.base) {
      const vm = x.git.vs_main;
      f.appendChild(fact("Against " + x.base, vm ? (vm.ahead || 0) + " ahead, " + (vm.behind || 0) + " behind" : "n/a"));
    }
    f.appendChild(fact("Versions", versions(x) || "n/a"));
    const ib = installBadge(x);
    if (ib) f.appendChild(fact("Installed vs main", ib.t + " (version numbers only)"));
    f.appendChild(fact("Last activity", tsAgo(x.last_ms)));
    $("pj-dev-state").value = STATES.includes(x.state) ? x.state : "active";
    $("pj-dev-status").value = x.status;
    $("pj-dev-next").value = x.next || "";
    $("pj-dev-blocker").value = x.blocker || "";
    $("pj-dev-notes").value = x.notes;
    $("pj-dev-run").replaceChildren(runRow(x, x.next || "", "Run next step", runNext));
    $("pj-dev-msg").textContent = "";
    disarm();
    const br = $("pj-dev-branches");
    br.innerHTML = "";
    if (!x.branches.length) br.appendChild(el("pj-empty", x.git.ok ? "No unmerged branches" + (x.base ? " against " + x.base : "") + "." : "Not a git repo."));
    x.branches.forEach((b) => {
      const r = el("pj-file pj-br");
      r.appendChild(el("pj-br-n", b.name, "span"));
      r.appendChild(el("pj-br-c", b.ahead + " ahead, " + b.behind + " behind " + x.base + (b.remote ? "" : ", not pushed") + ", " + tsAgo(b.last_ms), "span"));
      br.appendChild(r);
    });
    if (x.branches_total > x.branches.length) br.appendChild(el("pj-empty", "and " + (x.branches_total - x.branches.length) + " older ones"));
  }
  async function saveDev() {
    const x = S.dev.find((y) => y.id === S.devOpen);
    if (!x) return false;
    const msg = $("pj-dev-msg");
    try {
      const r = await window.HQ.call("dev.save", {
        id: x.id, state: $("pj-dev-state").value, status: $("pj-dev-status").value, next: $("pj-dev-next").value,
        blocker: $("pj-dev-blocker").value, notes: $("pj-dev-notes").value,
      });
      Object.assign(x, { state: r.state, status: r.status, next: r.next, blocker: r.blocker, notes: r.notes, edited: r.edited });
      paintDevOne();
      msg.textContent = "Saved.";
      return true;
    } catch (e) { msg.textContent = String(e && e.message || e); return false; }
  }
  async function loadDev() {
    try { S.dev = await window.HQ.call("dev.list", {}); S.err = ""; } catch (e) { S.dev = []; S.err = "Could not read the project list: " + String(e && e.message || e); }
    S.loaded = true;
    if (S.visible) paintAll();
  }

  function paintAll() {
    const dev = S.tab === "dev";
    $("pj-tab-dev").classList.toggle("on", dev);
    $("pj-tab-chat").classList.toggle("on", !dev);
    $("pj-new").hidden = dev;
    $("pj-dev-add").hidden = !dev;
    $("pj-dev-grid").hidden = !dev;
    $("pj-dev-top").hidden = !dev;
    $("pj-grid").hidden = dev;
    $("pj-list").hidden = dev ? !!S.devOpen : !!S.open;
    $("pj-detail").hidden = dev || !S.open;
    $("pj-dev-detail").hidden = !(dev && S.devOpen);
    if (dev) { if (S.devOpen) paintDevOne(); else paintDevList(); }
    else if (S.open) paintOne(); else paintList();
  }
  function openOne(id) { S.open = id; paintAll(); $("pj-detail").closest(".pj").scrollTop = 0; }
  // Called by the editor when it closes (saved, deleted or cancelled).
  async function refresh() {
    await host().reload();
    paintAll();
  }
  async function show() {
    S.visible = true;
    paintAll();
    loadDev();
    await host().reload();
    await host().reloadSessions();
    if (S.visible) paintAll();
  }
  function hide() { S.visible = false; }

  document.addEventListener("DOMContentLoaded", () => {
    buildAdd();
    $("pj-dev-add").addEventListener("click", () => { $("pj-add-path").value = ""; $("pj-add-name").value = ""; $("pj-add-err").textContent = ""; $("pj-add").hidden = false; $("pj-add-path").focus(); });
    $("pj-dev-remove").addEventListener("click", removeDev);
    $("pj-new").addEventListener("click", () => host().create());
    $("pj-tab-dev").addEventListener("click", () => { S.tab = "dev"; S.open = ""; paintAll(); });
    $("pj-tab-chat").addEventListener("click", () => { S.tab = "chat"; S.devOpen = ""; paintAll(); });
    $("pj-dev-back").addEventListener("click", () => { S.devOpen = ""; paintAll(); });
    $("pj-dev-save").addEventListener("click", saveDev);
    $("pj-dev-chat").addEventListener("click", () => { const x = S.dev.find((y) => y.id === S.devOpen); if (x) openChat(x); });
    $("pj-sort").addEventListener("change", (e) => { S.sort = e.target.value; paintAll(); });
    $("pj-back").addEventListener("click", () => { S.open = ""; paintAll(); });
    $("pj-d-edit").addEventListener("click", () => { const p = host().list().find((x) => x.id === S.open); if (p) host().edit(p); });
    $("pj-d-ins").addEventListener("click", () => $("pj-d-edit").click());
    $("pj-d-chat").addEventListener("click", () => { const p = host().list().find((x) => x.id === S.open); if (p) host().newChat(p); });
  });

  // For the Ctrl+K palette: a way to land on one card.
  function openDev(id) { S.tab = "dev"; S.open = ""; S.devOpen = id; }
  window.Projects = { show, hide, refresh, signals, openDev };
})();
