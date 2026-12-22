// The `hq` object every custom tab gets. HQ adds this file to the page by itself.
// The tab runs in a sandboxed frame with no network. Everything below is a message to HQ, which
// checks it against what you approved for this tab. The guide is CLAUDE.md in the tabs folder.
(function () {
  // Direct peer connections are the one kind of network the page's rules do not cover.
  for (const k of ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel"]) { try { delete window[k]; } catch (e) { /* not there */ } }
  let n = 0;
  const waiting = new Map(), onTheme = [], onData = {}, tail = {};
  const post = (m) => window.parent.postMessage(Object.assign({ hq: 1 }, m), "*");
  const call = (op, args) => new Promise((ok, no) => {
    const id = ++n;
    waiting.set(id, [ok, no]);
    post({ id, op, args: args || {} });
  });

  window.addEventListener("message", (e) => {
    const m = e.data;
    if (e.source !== window.parent || !m || m.hq !== 1) return;
    if (m.id && waiting.has(m.id)) {
      const [ok, no] = waiting.get(m.id);
      waiting.delete(m.id);
      if (m.error != null) no(new Error(m.error)); else ok(m.value);
    } else if (m.event === "theme") {
      document.documentElement.dataset.theme = hq.theme = m.theme;
      onTheme.forEach((f) => f(m.theme));
    } else if (m.event === "data") {
      (onData[m.key] || []).forEach((f) => call("load", { key: m.key }).then(f));
    }
  });

  // ---- days, as "YYYY-MM-DD" in the user's own time zone
  const pad = (x) => String(x).padStart(2, "0");
  const ymd = (d) => d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate());
  const parse = (s) => { const [y, m, d] = String(s).split("-").map(Number); return new Date(y, m - 1, d); };
  const day = (offset, from) => { const d = from ? parse(from) : new Date(); d.setDate(d.getDate() + (offset || 0)); return ymd(d); };

  const hq = window.hq = {
    theme: document.documentElement.dataset.theme || "dark",
    onTheme: (f) => { onTheme.push(f); },

    // ---- this tab's own data, saved on the computer in data/<key>.json
    load: (key) => call("load", { key }),
    save(key, value) {
      const v = value === undefined ? null : JSON.parse(JSON.stringify(value));
      // One at a time per key, so a quick second save can never land before the first.
      const p = (tail[key] || Promise.resolve()).catch(() => {}).then(() => call("save", { key, value: v }));
      tail[key] = p;
      return p;
    },
    // Runs f with the saved value now, and again whenever another device saves it.
    live(key, f) {
      (onData[key] = onData[key] || []).push(f);
      return call("load", { key }).then(f);
    },

    // ---- needs a permission in tab.json
    ask: (prompt, o) => call("ask", Object.assign({}, o, { prompt })),
    files: {
      list: (path) => call("files.list", { path }),
      read: (path) => call("files.read", { path }),
      write: (path, text) => call("files.write", { path, text }),
    },
    async fetch(url, o) {
      const r = await call("fetch", Object.assign({}, o, { url }));
      r.json = () => JSON.parse(r.text);
      return r;
    },

    // ---- always allowed
    // Opens Talk with this text typed in. The user reads it and sends it.
    chat: (text) => call("chat", { text }),
    // Links to websites work as normal <a href="https://...">. This is the same from code.
    open: (url) => call("open", { url }),

    // ---- small helpers
    id: () => Date.now().toString(36) + Math.random().toString(36).slice(2, 7),
    day,
    daysUntil: (s) => Math.round((parse(s) - parse(day())) / 86400000),
    niceDay: (s) => parse(s).toLocaleDateString([], { weekday: "short", month: "short", day: "numeric" }),
    // hq.h("button", { class: "primary", onclick: f }, "Save") builds an element. Text stays text.
    h(tag, props, ...kids) {
      const el = document.createElement(tag);
      for (const [k, v] of Object.entries(props || {})) {
        if (v == null || v === false) continue;
        if (typeof v === "function") el[k.toLowerCase()] = v;
        else if (k === "value" || k === "checked") el[k] = v;
        else el.setAttribute(k, v === true ? "" : v);
      }
      el.append(...kids.flat(9).filter((x) => x != null && x !== false));
      return el;
    },
  };

  // A crash in the tab shows in HQ, with a button that hands it to Claude.
  const crash = (m) => post({ op: "crash", text: String(m).slice(0, 1500) });
  window.addEventListener("error", (e) => { if (e.message) crash(e.message + (e.lineno ? " (line " + e.lineno + ")" : "")); });
  window.addEventListener("unhandledrejection", (e) => crash((e.reason && e.reason.message) || e.reason));

  document.addEventListener("click", (e) => {
    const a = e.target.closest && e.target.closest("a[href]");
    if (a && /^https?:/i.test(a.getAttribute("href"))) { e.preventDefault(); hq.open(a.href).catch(() => {}); }
  });
  // Ctrl+K belongs to HQ even while the cursor is in the tab.
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "k") { e.preventDefault(); post({ op: "palette" }); }
  });
  document.addEventListener("DOMContentLoaded", () => post({ op: "ready" }));
})();
