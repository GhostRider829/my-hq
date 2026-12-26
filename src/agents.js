// The Agents pane: channels by area of work, and the agents that answer in them.
// The core owns everything (channels.rs). This page shows it and refetches when told.
(function () {
  const $ = (id) => document.getElementById(id);
  const esc = window.Markdown.esc, md = window.Markdown.render;
  const MAIN = "all";
  const A = {
    open: false, data: null, id: localStorage.getItem("hq-channel") || MAIN,
    next: 0, items: 0, cut: false, tools: null, rows: {}, by: "", // the log on screen
    partial: {},      // conv -> { who, text, el, done }
    cards: {},        // conv + request -> element
    drafts: {}, files: {}, sending: false, checked: false,
  };
  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  function btn(cls, text, run, title) {
    const b = el("button", cls, text);
    b.type = "button";
    if (title) b.title = title;
    b.addEventListener("click", run);
    return b;
  }
  const chan = (id) => A.data && A.data.channels.find((c) => c.id === (id || A.id));
  const agent = (id) => A.data && A.data.agents.find((a) => a.id === id);
  const files = () => A.files[A.id] || (A.files[A.id] = []);
  const list = (names) => names.length < 2 ? names.join("") : names.slice(0, -1).join(", ") + " and " + names[names.length - 1];
  const oneLine = (t) => String(t || "").replace(/[*_`#>]+/g, "").replace(/\s+/g, " ").trim();

  let hintTimer = 0;
  function hint(text, bad) {
    clearTimeout(hintTimer);
    const h = $("ch-hint");
    h.textContent = text || h.dataset.rest;
    h.classList.toggle("bad", !!bad);
    h.classList.toggle("say", !!text);
    if (text) hintTimer = setTimeout(() => hint(""), bad ? 12000 : 6000);
  }

  // ---------------------------------------------------------------- fetching
  // One refresh at a time. Events that land during one ask for another right after.
  let timer = 0, running = false, again = false;
  function pull(wait) {
    if (running) { again = true; return; }
    if (timer) return;
    timer = setTimeout(async () => {
      timer = 0; running = true;
      try { await refresh(); } finally {
        running = false;
        if (again) { again = false; pull(); }
      }
    }, wait == null ? 120 : wait);
  }
  async function refresh() {
    try {
      A.data = await HQ.call("chan.list");
      badge();
      if (!A.open) return;
      if (!chan()) { select(MAIN); return; }
      const id = A.id, fresh = A.next === 0;
      const log = await HQ.call("chan.log", { channel: id, after: A.next });
      if (id !== A.id) { again = true; return; }
      paint(log, fresh);
    } catch (e) { if (A.open) hint(String(e), true); }
  }
  function badge() {
    const nav = document.querySelector('.nav[data-pane="agents"]');
    if (!nav) return;
    const n = A.data.cards.length;
    if (n) nav.dataset.live = "wait";
    else if (A.data.channels.some((c) => c.busy.length)) nav.dataset.live = "run";
    else delete nav.dataset.live;
    nav.title = n ? "Agents, " + n + (n === 1 ? " thing needs you" : " things need you") : "Agents";
  }

  // ---------------------------------------------------------------- left side
  function status(c) {
    if (c.main) {
      const n = A.data.cards.length;
      if (n) return ["wait", n === 1 ? "1 thing needs you" : n + " things need you"];
    }
    if (c.waiting.length) return ["wait", list(c.waiting) + (c.waiting.length > 1 ? " need you" : " needs you")];
    if (c.busy.length) return ["run", list(c.busy) + (c.busy.length > 1 ? " are working" : " is working")];
    if (c.last) return [c.last.bad ? "bad" : "idle", oneLine(c.last.text)];
    return ["idle", c.main ? "Sees every channel" : "Nothing yet"];
  }
  function paintSide() {
    const box = $("ch-side"), at = box.scrollTop;
    box.innerHTML = "";
    const row = (c) => {
      const [dot, text] = status(c);
      const b = btn("sess" + (c.id === A.id ? " on" : ""), null, () => { select(c.id); drawer(false); });
      b.dataset.channel = c.id;
      if (c.id === A.id) b.setAttribute("aria-current", "true");
      b.innerHTML = '<div class="sess-t">' + (c.main ? "" : '<span class="ch-hash">#</span>') + esc(c.name) + '</div><div class="sess-m"><span class="sdot ' + dot + '"></span><span class="p"></span></div>';
      b.querySelector(".p").textContent = text;
      return b;
    };
    const group = (name, label, run, title) => { const g = el("div", "ch-grp", name); g.appendChild(btn("pill ghost", label, run, title)); return g; };
    box.appendChild(row(chan(MAIN)));
    box.appendChild(group("Channels", "Add", () => channelModal(null), "Add a channel"));
    for (const c of A.data.channels) if (!c.main) box.appendChild(row(c));
    box.appendChild(group("Agents", "Manage", () => agentsModal(), "Add, edit or remove agents"));
    for (const a of A.data.agents) {
      const b = btn("ch-agent", null, () => agentsModal(a.id), a.problem || a.note || a.name);
      b.dataset.agent = a.id;
      b.append(el("span", "sdot " + (a.state === "ok" ? "ok" : a.state === "error" ? "bad" : "idle")), document.createTextNode(a.name), el("span", "ch-st", a.label));
      box.appendChild(b);
    }
    box.scrollTop = at;
  }
  function drawer(on) {
    $("ch-aside").classList.toggle("open", on);
    $("ch-scrim").classList.toggle("open", on);
  }

  // ---------------------------------------------------------------- the open channel
  const LOG = () => $("ch-log");
  const atEnd = () => { const l = LOG(); return l.scrollHeight - l.scrollTop - l.clientHeight < 80; };
  const toEnd = () => { const l = LOG(); l.style.scrollBehavior = "auto"; l.scrollTop = l.scrollHeight; l.style.scrollBehavior = ""; };

  function select(id) {
    if (!chan(id)) return;
    if (id !== A.id) { A.drafts[A.id] = $("ch-in").value; $("ch-in").value = A.drafts[id] || ""; }
    A.id = id;
    localStorage.setItem("hq-channel", id);
    clear();
    closePick();
    paintHead(); paintSide(); paintFiles(); grow();
    pull(0);
    if (window.innerWidth > 820) $("ch-in").focus();
  }
  function clear() {
    Object.assign(A, { next: 0, items: 0, cut: false, tools: null, rows: {}, by: "", partial: {}, cards: {} });
    for (const x of ["ch-over", "ch-items", "ch-live", "ch-cards"]) $(x).innerHTML = "";
  }
  function paintHead() {
    const c = chan(), [dot, text] = status(c);
    const live = c.waiting.length || c.busy.length || (c.main && A.data.cards.length);
    $("ch-name").textContent = c.name;
    $("ch-sub").innerHTML = '<span class="sdot ' + (live ? dot : "idle") + '"></span><span></span>';
    $("ch-sub").lastChild.textContent = live ? text : c.cwd ? "Works in " + c.cwd : list(c.agents.map((a) => agent(a).name));
    $("ch-new").hidden = !A.items;
    const who = agent(c.answers);
    $("ch-who").textContent = who ? who.name + " answers" : "No agent";
    $("ch-in").placeholder = "Message " + c.name + ". Type @ to pick who answers.";
    paintSend();
  }
  // What the main channel shows above its own conversation: every other channel.
  function paintOver() {
    const box = $("ch-over");
    box.innerHTML = "";
    const c = chan();
    if (c.main) {
      const top = el("div", "ch-top");
      top.appendChild(el("h2", "", "Channels"));
      for (const x of A.data.channels) {
        if (x.main) continue;
        const [dot, text] = status(x), b = btn("ch-row", null, () => select(x.id));
        b.dataset.channel = x.id;
        b.append(el("span", "sdot " + dot), el("span", "ch-n", x.name), el("span", "ch-l", text), el("span", "ch-w", x.last && !x.busy.length && !x.waiting.length ? x.last.who : ""));
        top.appendChild(b);
      }
      if (A.data.channels.length < 2) top.appendChild(el("p", "ch-note", "No other channels. Add one on the left."));
      box.appendChild(top);
    } else if (!A.items && !A.data.cards.some((x) => x.channel === c.id)) {
      const e = el("div", "empty");
      e.appendChild(el("p", "", "Nothing here yet. " + (agent(c.answers) ? agent(c.answers).name : "The agent") + " answers unless you name someone with @."));
      box.appendChild(e);
    }
    if (A.cut) box.appendChild(el("p", "ch-note", "Older messages are kept, but not shown here."));
  }
  function by(name) {
    // The name only where the speaker changes.
    if (A.by === name) return null;
    A.by = name;
    return el("span", "ch-by", name);
  }
  function toolRow(key, text, detail, sub, cls) {
    if (!A.tools) { A.tools = el("div", "tools"); $("ch-items").appendChild(A.tools); }
    const r = el("button", "tool" + (sub ? " sub" : "") + (cls ? " " + cls : ""));
    r.append(el("span", "s"), el("span", "t", text));
    r.title = "Show details";
    r.detail = detail || "";
    r.addEventListener("click", () => {
      const n = r.nextElementSibling;
      if (n && n.classList.contains("tool-detail")) { n.remove(); return; }
      r.after(el("div", "tool-detail", (r.detail || "(no details)") + (r.result ? "\n\n" + r.result : "")));
    });
    A.tools.appendChild(r);
    if (key) A.rows[key] = r;
  }
  function item(e) {
    const box = $("ch-items"), key = e.agent + "/" + e.id;
    if (e.kind === "tool") { toolRow(key, e.text, e.detail, e.sub); return; }
    if (e.kind === "tool_done") {
      const r = A.rows[key];
      if (r) { r.classList.add(e.bad ? "bad" : "ok"); r.result = e.text; }
      return;
    }
    if (e.kind === "answer") { toolRow(null, e.text + ": " + e.title, e.detail, false, e.ok ? "ok" : "bad"); return; }
    A.tools = null;
    if (e.kind === "user") {
      A.by = "";
      const m = el("div", "msg user");
      m.appendChild(el("div", "bubble", e.text || "(files)"));
      if (e.files && e.files.length) m.appendChild(el("span", "ch-by", e.files.map((f) => f.split(/[\\/]/).pop()).join(", ")));
      box.appendChild(m);
    } else if (e.kind === "text") {
      const m = el("div", "msg assistant"), n = by(e.who), b = el("div", "md");
      if (n) m.appendChild(n);
      b.innerHTML = md(e.text);
      m.appendChild(b);
      box.appendChild(m);
    } else if (e.kind === "note") {
      A.by = "";
      box.appendChild(el("div", "ch-note" + (e.bad ? " bad" : ""), e.text));
    } else if (e.kind === "line") {
      A.by = ""; A.partial = {}; A.rows = {};
      box.appendChild(el("div", "ch-line", e.text));
    }
  }
  function paintLive() {
    const box = $("ch-live"), end = atEnd();
    box.innerHTML = "";
    for (const p of Object.values(A.partial)) {
      if (!p.text) continue;
      const m = el("div", "msg assistant"), b = el("div", "md");
      if (A.by !== p.who) m.appendChild(el("span", "ch-by", p.who));
      b.innerHTML = md(p.text);
      m.appendChild(b);
      box.appendChild(m);
    }
    if (end) toEnd();
  }
  let raf = 0;
  const soonLive = () => { if (!raf) raf = requestAnimationFrame(() => { raf = 0; paintLive(); }); };

  // Approval cards. The main channel shows the ones from every channel. A card that is
  // still open keeps its element, so a half-picked answer survives a refresh.
  function paintCards() {
    const box = $("ch-cards"), want = A.data.cards.filter((x) => A.id === MAIN || x.channel === A.id), keep = {};
    let added = false;
    for (const x of want) {
      const key = x.conv + "|" + x.event.request_id;
      keep[key] = A.cards[key] || (added = true, box.appendChild(card(x)));
    }
    for (const [k, c] of Object.entries(A.cards)) if (!keep[k]) c.remove();
    A.cards = keep;
    return added;
  }
  function card(x) {
    const ev = x.event, q = ev.questions && !Array.isArray(ev.questions) ? ev.questions : {};
    const send = async (decision, answers) => {
      const bs = [...c.querySelectorAll("button")];
      bs.forEach((b) => { b.disabled = true; });
      try { await HQ.call("chan.answer", { conv: x.conv, request_id: ev.request_id, decision, answers }); pull(0); }
      catch (e) { hint(String(e), true); bs.forEach((b) => { b.disabled = false; }); pull(0); }
    };
    const c = window.HQApp.permCard(ev, x.agent_name + (x.channel === A.id ? "" : " in " + x.channel_name), send);
    if (ev.kind === "acp") {
      const ok = c.querySelector(".pill.ok");
      if (q.always) ok.after(btn("pill", "Allow for this job", () => send("always"), "Stop asking about this kind of thing until the job ends"));
      if (q.once === false) ok.remove();
    }
    return c;
  }

  function paint(log, fresh) {
    const end = fresh || atEnd();
    if (log.cut) A.cut = true;
    for (const [k, p] of Object.entries(A.partial)) if (p.done) delete A.partial[k];
    for (const e of log.items) item(e);
    A.items += log.items.length;
    A.next = log.next;
    if (fresh) for (const p of log.partial) if (!A.partial[p.conv]) A.partial[p.conv] = { who: p.who, text: p.text };
    paintSide(); paintHead(); paintOver();
    const asked = paintCards();
    paintLive();
    if (end || asked) toEnd();
  }

  // From the core, through app.js. `ch:<channel>` = something changed there;
  // `ch:<channel>:<agent>:<job>` = an agent's own event.
  function event(conv, e) {
    if (e.type === "text_delta") {
      if (!A.open || conv.split(":")[1] !== A.id) return;
      const p = A.partial[conv];
      const x = !p || p.done ? (A.partial[conv] = { who: (agent(conv.split(":")[2]) || { name: "Agent" }).name, text: "" }) : p;
      x.text += e.text;
      soonLive();
      return;
    }
    if ((e.type === "text" && !e.sub) || e.type === "result" || e.type === "exited") if (A.partial[conv]) A.partial[conv].done = true;
    pull(A.open ? null : 500);
  }

  // ---------------------------------------------------------------- composer
  const live = () => { const c = chan(); return !!c && (c.busy.length || c.waiting.length) > 0; };
  function grow() {
    const t = $("ch-in");
    t.style.height = "auto";
    t.style.height = Math.min(t.scrollHeight, window.innerHeight * 0.4) + "px";
    paintSend();
  }
  function paintSend() {
    const b = $("ch-send"), empty = !$("ch-in").value.trim() && !files().length;
    const stop = empty && live();
    b.dataset.mode = stop ? "stop" : "send";
    b.disabled = (empty && !stop) || A.sending;
    b.title = stop ? "Stop (Esc)" : "Send";
    b.setAttribute("aria-label", stop ? "Stop" : "Send");
  }
  async function send() {
    const text = $("ch-in").value.trim(), id = A.id, had = files().slice();
    if (A.sending || (!text && !had.length)) return;
    A.sending = true;
    $("ch-in").value = ""; A.files[id] = [];
    closePick(); paintFiles(); grow(); hint("");
    try {
      await HQ.call("chan.send", { channel: id, text, attachments: had.map((f) => f.path) });
      if (id === A.id) toEnd();
    } catch (e) {
      // Nothing was sent: their words go back in the box.
      A.files[id] = had.concat(A.files[id] || []);
      if (id === A.id) { const b = $("ch-in"); b.value = b.value ? text + "\n" + b.value : text; }
      else A.drafts[id] = text;
      hint(String(e), true);
    }
    A.sending = false;
    paintFiles(); grow();
    pull(0);
  }
  async function stop() {
    if (!live()) return;
    try { await HQ.call("chan.stop", { channel: A.id }); hint("Stopping."); } catch (e) { hint(String(e), true); }
    pull(0);
  }

  function paintFiles() {
    const box = $("ch-files");
    box.innerHTML = "";
    for (const f of files()) {
      const c = el("div", "file");
      c.append(el("div", "file-n", f.name));
      c.title = f.path;
      const x = btn("file-x", "×", () => { A.files[A.id] = files().filter((g) => g !== f); paintFiles(); }, "Remove");
      x.setAttribute("aria-label", "Remove " + f.name);
      c.appendChild(x);
      box.appendChild(c);
    }
    paintSend();
  }
  const add = (id, got) => { const l = A.files[id] || (A.files[id] = []); for (const f of got) if (!l.some((g) => g.path === f.path)) l.push(f); if (id === A.id) paintFiles(); };
  async function addPaths(paths) {
    const id = A.id;
    if (!paths.length) return;
    try { add(id, await HQ.call("attach.info", { paths })); } catch (e) { hint(String(e), true); }
  }
  async function addBlobs(blobs) {
    const id = A.id;
    for (const f of blobs) {
      try { add(id, [await HQ.call("attach.save", { name: f.name || "file", data: await window.HQApp.toBase64(f) })]); }
      catch (e) { hint(String(e), true); }
    }
  }

  // The list of agents over the box: opened by typing @, or by the "answers" button.
  let pick = null; // { rows, on, choose }
  function closePick() { pick = null; $("ch-pop").hidden = true; $("ch-pop").innerHTML = ""; }
  function openPick(rows, choose) {
    const box = $("ch-pop");
    box.innerHTML = "";
    if (!rows.length) { closePick(); return; }
    pick = { rows, on: 0, choose };
    rows.forEach((a, i) => {
      const b = btn(i ? "" : "on", null, () => choose(a));
      b.setAttribute("role", "option");
      b.append(el("span", "", a.name), el("span", "", a.label));
      b.addEventListener("mousedown", (e) => e.preventDefault()); // keep the caret
      box.appendChild(b);
    });
    box.hidden = false;
  }
  function movePick(by) {
    const bs = [...$("ch-pop").children];
    bs[pick.on].classList.remove("on");
    pick.on = (pick.on + by + bs.length) % bs.length;
    bs[pick.on].classList.add("on");
  }
  function atPick() {
    const t = $("ch-in"), m = /(^|\s)@([^\s@]*)$/.exec(t.value.slice(0, t.selectionStart));
    if (!m) { closePick(); return; }
    const q = m[2].toLowerCase();
    openPick(chan().agents.map(agent).filter((a) => a.name.toLowerCase().startsWith(q)), (a) => {
      const end = t.selectionStart, start = end - m[2].length;
      t.value = t.value.slice(0, start) + a.name + " " + t.value.slice(end).replace(/^\s/, "");
      t.selectionStart = t.selectionEnd = start + a.name.length + 1;
      closePick(); grow(); t.focus();
    });
  }
  function whoPick() {
    if (pick) { closePick(); return; }
    openPick(chan().agents.map(agent), async (a) => {
      closePick();
      try { await HQ.call("chan.save", { channel: Object.assign({}, chan(), { answers: a.id }) }); } catch (e) { hint(String(e), true); }
      pull(0);
      $("ch-in").focus();
    });
  }

  // ---------------------------------------------------------------- dialogs
  function closeModal() { $("ch-modal").hidden = true; $("ch-box").innerHTML = ""; }
  function modal(title, text) {
    const box = $("ch-box");
    box.innerHTML = "";
    $("ch-modal").setAttribute("aria-label", title);
    box.appendChild(el("h2", "", title));
    if (text) box.appendChild(el("p", "hint", text));
    $("ch-modal").hidden = false;
    return box;
  }
  function field(box, label, input) {
    const l = el("label", "lbl", label);
    input.id = "ch-f-" + label.toLowerCase().replace(/[^a-z]+/g, "-");
    l.htmlFor = input.id;
    box.append(l, input);
    return input;
  }
  function text(value, place, max) {
    const i = el("input", "field");
    i.value = value || ""; i.placeholder = place || ""; i.spellcheck = false;
    if (max) i.maxLength = max;
    return i;
  }
  function check(label, on, side) {
    const l = el("label", "ch-check"), i = el("input");
    i.type = "checkbox"; i.checked = on;
    l.append(i, el("span", "", label));
    if (side) l.appendChild(el("span", "ch-st", side));
    l.input = i;
    return l;
  }
  // The first click asks, the second one does it.
  function sure(label, ask, run) {
    const b = btn("pill", label, () => {
      if (b.dataset.sure) { run(); return; }
      b.dataset.sure = "1"; b.textContent = ask; b.classList.add("no");
      setTimeout(() => { delete b.dataset.sure; b.textContent = label; b.classList.remove("no"); }, 5000);
    });
    return b;
  }
  function buttons(box, err, ...bs) {
    const r = el("div", "ch-acts");
    r.append(...bs);
    box.append(err, r);
  }

  function channelModal(c) {
    const box = modal(c ? c.name : "New channel", c && c.main ? "The main channel. It sees every other channel and shows what needs you." : "One area of work, with its own conversation and agents.");
    const name = c && c.main ? null : field(box, "Name", text(c && c.name, "Fitness", 30));
    const cwd = text(c && c.cwd, "Empty: each agent gets its own scratch folder");
    const l = el("label", "lbl", "Folder"); cwd.id = "ch-f-folder"; l.htmlFor = cwd.id;
    const row = el("div", "row"); cwd.classList.add("grow");
    row.append(cwd);
    if (HQ.isTauri) row.append(btn("pill", "Browse", async () => { const p = await HQ.pickFolder(cwd.value); if (p) cwd.value = p; }));
    box.append(l, row);
    box.appendChild(el("div", "lbl", "Agents"));
    const has = c ? c.agents : chan(MAIN).agents, checks = el("div"), who = el("select", "field");
    const boxes = A.data.agents.map((a) => { const k = check(a.name, has.includes(a.id), a.label); k.input.value = a.id; checks.appendChild(k); return k.input; });
    const fill = () => {
      const now = who.value || (c ? c.answers : "claude");
      who.innerHTML = "";
      for (const i of boxes) if (i.checked) { const o = el("option", "", agent(i.value).name); o.value = i.value; o.selected = i.value === now; who.appendChild(o); }
    };
    boxes.forEach((i) => i.addEventListener("change", fill));
    box.appendChild(checks);
    field(box, "Who answers when you name nobody", who);
    fill();
    const shared = check("Agents here get the shared context", c ? c.shared : true);
    box.appendChild(shared);
    const err = el("p", "hint err");
    const save = btn("pill accent", c ? "Save" : "Add channel", async () => {
      err.textContent = "";
      try {
        const r = await HQ.call("chan.save", { channel: { id: c ? c.id : "", name: name ? name.value : "", cwd: cwd.value, agents: boxes.filter((i) => i.checked).map((i) => i.value), answers: who.value, shared: shared.input.checked } });
        A.data = await HQ.call("chan.list");
        closeModal();
        select(r.id);
      } catch (e) { err.textContent = String(e); }
    });
    const acts = [];
    if (c && !c.main) acts.push(sure("Delete", "Delete " + c.name + "?", async () => {
      try { await HQ.call("chan.delete", { channel: c.id }); A.data = await HQ.call("chan.list"); closeModal(); delete A.drafts[c.id]; $("ch-in").value = ""; select(MAIN); }
      catch (e) { err.textContent = String(e); }
    }));
    acts.push(el("span", "sp"), btn("pill ghost", "Cancel", closeModal), save);
    buttons(box, err, ...acts);
    (name || cwd).focus();
  }

  function sharedModal() {
    const box = modal("Shared context", "Every channel gets this, whichever agent answers. That includes agents outside Claude, like Copilot, so leave out anything private.");
    const t = el("textarea", "field");
    t.rows = 10; t.value = A.data.shared; t.setAttribute("aria-label", "Shared context"); t.id = "ch-f-shared";
    t.placeholder = "Who you are, how you want things done, what is going on right now.";
    box.appendChild(t);
    const err = el("p", "hint err");
    buttons(box, err, el("span", "sp"), btn("pill ghost", "Cancel", closeModal), btn("pill accent", "Save", async () => {
      try { await HQ.call("chan.shared", { text: t.value }); closeModal(); hint("Saved. Agents get it with your next message."); pull(0); } catch (e) { err.textContent = String(e); }
    }));
    t.focus();
  }

  const reload = async (focus) => { A.data = await HQ.call("chan.list"); if (A.open && chan()) { paintSide(); paintHead(); paintOver(); } if (!$("ch-modal").hidden) agentsModal(focus); };
  function agentsModal(focus) {
    const box = modal("Agents", "Anything that speaks the Agent Client Protocol can join with one command line. What an agent may do is always your call: its requests come to you as cards.");
    const err = el("p", "hint err"), rows = el("div", "ch-list");
    for (const a of A.data.agents) {
      const it = el("div", "ch-item"), r1 = el("div", "r1");
      it.dataset.agent = a.id;
      r1.append(el("span", "sdot " + (a.state === "ok" ? "ok" : a.state === "error" ? "bad" : "idle")), el("b", "", a.name), el("span", "ch-st", a.label));
      if (a.kind !== "mailbox") {
        const c = btn("pill", "Check", async () => {
          c.disabled = true; c.textContent = "Checking"; err.textContent = "";
          try { await HQ.call("chan.agent_check", { id: a.id }); await reload(a.id); } catch (e) { err.textContent = String(e); c.disabled = false; c.textContent = "Check"; }
        }, "Start it and see if it answers. Uses no credits.");
        r1.appendChild(c);
      }
      if (a.url) r1.appendChild(btn("pill", "Open", () => HQ.openUrl(a.url), a.url));
      r1.appendChild(btn("pill", "Edit", () => agentModal(a)));
      r1.appendChild(sure("Remove", "Remove " + a.name + "?", async () => {
        try { await HQ.call("chan.agent_remove", { id: a.id }); await reload(); } catch (e) { err.textContent = String(e); }
      }));
      const why = [a.note, a.state === "ok" || a.state === "mailbox" ? "" : a.problem, ["missing", "signin", "error"].includes(a.state) ? a.setup : ""].filter(Boolean);
      it.append(r1, el("div", "r2", why.join(" ")));
      rows.appendChild(it);
    }
    box.appendChild(rows);
    buttons(box, err, btn("pill", "Add agent", () => agentModal(null)), el("span", "sp"), btn("pill accent", "Done", closeModal));
    const f = focus && rows.querySelector('[data-agent="' + CSS.escape(focus) + '"]');
    if (f) f.scrollIntoView({ block: "nearest" });
  }
  function agentModal(a) {
    const acp = !a || a.kind === "acp";
    const box = modal(a ? a.name : "Add agent", acp ? "The command starts the agent in Agent Client Protocol mode, for example: opencode acp. Write {cap} where the credit limit goes, if it takes one." : a.note);
    const name = field(box, "Name", text(a && a.name, "OpenCode", 24));
    const cmd = acp ? field(box, "Command", text(a && a.command, "opencode acp")) : null;
    const cap = acp && a && a.has_cap ? field(box, "Credits one job may use", text(String(a.cap || 30))) : null;
    if (cap) { cap.type = "number"; cap.min = 1; cap.max = 200; }
    const err = el("p", "hint err");
    buttons(box, err, el("span", "sp"), btn("pill ghost", "Back", () => agentsModal()), btn("pill accent", a ? "Save" : "Add and check", async (e) => {
      const b = e.currentTarget;
      b.disabled = true; err.textContent = "";
      try {
        const v = { id: a ? a.id : "", name: name.value };
        if (cmd) v.command = cmd.value;
        if (cap) v.cap = Math.round(+cap.value) || 1;
        const r = await HQ.call("chan.agent_save", { agent: v });
        if (!a) { b.textContent = "Checking"; await HQ.call("chan.agent_check", { id: r.id }); }
        await reload(r.id);
      } catch (x) { err.textContent = String(x); b.disabled = false; }
    }));
    name.focus();
  }

  // Agents nobody has tried yet get one quiet check the first time the pane opens.
  async function checkNew() {
    if (A.checked || !A.data) return;
    A.checked = true;
    const fresh = A.data.agents.filter((a) => a.state === "new");
    await Promise.all(fresh.map((a) => HQ.call("chan.agent_check", { id: a.id }).then(() => pull(0), () => {})));
  }

  async function show() {
    A.open = true;
    try { A.data = await HQ.call("chan.list"); } catch (e) { hint(String(e), true); return; }
    badge();
    select(chan() ? A.id : MAIN);
    checkNew();
  }
  function hide() {
    if (!A.open) return;
    A.open = false;
    A.drafts[A.id] = $("ch-in").value;
    closePick(); closeModal(); drawer(false);
  }
  function escape() {
    if (!$("ch-modal").hidden) closeModal();
    else if (pick) closePick();
    else if ($("ch-aside").classList.contains("open")) drawer(false);
    else stop();
  }

  function wire() {
    const t = $("ch-in");
    $("ch-menu").addEventListener("click", () => drawer(true));
    $("ch-scrim").addEventListener("click", () => drawer(false));
    $("ch-share").addEventListener("click", sharedModal);
    $("ch-set").addEventListener("click", () => channelModal(chan()));
    $("ch-new").addEventListener("click", async () => {
      if (live() && !$("ch-new").dataset.sure) {
        hint("An agent is still on this job. Click New job again to end it.", true);
        $("ch-new").dataset.sure = "1";
        setTimeout(() => { delete $("ch-new").dataset.sure; }, 5000);
        return;
      }
      delete $("ch-new").dataset.sure;
      try { await HQ.call("chan.reset", { channel: A.id }); hint("New job. Agents start with a clean slate."); } catch (e) { hint(String(e), true); }
      pull(0);
    });
    $("ch-who").addEventListener("click", whoPick);
    $("ch-send").addEventListener("click", () => ($("ch-send").dataset.mode === "stop" ? stop() : send()));
    $("ch-attach").addEventListener("click", async () => {
      const paths = await HQ.pickFiles((chan() || {}).cwd);
      if (paths) addPaths(paths); else $("ch-file").click();
    });
    $("ch-file").addEventListener("change", (e) => { addBlobs([...e.target.files]); e.target.value = ""; });
    t.addEventListener("input", () => { grow(); atPick(); });
    t.addEventListener("blur", () => setTimeout(() => { if (document.activeElement !== t) closePick(); }, 150));
    t.addEventListener("paste", (e) => {
      const f = [...((e.clipboardData && e.clipboardData.files) || [])];
      if (f.length) { e.preventDefault(); addBlobs(f); }
    });
    t.addEventListener("keydown", (e) => {
      if (pick && !e.isComposing) {
        if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); movePick(e.key === "ArrowDown" ? 1 : -1); return; }
        if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); pick.choose(pick.rows[pick.on]); return; }
      }
      if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); }
    });
    $("ch-modal").addEventListener("mousedown", (e) => { if (e.target === $("ch-modal")) closeModal(); });
    // Links in replies behave as they do in Talk (markdown.js handles the click).
    if (!document.body.classList.contains("prof-guest")) HQ.call("chan.list").then((d) => { if (!A.data) { A.data = d; badge(); } }, () => {});
  }

  window.Agents = { show, hide, event, escape, addPaths, addBlobs, get open() { return A.open; } };
  wire();
})();
