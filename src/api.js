// One API for every way in: the app window (IPC), and a phone or browser (HTTP).
(function () {
  const T = window.__TAURI__;
  const isTauri = !!(T && T.core);

  // The computer forgot this device: its pairing page is what "/" serves now.
  let out = false;
  function signedOut() { if (!out) { out = true; location.replace("/"); } }

  async function call(cmd, args) {
    if (isTauri) return T.core.invoke("call", { cmd, args: args || {} });
    const r = await fetch("/api/call", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ cmd, args: args || {} }) });
    if (r.status === 401) { signedOut(); throw "This device is not paired any more."; }
    const j = await r.json();
    if (!j.ok) throw j.error;
    return j.value;
  }

  function on(handler) {
    if (isTauri) {
      T.event.listen("hq-event", (e) => handler(e.payload));
      return;
    }
    let since = "now"; // no backlog: the page loads its own state first
    (async function loop() {
      for (;;) {
        try {
          const r = await fetch("/api/poll?since=" + since);
          if (r.status === 401) { signedOut(); return; }
          const j = await r.json();
          for (const it of j.items) {
            if (it.data && it.data.name === "hq-event") handler(it.data.payload);
          }
          since = j.seq;
        } catch (e) {
          await new Promise((r) => setTimeout(r, 1000));
        }
      }
    })();
  }

  async function pickFolder(start) {
    if (!isTauri) return null;
    return T.core.invoke("pick_folder", { start: start || null });
  }

  // Real paths in the app. The browser shell has none, so it returns null and the
  // page falls back to its own file input.
  async function pickFiles(start) {
    if (!isTauri) return null;
    return T.core.invoke("pick_files", { start: start || null });
  }
  // Files dragged onto the window: over(true/false), then drop(paths).
  function onDrop(over, drop) {
    if (!isTauri) return;
    T.event.listen("tauri://drag-enter", () => over(true));
    T.event.listen("tauri://drag-leave", () => over(false));
    T.event.listen("tauri://drag-drop", (e) => { over(false); drop((e.payload && e.payload.paths) || []); });
  }

  async function openUrl(url) {
    if (!/^https?:\/\//.test(url)) return;
    if (isTauri && T.opener) return T.opener.openUrl(url);
    window.open(url, "_blank", "noopener");
  }

  // A local file from a [text](C:/path) link: the default app on the desktop. The phone has no
  // desktop to open it on, so images open full size in a tab (the server hands out only those).
  // Claude writes these links, and what it read may have told it to: only plain documents open.
  // Anything else (programs, scripts, shortcuts, unknown types) is shown in its folder instead.
  const DOCS = /\.(pdf|txt|md|markdown|csv|tsv|json|jsonl|log|xml|ya?ml|toml|html?|png|jpe?g|gif|webp|bmp|svg|heic|docx?|xlsx?|pptx?|odt|ods|odp|rtf|epub|mp3|wav|m4a|flac|mp4|mov|mkv|webm)$/i;
  function fileAction(path) {
    const p = String(path || "").replace(/[. ]+$/, "");  // Windows ignores these, so "a.exe." is a.exe
    if (!/^(?:[A-Za-z]:[\\/]|\/(?![\/\\?]))/.test(p)) return { act: "refuse", path: p };
    if (p.indexOf(":", 2) >= 0 || /[\u0000-\u001f]/.test(p)) return { act: "refuse", path: p };
    return { act: DOCS.test(p) ? "open" : "show", path: p };
  }
  async function openFile(path) {
    const f = fileAction(path);
    path = f.path;
    if (f.act === "refuse") throw new Error("That link does not point to a file on this computer.");
    if (isTauri && T.opener) return f.act === "open" ? T.opener.openPath(path) : T.opener.revealItemInDir(path);
    if (/\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(path)) window.open("/file?p=" + encodeURIComponent(path), "_blank", "noopener");
  }

  // Read (no argument) or set whether the app opens when you sign in.
  async function autostart(on) {
    if (!isTauri) return false;
    return T.core.invoke("autostart", { on: on === undefined ? null : on });
  }

  // The server marks the page it sends to phones. It refuses their calls to change settings.
  const isPhone = !isTauri && !!document.querySelector('meta[name="hq-build"]');

  window.HQ = { autostart, call, on, pickFolder, pickFiles, onDrop, openUrl, openFile, fileAction, isTauri, isPhone };
})();
