// Profile switcher (profiles.json in HQ's config folder): several people, or a work and a
// personal login, on one computer. With one profile there is nothing to see. Rules it follows:
// a guest profile needs an "at the keyboard" confirmation, the active profile is always
// visible, and nothing here touches logins. Switching happens on the computer, not on a phone.
(function () {
  let info = null;
  let menu = null;

  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };

  // Which panes this profile may see. custom-tabs.js asks when it decides what the rail shows.
  function allows(pane) {
    const ok = (info && info.panes) || [];
    return !ok.length || pane === "talk" || pane === "system" || ok.includes(pane);
  }

  function render() {
    document.body.classList.toggle("prof-guest", !!info.guest);
    document.body.dataset.profile = info.active;
    let strip = document.getElementById("prof-strip");
    if (info.guest && !strip) { strip = el("div"); strip.id = "prof-strip"; document.body.appendChild(strip); }
    if (!info.guest && strip) strip.remove();
    let btn = document.getElementById("prof-btn");
    if (window.CustomTabs) window.CustomTabs.paintRail();
    if ((info.profiles || []).length < 2) { if (btn) btn.remove(); return; }
    if (!btn) {
      btn = el("button", "prof-btn");
      btn.id = "prof-btn";
      btn.setAttribute("aria-haspopup", "menu");
      btn.setAttribute("aria-expanded", "false");
      const brand = document.querySelector(".rail .brand");
      brand.insertAdjacentElement("afterend", btn);
      btn.addEventListener("click", (e) => { e.stopPropagation(); toggleMenu(); });
    }
    btn.innerHTML = "";
    btn.append(el("span", "pf-dot", (info.name || "?").slice(0, 1).toUpperCase()), el("span", "pf-name", info.name));
    const here = HQ.isTauri || (window.HQApp && window.HQApp.all.status && window.HQApp.all.status.shell === "hq-dev");
    btn.disabled = !here;
    btn.title = "Profile: " + info.name + (info.guest ? " (guest)." : ".") + (here ? " Click to switch." : " Switch it on the computer.");
    btn.setAttribute("aria-label", "Profile " + info.name + ", switch profile");
  }

  function closeMenu() {
    if (menu) { menu.remove(); menu = null; }
    const b = document.getElementById("prof-btn");
    if (b) b.setAttribute("aria-expanded", "false");
  }

  function toggleMenu() {
    if (menu) return closeMenu();
    const btn = document.getElementById("prof-btn");
    menu = el("div", "prof-menu");
    menu.setAttribute("role", "menu");
    menu.append(el("div", "pm-h", "Run Claude as"));
    for (const p of info.profiles) {
      const b = el("button", p.id === info.active ? "on" : "");
      b.setAttribute("role", "menuitem");
      b.dataset.profile = p.id;
      b.append(el("span", "", p.name));
      if (p.guest) b.append(el("span", "pm-tag", "guest"));
      else if (p.id === info.active) b.append(el("span", "pm-tag", "active"));
      b.addEventListener("click", () => { closeMenu(); choose(p); });
      menu.append(b);
    }
    document.body.appendChild(menu);
    const r = btn.getBoundingClientRect();
    menu.style.left = Math.max(8, Math.min(r.right + 6, window.innerWidth - menu.offsetWidth - 8)) + "px";
    menu.style.top = Math.max(8, Math.min(r.top, window.innerHeight - menu.offsetHeight - 8)) + "px";
    btn.setAttribute("aria-expanded", "true");
  }

  // Resolves true (confirmed) or false (cancelled).
  function dialog(title, text, okLabel) {
    return new Promise((resolve) => {
      const wrap = el("div", "prof-modal");
      wrap.setAttribute("role", "dialog");
      wrap.setAttribute("aria-modal", "true");
      wrap.setAttribute("aria-label", title);
      const box = el("div", "pf-box");
      box.append(el("h2", "", title), el("p", "", text));
      const row = el("div", "pf-row");
      const no = el("button", "pill", "Cancel");
      no.id = "prof-cancel";
      const yes = el("button", "pill", okLabel);
      yes.id = "prof-ok";
      row.append(no, yes);
      box.append(row);
      wrap.append(box);
      const key = (e) => { if (e.key === "Escape") { e.stopPropagation(); done(false); } };
      const done = (v) => { document.removeEventListener("keydown", key, true); wrap.remove(); resolve(v); };
      document.addEventListener("keydown", key, true);
      no.addEventListener("click", () => done(false));
      yes.addEventListener("click", () => done(true));
      wrap.addEventListener("mousedown", (e) => { if (e.target === wrap) done(false); });
      document.body.appendChild(wrap);
      no.focus();
    });
  }

  async function choose(p) {
    if (p.id === info.active) return;
    const args = { id: p.id };
    if (p.guest) {
      const ok = await dialog(p.name + " at the keyboard?", "Only switch if " + p.name + " is physically at this computer. HQ then runs Claude on " + p.name + "'s own login, and every chat stops when you switch back. The switch is logged.", "Yes, " + p.name + " is here");
      if (!ok) return;
      args.confirm = true;
    }
    for (let tries = 0; tries < 2; tries++) {
      try {
        info = await HQ.call("profile.set", args);
        render();
        location.reload();
        return;
      } catch (e) {
        const m = String(e);
        if (/^running:/.test(m) && !args.stop_running) {
          const n = m.split(":")[1];
          const ok = await dialog("Stop running chats?", n + " chat(s) are still running. Switching profile stops them (you can resume them later under their own profile).", "Stop and switch");
          if (!ok) return;
          args.stop_running = true;
          continue;
        }
        await dialog("Could not switch", m, "OK");
        return;
      }
    }
  }

  async function init() {
    try { info = await HQ.call("profile.list"); } catch (e) { return; }
    render();
    document.addEventListener("click", (e) => { if (menu && !menu.contains(e.target)) closeMenu(); });
    document.addEventListener("keydown", (e) => { if (e.key === "Escape" && menu) { closeMenu(); document.getElementById("prof-btn").focus(); } });
    window.addEventListener("resize", closeMenu);
  }

  window.Profiles = { refresh: init, allows };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init); else init();
})();
