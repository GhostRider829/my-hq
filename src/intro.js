// "What could you hand off?" Shown once on a new computer, opened again from System or Ctrl+K.
// Pick a line, see what it looks like, press "Try this one" and you are standing where it
// happens. Nothing is sent: words land in a box and wait for you.
(function () {
  "use strict";
  const KEY = "hq.intro";
  const $ = (id) => document.getElementById(id);
  const el = (tag, cls, ...kids) => { const e = document.createElement(tag); if (cls) e.className = cls; e.append(...kids); return e; };
  const app = () => window.HQApp;
  const off = (pane) => { const b = document.querySelector('.nav[data-pane="' + pane + '"]'); return !b || b.hidden; };

  // ---- the little scenes
  const me = (t) => el("div", "in-me", t);
  const it = (t) => el("div", "in-it", t);
  const step = (t) => el("div", "in-step", el("i", "sdot ok"), t);
  const label = (t) => el("div", "in-k", t);
  const line = (a, b, c) => el("div", "in-row", el("b", "", a), el("small", "", b), el("em", "", c));

  const BOOKS = "A list of books I want to read, with a rating and a status";
  const ITEMS = [
    {
      id: "notes", text: "Turn my notes into a study guide",
      scene: () => [me("Turn the notes in this folder into a two page study guide"), step("Read 6 files"), step("Wrote study-guide.md"), it("Done. It covers all six lectures. The three topics your notes barely touch are listed at the end.")],
      say: "Claude works in a folder you choose. It reads, writes and runs things there, and shows you each step.",
      then: "Puts the request in Talk. Pick your notes folder at the top right, then send.",
      go: () => window.HQTypeChat("Turn the notes in this folder into a two page study guide. At the end, list the topics my notes barely cover."),
    },
    {
      id: "tab", text: "Build me a reading list",
      scene: () => [me(BOOKS), label("Your new tab: Books"), line("Project Hail Mary", "Reading", "5/5"), line("Being Mortal", "Next", ""), line("Dune", "Finished", "4/5")],
      say: "Write one sentence and Claude builds the tab in front of you. It stays in your HQ, and you can change it the same way.",
      then: "Opens New tab with this filled in. Change it to whatever you need.",
      go: () => window.CustomTabs.create({ name: "Books", description: BOOKS + ". Show what I'm reading now at the top." }),
    },
    {
      id: "folder", text: "Clean up a messy folder",
      scene: () => [me("Sort this folder. Show me the plan before you move anything."), step("Looked at 212 files"), it("The plan: four new folders, 171 files to move, nothing deleted. 41 look like duplicates, so those stay put for you to check."), el("div", "in-ask", el("span", "", "Go ahead?"), it("Yes, do it"))],
      say: "Ask for a plan first and nothing moves until you answer. System has a setting that asks before every step.",
      then: "Puts the request in Talk. Pick the messy folder at the top right, then send.",
      go: () => window.HQTypeChat("Look through this folder and suggest how to sort it. Show me the plan first, and don't move or delete anything until I say yes."),
    },
    {
      id: "fitness", text: "Plan my training week", when: () => !off("fitness"),
      scene: () => [me("My shoulder is sore. Swap the bench press today."), step("Changed today's session"), line("Landmine press", "3 x 8", ""), line("Chest-supported row", "3 x 10", ""), line("Pallof press", "3 x 12", "")],
      say: "Fitness starts with a full program, a set logger and exercise pictures. Tell Claude what to change, or have it write your own.",
      then: "Opens Fitness with the starter program.",
      go: () => app().showPane("fitness"),
    },
    {
      id: "phone", text: "Check on it from my phone", when: () => !HQ.isPhone,
      scene: () => [label("On your phone"), it("The study guide is ready."), me("Make it one page and add practice questions"), step("Changed study-guide.md"), it("One page now, with eight questions at the bottom.")],
      say: "The same chats and tabs, on your phone. Your computer does the work, so it has to be on.",
      then: "Opens the phone setup. It takes about ten minutes, once, with the free app Tailscale.",
      go: () => { app().showPane("system"); const s = $("ph-sec"); if (s) requestAnimationFrame(() => s.scrollIntoView({ block: "start" })); },
    },
  ];

  let root = null, back = null;
  const seen = () => { try { return localStorage.getItem(KEY) === "1"; } catch (e) { return true; } }; // no storage: never nag
  const remember = () => { try { localStorage.setItem(KEY, "1"); } catch (e) { /* storage off */ } };

  function close() {
    if (!root) return;
    remember();
    window.removeEventListener("keydown", keys, true);
    root.remove(); root = null;
    $("app").inert = false;
    if (back && back !== document.body && document.contains(back)) back.focus(); else if (!$("pane-talk").hidden) $("input").focus();
    back = null;
  }
  // On window, so it runs before the shortcuts HQ and the palette listen for on document.
  function keys(e) {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); return; }
    if (e.ctrlKey && /^(k|t|n|w|d|tab|[1-9])$/i.test(e.key)) { e.preventDefault(); e.stopPropagation(); }
  }

  function open() {
    if (root) return;
    const list = ITEMS.filter((x) => !x.when || x.when());
    let cur = list[0];
    back = document.activeElement;

    const h = el("h1", "in-h", "What could you hand off?"); h.id = "intro-h";
    const tabs = el("div", "in-list"); tabs.setAttribute("role", "tablist"); tabs.setAttribute("aria-orientation", "vertical"); tabs.setAttribute("aria-labelledby", "intro-h");
    const view = el("div", "in-view"); view.id = "intro-view"; view.setAttribute("role", "tabpanel"); view.tabIndex = -1;
    const go = el("button", "pill primary in-go", "Try this one"); go.id = "intro-go"; go.type = "button";
    const skip = el("button", "pill ghost in-go", seen() ? "Close" : "Skip"); skip.id = "intro-skip"; skip.type = "button";

    function pick(x, focus) {
      cur = x;
      for (const b of tabs.children) {
        const on = b.dataset.id === x.id;
        b.classList.toggle("on", on); b.setAttribute("aria-selected", on); b.tabIndex = on ? 0 : -1;
        if (on) { view.setAttribute("aria-labelledby", b.id); if (focus) b.focus(); }
      }
      const scene = el("div", "in-scene", ...x.scene()); scene.setAttribute("aria-label", "Example"); scene.setAttribute("role", "group");
      view.replaceChildren(el("div", "in-k", "Example"), scene, el("p", "in-say", x.say), el("p", "in-then", x.then));
    }
    for (const x of list) {
      const b = el("button", "in-item", x.text);
      b.type = "button"; b.id = "intro-" + x.id; b.dataset.id = x.id; b.setAttribute("role", "tab"); b.setAttribute("aria-controls", "intro-view");
      b.addEventListener("click", () => pick(x));
      tabs.append(b);
    }
    tabs.addEventListener("keydown", (e) => {
      const n = list.length, i = list.indexOf(cur);
      const to = { ArrowDown: (i + 1) % n, ArrowUp: (i + n - 1) % n, Home: 0, End: n - 1 }[e.key];
      if (to !== undefined) { e.preventDefault(); pick(list[to], true); }
    });
    skip.addEventListener("click", close);
    go.addEventListener("click", () => { const x = cur; close(); x.go(); });

    root = el("div", "intro", el("div", "in-left", h, tabs, el("div", "in-btns", go, skip)), el("div", "in-right", view));
    root.id = "intro"; root.setAttribute("role", "dialog"); root.setAttribute("aria-modal", "true"); root.setAttribute("aria-labelledby", "intro-h");
    document.body.append(root);
    $("app").inert = true;
    window.addEventListener("keydown", keys, true);
    pick(cur, true);
  }

  window.Intro = { open, close };
  $("btn-intro").addEventListener("click", open);
  // A phone is paired from a computer that has already shown this.
  if (!seen() && !HQ.isPhone) open();
})();
