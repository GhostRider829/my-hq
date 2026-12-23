(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };

  /* ---- the demo: Eddie's own tab files in the same kind of locked frame the app uses */
  const ICON = {
    planner: "M5 6h14v14H5z M5 10h14 M9 3v4 M15 3v4",
    study: "M4 5c3-1 6-.6 8 1 2-1.6 5-2 8-1v13c-3-1-6-.6-8 1-2-1.6-5-2-8-1z M12 6v13",
    board: "M4 5h4v14H4z M10 5h4v9h-4z M16 5h4v12h-4z",
    tracker: "M4 6h16 M4 12h16 M4 18h10 M4 6v12",
  };
  const day = (o) => { const d = new Date(); d.setDate(d.getDate() + o); return d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0"); };
  const tabs = [];
  const MAX = 5;
  let busy = false, touched = false;
  const svg = (d) => { const s = document.createElementNS("http://www.w3.org/2000/svg", "svg"); s.setAttribute("viewBox", "0 0 24 24"); s.setAttribute("aria-hidden", "true"); const p = document.createElementNS(s.namespaceURI, "path"); p.setAttribute("d", d); s.append(p); return s; };

  /* ---- the Talk tab: sample chats, laid out like the app's */
  const chats = [
    { title: "Study guide from my notes", folder: "thermo-notes", ago: "4m", run: ["done", "Done"], mode: 0, log: [
      ["me", "Turn the notes in this folder into a two page study guide"],
      ["steps", "Read lecture-01.md", "Read lecture-02.md", "Read lecture-03.md", "Write study-guide.md"],
      ["it", "The study guide is two pages and covers all three lectures. Your notes are thin on these, so I'd go over them first:", "Entropy balance on open systems", "When a process counts as reversible"]] },
    { title: "Sort my Downloads folder", folder: "Downloads", ago: "12m", run: ["needs", "Needs you"], mode: 1, log: [
      ["me", "Sort these files into folders and tell me what looks like a duplicate"],
      ["steps", "Bash: list files"],
      ["it", "There are 41 files here. Three look like copies of something you already have."],
      ["card", "Move 41 files into 4 folders", "PDFs        18\nImages      14\nInstallers   6\nDuplicates   3"]] },
    { title: "Exam countdown page", folder: "school", ago: "1h", run: ["done", "Done"], mode: 0, log: [
      ["me", "Put my three exams on the calendar page and count down to each one"],
      ["steps", "Read exams.txt", "Edit calendar.html"],
      ["it", "All three exams are on the page, soonest first, each with the days left."]] },
  ];
  const MODES = ["Auto", "Ask first", "Plan"], MODELS = ["Opus", "Sonnet", "Haiku"];
  let chat = chats[0];
  const open = [chats[0], chats[1]];
  function line(c, m) {
    const [kind, text, ...more] = m;
    if (kind === "steps") { const g = el("div", "t-steps"); g.append(...[text, ...more].map((s) => el("p", "", s))); return g; }
    if (kind === "it") { const g = el("div", "", text); if (more.length) { const u = el("ul"); u.append(...more.map((s) => el("li", "", s))); g.append(u); } return g; }
    if (kind !== "card") return el("div", kind === "me" ? "t-me" : "t-note", text);
    const g = el("div", "t-card" + (m.done ? " settled" : "")), top = el("small"); top.append(el("i", "t-dot" + (m.done ? "" : " needs")), el("span", "", m.done || "Needs you"));
    g.append(top, el("b", "", text), el("pre", "", more[0]));
    if (!m.done) {
      const row = el("div"), end = (word, reply) => { m.done = word; c.run = ["done", "Done"]; c.log.push(...reply); talk(); $("t-input").focus({ preventScroll: true }); };
      const yes = el("button", "t-pill t-yes", "Approve"), no = el("button", "t-pill t-no", "Reject"); yes.type = no.type = "button";
      yes.addEventListener("click", () => end("Approved", [["steps", "Bash: move files into folders"], ["it", "All 41 files are sorted. The three copies are in Duplicates, so you can check them before you delete anything."]]));
      no.addEventListener("click", () => end("Rejected", [["it", "I didn't move anything. Tell me how you'd like them sorted instead."]]));
      row.append(yes, no); g.append(row);
    }
    return g;
  }
  function talk() {
    const pick = (c, b) => { b.type = "button"; b.addEventListener("click", () => { chat = c; if (!open.includes(c)) open.push(c); talk(); }); return b; };
    $("t-list").replaceChildren(...chats.map((c) => { const b = pick(c, el("button", "", c.title)), s = el("small"); if (c.run[0] === "needs") s.append(el("i", "t-dot needs")); s.append(el("span", "", c.folder), el("span", "", c.ago)); b.append(s); b.setAttribute("aria-current", String(c === chat)); return b; }));
    $("t-tabs").replaceChildren(...open.map((c) => { const b = pick(c, el("button", "", c.title)); b.setAttribute("aria-pressed", String(c === chat)); return b; }));
    $("t-title").textContent = chat.title; $("t-folder").textContent = chat.folder; $("t-run").textContent = chat.run[1]; $("t-dot").className = "t-dot " + chat.run[0];
    $("t-mode").textContent = MODES[chat.mode]; $("t-model").textContent = MODELS[chat.model || 0];
    const log = $("t-log");
    if (chat.log.length) log.replaceChildren(...chat.log.map((m) => line(chat, m)));
    else { const e = el("div", "t-empty"); e.append(el("b", "", "HQ"), el("p", "", "Talk to Claude in your folder. Its CLAUDE.md loads, and so do your memory, skills and hooks.")); log.replaceChildren(e); }
    log.scrollTop = log.scrollHeight;
  }
  function fresh() {
    let c = chats.find((x) => !x.log.length);
    if (!c) { c = { title: "New session", folder: "my-folder", ago: "now", run: ["", "Idle"], mode: 0, log: [] }; chats.unshift(c); open.push(c); }
    chat = c; talk();
  }
  const input = $("t-input"), grow = () => { input.style.height = "auto"; if (input.scrollHeight) input.style.height = input.scrollHeight + "px"; };
  $("t-new").addEventListener("click", () => { fresh(); input.focus({ preventScroll: true }); });
  $("t-mode").addEventListener("click", () => { chat.mode = (chat.mode + 1) % 3; talk(); });
  $("t-model").addEventListener("click", () => { chat.model = ((chat.model || 0) + 1) % 3; talk(); });
  input.addEventListener("input", grow);
  input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); $("t-form").requestSubmit(); } });
  $("t-form").addEventListener("submit", (e) => {
    e.preventDefault(); const text = input.value.trim(); if (!text) { input.focus({ preventScroll: true }); return; }
    if (!chat.log.length) chat.title = text.length > 42 ? text.slice(0, 40) + "..." : text;
    chat.log.push(["me", text], ["note", "Nothing answers on this page. In the app, Claude would start on it now."]);
    input.value = ""; grow(); talk();
  });
  talk();

  function show(which) {
    const t = tabs.find((x) => x.id === which);
    $("pane-new").hidden = which !== "new";
    $("pane-talk").hidden = which !== "talk";
    $("pane-tab").hidden = !t;
    tabs.forEach((x) => { x.frame.hidden = x !== t; });
    document.querySelectorAll(".rail [role=tab]").forEach((b) => b.setAttribute("aria-selected", String(b.dataset.pane === which)));
    $("stage-name").textContent = t ? t.name : which === "talk" ? "Talk" : "New tab";
  }
  document.querySelector(".rail").addEventListener("click", (e) => { const b = e.target.closest("[data-pane]"); if (b) show(b.dataset.pane); });

  function error(text) {
    $("tab-err").textContent = text;
    const n = $("tab-name"); n.classList.remove("shake"); void n.offsetWidth; n.classList.add("shake");
  }
  async function make(name, kind) {
    if (busy) return;
    if (!name) { error("Give it a name."); $("tab-name").focus({ preventScroll: true }); return; }
    if (tabs.length >= MAX) { error("Five is enough for a demo. The app has no such limit."); return; }
    busy = true; $("tab-err").textContent = "";
    const id = "t" + (tabs.length + 1);
    const f = el("iframe"); f.setAttribute("sandbox", "allow-scripts allow-forms"); f.title = name; f.src = "tabs/" + kind + ".html"; f.hidden = true;
    const t = { id, name, kind, frame: f, data: { [kind]: seed(day)[kind] } };
    tabs.push(t); $("pane-tab").append(f);
    const b = el("button"); b.type = "button"; b.setAttribute("role", "tab"); b.dataset.pane = id; b.title = name; b.append(svg(ICON[kind]), el("span", "", name));
    $("made").append(b);
    if (!calm) {
      const a = $("make").getBoundingClientRect(), z = b.getBoundingClientRect(), g = el("div", "fly"); g.append(svg(ICON[kind])); document.body.append(g);
      b.style.visibility = "hidden";
      const x0 = a.left + a.width / 2 - 20, y0 = a.top, x1 = z.left + z.width / 2 - 20, y1 = z.top + 2;
      await g.animate([{ transform: "translate(" + x0 + "px," + y0 + "px) scale(1.15)" }, { transform: "translate(" + (x0 + x1) / 2 + "px," + (Math.min(y0, y1) - 30) + "px) scale(1)", offset: .5 }, { transform: "translate(" + x1 + "px," + y1 + "px) scale(.7)" }], { duration: 520, easing: "cubic-bezier(.5,0,.2,1)" }).finished.catch(() => {});
      g.remove(); b.style.visibility = "";
    }
    show(id); $("tab-name").value = ""; busy = false;
  }
  $("pane-new").addEventListener("submit", (e) => { e.preventDefault(); make($("tab-name").value.trim(), document.querySelector("[name=tpl]:checked").value); });

  // The other end of hq-tab.js. Saves live in memory and are gone on reload.
  addEventListener("message", (e) => {
    const t = tabs.find((x) => x.frame.contentWindow === e.source), m = e.data;
    if (!t || !m || m.hq !== 1 || !m.id) return;
    const a = m.args || {}, reply = (v) => e.source.postMessage(Object.assign({ hq: 1, id: m.id }, v), "*");
    if (m.op === "load") reply({ value: t.data[a.key] || null });
    else if (m.op === "save") { t.data[a.key] = a.value; reply({ value: true }); }
    else if (m.op === "chat") { fresh(); show("talk"); input.value = String(a.text).slice(0, 600); grow(); input.focus({ preventScroll: true }); reply({ value: true }); }
    else reply({ error: "This only works in the app." });
  });

  // Once, on arrival: the app makes a tab by itself. Any touch stops it.
  const app = $("hq");
  ["pointerdown", "keydown", "focusin"].forEach((k) => app.addEventListener(k, () => { touched = true; }, { once: true }));
  (async () => {
    if (calm) { await make("My week", "planner"); return; }
    await wait(1700);
    const n = $("tab-name");
    for (const c of "My week") { if (touched) return; n.value += c; await wait(75); }
    await wait(450);
    if (!touched) make(n.value, "planner");
  })();

  /* ---- hand-offs: the examples from the app's first page */
  const BOOKS = "A list of books I want to read, with a rating and a status";
  const HAND = [
    ["Turn my notes into a study guide", [["me", "Turn the notes in this folder into a two page study guide"], ["step", "Read 6 files"], ["step", "Wrote study-guide.md"], ["it", "Done. It covers all six lectures. The three topics your notes barely touch are listed at the end."]], "Claude works in a folder you choose. It reads, writes and runs things there, and shows you each step."],
    ["Build me a reading list", [["me", BOOKS], ["it", "Your new tab: Books"], ["line", "Project Hail Mary", "Reading", "5/5"], ["line", "Being Mortal", "Next", ""], ["line", "Dune", "Finished", "4/5"]], "Write one sentence and Claude builds the tab in front of you. It stays in your HQ, and you can change it the same way."],
    ["Clean up a messy folder", [["me", "Sort this folder. Show me the plan before you move anything."], ["step", "Looked at 212 files"], ["it", "The plan: four new folders, 171 files to move, nothing deleted. 41 look like duplicates, so those stay put for you to check."], ["it", "Go ahead?"], ["me", "Yes, do it"]], "Ask for a plan first and nothing moves until you answer. System has a setting that asks before every step."],
    ["Plan my training week", [["me", "My shoulder is sore. Swap the bench press today."], ["step", "Changed today's session"], ["line", "Landmine press", "3 x 8", ""], ["line", "Chest-supported row", "3 x 10", ""], ["line", "Pallof press", "3 x 12", ""]], "Fitness starts with a full program. Tell Claude what to change, or have it write your own."],
    ["Check on it from my phone", [["it", "The study guide is ready."], ["me", "Make it one page and add practice questions"], ["step", "Changed study-guide.md"], ["it", "One page now, with eight questions at the bottom."]], "The same chats and tabs, on your phone. Your computer does the work, so it has to be on."],
  ];
  const list = document.querySelector(".asks");
  const pick = (i, focus) => {
    [...list.children].forEach((b, j) => { b.setAttribute("aria-selected", String(i === j)); b.tabIndex = i === j ? 0 : -1; if (focus && i === j) b.focus(); });
    $("scene").replaceChildren(...HAND[i][1].map((r, n) => {
      const p = el(r[0] === "line" ? "div" : "p", r[0], r[0] === "line" ? null : r[1]);
      if (r[0] === "line") p.append(el("b", "", r[1]), el("span", "", r[2]), el("em", "", r[3]));
      p.style.animationDelay = n * 260 + "ms"; return p;
    }));
    $("say").textContent = HAND[i][2];
  };
  HAND.forEach((h, i) => { const b = el("button", "", h[0]); b.type = "button"; b.setAttribute("role", "tab"); b.setAttribute("aria-controls", "scene"); b.addEventListener("click", () => pick(i)); list.append(b); });
  list.addEventListener("keydown", (e) => {
    const d = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key]; if (!d) return;
    e.preventDefault(); const at = [...list.children].indexOf(document.activeElement); pick((at + d + HAND.length) % HAND.length, true);
  });
  pick(0);

  /* ---- photos flip between start and finish */
  const two = [...document.querySelectorAll(".two")], hold = $("hold");
  let on = !calm, seen = false, beat = 0;
  const label = () => { hold.textContent = on ? "Pause the pictures" : "Play the pictures"; hold.setAttribute("aria-pressed", String(!on)); };
  hold.addEventListener("click", () => { on = !on; label(); }); label();
  new IntersectionObserver((es) => { seen = es[0].isIntersecting; }).observe($("wall"));
  setInterval(() => { if (on && seen && !document.hidden) { beat++; two.forEach((t, i) => { if ((i + beat) % 3 === 0) t.classList.toggle("b"); }); } }, 380);

  /* ---- permission card */
  $("perm").addEventListener("click", (e) => {
    const b = e.target.closest("[data-perm]"); if (!b) return;
    const yes = b.dataset.perm === "1";
    $("perm-h").textContent = yes ? "Ride weather may:" : "Ride weather asks for permission to:";
    $("perm-r").textContent = yes ? "It can do those two things and nothing else. You can take it back later." : "Then it gets neither. The tab still opens, and you can decide later.";
  });

  /* ---- install */
  const note = $("dl-note"), win = /Windows/.test(navigator.userAgent), get = document.querySelector("[data-get]");
  if (/^https?:$/.test(location.protocol)) { $("cmd").textContent = "irm " + new URL("install.ps1", location.href).href + " | iex"; $("cmd-box").hidden = false; }
  $("copy").addEventListener("click", async () => {
    const s = $("copy").firstElementChild;
    try { await navigator.clipboard.writeText($("cmd").textContent); s.textContent = "Copied"; }
    catch (e) { const r = document.createRange(); r.selectNodeContents($("cmd")); const g = getSelection(); g.removeAllRanges(); g.addRange(r); s.textContent = "Press Ctrl+C"; }
    setTimeout(() => { s.textContent = "Copy"; }, 2000);
  });
  const started = () => { note.textContent = "Your download has started. Open the file when it's done. When Windows says it protected your PC, press More info, then Run anyway. You also need Claude Code, signed in."; };
  document.querySelectorAll("[data-arch]").forEach((a) => a.addEventListener("click", started));
  if (win && navigator.userAgentData) navigator.userAgentData.getHighEntropyValues(["architecture"]).then((v) => { if (v.architecture === "arm") get.href = document.querySelector("[data-arch=arm64]").href; }).catch(() => {});
  if (!win) { get.firstElementChild.textContent = "Get it for Windows"; get.href = "#install"; note.prepend("My HQ needs a Windows computer, so open this page there. "); }
  else get.addEventListener("click", () => { started(); setTimeout(() => $("install").scrollIntoView(), 350); });

  /* ---- entrances */
  const groups = [".wall figure", ".train>*", ".asks button", ".phone-t>*", ".perm-t>*", ".facts>div", ".way", ".lead", ".perm", ".play"];
  groups.forEach((g) => document.querySelectorAll(g).forEach((n) => n.setAttribute("data-reveal", "")));
  document.querySelectorAll("[data-reveal]").forEach((n) => { n.style.setProperty("--i", Math.min([...n.parentNode.children].indexOf(n), 8)); });
  const all = document.querySelectorAll("[data-reveal],.sheet>h2");
  const io = new IntersectionObserver((es) => es.forEach((x) => { if (x.isIntersecting) { x.target.classList.add("is-in"); io.unobserve(x.target); setTimeout(() => x.target.style.removeProperty("--i"), 1500); } }), { rootMargin: "0px 0px -8% 0px" });
  all.forEach((n) => io.observe(n));
})();
