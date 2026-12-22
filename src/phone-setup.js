// System > Phone: turn phone access on, pair a phone with a QR code, forget a phone. Only on the
// computer itself; the server refuses these calls from a phone (web.rs).
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
  const btn = (cls, text, f) => { const b = el("button", cls, text); b.type = "button"; b.addEventListener("click", f); return b; };
  const msgOf = (e) => String((e && e.message) || e);
  const P = { st: null, pair: null, link: "", busy: "", err: "", known: 0, armed: "", key: "" };
  window.PhoneSetupState = P; // QA reads this
  let timer = 0;

  const visible = () => !$("pane-system").hidden && !document.hidden;
  async function act(what, f) {
    if (P.busy) return;
    P.busy = what; P.err = ""; paint();
    try { await f(); } catch (e) { P.err = msgOf(e); }
    P.busy = ""; paint();
    next();
  }
  async function read() { P.st = await HQ.call("phone.status"); }
  const turnOn = () => act("Turning on...", async () => {
    P.link = "";
    const r = await HQ.call("phone.on");
    if (r.link) { P.link = r.link; return; }
    P.st = r;
  });
  const turnOff = () => act("Turning off...", async () => { P.pair = null; P.st = await HQ.call("phone.off"); });
  const addPhone = () => act("Making a code...", async () => { await read(); P.known = P.st.devices.length; P.pair = await HQ.call("phone.pair"); });
  const forget = (d) => {
    if (P.armed !== d.id) { P.armed = d.id; paint(); return; }
    P.armed = "";
    act("Forgetting...", async () => { await HQ.call("phone.forget", { id: d.id }); await read(); });
  };
  const site = (label, url) => btn("pill primary", label, () => HQ.openUrl(url));
  function steps(items) { const o = el("ol"); items.forEach((t) => o.append(el("li", "", t))); return o; }

  function paint() {
    const box = $("ph-box"), s = P.st;
    // Rebuilt only when something it shows changed, so a click never lands on a dead button.
    const key = JSON.stringify([s, P.pair && P.pair.code, P.link, P.busy, P.err, P.armed]);
    if (key === P.key) return;
    P.key = key;
    box.replaceChildren();
    if (!s) { box.append(el("p", "hint", P.err || "Checking...")); return; }
    const row = el("div", "row wrap");
    if (!s.installed) {
      box.append(el("p", "", "HQ reaches your phone through Tailscale, a free private network between your own devices. Nothing goes on the public internet."),
        steps(["Install Tailscale on this computer and sign in.", "Install the Tailscale app on your phone and sign in with the same account.", "Come back here and turn on phone access."]));
      row.append(site("Get Tailscale", "https://tailscale.com/download"));
    } else if (!s.running) {
      box.append(el("p", "", s.error || (s.state === "NeedsLogin" ? "Tailscale is installed but not signed in. Open it from the taskbar and sign in." : "Tailscale is installed but not connected. Open it and turn it on.")));
    } else if (!s.on) {
      box.append(el("p", "", "Open HQ on your phone with everything it can do here. A paired phone can do whatever you can do in HQ on this computer, so only pair your own."));
      if (P.link) {
        box.append(el("p", "", "Tailscale needs one yes from you first: open the page, allow HTTPS (Serve), then turn it on again."));
        row.append(site("Open the Tailscale page", P.link));
      }
      row.append(btn(P.link ? "pill" : "pill primary", "Turn on phone access", turnOn));
    } else {
      const devs = s.devices || [];
      if (s.serving === false) {
        box.append(el("p", "", "Phone access is on, but Tailscale is not passing it on right now."));
        row.append(btn("pill primary", "Repair", turnOn));
      }
      if (P.pair) {
        const q = el("div", "ph-qr"), qr = el("div", "qr"), img = el("img"), side = el("div");
        img.alt = "QR code to pair a phone";
        img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(P.pair.svg);
        qr.append(img);
        side.append(steps(["Phone: Tailscale is on, same account.", "Point the camera at the code and open the link. The first time can take up to a minute.", "Press Connect this phone.", "iPhone: Share, Add to Home Screen. Android: menu, Add to Home screen. Open HQ from that icon."]),
          el("div", "ph-code", P.pair.code.replace(/(.{4})(?=.)/, "$1 ")), el("div", "ph-url", P.pair.url),
          el("p", "hint", "Works once, for 10 minutes."));
        q.append(qr, side);
        box.append(q);
        row.append(btn("pill", "New code", addPhone), btn("pill ghost", "Done", () => { P.pair = null; paint(); }));
      } else {
        box.append(el("p", "", "On at " + s.url));
        row.append(btn("pill primary", "Add a phone", addPhone));
      }
      devs.forEach((d) => {
        const r = el("div", "ph-dev"), b = btn("pill ghost", P.armed === d.id ? "Really forget?" : "Forget", () => forget(d));
        r.append(el("span", "", d.name + (d.last ? ", last seen " + window.HQProjectsHost.ago(d.last) : "")), b);
        box.append(r);
      });
      row.append(btn("pill ghost", "Turn off", turnOff));
      box.append(el("p", "hint", "The computer has to be awake, with HQ running. A chat that is running on one device should not be continued on the other at the same time."));
    }
    if (P.busy) { row.querySelectorAll("button").forEach((b) => { b.disabled = true; }); row.append(el("span", "hint", P.busy)); }
    if (row.childNodes.length) box.append(row);
    if (P.err) box.append(el("p", "hint err", P.err));
  }

  async function poll() {
    clearTimeout(timer);
    if (!visible() || $("ph-sec").hidden) return;
    if (!P.busy) {
      try { await read(); if (!P.st.on || !P.pair) { /* nothing on screen to finish */ } else if (P.st.devices.length > P.known) P.pair = null; else if (Date.now() > P.pair.until) P.pair = null; } catch (e) { P.err = msgOf(e); }
      paint();
    }
    next();
  }
  function next() { clearTimeout(timer); timer = setTimeout(poll, P.pair ? 2500 : 10000); }
  function render() {
    // The server marks the page it sends to phones; those calls are refused there anyway.
    const here = HQ.isTauri || !document.querySelector('meta[name="hq-build"]');
    $("ph-sec").hidden = !here;
    if (here) { paint(); poll(); }
  }
  document.addEventListener("visibilitychange", () => { if (!document.hidden && window.HQApp) poll(); });
  window.PhoneSetup = { render };
})();
