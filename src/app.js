// The Talk pane, the rail and System. Everything goes through window.HQ (api.js).
(function () {
  const $ = (id) => document.getElementById(id);
  const esc = window.Markdown.esc;
  const md = window.Markdown.render;

  // Things shared by every tab.
  const G = { defaultCwd: "", sessions: [], status: null, n: 0, tabs: [], ready: false, caps: { commands: [], models: [] }, gemini: [] };

  // One tab = one conversation with its own claude process. Tabs keep working
  // while another one is on screen; only closing a tab or Stop ends its work.
  function makeTab(o) {
    o = o || {};
    G.n += 1;
    const box = document.createElement("div");
    box.className = "tablog";
    return {
      conv: "c" + Date.now().toString(36) + G.n + Math.random().toString(36).slice(2, 7), // id of its claude process in the core
      started: false,      // a process exists (or existed) for this tab
      resume: o.session || null, // session id to continue on the next start
      sessionId: o.session || null,
      loaded: !o.session,  // history drawn
      cwd: o.cwd || G.defaultCwd,
      title: o.title || "New session",
      model: o.model || "",
      project: o.project || "",
      agent: o.agent || "",  // name of the outside agent that started it, "" = the user
      agentMode: "manual",   // where its approvals go back to after a plan
      effort: o.effort || "",
      mode: o.mode || "",  // approvals for this chat; "" = the System setting
      files: [],           // attachments waiting to be sent
      cache: null,         // { tokens, ttl, at } of the last API reply
      realModel: "",
      windows: {},         // context size per model
      busy: false,         // the main thread is in a turn
      tasks: [],           // background subagents / commands still running
      steps: {},           // task id -> what it is doing
      live: null,          // the assistant bubble being streamed
      liveText: "",
      tools: null,         // current group of tool rows
      toolRows: {},
      waiting: 0,          // approval cards nobody answered yet
      run: ["", "Idle"],
      unread: false,
      draft: "",
      scroll: null,
      usedAt: Date.now(),
      box,
    };
  }
  // S is the tab the code below is working on. It is the tab on screen, except
  // inside withTab(), which points it at a background tab while handling its events.
  let shown = makeTab();
  let S = shown;
  G.tabs.push(shown);
  function withTab(t, fn) { const prev = S; S = t; try { return fn(); } finally { S = prev; } }
  const onScreen = () => S === shown;
  const working = (t) => t.busy || t.tasks.length > 0 || !!t.wrap;
  const blank = (t) => !t.started && !t.resume && !t.box.childElementCount && !t.files.length;

  // ---------------------------------------------------------------- helpers
  function baseName(p) { return String(p || "").replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p; }
  function ago(ms) {
    const s = (Date.now() - ms) / 1000;
    if (s < 60) return "now";
    if (s < 3600) return Math.floor(s / 60) + "m";
    if (s < 86400) return Math.floor(s / 3600) + "h";
    const d = new Date(ms);
    return (d.getMonth() + 1) + "/" + d.getDate();
  }
  function scrollDown(force) {
    if (!onScreen()) return;
    const log = $("log");
    const near = log.scrollHeight - log.scrollTop - log.clientHeight < 160;
    if (force || near) log.scrollTop = log.scrollHeight;
  }
  function add(el, force) {
    if (onScreen()) $("empty").hidden = true;
    S.box.appendChild(el);
    scrollDown(force);
    return el;
  }
  function div(cls, html) { const d = document.createElement("div"); d.className = cls; if (html != null) d.innerHTML = html; return d; }

  // Two letters for an outside agent: "Codex" is CO, "Night Shift" is NS.
  function agentBadge(name) {
    const b = document.createElement("span");
    const w = name.trim().split(/\s+/);
    b.className = "abadge";
    b.textContent = (w.length > 1 ? w[0][0] + w[1][0] : name.trim().slice(0, 2)).toUpperCase();
    b.title = name + " (agent)";
    b.setAttribute("aria-label", name + ", agent");
    return b;
  }

  function setRun(state, text) {
    S.run = [state || "", text];
    if (onScreen()) paintHead();
    paintTabs();
  }
  // The honest state: a turn that ended while subagents still run is not "Done".
  function refreshRun(idleState, idleText) {
    if (S.waiting > 0) return setRun("needs", "Needs you");
    if (S.busy) return setRun("working", "Working");
    if (S.tasks.length) {
      const a = S.tasks.filter((t) => t.kind === "agent").length, c = S.tasks.length - a;
      const bits = [];
      if (a) bits.push(a + (a === 1 ? " agent" : " agents"));
      if (c) bits.push(c + (c === 1 ? " command" : " commands"));
      return setRun("working", bits.join(" and ") + " still running");
    }
    if (S.wrap) return setRun("working", "Reading the results");
    setRun(idleState || "", idleText || "Idle");
  }
  // Between an agent finishing and Claude starting the turn that uses its report
  // there is a short gap. That is still work, not "Done".
  function wrapUp() {
    const t = S;
    endWrap();
    t.wrap = setTimeout(() => { t.wrap = 0; withTab(t, () => refreshRun("done", "Done")); }, 5000);
  }
  function endWrap() { clearTimeout(S.wrap); S.wrap = 0; }
  function paintHead() {
    $("run-dot").className = "dot " + S.run[0];
    $("run-text").textContent = S.run[1];
    $("chat-title").textContent = S.title; $("chat-title").title = S.title;
    $("sid").textContent = S.sessionId ? S.sessionId.slice(0, 8) : ""; $("sid").title = S.sessionId || "";
    $("agent-chip").hidden = !S.agent;
    $("agent-chip").textContent = S.agent ? "Started by " + S.agent + ", agent" : "";
    $("folder-name").textContent = baseName(S.cwd);
    $("btn-folder").title = "Working folder: " + S.cwd;
    $("empty-folder").textContent = baseName(S.cwd);
    paintSend();
    paintTasks();
    paintBar();
    paintProjChip();
  }
  // Empty box while it works = Stop. Something typed = Send, which adds to the running job.
  function paintSend() {
    const typed = $("input").value.trim() || shown.files.length || rec;
    const stopping = working(shown) && !typed;
    const btn = $("btn-send");
    btn.dataset.mode = stopping ? "stop" : "send";
    btn.setAttribute("aria-label", stopping ? "Stop" : "Send");
    btn.disabled = !stopping && !typed;
    btn.title = stopping ? "Stop (Esc)" : working(shown) ? "Send now, Claude picks it up without stopping (Enter)" : "Send (Enter)";
  }
  function paintTasks() {
    const el = $("tasks");
    el.innerHTML = "";
    for (const t of shown.tasks) {
      const r = div("task", '<span class="dot working"></span><b></b><span class="step"></span>');
      r.querySelector("b").textContent = (t.kind === "agent" ? "Agent: " : "") + t.label;
      const step = shown.steps[t.id] || "";
      r.querySelector(".step").textContent = step === t.label ? "" : step;
      el.appendChild(r);
    }
  }
  function setBusy(b) {
    S.busy = b;
    if (b) refreshRun(); else if (onScreen()) paintSend();
  }
  function banner(html) {
    const b = $("banner");
    if (!html) { b.hidden = true; b.innerHTML = ""; return; }
    b.innerHTML = html; b.hidden = false;
  }
  function setTitle(t) { S.title = t; if (onScreen()) paintHead(); paintTabs(); saveTabs(); }
  function setCwd(p) { S.cwd = p; if (onScreen()) paintHead(); saveTabs(); }
  function setSid(id) { if (S.sessionId === id) return; S.sessionId = id; if (onScreen()) paintHead(); saveTabs(); }

  // ---------------------------------------------------------------- tabs
  function paintTabs() {
    const strip = $("tabs");
    strip.innerHTML = "";
    G.tabs.forEach((t, i) => {
      const b = div("tab" + (t === shown ? " on" : ""));
      b.setAttribute("role", "tab");
      b.setAttribute("aria-selected", t === shown ? "true" : "false");
      b.tabIndex = 0;
      b.title = (t.agent ? "Started by " + t.agent + " (agent)\n" : "") + t.title + "\n" + t.cwd + "\n" + t.run[1] + (t.handedOff ? "\nHanded off: closes when Done" : "");
      if (t.handedOff) b.classList.add("handed");
      const state = t.waiting > 0 ? "needs" : working(t) ? "working" : t.unread ? (t.run[0] === "err" ? "err" : "done") : "";
      b.innerHTML = '<span class="dot ' + state + '"></span><span class="tab-t"></span><button class="tab-x" title="Close tab (Ctrl+W)" aria-label="Close tab"></button>';
      b.querySelector(".tab-t").textContent = t.title;
      if (t.agent) b.insertBefore(agentBadge(t.agent), b.querySelector(".tab-t"));
      const x = b.querySelector(".tab-x");
      x.textContent = t.confirm ? "Stop it?" : "\u00d7";
      x.classList.toggle("ask", !!t.confirm);
      x.addEventListener("click", (e) => { e.stopPropagation(); closeTab(t); });
      b.addEventListener("click", () => showTab(t));
      b.addEventListener("auxclick", (e) => { if (e.button === 1) { e.preventDefault(); closeTab(t); } });
      b.addEventListener("keydown", (e) => { if (e.target === b && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); showTab(t); } });
      b.dataset.i = i;
      strip.appendChild(b);
    });
    const on = strip.querySelector(".tab.on");
    if (on) {
      if (on.offsetLeft < strip.scrollLeft) strip.scrollLeft = on.offsetLeft;
      else if (on.offsetLeft + on.offsetWidth > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = on.offsetLeft + on.offsetWidth - strip.clientWidth;
    }
  }
  let saveTimer = 0;
  function saveTabs() {
    if (!G.ready) return;
    keepTaskChats();
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      const keep = G.tabs.filter((t) => t.sessionId);
      const state = {
        tabs: keep.map((t) => ({ session: t.sessionId, cwd: t.cwd, title: t.title, model: t.model, effort: t.effort, mode: t.mode, project: t.project, agent: t.agent })),
        active: shown.sessionId || "",
      };
      HQ.call("tabs.set", { state }).catch((e) => console.debug("tabs not saved:", e));
    }, 300);
  }
  // Put a tab on screen. The one it replaces keeps running.
  function showTab(t) {
    const log = $("log");
    if (t !== shown) {
      shown.draft = $("input").value;
      shown.scroll = log.scrollHeight - log.scrollTop - log.clientHeight < 160 ? null : log.scrollTop;
      shown.usedAt = Date.now();
      shown.box.remove();
      shown = t; S = t;
      $("input").value = t.draft;
      closePop();
    }
    if (t.box.parentNode !== log) log.appendChild(t.box);
    t.unread = false;
    t.usedAt = Date.now();
    $("empty").hidden = t.box.childElementCount > 0;
    paintFiles();
    grow();
    paintHead(); paintTabs(); markActive(); saveTabs();
    log.style.scrollBehavior = "auto";
    log.scrollTop = t.scroll == null ? log.scrollHeight : t.scroll;
    log.style.scrollBehavior = "";
    closeDrawer();
    if (!t.loaded) loadHistory(t);
    if (!$("pane-talk").hidden) $("input").focus();
    closeHandedOff();
  }
  function newTab(o) {
    // A blank tab already open is the new tab.
    const spare = !o && G.tabs.find(blank);
    const t = spare || makeTab(Object.assign({ cwd: shown.cwd, model: shown.model, effort: shown.effort, mode: shown.mode === "plan" ? "" : shown.mode }, o));
    if (!spare) G.tabs.push(t);
    showTab(t);
    closeStale();
    return t;
  }
  // A new chat sweeps the old ones. A quiet tab goes once it has been off screen for
  // 30 minutes, or once its chat is too big to be worth continuing. Closing only frees the
  // claude process: the transcript stays in the sidebar and the next message resumes it.
  // Never touches a tab that is working, waiting on an approval, or holds an unsent draft.
  const STALE_MS = 30 * 60 * 1000;
  const BIG_CHAT_TOKENS = 150000;
  function closeStale() {
    for (const t of G.tabs.slice()) {
      if (t === shown || working(t) || t.waiting || t.draft.trim() || t.files.length) continue;
      const big = !!t.cache && t.cache.tokens >= BIG_CHAT_TOKENS;
      const stale = Date.now() - t.usedAt >= STALE_MS;
      if (big || stale) closeTab(t);
    }
  }
  // A tab can go without losing anything: nothing running, no approval waiting, nothing
  // typed or attached, and it is not the one on screen (where you may be reading or typing).
  const finished = (t) => t !== shown && !working(t) && !t.waiting && !t.draft.trim() && !t.files.length;
  // A chat that handed off (an open request with closeSource) closes once its turn is Done.
  // Checked after its events and whenever you leave a tab, so a busy or typed-in tab waits.
  function closeHandedOff() {
    for (const t of G.tabs.slice()) if (t.handedOff && finished(t)) closeTab(t);
  }
  // "Close finished tabs" (button, Ctrl+Shift+W): every finished tab goes. Sessions keep them.
  function closeFinished() {
    let n = 0;
    for (const t of G.tabs.slice()) if (finished(t)) { closeTab(t); n += 1; }
    hint(n ? "Closed " + n + " finished tab" + (n === 1 ? "" : "s") + ". They stay in Sessions." : "No finished tabs to close.");
    return n;
  }
  async function closeTab(t) {
    if (working(t) && !t.confirm) {
      // Closing kills the work, so a busy tab asks once.
      t.confirm = true; paintTabs();
      setTimeout(() => { t.confirm = false; paintTabs(); }, 3000);
      return;
    }
    const i = G.tabs.indexOf(t);
    if (i < 0) return;
    G.tabs.splice(i, 1);
    if (!G.tabs.length) G.tabs.push(makeTab({ cwd: t.cwd, model: t.model }));
    if (t === shown) showTab(G.tabs[Math.min(i, G.tabs.length - 1)]);
    paintTabs(); saveTabs();
    if (t.started) { try { await HQ.call("talk.close", { conv: t.conv }); } catch (e) { /* already gone */ } }
  }
  // A quiet tab's claude process (and its MCP servers) costs memory. After half an
  // hour off screen it is put to sleep; the next message resumes the same session.
  async function sleepIdle(maxMs) {
    for (const t of G.tabs) {
      if (t === shown || !t.started || working(t) || t.waiting || !t.sessionId || Date.now() - t.usedAt < maxMs) continue;
      t.resume = t.sessionId; t.started = false;
      try { await HQ.call("talk.close", { conv: t.conv }); } catch (e) { /* already gone */ }
    }
  }

  // ---------------------------------------------------------------- log rows
  function userMsg(text, agent) {
    const m = div("msg user" + (agent ? " by-agent" : ""));
    if (agent) {
      const by = m.appendChild(div("by"));
      by.append(agentBadge(agent), agent + ", agent");
    }
    const cut = text.match(/(?:^|\n\n)Attached files:((?:\n- .+)+)$/);
    const body = cut ? text.slice(0, cut.index) : text;
    if (body) m.appendChild(div("bubble")).textContent = body;
    if (cut) {
      const row = m.appendChild(div("sent-files"));
      for (const l of cut[1].trim().split("\n")) {
        const c = row.appendChild(div("sent-file"));
        c.textContent = baseName(l.slice(2)).replace(/^\d{13}-/, ""); c.title = l.slice(2);
      }
    }
    add(m, true);
    S.tools = null;
  }
  function assistantMsg(text) {
    const m = div("msg assistant");
    const b = div("md", md(text));
    m.appendChild(b);
    add(m);
    S.tools = null;
    return b;
  }
  function errMsg(title, detail) {
    const m = div("msg err", "<div>" + esc(title) + "</div>" + (detail ? "<pre>" + esc(detail) + "</pre>" : ""));
    add(m, true);
    S.tools = null;
  }
  function note(text) { add(div("msg note"), false).textContent = text; }
  function toolRow(id, summary, detail, sub, done) {
    // A subagent's steps go under the last group of tool rows. They arrive while
    // Claude may be mid-sentence, so they must not split the reply.
    const group = sub && S.lastTools ? S.lastTools : S.tools || (S.tools = add(div("tools")));
    if (!sub) S.lastTools = group;
    const r = document.createElement("button");
    r.className = "tool" + (sub ? " sub" : "") + (done ? " ok" : "");
    r.innerHTML = '<span class="s"></span><span class="t"></span>';
    r.querySelector(".t").textContent = summary;
    r.title = "Show details";
    r.dataset.detail = detail || "";
    r.addEventListener("click", () => {
      const next = r.nextElementSibling;
      if (next && next.classList.contains("tool-detail")) { next.remove(); return; }
      const d = div("tool-detail");
      d.textContent = (r.dataset.detail || "(no details)") + (r.dataset.result ? "\n\n" + r.dataset.result : "");
      r.after(d);
    });
    group.appendChild(r);
    if (id) S.toolRows[id] = r;
    scrollDown();
    return r;
  }

  // Streamed text: deltas build a live bubble, the finished block replaces it.
  function paintLive(t) {
    t.raf = 0;
    withTab(t, () => { if (S.live) { S.live.innerHTML = md(S.liveText); scrollDown(); } });
  }
  function onDelta(t) {
    if (!S.live) { S.live = assistantMsg(""); S.liveText = ""; }
    S.liveText += t;
    if (!S.raf) { const t = S; t.raf = requestAnimationFrame(() => paintLive(t)); }
  }
  function onText(t) {
    if (S.live) { S.live.innerHTML = md(t); S.live = null; S.liveText = ""; scrollDown(); }
    else assistantMsg(t);
  }

  // ---------------------------------------------------------------- permissions
  // One card per request. `answer(decision, answers)` resolves it.
  function permCard(p, from, answer) {
    const c = div("card");
    c.dataset.req = p.request_id || p.id;
    const top = div("card-top");
    top.innerHTML = '<span class="dot needs"></span><span>' + (p.kind === "question" ? "Question" : p.kind === "plan" ? "Plan" : "Needs you") + '</span><span class="from"></span>';
    top.querySelector(".from").textContent = from || "";
    c.appendChild(top);
    c.appendChild(div("card-title")).textContent = p.title || p.tool;
    if (p.detail) c.appendChild(document.createElement("pre")).textContent = p.detail;
    const picks = {};
    const qs = Array.isArray(p.questions) ? p.questions : [];
    qs.forEach((q) => {
      c.appendChild(div("q")).textContent = q.question;
      const opts = div("opts");
      (q.options || []).forEach((o) => {
        const b = document.createElement("button");
        b.className = "opt"; b.textContent = o.label; b.title = o.description || o.label;
        b.addEventListener("click", () => {
          if (q.multiSelect) {
            b.classList.toggle("on");
            picks[q.question] = [...opts.querySelectorAll(".opt.on")].map((x) => x.textContent).join(", ");
          } else {
            opts.querySelectorAll(".opt").forEach((x) => x.classList.remove("on"));
            b.classList.add("on");
            picks[q.question] = o.label;
          }
          send.disabled = qs.some((qq) => !picks[qq.question]);
        });
        opts.appendChild(b);
      });
      c.appendChild(opts);
    });
    const row = div("row");
    const send = document.createElement("button");
    if (qs.length) {
      send.className = "pill accent"; send.textContent = "Send answer"; send.disabled = true;
      send.addEventListener("click", () => answer("allow", picks));
    } else {
      send.className = "pill ok"; send.textContent = p.kind === "plan" ? "Approve plan" : "Approve";
      send.addEventListener("click", () => answer("allow"));
    }
    const no = document.createElement("button");
    no.className = "pill no"; no.textContent = qs.length ? "Skip" : "Reject";
    no.addEventListener("click", () => answer("deny"));
    row.append(send, no);
    c.appendChild(row);
    return c;
  }
  function settle(card, text) {
    if (!card) return;
    card.classList.add("settled");
    card.querySelectorAll("button").forEach((b) => b.remove());
    card.querySelector(".card-top span:nth-child(2)").textContent = text;
    card.querySelector(".card-top .dot").className = "dot";
  }
  function inlinePermission(p) {
    const t = S;
    let open = true;
    const done = (text) => { if (!open) return; open = false; t.waiting -= 1; settle(card, text); withTab(t, () => refreshRun()); };
    const card = permCard(p, t.agent ? "in " + t.agent + "'s thread" : "", async (decision, answers) => {
      try {
        await HQ.call("talk.answer", { conv: t.conv, request_id: p.request_id, decision, answers });
        done(decision === "allow" ? (answers ? "Answered" : "Approved") : "Rejected");
        // An approved plan means go: back to the normal mode.
        if (p.kind === "plan" && decision === "allow") withTab(t, () => setOpt("mode", t.agent ? t.agentMode : defaultMode()));
      } catch (e) { done(String(e)); }
    });
    card.hqDone = done;
    t.waiting += 1;
    refreshRun();
    add(card, true);
    S.tools = null;
    if (t.agent && !onScreen()) hint(t.agent + "'s thread needs you: " + t.title);
  }
  function dropCards(text) { S.box.querySelectorAll(".card").forEach((c) => c.hqDone && c.hqDone(text)); }

  // Requests from OTHER Claude sessions (editors, terminals), when a helper app leaves them as files.
  const notchCards = {};
  async function pollNotch() {
    try {
      const r = await HQ.call("notch.pending");
      const items = (r.items || []).filter((p) => !G.tabs.some((t) => t.sessionId && t.sessionId === p.session_id));
      const ids = new Set(items.map((p) => p.id));
      for (const id of Object.keys(notchCards)) if (!ids.has(id)) { notchCards[id].remove(); delete notchCards[id]; }
      for (const p of items) {
        if (notchCards[p.id]) continue;
        const card = permCard(p, (p.name || "Claude") + " (via notch)", async (decision, answers) => {
          try { await HQ.call("notch.respond", { id: p.id, decision, answers }); settle(card, decision === "allow" ? "Approved" : "Rejected"); }
          catch (e) { settle(card, String(e)); }
        });
        const pass = document.createElement("button");
        pass.className = "pill neutral"; pass.textContent = "In editor"; pass.title = "Leave it to the editor's own dialog";
        pass.addEventListener("click", async () => {
          try { await HQ.call("notch.respond", { id: p.id, decision: "pass" }); settle(card, "Handed to the editor"); }
          catch (e) { settle(card, String(e)); }
        });
        card.querySelector(".row").appendChild(pass);
        notchCards[p.id] = card;
        $("approvals").appendChild(card);
      }
    } catch (e) { /* notch folder unreadable: nothing to show */ }
  }

  // ---------------------------------------------------------------- events
  function onEvent(msg) {
    if (msg && msg.event && msg.event.type === "open_requests") { takeOpen(); return; }
    if (msg && msg.event && msg.event.type === "agent_message") { agentMessage(msg.conv, msg.event); return; }
    // Conversations of the Agents pane. Talk never shows them.
    if (msg && String(msg.conv).startsWith("ch:")) { if (window.Agents) window.Agents.event(msg.conv, msg.event); return; }
    if (msg && msg.event && msg.event.type === "tab_data") { if (window.CustomTabs) window.CustomTabs.onData(msg.event); return; }
    const t = msg && G.tabs.find((x) => x.conv === msg.conv);
    if (t) { withTab(t, () => handle(msg.event)); if (t.handedOff) closeHandedOff(); }
  }
  // The tab of an agent's thread, made in the background if there is none. It never takes
  // the screen or the text box from the user.
  function agentTab(th) {
    let t = G.tabs.find((x) => x.conv === th.conv) || (th.session && G.tabs.find((x) => x.sessionId === th.session));
    if (!t) {
      t = makeTab({ session: th.session, cwd: th.cwd, title: th.title, model: th.model });
      G.tabs.push(t);
    }
    Object.assign(t, { conv: th.conv, started: true, resume: null, agent: th.agent_name, mode: th.mode, usedAt: Date.now() });
    if (th.mode === "auto") t.agentMode = "auto";
    if (t === shown) paintBar();
    return t;
  }
  function agentMessage(conv, e) {
    const t = agentTab(e.thread);
    withTab(t, () => {
      if (!t.loaded) {
        t.loaded = true;
        if (e.prior) drawHistory(e.prior);
      }
      userMsg(e.text, e.thread.agent_name);
      t.owed = true;
      setBusy(true);
    });
    saveTabs();
  }
  // After a page reload: threads that kept running, and the cards still waiting on the user.
  async function adoptAgents() {
    try {
      for (const a of await HQ.call("agents.ready")) {
        const t = agentTab(a.thread);
        if (!t.loaded) await loadHistory(t);
        withTab(t, () => {
          if (a.busy) setBusy(true);
          for (const c of a.cards) if (!t.box.querySelector('.card[data-req="' + CSS.escape(c.request_id) + '"]')) inlinePermission(c);
        });
      }
      paintTabs(); saveTabs();
    } catch (e) { console.debug("agents:", e); }
  }
  function handle(e) {
    switch (e.type) {
      case "agent_failed": S.owed = false; setBusy(false); S.started = false; S.resume = S.sessionId; errMsg(e.text); refreshRun("err", "Error"); break;
      // Every turn opens with init, including the ones Claude starts itself when
      // a background agent reports back.
      case "init": endWrap(); S.realModel = e.model; setSid(e.session_id); setBusy(true); break;
      case "cache":
        S.cache = { tokens: e.tokens, ttl: e.ttl_ms || (S.cache && S.cache.ttl) || 3600000, at: Date.now() };
        if (onScreen()) paintCache();
        break;
      case "mode": S.mode = e.mode === "default" ? "manual" : e.mode; if (onScreen()) paintBar(); saveTabs(); break;
      case "caps": G.caps.commands = e.commands; if (e.models.length) G.caps.models = e.models; paintBar(); break;
      case "tasks": {
        const had = S.tasks.length;
        const stopping = S.run[1] === "Stopping";
        S.tasks = e.tasks;
        if (onScreen()) paintTasks();
        if (had && !e.tasks.length && !S.busy && !stopping) wrapUp();
        if (had || e.tasks.length) refreshRun(stopping ? "" : "done", stopping ? "Stopped" : "Done");
        break;
      }
      case "task_step": S.steps[e.id] = e.text; if (onScreen()) paintTasks(); break;
      case "text_delta": onDelta(e.text); break;
      case "text": if (!e.sub) onText(e.text); break;
      case "tool": if (!e.sub) S.live = null; toolRow(e.id, e.summary, e.detail, e.sub); break;
      case "tool_done": {
        const r = S.toolRows[e.id];
        if (r) { r.classList.add(e.is_error ? "bad" : "ok"); r.dataset.result = e.preview; }
        break;
      }
      case "permission": inlinePermission(e); break;
      case "permission_gone": {
        const card = S.box.querySelector('.card[data-req="' + CSS.escape(e.request_id) + '"]');
        if (card && card.hqDone) card.hqDone("Answered somewhere else");
        break;
      }
      case "usage":
        $("usage").textContent = (e.five_hour != null ? "5h " + Math.round(e.five_hour) + "%" : "") + (e.seven_day != null ? "  week " + Math.round(e.seven_day) + "%" : "");
        $("usage").style.color = e.five_hour >= 90 ? "var(--danger)" : e.five_hour >= 70 ? "var(--warn)" : "";
        break;
      case "result": {
        if (S.live) { S.live = null; }
        if (e.bookkeeping && S.owed) break; // your message is still queued behind this
        if (!e.bookkeeping) S.owed = false;
        S.windows = e.windows || {};
        if (onScreen()) paintCache();
        setBusy(false);
        if (e.session_id) setSid(e.session_id);
        if (!S.tasks.length) dropCards("Expired");
        if (!onScreen()) S.unread = true;
        S.usedAt = Date.now();
        if (e.is_error) {
          if (e.auth_problem) banner("Claude Code is not logged in. Open a terminal and run <code>claude auth login</code>, then send again.");
          const stopped = /interrupt|error_during_execution/.test(e.subtype) && !e.text;
          if (stopped) note("Stopped.");
          else errMsg(e.auth_problem ? "Not logged in." : e.subtype === "gemini_error" ? "Gemini reported an error." : "Claude Code reported an error (" + e.subtype + ").", e.text);
          refreshRun(stopped ? "" : "err", stopped ? "Stopped" : "Error");
        } else if (!e.num_turns) {
          refreshRun("done", "Done"); // bookkeeping result after an agent report, nothing was said
        } else {
          refreshRun("done", "Done");
          const secs = (e.duration_ms / 1000).toFixed(1);
          add(div("msg meta")).textContent = secs + " s, " + e.num_turns + (e.num_turns === 1 ? " turn" : " turns");
        }
        loadSessions();
        break;
      }
      case "exited": {
        const died = e.during_turn || S.busy || S.tasks.length > 0;
        endWrap();
        S.owed = false;
        S.tasks = []; S.steps = {};
        dropCards("Expired");
        setBusy(false);
        S.resume = S.sessionId; S.started = false;
        if (died) {
          if (!onScreen()) S.unread = true;
          errMsg("Claude Code stopped unexpectedly" + (e.code != null ? " (exit code " + e.code + ")" : "") + ". Send again to restart it; the session is kept.", e.stderr);
          setRun("err", "Stopped");
        } else if (S.run[0] === "working") setRun("", "Idle");
        if (onScreen()) paintHead();
        break;
      }
      case "log": console.debug("claude:", e.text); break;
    }
  }

  // ---------------------------------------------------------------- actions
  async function send() {
    if (rec) await micStop(true);
    const box = $("input");
    const text = box.value.trim();
    const t = S, files = t.files;
    if (!text && !files.length) return;
    closePop();
    const wasBusy = t.busy;
    userMsg(files.length ? text + "\n\nAttached files:" + files.map((f) => "\n- " + f.path).join("") : text);
    box.value = ""; t.files = []; paintFiles(); grow();
    if (t.title === "New session") setTitle((text || files[0].name).slice(0, 80));
    t.owed = true;
    setBusy(true);
    // One at a time per tab, so two quick messages arrive in order.
    const before = t.sending;
    let release;
    t.sending = new Promise((r) => { release = r; });
    if (before) await before;
    t.started = true;
    try {
      await HQ.call("talk.send", { conv: t.conv, text, cwd: t.cwd, resume: t.resume || "", model: t.model, effort: t.effort, mode: t.mode, project: t.project, attachments: files.map((f) => f.path) });
      t.resume = null;
    } catch (e) {
      withTab(t, () => {
        t.owed = false;
        setBusy(wasBusy);
        refreshRun("err", "Error");
        const msg = String(e);
        if (/not installed/i.test(msg)) banner(esc(msg) + " Then set the path under System.");
        errMsg(msg);
      });
    } finally { release(); }
  }
  async function stop() {
    const t = S;
    if (!working(t)) return;
    endWrap();
    if (!working(t)) return refreshRun("", "Stopped");
    setRun("working", "Stopping");
    try { await HQ.call("talk.stop", { conv: t.conv }); } catch (e) { withTab(t, () => errMsg(String(e))); }
  }
  function openSession(s) {
    const open = G.tabs.find((t) => t.sessionId === s.id);
    if (open) { showTab(open); return; }
    const t = makeTab({ session: s.id, cwd: s.cwd || G.defaultCwd, title: s.title, agent: s.agent });
    if (blank(shown)) G.tabs[G.tabs.indexOf(shown)] = t; else G.tabs.push(t);
    showTab(t);
  }
  function drawHistory(h) {
    if (h.tokens) {
      S.cache = { tokens: h.tokens, ttl: h.ttl_ms || 3600000, at: Date.parse(h.last_at) || 0 };
      S.realModel = h.model;
      if (onScreen()) paintBar();
    }
    if (h.truncated) note("Earlier messages not shown.");
    for (const it of h.items) {
      if (it.role === "user") userMsg(it.text, it.from);
      else if (it.role === "assistant") assistantMsg(it.text);
      else toolRow(null, it.text, "", false, true);
    }
  }
  async function loadHistory(t) {
    t.loaded = true;
    withTab(t, () => setRun("", "Resumed"));
    try {
      const ok = t.cwd ? await HQ.call("fs.check_dir", { path: t.cwd }) : false;
      if (!ok) withTab(t, () => { note("The session's folder is gone (" + t.cwd + "). Using " + G.defaultCwd + "."); setCwd(G.defaultCwd); });
      if (t.sessionId.startsWith("agy:")) {
        withTab(t, () => note("Gemini chat restored. Your next message continues it."));
        return;
      }
      const h = await HQ.call("sessions.history", { id: t.sessionId });
      withTab(t, () => {
        drawHistory(h);
        note("Resumed. Your next message continues this session.");
        scrollDown(true);
      });
    } catch (e) { withTab(t, () => errMsg("Could not load this session.", String(e))); }
  }

  // ---------------------------------------------------------------- the talk bar
  const MODES = [
    ["auto", "Auto", "Routine work runs by itself, risky actions still get stopped."],
    ["manual", "Ask first", "A card for anything that isn't already allowed."],
    ["plan", "Plan", "Looks around and writes a plan. Changes nothing until you approve it."],
  ];
  const EFFORT = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max" };
  function defaultMode() { return G.status && G.status.config.approvals === "ask" ? "manual" : "auto"; }
  function modelInfo(v) { return G.caps.models.find((m) => m.value === (v || G.caps.default || "default")); }
  const isGemini = (v) => !!v && v.startsWith("gemini");
  function modelName(v) {
    if (v) { const m = modelInfo(v) || G.gemini.find((x) => x.value === v); return m ? m.name : v; }
    const d = modelInfo("");
    if (d && d.value !== "default") return d.name;
    const same = d && G.caps.models.find((m) => m.value !== "default" && m.resolved === d.resolved);
    return same ? same.name : "Default model";
  }
  function setOpt(what, value) {
    if (what === "model" && isGemini(value) !== isGemini(S.model) && S.sessionId) {
      note("Now on " + (isGemini(value) ? "Gemini" : "Claude") + ". It starts a fresh session and doesn't see the messages above.");
      S.sessionId = null; S.resume = null; S.cache = null;
    }
    if (what === "model" && isGemini(value)) S.effort = "";
    S[what] = value;
    if (onScreen()) paintBar();
    saveTabs();
    if (S.started) HQ.call("talk.set", { conv: S.conv, what, value }).catch((e) => hint(String(e), true));
  }
  function paintBar() {
    const mode = shown.mode || defaultMode();
    $("btn-mode").textContent = (MODES.find((m) => m[0] === mode) || MODES[0])[1];
    $("btn-mode").dataset.mode = mode;
    $("btn-model").textContent = modelName(shown.model) + (shown.effort ? ", " + EFFORT[shown.effort].toLowerCase() : "");
    paintCache();
  }
  const kilo = (n) => (n >= 1e6 ? (n / 1e6).toFixed(n % 1e6 ? 1 : 0) + "M" : Math.round(n / 1000) + "k");
  // Two facts: how full the chat is, and how long its prompt cache stays warm.
  function paintCache() {
    const c = shown.cache;
    $("ctx").hidden = $("cache").hidden = !c;
    if (!c) return;
    const win = shown.windows[shown.realModel];
    $("ctx").textContent = win ? Math.max(1, Math.round((c.tokens / win) * 100)) + "%" : kilo(c.tokens);
    $("ctx").title = "Chat size: " + kilo(c.tokens) + (win ? " of " + kilo(win) : "") + " tokens. /compact shrinks it.";
    const left = c.at + c.ttl - Date.now();
    const warm = left > 0;
    const s = Math.ceil(left / 1000);
    $("cache-t").textContent = !warm ? "cold" : s > 99 ? Math.ceil(s / 60) + "m" : s + "s";
    $("cache-arc").style.strokeDasharray = (warm ? Math.max(2, (left / c.ttl) * 100) : 0) + " 100";
    $("cache").dataset.state = !warm ? "cold" : left < 300000 ? "low" : "warm";
    $("cache").title = warm
      ? "Prompt cache stays warm for " + $("cache-t").textContent + ". A message before then is faster and uses far less of your limit. Every reply resets it."
      : "Prompt cache expired. The next message rereads the whole chat (" + kilo(c.tokens) + " tokens) at full cost. For a long old chat, a new tab is cheaper.";
  }
  let hintTimer = 0;
  const HINT = $("hint").textContent;
  function hint(text, bad) {
    clearTimeout(hintTimer);
    $("hint").textContent = text || HINT;
    $("hint").classList.toggle("bad", !!bad);
    $("hint").classList.toggle("say", !!text);
    if (text) hintTimer = setTimeout(() => hint(""), 7000);
  }

  // One popup for commands, models and modes. Arrow keys, Enter and Esc work in all.
  let pop = null;
  function closePop() { if (!pop) return; pop = null; $("pop").hidden = true; $("pop").innerHTML = ""; }
  function openPop(kind, items, side) {
    const el = $("pop");
    el.innerHTML = ""; el.className = "pop " + (side || "");
    const rows = [];
    for (const it of items) {
      if (it.head) { el.appendChild(div("pop-h")).textContent = it.head; continue; }
      const b = document.createElement("button");
      b.className = "pop-i" + (it.chip ? " chip" : "") + (it.on ? " on" : "");
      b.setAttribute("role", "option"); b.setAttribute("aria-selected", it.on ? "true" : "false");
      if (it.value != null) b.dataset.value = it.value;
      b.appendChild(div("pop-n")).textContent = it.name;
      if (it.desc) { b.appendChild(div("pop-d")).textContent = it.desc; b.title = it.desc; }
      b.addEventListener("mousedown", (e) => e.preventDefault()); // keep the caret in the box
      b.addEventListener("click", () => { closePop(); it.run(); $("input").focus(); });
      el.appendChild(b); rows.push(b);
    }
    if (!rows.length) el.appendChild(div("pop-h")).textContent = "Nothing matches.";
    el.hidden = false; el.scrollTop = 0;
    pop = { kind, rows, at: -1 };
    popMove(kind === "cmd" ? 0 : Math.max(0, items.filter((i) => !i.head).findIndex((i) => i.on)));
  }
  function popMove(to) {
    if (!pop || !pop.rows.length) return;
    const n = pop.rows.length;
    if (pop.rows[pop.at]) pop.rows[pop.at].classList.remove("at");
    pop.at = (to + n) % n;
    const r = pop.rows[pop.at];
    r.classList.add("at");
    const el = $("pop");
    if (pop.at === 0) el.scrollTop = 0;
    else if (r.offsetTop < el.scrollTop) el.scrollTop = r.offsetTop - 4;
    else if (r.offsetTop + r.offsetHeight > el.scrollTop + el.clientHeight) el.scrollTop = r.offsetTop + r.offsetHeight - el.clientHeight + 4;
  }
  function popKey(e) {
    if (!pop) return false;
    if (e.key === "ArrowDown") popMove(pop.at + 1);
    else if (e.key === "ArrowUp") popMove(pop.at - 1);
    else if (e.key === "Escape") closePop();
    else if ((e.key === "Enter" && !e.shiftKey) || (e.key === "Tab" && !e.ctrlKey)) {
      // Typed a command nothing matches: let Enter send it as it is.
      if (!pop.rows.length) { closePop(); return false; }
      pop.rows[pop.at].click();
    } else return false;
    e.preventDefault(); e.stopPropagation();
    return true;
  }
  function commandMenu(fromButton) {
    const box = $("input");
    const typed = box.value.match(/^\/(\S*)$/);
    if (!typed && !fromButton) { if (pop && pop.kind === "cmd") closePop(); return; }
    const q = typed ? typed[1].toLowerCase() : "";
    const items = [];
    if (!q) {
      const clear = () => { if (typed) { box.value = ""; grow(); } };
      items.push({ head: "Do" },
        { name: "Attach files", run: () => { clear(); attachPick(); } },
        { name: "Dictate", desc: "Ctrl+D", run: () => { clear(); micToggle(); } },
        { name: "Switch model or effort", run: () => { clear(); modelMenu(); } },
        { name: "New tab", desc: "Ctrl+T", run: () => { clear(); newTab(); } },
        { head: "Commands and skills" });
    }
    const rank = (c) => { const n = c.name.toLowerCase(); return n === q ? 0 : n.startsWith(q) ? 1 : n.split(/[:\-_]/).some((w) => w.startsWith(q)) ? 2 : n.includes(q) ? 3 : 9; };
    const hits = G.caps.commands.filter((c) => !c.name.startsWith("__") && !c.description.startsWith("(removed)")).map((c) => [rank(c), c]).filter((x) => x[0] < 9).sort((x, y) => x[0] - y[0] || x[1].name.localeCompare(y[1].name));
    for (const [, c] of hits) {
      items.push({ name: "/" + c.name, desc: (c.hint ? c.hint + "  " : "") + c.description, value: c.name, run: () => {
        const rest = typed ? "" : box.value;
        box.value = "/" + c.name + " " + rest;
        grow(); box.focus(); box.setSelectionRange(c.name.length + 2, c.name.length + 2);
      } });
    }
    openPop("cmd", items, "wide");
  }
  function modelMenu() {
    const t = shown;
    const items = [];
    // Gemini's effort is part of the model name.
    const efforts = isGemini(t.model) ? [] : (modelInfo(t.model) || {}).efforts || Object.keys(EFFORT);
    if (efforts.length) {
      items.push({ head: "Effort" }, { name: "Default", chip: true, value: "effort:", on: !t.effort, run: () => withTab(t, () => setOpt("effort", "")) });
      for (const e of efforts) items.push({ name: EFFORT[e] || e, chip: true, value: "effort:" + e, on: t.effort === e, run: () => withTab(t, () => setOpt("effort", e)) });
    }
    items.push({ head: "Model" });
    const models = G.caps.models.length ? G.caps.models : [["default", "Default"], ["opus", "Opus"], ["sonnet", "Sonnet"], ["haiku", "Haiku"]].map(([value, name]) => ({ value, name, description: "" }));
    for (const m of models) {
      const isDefault = m.value === "default", v = isDefault ? "" : m.value;
      items.push({ name: isDefault ? "Default" : m.name, desc: isDefault ? "From your Claude settings, now " + modelName("") : m.description, value: "model:" + v, on: t.model === v, run: () => withTab(t, () => { if (S.model !== v) setOpt("model", v); }) });
    }
    if (G.gemini.length) items.push({ head: "Gemini (sends this chat and your CLAUDE.md files to Google)" });
    for (const m of G.gemini) items.push({ name: m.name, value: "model:" + m.value, on: t.model === m.value, run: () => withTab(t, () => { if (S.model !== m.value) setOpt("model", m.value); }) });
    openPop("model", items, "right");
  }
  function modeMenu() {
    const t = shown, now = t.mode || defaultMode();
    openPop("mode", [{ head: "Approvals for this chat" }].concat(MODES.map(([v, name, desc]) => ({ name, desc, value: v, on: now === v, run: () => withTab(t, () => setOpt("mode", v)) }))), "left");
  }
  function toggleMenu(kind, open) { if (pop && pop.kind === kind) closePop(); else open(); $("input").focus(); }

  // Attachments
  function paintFiles() {
    const el = $("files");
    el.innerHTML = "";
    shown.files.forEach((f) => {
      const c = div("file");
      if (f.preview) { const i = document.createElement("img"); i.src = f.preview; i.alt = ""; c.appendChild(i); }
      c.appendChild(div("file-n")).textContent = f.name;
      c.title = f.path;
      const x = document.createElement("button");
      x.className = "file-x"; x.textContent = "×"; x.title = "Remove"; x.setAttribute("aria-label", "Remove " + f.name);
      x.addEventListener("click", () => { shown.files = shown.files.filter((g) => g !== f); paintFiles(); $("input").focus(); });
      c.appendChild(x); el.appendChild(c);
    });
    paintSend();
  }
  function addFiles(t, list) {
    for (const f of list) if (!t.files.some((g) => g.path === f.path)) t.files.push(f);
    if (t === shown) paintFiles();
  }
  async function attachPaths(paths) {
    if (window.Agents && window.Agents.open) return window.Agents.addPaths(paths);
    const t = shown;
    if (!paths.length) return;
    try { addFiles(t, await HQ.call("attach.info", { paths })); } catch (e) { hint(String(e), true); }
  }
  function toBase64(blob) {
    return new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(String(r.result).split(",")[1] || ""); r.onerror = () => no("Could not read that file."); r.readAsDataURL(blob); });
  }
  async function attachBlobs(files) {
    if (window.Agents && window.Agents.open) return window.Agents.addBlobs(files);
    const t = shown;
    for (const f of files) {
      try { addFiles(t, [await HQ.call("attach.save", { name: f.name || "file", data: await toBase64(f) })]); }
      catch (e) { hint(String(e), true); }
    }
  }
  async function attachPick() {
    const paths = await HQ.pickFiles(shown.cwd);
    if (paths) attachPaths(paths); else $("file-input").click();
  }

  // Dictation: record here, transcribe with a local whisper, if one is installed.
  let rec = null;
  async function micStart() {
    if (rec) return;
    const r = rec = { tab: shown, chunks: [], at: Date.now(), stop: () => {} };
    paintMic();
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1, noiseSuppression: true, autoGainControl: true } });
      const ctx = new AudioContext({ sampleRate: 16000 });
      r.stop = () => { stream.getTracks().forEach((x) => x.stop()); ctx.close(); };
      await ctx.audioWorklet.addModule("mic-worklet.js");
      if (rec !== r) { r.stop(); return; } // cancelled while the mic was opening
      const node = new AudioWorkletNode(ctx, "hq-mic", { numberOfOutputs: 0 });
      node.port.onmessage = (e) => {
        r.chunks.push(e.data);
        if (r.chunks.length % 12 === 0) { let s = 0; for (const v of e.data) s += v * v; $("rec-lv").style.transform = "scaleX(" + Math.min(1, Math.sqrt(s / e.data.length) * 8).toFixed(2) + ")"; }
      };
      ctx.createMediaStreamSource(stream).connect(node);
      r.at = Date.now();
      r.tick = setInterval(() => {
        const s = Math.floor((Date.now() - r.at) / 1000);
        $("rec-t").textContent = Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
        if (s >= 300) micStop(true);
      }, 250);
    } catch (e) {
      r.stop();
      if (rec === r) rec = null;
      paintMic();
      hint(e && e.name === "NotAllowedError" ? "HQ isn't allowed to use the microphone. Allow it in Windows Settings, Privacy, Microphone." : e && e.name === "NotFoundError" ? "No microphone found." : "Microphone failed: " + ((e && e.message) || e), true);
    }
  }
  function paintMic() {
    $("btn-mic").classList.toggle("on", !!rec);
    $("btn-mic").title = rec ? "Stop and write it down (Ctrl+D). Esc cancels." : "Dictate (Ctrl+D)";
    $("rec").hidden = !rec;
    if (rec) $("rec-t").textContent = "0:00";
    $("composer").classList.toggle("recording", !!rec);
    paintSend();
  }
  function wav(chunks) {
    const n = chunks.reduce((a, c) => a + c.length, 0);
    const v = new DataView(new ArrayBuffer(44 + n * 2));
    const str = (o, s) => { for (let i = 0; i < s.length; i++) v.setUint8(o + i, s.charCodeAt(i)); };
    str(0, "RIFF"); v.setUint32(4, 36 + n * 2, true); str(8, "WAVEfmt "); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
    v.setUint32(24, 16000, true); v.setUint32(28, 32000, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true); str(36, "data"); v.setUint32(40, n * 2, true);
    let o = 44;
    for (const c of chunks) for (const x of c) { v.setInt16(o, Math.max(-1, Math.min(1, x)) * 32767, true); o += 2; }
    return new Blob([v], { type: "audio/wav" });
  }
  async function micStop(keep) {
    const r = rec;
    if (!r) return;
    rec = null;
    clearInterval(r.tick); r.stop();
    paintMic();
    if (!keep || !r.chunks.length) return;
    $("btn-mic").classList.add("wait");
    hint("Writing it down...");
    try {
      const text = await HQ.call("dictate", { data: await toBase64(wav(r.chunks)) });
      if (!text) { hint("Didn't catch any words.", true); return; }
      hint("");
      // You switched tabs meanwhile: the words go to the tab you were talking to.
      if (r.tab !== shown) { r.tab.draft = (r.tab.draft ? r.tab.draft.trimEnd() + " " : "") + text; return; }
      const box = $("input");
      const a = box.value.slice(0, box.selectionStart), b = box.value.slice(box.selectionEnd);
      const put = (a && !/\s$/.test(a) ? " " : "") + text + (b && !/^\s/.test(b) ? " " : "");
      box.value = a + put + b;
      box.setSelectionRange(a.length + put.length, a.length + put.length);
      grow(); box.focus();
    } catch (e) { hint(String(e), true); } finally { $("btn-mic").classList.remove("wait"); paintSend(); }
  }
  function micToggle() { if (rec) micStop(true); else micStart(); }

  function wireBar() {
    $("btn-attach").addEventListener("click", attachPick);
    $("file-input").addEventListener("change", (e) => { attachBlobs([...e.target.files]); e.target.value = ""; });
    $("btn-cmd").addEventListener("click", () => toggleMenu("cmd", () => commandMenu(true)));
    $("btn-mode").addEventListener("click", () => toggleMenu("mode", modeMenu));
    $("btn-model").addEventListener("click", () => toggleMenu("model", modelMenu));
    $("btn-mic").addEventListener("click", micToggle);
    $("input").addEventListener("input", () => commandMenu(false));
    $("input").addEventListener("paste", (e) => {
      const files = [...((e.clipboardData && e.clipboardData.files) || [])];
      if (files.length) { e.preventDefault(); attachBlobs(files); }
    });
    document.addEventListener("mousedown", (e) => { if (pop && !e.target.closest("#pop, #btn-cmd, #btn-mode, #btn-model")) closePop(); });
    document.addEventListener("keydown", (e) => {
      if (popKey(e)) return;
      if (rec && e.key === "Escape") { e.preventDefault(); e.stopPropagation(); micStop(false); hint("Dictation cancelled."); }
      else if (e.ctrlKey && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "d" && !$("pane-talk").hidden) { e.preventDefault(); e.stopPropagation(); if (!e.repeat) micToggle(); }
    }, true);
    const over = (on) => $(on && window.Agents && window.Agents.open ? "ch-cbox" : "box").classList.toggle("drop", on) || on || $("ch-cbox").classList.remove("drop");
    HQ.onDrop(over, attachPaths);
    if (!HQ.isTauri) {
      document.addEventListener("dragover", (e) => { e.preventDefault(); over(true); });
      document.addEventListener("dragleave", (e) => { if (!e.relatedTarget) over(false); });
      document.addEventListener("drop", (e) => { e.preventDefault(); over(false); attachBlobs([...e.dataTransfer.files]); });
    }
    setInterval(() => { if (!document.hidden) paintCache(); }, 1000);
  }
  async function loadCaps() {
    try {
      const c = await HQ.call("caps.get");
      if (c.commands.length) { G.caps = c; paintBar(); }
      HQ.call("gemini.models").then((m) => { G.gemini = m; paintBar(); }, () => {});
      if (!c.at_ms || Date.now() - c.at_ms > 12 * 3600 * 1000) { G.caps = await HQ.call("caps.refresh"); paintBar(); }
    } catch (e) { console.debug("commands not loaded:", e); }
  }

  // ---------------------------------------------------------------- sessions list
  function markActive() {
    const id = shown.sessionId;
    document.querySelectorAll(".sess").forEach((b) => b.classList.toggle("on", !!id && b.dataset.id === id));
  }
  function renderSessions() {
    const q = $("sess-search").value.trim().toLowerCase();
    const list = $("sess-list");
    list.innerHTML = "";
    const rows = G.sessions.filter((s) => !q || (s.title + " " + s.project).toLowerCase().includes(q));
    if (!rows.length) { list.appendChild(div("sess-empty")).textContent = q ? "No match." : "No sessions yet."; return; }
    for (const s of rows) {
      const b = document.createElement("button");
      b.className = "sess"; b.dataset.id = s.id; b.setAttribute("role", "listitem");
      const dot = s.state === "working" ? "working" : s.state === "needs_you" ? "needs" : "";
      b.innerHTML = '<div class="sess-t"></div><div class="sess-m">' + (dot ? '<span class="dot ' + dot + '"></span>' : "") + '<span class="p"></span><span>' + ago(s.modified_ms) + "</span></div>";
      b.querySelector(".sess-t").textContent = s.title;
      b.querySelector(".p").textContent = s.project || "";
      if (s.agent) b.querySelector(".sess-m").prepend(agentBadge(s.agent));
      b.title = s.cwd + "\n" + s.id;
      b.addEventListener("click", () => openSession(s));
      list.appendChild(b);
    }
    markActive();
  }
  async function loadSessions() {
    try {
      G.sessions = await HQ.call("sessions.list", { limit: 80, include_temp: $("sess-temp").checked });
    } catch (e) { G.sessions = []; }
    renderSessions();
  }
  function openDrawer() { $("sessions").classList.add("open"); $("scrim").classList.add("open"); }
  function closeDrawer() { $("sessions").classList.remove("open"); $("scrim").classList.remove("open"); }

  // ---------------------------------------------------------------- folder picker
  async function openFolder() {
    $("folder-modal").hidden = false;
    $("folder-input").value = S.cwd;
    $("folder-err").textContent = "";
    $("btn-browse").hidden = !HQ.isTauri;
    const rec = $("folder-recent");
    rec.innerHTML = "";
    const cfg = G.status ? G.status.config : { recent_cwds: [] };
    const seen = new Set();
    [G.defaultCwd, ...(cfg.recent_cwds || [])].forEach((p) => {
      if (!p || seen.has(p.toLowerCase())) return;
      seen.add(p.toLowerCase());
      const b = document.createElement("button");
      b.textContent = p;
      b.addEventListener("click", () => { $("folder-input").value = p; });
      rec.appendChild(b);
    });
    $("folder-input").focus();
  }
  async function useFolder() {
    const p = $("folder-input").value.trim();
    let ok = false;
    try { ok = await HQ.call("fs.check_dir", { path: p }); } catch (e) { ok = false; }
    if (!ok) { $("folder-err").textContent = "That folder does not exist."; return; }
    const changed = p.toLowerCase() !== S.cwd.toLowerCase();
    $("folder-modal").hidden = true;
    if (!changed) return;
    // A claude process is tied to its folder, so a tab that has a chat stays where
    // it is and the new folder opens in a new tab.
    if (blank(shown)) setCwd(p);
    else newTab({ cwd: p });
  }

  // ---------------------------------------------------------------- projects
  // A project = folder + standing instructions + reference files (projects.rs).
  // The backend does the checks; this only shows its errors.
  const SWATCHES = { yellow: "#FFD60A", blue: "#4A9EFF", green: "#34C759", red: "#FF453A", purple: "#AF82FF", gray: "#8E8E93" };
  let projDraft = null;   // the project open in the editor (a copy); id "" = new
  let projDelArmed = false;
  function projById(id) { return (id && G.projects.find((p) => p.id === id)) || null; }
  async function loadProjects() {
    try { G.projects = (await HQ.call("projects.list")) || []; } catch (e) { hint(String(e), true); }
    paintProjChip();
  }
  // The chip in the chat header shows the project of the tab on screen.
  function paintProjChip() {
    const p = projById(shown.project);
    $("btn-proj").hidden = !p;
    if (!p) return;
    $("proj-name").textContent = p.name;
    $("btn-proj").querySelector(".pdot").style.background = SWATCHES[p.color] || SWATCHES.gray;
    $("btn-proj").title = "Project: " + p.name + "\n" + p.cwd + "\nClick to edit";
  }
  function closePmenu() { $("pmenu").hidden = true; $("btn-tab-menu").setAttribute("aria-expanded", "false"); }
  // The arrow next to "+": a new chat in a project, or manage projects.
  function openPmenu() {
    const m = $("pmenu");
    m.innerHTML = "";
    const item = (label, run, cls) => {
      const b = document.createElement("button");
      b.className = "pitem" + (cls ? " " + cls : "");
      b.setAttribute("role", "menuitem");
      b.textContent = label;
      b.addEventListener("click", () => { closePmenu(); run(); });
      m.appendChild(b);
    };
    item("New chat, no project", () => newTab());
    G.projects.forEach((p) => item("New chat in " + p.name, () => newTab({ cwd: p.cwd, project: p.id })));
    item("Manage projects...", () => openProjects(), "manage");
    m.hidden = false;
    $("btn-tab-menu").setAttribute("aria-expanded", "true");
  }
  function openProjects() {
    closePmenu();
    paintProjList();
    $("projs-modal").hidden = false;
  }
  function paintProjList() {
    const list = $("projs-list");
    list.innerHTML = "";
    if (!G.projects.length) { list.appendChild(div("hint", "No projects yet. Make one for a folder you keep coming back to.")); return; }
    G.projects.forEach((p) => {
      const row = document.createElement("button");
      row.className = "prow";
      row.innerHTML = '<span class="pdot"></span><span class="pn"></span><span class="pc"></span>';
      row.querySelector(".pdot").style.background = SWATCHES[p.color] || SWATCHES.gray;
      row.querySelector(".pn").textContent = p.name;
      row.querySelector(".pc").textContent = p.cwd;
      row.addEventListener("click", () => openProject(p));
      list.appendChild(row);
    });
  }
  let projFromPane = false;  // the editor was opened from the Projects pane: go back there, not to the list
  function afterProj() {
    if (projFromPane) { projFromPane = false; if (window.Projects) window.Projects.refresh(); return; }
    openProjects();
  }
  function openProject(p, fromPane) {
    projFromPane = !!fromPane;
    projDraft = p ? Object.assign({}, p, { files: p.files.slice() }) : { id: "", name: "", cwd: shown.cwd || "", instructions: "", files: [], color: "yellow" };
    projDelArmed = false;
    $("proj-h").textContent = p ? "Edit project" : "New project";
    $("proj-f-name").value = projDraft.name;
    $("proj-f-cwd").value = projDraft.cwd;
    $("proj-f-ins").value = projDraft.instructions;
    $("proj-f-file").value = "";
    $("proj-err").textContent = "";
    $("btn-proj-browse").hidden = !HQ.isTauri;
    $("btn-proj-browsefiles").hidden = !HQ.isTauri;
    $("btn-proj-del").hidden = !p;
    $("btn-proj-del").textContent = "Delete project";
    paintProjFiles();
    paintSwatches();
    $("projs-modal").hidden = true;
    $("proj-modal").hidden = false;
    $("proj-f-name").focus();
  }
  function closeProject() {
    $("proj-modal").hidden = true;
    projDraft = null;
    afterProj();
  }
  function paintProjFiles() {
    const box = $("proj-files");
    box.innerHTML = "";
    projDraft.files.forEach((f, i) => {
      const row = div("pfile");
      row.innerHTML = '<span class="pf-p"></span><button class="pf-x" aria-label="Remove file">×</button>';
      row.querySelector(".pf-p").textContent = f;
      row.querySelector(".pf-x").addEventListener("click", () => { projDraft.files.splice(i, 1); paintProjFiles(); });
      box.appendChild(row);
    });
  }
  function addProjFile(path) {
    const p = String(path || "").trim().replace(/^"|"$/g, "");
    if (!p) return;
    if (!projDraft.files.includes(p)) projDraft.files.push(p);
    $("proj-f-file").value = "";
    paintProjFiles();
  }
  function paintSwatches() {
    const box = $("proj-swatches");
    box.innerHTML = "";
    Object.keys(SWATCHES).forEach((name) => {
      const on = projDraft.color === name;
      const b = document.createElement("button");
      b.className = "swatch" + (on ? " on" : "");
      b.setAttribute("role", "radio");
      b.setAttribute("aria-checked", on ? "true" : "false");
      b.setAttribute("aria-label", name);
      b.title = name;
      b.style.background = SWATCHES[name];
      b.addEventListener("click", () => { projDraft.color = name; paintSwatches(); });
      box.appendChild(b);
    });
  }
  async function saveProject() {
    projDraft.name = $("proj-f-name").value;
    projDraft.cwd = $("proj-f-cwd").value.trim();
    projDraft.instructions = $("proj-f-ins").value;
    addProjFile($("proj-f-file").value);
    $("proj-err").textContent = "";
    try {
      await HQ.call("projects.save", { project: projDraft });
      await loadProjects();
      $("proj-modal").hidden = true;
      projDraft = null;
      afterProj();
    } catch (e) { $("proj-err").textContent = String(e); }
  }
  // Two clicks: the first arms it, so one stray click does not delete a project.
  async function deleteProject() {
    if (!projDraft || !projDraft.id) return;
    if (!projDelArmed) { projDelArmed = true; $("btn-proj-del").textContent = "Really delete?"; return; }
    try {
      await HQ.call("projects.delete", { id: projDraft.id });
      await loadProjects();
      $("proj-modal").hidden = true;
      projDraft = null;
      afterProj();
    } catch (e) { $("proj-err").textContent = String(e); }
  }
  async function browseProjFolder() {
    const p = await HQ.pickFolder($("proj-f-cwd").value);
    if (p) $("proj-f-cwd").value = p;
  }
  async function browseProjFiles() {
    const paths = await HQ.pickFiles(projDraft.cwd || null);
    (paths || []).forEach(addProjFile);
  }

  // What the Projects pane (projects.js) needs from this file. The pane never edits a project
  // itself: it opens the same editor the Talk menu uses.
  window.HQProjectsHost = {
    list: () => G.projects,
    sessions: () => G.sessions,
    reload: loadProjects,
    reloadSessions: () => loadSessions(),
    edit: (p) => openProject(p, true),
    create: () => openProject(null, true),
    newChat: (p) => { newTab({ cwd: p.cwd, project: p.id }); showPane("talk"); },
    openSession: (s) => { showPane("talk"); openSession(s); },
    // New chat in a folder. A chat project that points at the same folder is used, so its
    // instructions and files come along.
    projectIn(cwd) {
      const n = (x) => String(x || "").split("\\").join("/").replace(/\/+$/, "").toLowerCase();
      return G.projects.find((x) => n(x.cwd) === n(cwd));
    },
    chatIn(cwd) {
      const p = this.projectIn(cwd);
      newTab(p ? { cwd: p.cwd, project: p.id } : { cwd });
      showPane("talk");
    },
    ago: (ms) => ago(ms),
  };

  // ---------------------------------------------------------------- panes + system
  // Built-in panes and the object that runs each one. A custom tab is "tab:<id>" and belongs
  // to custom-tabs.js.
  const PANES = { talk: null, agents: "Agents", projects: "Projects", fitness: "Fitness", usage: "Usage", system: null };
  function showPane(name) {
    const custom = /^tab:/.test(name);
    if (!custom && !(name in PANES)) name = "talk";
    G.pane = name;
    document.querySelectorAll(".nav[data-pane]").forEach((n) => {
      const on = n.dataset.pane === name;
      n.classList.toggle("on", on);
      if (on) n.setAttribute("aria-current", "page"); else n.removeAttribute("aria-current");
    });
    for (const p of Object.keys(PANES)) {
      $("pane-" + p).hidden = p !== name;
      const mod = PANES[p] && window[PANES[p]];
      if (mod) { if (p === name) mod.show(); else mod.hide(); }
    }
    if (window.CustomTabs) { if (custom) window.CustomTabs.show(name.slice(4)); else window.CustomTabs.hide(); }
    if (name === "system") renderSystem();
    if (name === "talk") $("input").focus();
  }
  async function loadStatus() {
    try { G.status = await HQ.call("status"); } catch (e) { G.status = null; banner("HQ could not read its status: " + esc(String(e))); return; }
    const st = G.status;
    G.defaultCwd = st.config.default_cwd;
    if (!S.cwd) setCwd(G.defaultCwd);
    const c = st.claude;
    if (!c.installed) banner(esc(c.detail || "Claude Code was not found.") + " Set the path under System.");
    else if (!c.logged_in) banner(esc(c.detail || "Claude Code is not logged in.") + " ");
    else banner(null);
  }
  function renderSystem() {
    const st = G.status;
    const g = $("sys-grid");
    g.innerHTML = "";
    const row = (k, v, cls) => { g.appendChild(div("k")).textContent = k; const d = g.appendChild(div("v " + (cls || ""))); d.textContent = v; };
    if (!st) { row("Status", "unavailable", "bad"); return; }
    const c = st.claude;
    row("Claude Code", c.installed ? c.version || "installed" : "not found", c.installed ? "ok" : "bad");
    row("Logged in", c.logged_in ? "yes" + (c.subscription ? " (" + c.subscription + ")" : "") : "no", c.logged_in ? "ok" : "bad");
    if (st.notch_alive) row("Notch", "running, approvals also go there", "ok");
    row("Hotkey", st.hotkey ? st.hotkey.replace(/\+/g, " + ") : st.shell === "hq-dev" ? "none (browser dev mode)" : "none free", st.hotkey ? "ok" : "");
    row("Build", "v" + st.version + " " + st.os + " " + st.arch);
    row("Shown in", HQ.isTauri ? "app window" : st.shell === "hq-dev" ? "browser (hq-dev)" : "browser, from your computer");
    $("approvals-mode").value = st.config.approvals === "ask" ? "ask" : "auto";
    $("claude-path").value = st.config.claude_path;
    $("default-cwd").value = st.config.default_cwd;
    loadAgents();
    if (HQ.isPhone) {
      for (const id of ["approvals-mode", "claude-path", "default-cwd", "btn-save-path", "btn-save-cwd"]) $(id).disabled = true;
      $("sys-msg").textContent = "Approvals and paths can only be changed on the computer itself.";
    }
    if (HQ.isTauri) {
      $("start-sec").hidden = false;
      HQ.autostart().then((on) => { $("sys-autostart").checked = !!on; }, () => { $("start-sec").hidden = true; });
    }
    if (window.PhoneSetup) window.PhoneSetup.render();
    if (window.CustomTabs) window.CustomTabs.paintSystem();
  }
  // ---------------------------------------------------------------- outside agents
  const SCOPES = [["read", "Read only"], ["ask", "Start chats, ask me first"], ["auto", "Start chats, Auto"]];
  async function loadAgents(msg) {
    const list = $("agent-list");
    let r;
    try { r = await HQ.call("agents.list"); } catch (e) { $("agent-msg").textContent = String(e); return; }
    list.innerHTML = "";
    const change = async (cmd, args, said) => {
      try { await HQ.call(cmd, args); await loadAgents(said); } catch (e) { await loadAgents(String(e)); }
    };
    for (const a of r.agents) {
      const el = list.appendChild(div("agent"));
      el.dataset.name = a.name;
      const who = el.appendChild(div("agent-who"));
      who.append(agentBadge(a.name));
      who.appendChild(div("agent-n")).textContent = a.name;
      who.appendChild(div("hint")).textContent = a.last_ms ? "last used " + ago(a.last_ms) : "never used";
      const row = el.appendChild(div("row wrap"));
      const sel = document.createElement("select");
      sel.className = "select"; sel.setAttribute("aria-label", "What " + a.name + " can do");
      for (const [v, n] of SCOPES) sel.add(new Option(n, v));
      sel.value = a.scope;
      sel.addEventListener("change", () => change("agents.set", { id: a.id, scope: sel.value }, a.name + " saved."));
      const see = document.createElement("label");
      see.className = "agent-see";
      const box = document.createElement("input");
      box.type = "checkbox"; box.checked = a.see_all;
      box.addEventListener("change", () => change("agents.set", { id: a.id, see_all: box.checked }, a.name + " saved."));
      see.append(box, "Can read my chats");
      const btn = (text, cls, fn) => { const b = document.createElement("button"); b.className = "pill " + cls; b.textContent = text; b.addEventListener("click", () => fn(b)); return b; };
      const copy = async (text, said) => {
        try { await navigator.clipboard.writeText(text); $("agent-msg").textContent = said; } catch (e) { $("agent-msg").textContent = "Could not copy: " + e; }
      };
      row.append(sel, see,
        btn("Copy Claude Code setup", "neutral", () => copy('claude mcp add hq -- "' + r.exe + '" mcp --key ' + a.key, "Copied. Run it in a terminal. It holds " + a.name + "'s key, so don't share it.")),
        btn("Copy JSON setup", "neutral", () => copy(JSON.stringify({ mcpServers: { hq: { command: r.exe, args: ["mcp", "--key", a.key] } } }, null, 2), "Copied. Paste it into the agent's MCP settings. It holds " + a.name + "'s key.")),
        btn("Remove", "no", (b) => {
          if (b.dataset.sure) return change("agents.remove", { id: a.id }, a.name + " removed. Its key stopped working. Its chats stay.");
          b.dataset.sure = "1"; b.textContent = "Remove it?";
          setTimeout(() => { delete b.dataset.sure; b.textContent = "Remove"; }, 3000);
        }));
    }
    $("agent-msg").textContent = msg || (r.agents.length ? "" : "No agents yet.");
  }
  async function addAgent() {
    const name = $("agent-name").value.trim();
    if (!name) { $("agent-msg").textContent = "Give it a name first."; return; }
    try {
      await HQ.call("agents.add", { name, scope: $("agent-scope").value });
      $("agent-name").value = "";
      await loadAgents(name + " added. Copy its setup and run it where the agent lives.");
    } catch (e) { $("agent-msg").textContent = String(e); }
  }
  function ago(ms) {
    if (!ms) return "never";
    const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
    if (s < 60) return s + " s ago";
    if (s < 3600) return Math.round(s / 60) + " min ago";
    if (s < 86400) return Math.round(s / 3600) + " h ago";
    return new Date(ms).toLocaleString();
  }
  async function savePatch(patch, what) {
    try {
      if (patch.default_cwd && !(await HQ.call("fs.check_dir", { path: patch.default_cwd }))) { $("sys-msg").textContent = "That folder does not exist."; return; }
      await HQ.call("config.set", { patch });
      await loadStatus();
      renderSystem();
      $("sys-msg").textContent = what + " saved.";
    } catch (e) { $("sys-msg").textContent = String(e); }
  }

  // ---------------------------------------------------------------- input
  function grow() {
    const t = $("input");
    t.style.height = "auto";
    t.style.height = Math.min(t.scrollHeight, window.innerHeight * 0.4) + "px";
    paintSend();
  }

  function wire() {
    document.querySelector(".rail").addEventListener("click", (e) => { const n = e.target.closest(".nav[data-pane]"); if (n) showPane(n.dataset.pane); });
    $("empty-tab").addEventListener("click", () => window.CustomTabs.create());
    $("sys-autostart").addEventListener("change", async (e) => {
      const box = e.target, want = box.checked;
      try { box.checked = !!(await HQ.autostart(want)); $("sys-msg").textContent = box.checked ? "HQ opens when you sign in." : "HQ no longer opens by itself."; }
      catch (err) { box.checked = !want; $("sys-msg").textContent = String(err); }
    });
    $("btn-new").addEventListener("click", () => newTab());
    $("btn-tab-new").addEventListener("click", () => newTab());
    $("btn-send").addEventListener("click", () => ($("btn-send").dataset.mode === "stop" ? stop() : send()));
    $("input").addEventListener("input", () => { grow(); paintSend(); });
    $("input").addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); send(); }
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        if (!$("folder-modal").hidden) { $("folder-modal").hidden = true; return; }
        if (!$("pmenu").hidden) { closePmenu(); return; }
        if (!$("proj-modal").hidden) { closeProject(); return; }
        if (!$("projs-modal").hidden) { $("projs-modal").hidden = true; return; }
        if (window.Agents && window.Agents.open) { window.Agents.escape(); return; }
        if ($("sessions").classList.contains("open")) { closeDrawer(); return; }
        stop();
        return;
      }
      if (!e.ctrlKey || e.altKey || e.metaKey) return;
      const k = e.key.toLowerCase();
      const go = (t) => { e.preventDefault(); showPane("talk"); showTab(t); };
      if (k === "t" || k === "n") { e.preventDefault(); showPane("talk"); newTab(); }
      else if (k === "w" && e.shiftKey) { e.preventDefault(); showPane("talk"); closeFinished(); }
      else if (k === "w") { e.preventDefault(); if (!$("pane-talk").hidden) closeTab(shown); }
      else if (k === "tab") go(G.tabs[(G.tabs.indexOf(shown) + (e.shiftKey ? G.tabs.length - 1 : 1)) % G.tabs.length]);
      else if (/^[1-9]$/.test(k)) { const t = k === "9" ? G.tabs[G.tabs.length - 1] : G.tabs[+k - 1]; if (t) go(t); }
    });
    $("btn-tab-sweep").addEventListener("click", closeFinished);
    $("sess-search").addEventListener("input", renderSessions);
    $("sess-temp").addEventListener("change", loadSessions);
    $("btn-sessions").addEventListener("click", openDrawer);
    $("scrim").addEventListener("click", closeDrawer);
    $("btn-folder").addEventListener("click", openFolder);
    $("btn-folder-cancel").addEventListener("click", () => { $("folder-modal").hidden = true; });
    $("btn-folder-use").addEventListener("click", useFolder);
    $("btn-tab-menu").addEventListener("click", () => { if ($("pmenu").hidden) openPmenu(); else closePmenu(); });
    document.addEventListener("click", (e) => { if (!e.target.closest("#pmenu, #btn-tab-menu")) closePmenu(); });
    $("btn-proj").addEventListener("click", () => { const p = projById(shown.project); if (p) openProject(p); });
    $("btn-projs-close").addEventListener("click", () => { $("projs-modal").hidden = true; });
    $("btn-projs-new").addEventListener("click", () => openProject(null));
    $("btn-proj-cancel").addEventListener("click", closeProject);
    $("btn-proj-save").addEventListener("click", saveProject);
    $("btn-proj-del").addEventListener("click", deleteProject);
    $("btn-proj-browse").addEventListener("click", browseProjFolder);
    $("btn-proj-addfile").addEventListener("click", () => addProjFile($("proj-f-file").value));
    $("proj-f-file").addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); addProjFile($("proj-f-file").value); } });
    $("btn-proj-browsefiles").addEventListener("click", browseProjFiles);
    $("folder-input").addEventListener("keydown", (e) => { if (e.key === "Enter") useFolder(); });
    $("btn-browse").addEventListener("click", async () => {
      const p = await HQ.pickFolder($("folder-input").value);
      if (p) $("folder-input").value = p;
    });
    $("btn-agent-add").addEventListener("click", addAgent);
    $("agent-name").addEventListener("keydown", (e) => { if (e.key === "Enter") addAgent(); });
    $("btn-save-path").addEventListener("click", () => savePatch({ claude_path: $("claude-path").value.trim() }, "Claude Code path"));
    $("btn-save-cwd").addEventListener("click", () => savePatch({ default_cwd: $("default-cwd").value.trim() }, "Default folder"));
    $("approvals-mode").addEventListener("change", () => savePatch({ approvals: $("approvals-mode").value }, "Approvals (new and resumed chats)"));
    $("btn-refresh").addEventListener("click", async () => { $("sys-msg").textContent = "Checking..."; await loadStatus(); renderSystem(); $("sys-msg").textContent = "Checked."; });
    $("log").addEventListener("click", (e) => {
      const a = e.target.closest("a[data-url]");
      if (a) { e.preventDefault(); HQ.openUrl(a.dataset.url); return; }
      const f = e.target.closest("a[data-file]");
      if (f) { e.preventDefault(); Promise.resolve(HQ.openFile(f.dataset.file)).catch((err) => hint(String(err), true)); return; }
      const ld = e.target.closest("button.md-load");
      if (ld) {
        window.Markdown.allowImg(ld.dataset.img);
        ld.outerHTML = window.Markdown.webImg(ld.dataset.img, esc(ld.textContent.split(": ").slice(1).join(": ")));
        return;
      }
      const im = e.target.closest("img.md-img");
      if (im) { e.preventDefault(); openLightbox(im); }
    });
  }

  // Click an image in a reply: it opens full size over the chat. Click, or Escape, closes it.
  function closeLightbox() { const l = document.getElementById("lightbox"); if (l) l.remove(); }
  function openLightbox(img) {
    closeLightbox();
    const l = document.createElement("div");
    l.id = "lightbox"; l.className = "lightbox"; l.setAttribute("role", "dialog"); l.setAttribute("aria-label", "Image");
    const big = document.createElement("img");
    big.src = img.currentSrc || img.src; big.alt = img.alt || "";
    l.appendChild(big);
    l.addEventListener("click", closeLightbox);
    document.body.appendChild(l);
  }
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && document.getElementById("lightbox")) { e.stopPropagation(); closeLightbox(); } }, true);

  // "Open a new chat" from outside (a script that writes an open request): a new tab that sends the prompt
  // straight away, so the handoff needs no click. Other panes (Fitness' "Review with
  // Claude") use the same path through window.HQOpenChat.
  async function openChat(prompt, cwd, closeSource) {
    const src = closeSource && G.tabs.find((x) => x.conv === closeSource);
    if (src) { src.handedOff = true; paintTabs(); }
    const t = newTab(cwd ? { cwd } : undefined);
    $("input").value = prompt; grow();
    await withTab(t, send);
    return t;
  }
  let opening = false;
  async function takeOpen() {
    if (!G.ready || opening) return;
    opening = true;
    try {
      for (const r of await HQ.call("open.take")) {
        if (!r.prompt) continue;
        await openChat(r.prompt, r.cwd, r.closeSource);
      }
    } catch (e) { hint(String(e), true); } finally { opening = false; }
  }
  window.HQOpenChat = async (prompt, cwd) => { showPane("talk"); return openChat(prompt, cwd); };
  // The same, but the words only wait in the box: a custom tab may suggest, you send.
  window.HQTypeChat = (text) => {
    showPane("talk");
    if (!blank(shown) || $("input").value.trim()) newTab();
    $("input").value = text; grow(); $("input").focus();
  };

  // A chat started from a task (Run on a project's next step) belongs to that task: `key` finds
  // it again after its tab was closed, swept or HQ restarted, so a second press continues the
  // same session instead of starting over.
  const TASK_KEY = "hq.taskchats", TASK_MAX = 200;
  function taskChats() { try { return JSON.parse(localStorage.getItem(TASK_KEY)) || {}; } catch (e) { return {}; } }
  function keepTaskChats() {
    const mine = G.tabs.filter((t) => t.task && t.sessionId);
    if (!mine.length) return;
    const m = taskChats();
    for (const t of mine) { delete m[t.task]; m[t.task] = { id: t.sessionId, cwd: t.cwd, title: t.title }; }
    for (const k of Object.keys(m).slice(0, -TASK_MAX)) delete m[k];
    try { localStorage.setItem(TASK_KEY, JSON.stringify(m)); } catch (e) { /* only lives as long as the tab */ }
  }
  window.HQTaskChat = {
    has: (key) => G.tabs.some((t) => t.task === key) || !!taskChats()[key],
    // false = there is no chat for this task yet
    open(key) {
      const t = G.tabs.find((x) => x.task === key), s = taskChats()[key];
      if (!t && !s) return false;
      showPane("talk");
      if (t) showTab(t); else { openSession(s); shown.task = key; }
      return true;
    },
    // project = id of a chat project whose instructions and files come along
    async start(key, title, prompt, cwd, project) {
      for (const t of G.tabs) if (t.task === key) t.task = "";
      showPane("talk");
      const t = newTab(project ? { cwd, title, project } : { cwd, title });
      t.task = key;
      $("input").value = prompt; grow();
      await withTab(t, send);
    },
  };
  async function boot() {
    wire();
    wireBar();
    HQ.on(onEvent);
    await loadStatus();
    S.model = (G.status && G.status.config.model) || "";
    loadCaps();
    await loadProjects();
    try {
      const saved = await HQ.call("tabs.get");
      const back = (saved.tabs || []).filter((t) => t.session).map(makeTab);
      if (back.length && blank(shown)) {
        G.tabs = back;
        showTab(back.find((t) => t.sessionId === saved.active) || back[0]);
      }
    } catch (e) { /* no saved tabs: start with a blank one */ }
    G.ready = true;
    showTab(shown);
    await adoptAgents();
    takeOpen();
    await loadSessions();
    pollNotch();
    setInterval(pollNotch, 2000);
    setInterval(loadSessions, 30000);
    setInterval(() => sleepIdle(30 * 60 * 1000), 60000);
    $("input").focus();
  }
  window.HQApp = { permCard, toBase64, get state() { return shown; }, all: G, sleepIdle, takeOpen, closeFinished, showPane, newTab: (o) => newTab(o), openSession, working, showTab, get shown() { return shown; } };
  boot();
})();
