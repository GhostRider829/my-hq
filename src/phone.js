// The phone layer. Served only to phones and browsers, so the app window never loads it.
(function () {
  // no pinch zoom: it fights the app layout in a Home Screen app
  document.addEventListener("touchmove", function (e) { if (e.touches.length > 1) e.preventDefault(); }, { passive: false });
})();

// Update button. The computer serves this page, so a new version there means this page is old
// until it reloads. A Home Screen app has no address bar and no reload, so it lives here: a pill
// when the computer runs another version, a card in System and a dot on the System tab. Checks on
// focus and every 60 s. Everything is served no-store, so a reload is the whole update.
(function () {
  var meta = document.querySelector('meta[name="hq-build"]');
  var mine = meta ? meta.content : "", pill = null, busy = false, updating = false;
  var state = { server: null, err: "", checked: 0 };
  function behind() { return !!(state.server && state.server.version && state.server.version !== mine); }

  function getVersion() {
    return fetch("/api/version", { cache: "no-store", credentials: "same-origin" })
      .then(function (r) { if (r.status === 401) { location.replace("/"); throw new Error("signed out"); } return r.ok ? r.json() : null; });
  }
  function update() {
    if (updating) return;
    updating = true; paint();
    var tries = 0;
    (function wait() {
      getVersion().then(function (j) {
        if (j && j.version) location.reload();
        else throw new Error("starting");
      }).catch(function (e) {
        if (++tries < 30) return setTimeout(wait, 1000);
        updating = false; state.err = "Your computer is not answering (asleep, HQ closed or Tailscale off). Try again in a minute."; paint();
      });
    })();
  }

  function card() {
    var sys = document.querySelector("#pane-system .sys"), grid = document.getElementById("sys-grid");
    if (!sys || !grid) return null;
    var c = document.getElementById("hq-rm");
    if (!c) {
      c = document.createElement("div");
      c.id = "hq-rm";
      c.innerHTML = '<h2>Phone app</h2><div class="sys-grid" id="hq-rm-grid"></div>' +
        '<div class="row"><button class="pill primary" id="hq-rm-update" type="button"></button>' +
        '<button class="pill" id="hq-rm-check" type="button">Check for update</button></div>' +
        '<p class="hint" id="hq-rm-msg"></p>';
      grid.insertAdjacentElement("afterend", c);
      c.querySelector("#hq-rm-update").addEventListener("click", update);
      c.querySelector("#hq-rm-check").addEventListener("click", function () { check(true); });
    }
    return c;
  }
  function paint() {
    var up = behind(), sv = state.server ? state.server.version : "";
    if (up && !pill) {
      pill = document.createElement("button");
      pill.id = "hq-update"; pill.type = "button";
      pill.addEventListener("click", update);
      document.body.appendChild(pill);
    }
    if (pill) pill.textContent = updating ? "Updating..." : "Update to " + sv;
    var nav = document.querySelector('.nav[data-pane="system"]');
    if (nav) nav.classList.toggle("hq-has-update", up);
    var c = card();
    if (!c) return;
    var g = c.querySelector("#hq-rm-grid");
    g.innerHTML = "";
    function row(k, v, cls) {
      var a = document.createElement("div"); a.className = "k"; a.textContent = k; g.appendChild(a);
      var b = document.createElement("div"); b.className = "v " + (cls || ""); b.textContent = v; g.appendChild(b);
    }
    row("This screen", "v" + mine);
    row("Computer", state.server ? "v" + sv : state.err ? "unreachable" : "checking...", state.server ? "" : state.err ? "bad" : "");
    row("Status", updating ? "updating..." : up ? "update ready" : state.server ? "up to date" : "unknown", up ? "warn" : state.server ? "ok" : "");
    var u = c.querySelector("#hq-rm-update");
    u.textContent = updating ? "Updating..." : up ? "Update now" : "Reload app";
    u.disabled = updating;
    c.querySelector("#hq-rm-msg").textContent = state.err ||
      (state.checked ? "Checked " + new Date(state.checked).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }) +
        ". Updates install on the computer; this button loads them here." : "");
  }
  function check(force) {
    if (busy || updating || !mine || (document.hidden && !force)) return;
    busy = true;
    getVersion()
      .then(function (j) { if (j && j.version) { state.server = j; state.err = ""; } state.checked = Date.now(); })
      .catch(function (e) { state.server = null; state.err = String(e.message) === "signed out" ? "This phone is not paired any more." : "Your computer is not answering (asleep, HQ closed or Tailscale off)."; })
      .then(function () { busy = false; paint(); });
  }
  window.hqCheckUpdate = check;
  window.hqUpdate = update;
  document.addEventListener("visibilitychange", function () { check(); });
  window.addEventListener("focus", function () { check(); });
  document.addEventListener("click", function (e) { if (e.target.closest && e.target.closest('.nav[data-pane="system"]')) check(true); });
  setInterval(check, 60000);
  paint();
  setTimeout(check, 1500);
})();

/* iPhone keyboard: fit the app above it and drop the chrome while typing */
(() => {
  const vv = window.visualViewport;
  if (!vv) return;
  const fit = () => {
    const app = document.getElementById("app");
    if (!app) return;
    const a = document.activeElement;
    const open = !!a && /^(INPUT|TEXTAREA)$/.test(a.tagName) && window.innerHeight - vv.height > 150 && vv.scale < 1.1;
    const was = document.body.classList.contains("kb");
    document.body.classList.toggle("kb", open);
    app.style.height = open ? vv.height + "px" : "";
    if (open) window.scrollTo(0, 0);
    if (open && !was) { const log = document.querySelector(".log"); if (log) log.scrollTop = log.scrollHeight; }
  };
  vv.addEventListener("resize", fit);
  vv.addEventListener("scroll", fit);
  document.addEventListener("focusin", fit);
  document.addEventListener("focusout", () => setTimeout(fit, 100));
})();
