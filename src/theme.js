// Theme before first paint. "dark" is the default; Ctrl+K has a toggle; System has a select.
// Stored in localStorage as hq.theme = dark | light | system. No network, nothing else reads it.
(function () {
  const KEY = "hq.theme";
  const mq = window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null;
  const get = () => { try { return localStorage.getItem(KEY) || "dark"; } catch (_) { return "dark"; } };
  const eff = (m) => (m === "system" ? (mq && mq.matches ? "light" : "dark") : m === "light" ? "light" : "dark");
  function apply() {
    const t = eff(get());
    document.documentElement.dataset.theme = t;
    const meta = document.querySelector('meta[name="color-scheme"]');
    if (meta) meta.content = t;
  }
  function set(m) {
    if (m !== "light" && m !== "dark" && m !== "system") m = "dark";
    try { localStorage.setItem(KEY, m); } catch (_) { /* storage off: applies for this run only */ }
    apply();
    document.dispatchEvent(new CustomEvent("hq-theme", { detail: eff(m) }));
  }
  const toggle = () => set(eff(get()) === "light" ? "dark" : "light");
  if (mq && mq.addEventListener) mq.addEventListener("change", () => { if (get() === "system") set("system"); });
  apply();
  window.HQTheme = { get, set, toggle, effective: () => eff(get()) };
})();
