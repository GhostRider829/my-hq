// HQ Usage pane. Numbers come from usage.get (Claude Code's own get_usage, no tokens spent).
// Anything Claude Code does not send is shown as "not reported", never as a zero.
(function () {
  const $ = (id) => document.getElementById(id);
  const esc = (s) => String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const NA = '<span class="na">Not reported</span>';
  const EFFORT = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max" };
  const MODE = { auto: "Auto", ask: "Ask every time", manual: "Ask first", plan: "Plan" };
  const S = window.UsageState = { data: null, err: "", busy: false, visible: false, poll: null, tick: null };

  function left(ms) {
    const m = Math.max(1, Math.ceil(ms / 60000)), d = Math.floor(m / 1440), h = Math.floor((m % 1440) / 60);
    return d ? d + " d " + h + " h" : h ? h + " h " + (m % 60) + " min" : m + " min";
  }
  function resets(iso) {
    const t = Date.parse(iso || "");
    if (!t) return "Reset time not reported";
    if (t <= Date.now()) return "Window has reset, refresh for the new number";
    const same = new Date(t).toDateString() === new Date().toDateString();
    const at = new Date(t).toLocaleString([], Object.assign({ hour: "numeric", minute: "2-digit" }, same ? {} : { weekday: "short", month: "short", day: "numeric" }));
    return "Resets in " + left(t - Date.now()) + " (" + at + ")";
  }
  function meter(id, title, w) {
    const d = S.data, pct = w ? Math.round(w.pct) : null;
    const cls = pct == null ? "" : d.critical != null && pct >= d.critical ? " crit" : d.warn != null && pct >= d.warn ? " warn" : "";
    return '<section class="us-card' + cls + '" id="' + id + '"><div class="us-k">' + esc(title) + "</div>" +
      (pct == null ? '<div class="us-big none">Not reported</div>' :
        '<div class="us-big">' + pct + "%<small>used</small></div>" +
        '<div class="us-bar" role="progressbar" aria-label="' + esc(title) + '" aria-valuemin="0" aria-valuemax="100" aria-valuenow="' + pct + '"><i style="width:' + Math.min(100, pct) + '%"></i></div>' +
        '<div class="us-reset">' + esc(resets(w.resets_at)) + "</div>") + "</section>";
  }
  const row = (id, k, html) => '<div class="us-row" id="' + id + '"><span>' + esc(k) + "</span><span>" + html + "</span></div>";

  function money(n, c) {
    if (n == null || c.decimals == null) return null;
    return (n / Math.pow(10, c.decimals)).toLocaleString([], { style: "currency", currency: c.currency || "USD" });
  }
  function credits(c) {
    if (!c) return NA;
    const used = money(c.used, c), cap = money(c.limit, c);
    const why = c.reason ? " (" + String(c.reason).replace(/_/g, " ") + ")" : "";
    return esc((c.enabled ? "On" : "Off") + why) + (used ? "<br>" + esc(used + " used" + (cap ? " of " + cap + " monthly cap" : "")) : "");
  }
  function modelName(id) {
    if (!id) return "";
    const ms = (window.HQApp && HQApp.all.caps.models) || [];
    const m = ms.find((x) => x.value !== "default" && (x.resolved === id || x.value === id));
    if (m) return m.name;
    const f = /^claude-([a-z]+)-(\d+)-(\d{1,2})$/.exec(id); // model list not loaded yet: claude-opus-5-6 is Opus 5.6
    return f ? f[1][0].toUpperCase() + f[1].slice(1) + " " + f[2] + "." + f[3] : id;
  }

  function paint() {
    const d = S.data, st = window.HQApp && HQApp.all.status, tab = window.HQApp && HQApp.shown;
    $("us-err").hidden = !S.err;
    $("us-err").textContent = S.err ? S.err + (d ? " Showing the last good read." : "") : "";
    $("us-refresh").disabled = S.busy;
    $("us-refresh").textContent = S.busy ? "Reading..." : "Refresh";
    $("us-sub").textContent = d ? (d.plan ? d.plan[0].toUpperCase() + d.plan.slice(1) + " plan, " : "") + "read " + new Date(d.at_ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }) : S.busy ? "Asking Claude Code..." : "";
    if (!d) { $("us-body").innerHTML = ""; return; }
    const approvals = st && st.config ? (st.config.approvals === "ask" ? "ask" : "auto") : "";
    let chat = "";
    if (tab && (tab.model || tab.effort || tab.mode)) {
      chat = [tab.model && modelName(tab.model), tab.effort && (EFFORT[tab.effort] || tab.effort), tab.mode && (MODE[tab.mode] || tab.mode)].filter(Boolean).join(", ");
    }
    $("us-body").innerHTML =
      meter("us-session", "Current session", d.session) + meter("us-week", "This week, all models", d.week) +
      d.other.map((o, i) => meter("us-other-" + i, String(o.kind || "Other limit").replace(/_/g, " ") + (typeof o.scope === "string" ? " " + o.scope : ""), o.pct == null ? null : o)).join("") +
      '<section class="us-card" id="us-settings"><div class="us-k">Settings for new chats</div>' +
        row("us-model", "Model", d.model ? esc(modelName(d.model)) : NA) +
        row("us-effort", "Effort", d.effort ? esc(EFFORT[d.effort] || d.effort) : NA) +
        row("us-mode", "Approvals", approvals ? esc(MODE[approvals]) : NA) +
        (chat ? row("us-chat", "Open chat overrides", esc(chat)) : "") +
        '<button class="pill" id="us-system" type="button">Change approvals</button></section>' +
      '<section class="us-card" id="us-credits"><div class="us-k">Credits and resets</div>' +
        row("us-extra", "Usage credits", credits(d.credits)) +
        (d.promo != null ? row("us-promo", "Promo credits (raw)", esc(JSON.stringify(d.promo))) : "") +
        row("us-holiday", "Holiday usage credit", NA) + row("us-duet", "Claude Duet credit", NA) + row("us-limit-reset", "Limit reset", NA) +
        '<p class="us-note">Claude Code does not send the "Not reported" items. That does not mean you have none. Check them on Claude\'s own usage page.</p>' +
        '<button class="pill" id="us-open" type="button">Open Claude usage page</button></section>';
    if (!d.available) { $("us-err").hidden = false; $("us-err").textContent = S.err || "Claude Code answered, but without plan limits this time. Try Refresh."; }
  }

  async function load(force) {
    if (S.busy) return;
    S.busy = true; paint();
    try { S.data = await HQ.call("usage.get", { force: !!force }); S.err = ""; }
    catch (e) { S.err = "Could not read usage: " + String((e && e.message) || e); }
    S.busy = false; paint();
  }
  function show() {
    S.visible = true;
    clearInterval(S.poll); clearInterval(S.tick);
    S.poll = setInterval(() => { if (!document.hidden) load(); }, 120000);
    S.tick = setInterval(() => { if (!document.hidden && !S.busy) paint(); }, 30000);
    load();
  }
  function hide() { S.visible = false; clearInterval(S.poll); clearInterval(S.tick); }

  $("us-refresh").addEventListener("click", () => load(true));
  $("us-body").addEventListener("click", (e) => {
    if (e.target.closest("#us-open")) HQ.openUrl("https://claude.ai/settings/usage");
    if (e.target.closest("#us-system")) window.HQApp.showPane("system");
  });
  document.addEventListener("visibilitychange", () => { if (!document.hidden && S.visible) load(); });
  window.Usage = { show, hide, load };
})();
