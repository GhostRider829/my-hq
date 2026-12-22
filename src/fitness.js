// Fitness pane. Reads the program (a JSON file you or Claude edit) and the set log
// (append-only, written here). Everything goes through window.HQ (api.js).
(function () {
  const $ = (id) => document.getElementById(id);
  const HD = window.HQDiagrams || null;
  const esc = (s) => String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  // Main lifts = the keys of program.maxes (squat, bench, trap_bar...), plus any lift a
  // "main" exercise names. Nothing in the program: the big three as empty states.
  function lifts() {
    const out = [];
    const m = F.program && F.program.maxes && typeof F.program.maxes === "object" ? Object.keys(F.program.maxes) : [];
    m.forEach((k) => out.includes(k) || out.push(k));
    for (const s of sessions()) for (const x of exercises(s)) if (x.kind === "main" && x.lift && !out.includes(x.lift)) out.push(x.lift);
    // The core sends object keys sorted, so put the big three first, the rest A-Z.
    const rank = (k) => { const i = ["squat", "bench", "deadlift"].indexOf(k); return i < 0 ? 9 : i; };
    out.sort((x, y) => rank(x) - rank(y) || x.localeCompare(y));
    return out.length ? out : ["squat", "bench", "deadlift"];
  }
  const liftName = (k) => { const t = String(k).replace(/_/g, " "); return t[0].toUpperCase() + t.slice(1); };
  const DOW = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
  const MON = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

  const F = {
    program: null, progErr: null, log: [], logBad: 0, programPath: "", logPath: "",
    stamps: {}, sel: null, pick: {}, extra: {}, drafts: {}, feel: {}, note: {},
    dgOpen: {}, visible: false, timer: 0, busy: false,
    view: "session", libQ: "", libQuality: "", libPattern: "",
  };
  window.FitnessState = F; // QA reads this

  // ------------------------------------------------------------ dates
  const pad = (n) => String(n).padStart(2, "0");
  const ymd = (d) => d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate());
  const parse = (s) => { const [y, m, d] = s.slice(0, 10).split("-").map(Number); return new Date(y, m - 1, d); };
  const addDays = (s, n) => { const d = parse(s); d.setDate(d.getDate() + n); return ymd(d); };
  const daysBetween = (a, b) => Math.round((parse(b) - parse(a)) / 86400000);
  const todayYmd = () => ymd(new Date());
  const nice = (s) => { const d = parse(s); return DOW[d.getDay()] + " " + MON[d.getMonth()] + " " + d.getDate(); };
  function monday(s) { const d = parse(s); const back = (d.getDay() + 6) % 7; d.setDate(d.getDate() - back); return ymd(d); }

  // ------------------------------------------------------------ program helpers
  const sessions = () => (F.program && Array.isArray(F.program.sessions) ? F.program.sessions.filter((x) => x && typeof x === "object") : []);
  const exercises = (s) => (s && Array.isArray(s.exercises) ? s.exercises.filter((x) => x && x.name) : []);
  const sessById = (id) => sessions().find((s) => String(s.id) === String(id)) || null;
  const maxOf = (lift) => { const m = F.program && F.program.maxes && F.program.maxes[lift]; return m && typeof m === "object" ? m : null; };
  const r5 = (x) => Math.round(x / 5) * 5;

  // ------------------------------------------------------------ library + rotation
  // program.library = { category: [ {name, pattern, quality, equipment, cues, why, source} ] }
  function library() {
    const L = F.program && F.program.library && typeof F.program.library === "object" && !Array.isArray(F.program.library) ? F.program.library : {};
    const out = [];
    for (const cat of Object.keys(L)) {
      if (!Array.isArray(L[cat])) continue;
      for (const e of L[cat]) if (e && typeof e === "object" && e.name) out.push(Object.assign({}, e, { category: cat }));
    }
    return out;
  }
  const libEntry = (name) => library().find((e) => String(e.name).toLowerCase() === String(name).toLowerCase()) || null;
  const slotOf = (ex) => String(ex.slot || ex.name);
  // The choices for a slot: the program's own exercise first, then its pool.
  function choices(ex) {
    const pool = Array.isArray(ex.pool) ? ex.pool.filter((x) => typeof x === "string" && x.trim()) : [];
    const out = [ex.name];
    pool.forEach((x) => out.includes(x) || out.push(x));
    return out;
  }
  function lastSwap(date, sid, slot) {
    let got = null;
    for (const e of F.log) if (e.type === "swap" && e.session === sid && (e.slot || e.from_slot || null) === slot && e.date <= date) got = e;
    if (got) return got;
    // Older swap lines without a slot: match on the program name they swapped from.
    for (const e of F.log) if (e.type === "swap" && e.session === sid && !e.slot && e.from === slot && e.date <= date) got = e;
    return got;
  }
  // What the slot holds on a day: the latest manual swap (kept per session + slot),
  // else the weekly / per-wave rotation through the pool, else the program's exercise.
  function pickFor(ex, sid, date) {
    const ch = choices(ex);
    const sw = lastSwap(date, sid, slotOf(ex));
    if (sw && sw.to) return { name: sw.to, how: "swap" };
    if (ch.length > 1 && (ex.rotate === "weekly" || ex.rotate === "wave")) {
      const w = F.program && F.program.wave;
      const start = waveStart();
      if (start) {
        const weeks = Math.floor(daysBetween(monday(start), date) / 7);
        if (weeks >= 0) {
          const per = ex.rotate === "wave" && Array.isArray(w.weeks) && w.weeks.length ? w.weeks.length : 1;
          const i = Math.floor(weeks / per) % ch.length;
          return { name: ch[i], how: i ? ex.rotate : "" };
        }
      }
    }
    return { name: ex.name, how: "" };
  }
  // The session's exercises as they stand on a day (rotations and swaps applied).
  function slots(sess, date) {
    return exercises(sess).map((ex) => {
      const pk = pickFor(ex, sess.id, date);
      const swapped = pk.name !== ex.name;
      const lib = libEntry(pk.name);
      return Object.assign({}, ex, {
        name: pk.name, base: ex.name, slot: slotOf(ex), how: pk.how, choices: choices(ex), lib,
        lift: swapped ? (lib && lib.lift) || null : ex.lift, pct: swapped ? null : ex.pct,
      });
    });
  }

  // The program's start date, else the first logged day, else this week.
  function waveStart() {
    const w = F.program && F.program.wave;
    if (!w) return null;
    if (w.start) return w.start;
    const days = F.log.map((e) => e.date).filter(Boolean).sort();
    return monday(days[0] || todayYmd());
  }
  // Wave week for a day. Before the start = pre-wave; after, the weeks repeat.
  function waveFor(date) {
    const w = F.program && F.program.wave;
    if (!w || !Array.isArray(w.weeks) || !w.weeks.length) return null;
    const start = waveStart();
    if (daysBetween(start, date) < 0) return { pre: true, start };
    const off = daysBetween(monday(start), date);
    const i = Math.floor(off / 7);
    const wk = w.weeks[i % w.weeks.length] || {};
    return { pre: false, n: wk.n || (i % w.weeks.length) + 1, label: wk.label || "Week " + ((i % w.weeks.length) + 1), rpe: wk.rpe, pct: Array.isArray(wk.pct) ? wk.pct : null, deload: !!wk.deload, cycle: Math.floor(i / w.weeks.length) + 1 };
  }
  function waveText(wv) {
    if (!wv) return "No wave in the program";
    if (wv.pre) return "Pre-wave, wave 1 starts " + nice(wv.start);
    return wv.label + (wv.rpe ? ", RPE " + wv.rpe : "") + (wv.pct ? ", " + Math.round(wv.pct[0] * 100) + "-" + Math.round(wv.pct[wv.pct.length - 1] * 100) + "%" : "") + (wv.cycle > 1 ? " (cycle " + wv.cycle + ")" : "");
  }
  function target(ex, wv) {
    if (!ex.lift) return null;
    const m = maxOf(ex.lift);
    const e1 = m && typeof m.e1rm === "number" && m.e1rm > 0 ? m.e1rm : null;
    if (!e1) return null;
    let pct = Array.isArray(ex.pct) && ex.pct.length ? ex.pct : null;
    if (!pct && ex.kind === "main" && wv && !wv.pre && wv.pct) pct = wv.pct;
    if (!pct) return null;
    const lo = r5(e1 * pct[0]), hi = r5(e1 * pct[pct.length - 1]);
    return lo === hi ? lo + " lb" : lo + "-" + hi + " lb";
  }
  function targetLow(ex, wv) { const t = target(ex, wv); return t ? parseFloat(t) : null; }
  // "1x2-3 top, 2x3 backoff" -> 2, "8/leg" -> 8, "30s/side" -> 30
  function repsGuess(r) {
    const s = String(r == null ? "" : r);
    const m = s.match(/x\s*(\d+)/i) || s.match(/(\d+)/);
    return m ? +m[1] : "";
  }

  // ------------------------------------------------------------ calendar
  // program.schedule says which session falls on which weekday ({"mon": "L1"}); finished
  // sessions come from the log and win over the plan.
  function rowsOn(date) {
    const plan = (F.program && F.program.schedule) || {};
    const day = DOW[parse(date).getDay()].toLowerCase();
    const key = Object.keys(plan).find((k) => k.toLowerCase().slice(0, 3) === day);
    const row = (sess, status) => ({ date, sess, title: sess.name || sess.id, status });
    const done = [];
    for (const e of F.log) if (e.type === "session_done" && e.date === date && !done.some((r) => r.sess.id === e.session)) done.push(row(sessById(e.session) || { id: e.session }, "Done"));
    if (done.length) return done;
    const s = key && sessById(plan[key]);
    return s ? [row(s, "Planned")] : [];
  }

  // ------------------------------------------------------------ log helpers
  const sets = () => F.log.filter((e) => !e.type && e.exercise);
  const doneLine = (date, sid) => { let d = null; for (const e of F.log) if (e.type === "session_done" && e.date === date && e.session === sid) d = e; return d; };
  function loggedSet(date, sid, ex, n) { let got = null; for (const e of sets()) if (e.date === date && e.session === sid && e.exercise === ex && +e.set === n) got = e; return got; }
  function lastOf(ex, before) { let got = null; for (const e of sets()) if (e.exercise === ex && (!before || e.date <= before)) got = e; return got; }
  function kindOf(exName) { for (const s of sessions()) for (const x of exercises(s)) if (x.name === exName) return x.kind || ""; return null; }
  function epley(w, r) { return r === 1 ? w : w * (1 + r / 30); }
  // Best Epley per day for a main lift. Speed work and accessories don't count:
  // only exercises the program calls "main" (or ones no longer in the program).
  function trend(lift) {
    const best = {};
    for (const e of sets()) {
      if (e.lift !== lift || !(e.weight > 0) || !(e.reps >= 1 && e.reps <= 12)) continue;
      const k = kindOf(e.exercise);
      if (k !== null && k !== "main") continue;
      const v = epley(+e.weight, +e.reps);
      if (!best[e.date] || v > best[e.date]) best[e.date] = v;
    }
    return Object.keys(best).sort().map((d) => ({ date: d, v: Math.round(best[d]) }));
  }

  // ------------------------------------------------------------ loading
  async function load(what) {
    const all = !what;
    try {
      if (all || what.program) {
        const r = await HQ.call("fitness.program");
        F.program = r.program; F.progErr = r.error; F.programPath = r.path;
      }
      if (all || what.log) {
        const r = await HQ.call("fitness.log");
        F.log = r.entries || []; F.logBad = r.bad || 0; F.logPath = r.path;
      }
      if (all) F.stamps = await HQ.call("fitness.stat");
    } catch (e) { F.progErr = String(e); }
    render();
  }
  async function poll() {
    if (!F.visible) return;
    try {
      const s = await HQ.call("fitness.stat");
      const ch = { program: s.program !== F.stamps.program, log: s.log !== F.stamps.log };
      F.stamps = s;
      if (ch.program || ch.log) await load(ch);
    } catch (e) { /* next tick */ }
  }

  // ------------------------------------------------------------ render
  function render() {
    if (!$("pane-fitness")) return;
    const err = $("fit-err");
    err.hidden = !F.progErr;
    err.textContent = F.progErr ? F.progErr + " The pane shows what it can." : "";
    const today = todayYmd();
    if (!F.sel) F.sel = today;
    $("fit-wave").textContent = waveText(waveFor(F.sel)) + (F.sel === today ? "" : "  (" + nice(F.sel) + ")");
    renderStrip(today);
    renderSession(today);
    renderProgress();
    renderRules();
    renderView();
  }

  function renderStrip(today) {
    const box = $("fit-strip");
    const start = monday(today);
    let html = "";
    for (let i = 0; i < 14; i++) {
      const d = addDays(start, i);
      const rows = rowsOn(d);
      const chips = rows.map((r) => `<span class="chip-s k-lift s-${r.status === "Done" ? "done" : "plan"}" title="${esc(r.title + " (" + r.status + ")")}">${esc(r.sess.id)}</span>`).join("");
      const dd = parse(d);
      html += `<button class="day${d === today ? " today" : ""}${d === F.sel ? " sel" : ""}${d < today ? " past" : ""}" role="listitem" data-date="${d}" aria-label="${esc(nice(d))}, ${rows.length} sessions">
        <span class="dw">${DOW[dd.getDay()].slice(0, 2)}</span><span class="dn">${dd.getDate()}</span><span class="chips">${chips}</span></button>`;
    }
    box.innerHTML = html;
  }

  function sessionFor(date) {
    const row = rowsOn(date)[0] || null;
    return { sess: F.pick[date] ? sessById(F.pick[date]) : row ? sessById(row.sess.id) : null, row };
  }

  function renderSession(today) {
    const card = $("fit-session");
    const date = F.sel;
    const { sess, row } = sessionFor(date);
    const wv = waveFor(date);
    const head = date === today ? "Today's session" : nice(date);
    const opts = sessions().map((s) => `<option value="${esc(s.id)}"${sess && s.id === sess.id ? " selected" : ""}>${esc(s.name || s.id)}</option>`).join("");
    const picker = sessions().length ? `<select class="select fit-pick" id="fit-pick" aria-label="Program session"><option value="">${sess ? "Change session" : "Pick a session"}</option>${opts}</select>` : "";
    let html = `<div class="fs-head"><div><div class="fs-k">${esc(head)}</div>
      <h2 class="fs-t">${esc(sess ? sess.name || sess.id : row ? row.title : "No lift on this day")}</h2>
      <div class="fs-m">${esc([row ? row.title : null, sess && sess.focus, waveText(wv)].filter(Boolean).filter((x, i, a) => a.indexOf(x) === i).join("  ·  "))}</div>
      </div>${picker}</div>`;
    if (!sessions().length) {
      html += `<div class="fit-empty">The program has no sessions yet. Tell Claude what you want to train in the box above.</div>`;
      card.innerHTML = html; return;
    }
    if (!sess) {
      html += `<div class="fit-empty">Rest day. Pick a session above to log one anyway.</div>`;
      card.innerHTML = html; return;
    }
    const sid = sess.id;
    html += `<div class="fs-list">`;
    slots(sess, date).forEach((ex, xi) => {
      const n = Math.max(1, Math.min(20, parseInt(ex.sets, 10) || 1)) + (F.extra[date + "|" + sid + "|" + ex.name] || 0);
      const tg = target(ex, wv);
      const swap = ex.choices.length > 1 ? `<select class="select swap" data-swap="${xi}" title="Swap this exercise" aria-label="Swap ${esc(ex.name)}">${ex.choices.map((c) => `<option value="${esc(c)}"${c === ex.name ? " selected" : ""}>${esc(c)}</option>`).join("")}</select>` : "";
      const how = ex.how === "swap" ? "swapped in" : ex.how === "weekly" ? "this week's pick" : ex.how === "wave" ? "this wave's pick" : "";
      html += `<section class="ex" data-ex="${xi}"><div class="ex-h"><span class="ex-n">${esc(ex.name)}</span><span class="ex-s">${esc((ex.sets || 1) + " x " + (ex.reps == null ? "" : ex.reps))}</span>${ex.kind ? `<span class="ex-k">${esc(ex.kind)}</span>` : ""}${how ? `<span class="ex-rot">${esc(how)}</span>` : ""}${swap}${HD && HD.has(ex.name) ? `<button class="dgbtn${F.dgOpen[ex.name] ? " on" : ""}" data-act="dg" data-n="${esc(ex.name)}" aria-pressed="${!!F.dgOpen[ex.name]}" title="Show how it looks">Diagram</button>` : ""}</div>`;
      if (HD && F.dgOpen[ex.name]) html += HD.html(ex.name);
      const meta = [tg ? "Target " + tg : null, ex.rest ? "rest " + ex.rest : null, ex.name === ex.base ? ex.note : null, ex.lib && ex.lib.cues ? ex.lib.cues : null].filter(Boolean);
      if (meta.length) html += `<div class="ex-meta">${meta.map(esc).join("  ·  ")}</div>`;
      for (let i = 1; i <= n; i++) {
        const got = loggedSet(date, sid, ex.name, i);
        const v = values(date, sid, ex, i, wv);
        html += `<div class="setrow${got ? " logged" : ""}" data-ex="${xi}" data-set="${i}">
          <span class="sn">${i}</span>
          <input class="field num w" type="number" inputmode="decimal" min="0" step="2.5" value="${esc(v.weight)}" placeholder="lb" aria-label="${esc(ex.name)} set ${i} weight">
          <span class="x">x</span>
          <input class="field num r" type="number" inputmode="numeric" min="0" step="1" value="${esc(v.reps)}" placeholder="reps" aria-label="${esc(ex.name)} set ${i} reps">
          <input class="field num e" type="number" inputmode="decimal" min="1" max="10" step="0.5" value="${esc(v.rpe)}" placeholder="RPE" aria-label="${esc(ex.name)} set ${i} RPE">
          <button class="tick" data-act="log" title="${got ? "Logged. Tap again to log the changed numbers" : "Log this set"}" aria-label="Log ${esc(ex.name)} set ${i}"><svg viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg></button>
        </div>`;
      }
      html += `<button class="addset" data-act="add" data-ex="${xi}">+ set</button></section>`;
    });
    html += `</div>`;
    const done = doneLine(date, sid);
    const key = date + "|" + sid;
    if (done) {
      html += `<div class="fs-done"><span>Finished${done.feel ? ", feel " + done.feel + "/5" : ""}</span></div>`;
    } else {
      const feel = F.feel[key] || 0;
      html += `<div class="fs-finish"><div class="feel" role="group" aria-label="How did it feel">
        <span class="fk">Feel</span>${[1, 2, 3, 4, 5].map((k) => `<button class="fb${feel === k ? " on" : ""}" data-act="feel" data-v="${k}" aria-pressed="${feel === k}">${k}</button>`).join("")}</div>
        <textarea class="field fit-note" id="fit-note" rows="2" placeholder="Notes">${esc(F.note[key] || "")}</textarea>
        <button class="pill accent" data-act="finish" id="fit-finish">Finish workout</button></div>`;
    }
    card.innerHTML = html;
  }

  // What a set row shows: what was logged, else what you typed, else the last set
  // of this exercise (earlier set today first), else the target and planned reps.
  function values(date, sid, ex, i, wv) {
    const k = date + "|" + sid + "|" + ex.name + "|" + i;
    if (F.drafts[k]) return F.drafts[k];
    const got = loggedSet(date, sid, ex.name, i);
    const src = got || (i > 1 && loggedSet(date, sid, ex.name, i - 1)) || lastOf(ex.name, date);
    if (src) return { weight: src.weight == null ? "" : src.weight, reps: src.reps == null ? "" : src.reps, rpe: src.rpe == null ? "" : src.rpe };
    const lo = targetLow(ex, wv);
    return { weight: lo == null ? "" : lo, reps: repsGuess(ex.reps), rpe: "" };
  }

  function renderProgress() {
    const box = $("fit-prog");
    let html = `<h2 class="fp-t">Progress</h2>`;
    for (const lift of lifts()) {
      const m = maxOf(lift) || {};
      const pts = trend(lift);
      const cur = pts.length ? pts[pts.length - 1].v : typeof m.e1rm === "number" ? m.e1rm : null;
      const goal = typeof m.goal === "number" ? m.goal : null;
      const pct = cur && goal ? Math.max(0, Math.min(100, Math.round((cur / goal) * 100))) : null;
      html += `<div class="lift" data-lift="${esc(lift)}"><div class="lh"><span class="ln">${esc(liftName(lift))}</span>
        <span class="lv">${cur ? cur + " lb" : "no e1RM"}${goal ? ` <span class="lg">/ ${goal}</span>` : ""}</span></div>`;
      if (pct != null) html += `<div class="pbar" title="${pct}% of goal"><i style="width:${pct}%"></i></div>`;
      html += pts.length ? chart(pts, goal) : `<div class="fit-empty sm">No ${esc(liftName(lift).toLowerCase())} sets logged yet${m.basis ? ". On file: " + esc(m.basis) : ""}</div>`;
      html += `</div>`;
    }
    html += `<div class="fp-foot">e1RM = Epley, best main-lift set per day.${F.logBad ? " " + F.logBad + " unreadable log line" + (F.logBad > 1 ? "s" : "") + " skipped." : ""}</div>`;
    box.innerHTML = html;
  }
  function chart(pts, goal) {
    const W = 260, H = 64, P = 4;
    const vals = pts.map((p) => p.v);
    let lo = Math.min(...vals), hi = Math.max(...vals);
    if (hi - lo < 20) { lo -= 10; hi += 10; }
    const x = (i) => (pts.length === 1 ? W / 2 : P + (i * (W - 2 * P)) / (pts.length - 1));
    const y = (v) => H - P - ((v - lo) * (H - 2 * P)) / (hi - lo);
    const line = pts.map((p, i) => x(i).toFixed(1) + "," + y(p.v).toFixed(1)).join(" ");
    const dots = pts.map((p, i) => `<circle cx="${x(i).toFixed(1)}" cy="${y(p.v).toFixed(1)}" r="2.2"><title>${p.date}: ${p.v} lb</title></circle>`).join("");
    const goalLine = goal && goal >= lo && goal <= hi ? `<line class="goal" x1="0" x2="${W}" y1="${y(goal)}" y2="${y(goal)}"/>` : "";
    return `<svg class="spark" viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" role="img" aria-label="e1RM trend, ${pts.length} days">${goalLine}<polyline points="${line}"/>${dots}</svg>
      <div class="sx"><span>${esc(pts[0].date.slice(5))}</span><span>${Math.round(lo)}-${Math.round(hi)}</span><span>${esc(pts[pts.length - 1].date.slice(5))}</span></div>`;
  }
  function renderRules() {
    const r = F.program && Array.isArray(F.program.rules) ? F.program.rules : [];
    $("fit-rules").hidden = !r.length;
    $("fit-rules-list").innerHTML = r.map((x) => `<li>${esc(x)}</li>`).join("");
  }

  // ------------------------------------------------------------ actions
  function nowIso() {
    const d = new Date(), o = -d.getTimezoneOffset();
    return ymd(d) + "T" + pad(d.getHours()) + ":" + pad(d.getMinutes()) + ":" + pad(d.getSeconds()) + (o >= 0 ? "+" : "-") + pad(Math.floor(Math.abs(o) / 60)) + ":" + pad(Math.abs(o) % 60);
  }
  const num = (s) => (String(s).trim() === "" ? null : Number(s));

  async function logSet(row) {
    const { sess } = sessionFor(F.sel);
    if (!sess) return;
    const ex = slots(sess, F.sel)[+row.dataset.ex];
    const i = +row.dataset.set;
    const [w, r, e] = ["w", "r", "e"].map((c) => row.querySelector("input." + c).value);
    if (num(r) == null || isNaN(num(r))) { row.classList.add("bad"); row.querySelector("input.r").focus(); return; }
    row.classList.remove("bad");
    const entry = { ts: nowIso(), date: F.sel, session: sess.id, exercise: ex.name, lift: ex.lift || null, set: i, weight: num(w), reps: num(r), rpe: num(e), note: "" };
    row.classList.add("saving");
    try {
      const v = await HQ.call("fitness.append", { entry });
      F.log.push(v);
      delete F.drafts[F.sel + "|" + sess.id + "|" + ex.name + "|" + i];
      F.stamps = await HQ.call("fitness.stat");
      renderSession(todayYmd()); renderProgress();
    } catch (err) {
      row.classList.remove("saving"); row.classList.add("bad");
      row.title = "Not saved: " + err;
    }
  }

  async function finish() {
    const date = F.sel;
    const { sess } = sessionFor(date);
    if (!sess || F.busy) return;
    const key = date + "|" + sess.id;
    const feel = F.feel[key] || null;
    const note = ($("fit-note") || {}).value || "";
    F.busy = true;
    try {
      const v = await HQ.call("fitness.append", { entry: { ts: nowIso(), date, session: sess.id, type: "session_done", feel, note } });
      F.log.push(v);
      delete F.note[key];
      F.stamps = await HQ.call("fitness.stat");
      render();
    } catch (e) {
      const b = $("fit-finish"); if (b) { b.textContent = "Not saved, try again"; b.title = String(e); }
    } finally { F.busy = false; }
  }
  async function swapTo(xi, to, sel) {
    const { sess } = sessionFor(F.sel);
    if (!sess) return;
    const ex = slots(sess, F.sel)[xi];
    if (!ex || to === ex.name) return;
    try {
      const v = await HQ.call("fitness.append", { entry: { ts: nowIso(), date: F.sel, session: sess.id, type: "swap", slot: ex.slot, from: ex.name, to } });
      F.log.push(v);
      F.stamps = await HQ.call("fitness.stat");
      renderSession(todayYmd());
    } catch (err) { sel.value = ex.name; sel.title = "Not saved: " + err; }
  }

  // ------------------------------------------------------------ library view
  function renderView() {
    const lib = F.view === "library";
    document.querySelectorAll("#fit-views button").forEach((b) => { b.classList.toggle("on", b.dataset.view === F.view); b.setAttribute("aria-pressed", String(b.dataset.view === F.view)); });
    $("fit-main").hidden = lib;
    $("fit-ask").hidden = lib;
    $("fit-lib").hidden = !lib;
    if (lib) renderLibrary();
  }
  function renderLibrary() {
    const all = library();
    const uniq = (k) => [...new Set(all.map((e) => e[k]).filter((x) => typeof x === "string" && x))].sort();
    const chips = (k, cur) => uniq(k).map((v) => `<button class="lchip${cur === v ? " on" : ""}" data-lf="${k}" data-v="${esc(v)}" aria-pressed="${cur === v}">${esc(v)}</button>`).join("");
    $("fit-lib-q").value = F.libQ;
    $("fit-lib-chips").innerHTML = all.length ? `<div class="lrow"><span class="lk">Quality</span>${chips("quality", F.libQuality)}</div><div class="lrow"><span class="lk">Pattern</span>${chips("pattern", F.libPattern)}</div>` : "";
    renderLibList();
  }
  function renderLibList() {
    const all = library();
    const box = $("fit-lib-list");
    if (!all.length) { box.innerHTML = `<div class="fit-empty">No exercise library in the program yet. Ask Claude to add one.</div>`; return; }
    const q = F.libQ.trim().toLowerCase();
    // Where each exercise is used: a slot's own exercise or its pool.
    const used = {};
    for (const s of sessions()) for (const ex of exercises(s)) for (const c of choices(ex)) (used[c.toLowerCase()] = used[c.toLowerCase()] || []).push(s.id);
    const hits = all.filter((e) => (!F.libQuality || e.quality === F.libQuality) && (!F.libPattern || e.pattern === F.libPattern)
      && (!q || [e.name, e.pattern, e.quality, e.category, e.cues, e.why, (e.equipment || []).join(" ")].join(" ").toLowerCase().includes(q)));
    if (!hits.length) { box.innerHTML = `<div class="fit-empty">Nothing matches.</div>`; return; }
    let html = "", cat = null;
    for (const e of hits) {
      if (e.category !== cat) { cat = e.category; html += `<h3 class="lcat">${esc(cat)}</h3>`; }
      const eq = Array.isArray(e.equipment) ? e.equipment.filter(Boolean).join(", ") : "";
      const where = [...new Set(used[String(e.name).toLowerCase()] || [])];
      html += `<details class="lcard"><summary><span class="ln2">${esc(e.name)}</span><span class="lm">${esc([e.pattern, e.quality].filter(Boolean).join(" · "))}</span></summary>
        <div class="lbody">${HD && HD.has(e.name) ? HD.html(e.name) : ""}${eq ? `<div><span class="lk">Equipment</span> ${esc(eq)}</div>` : ""}${e.cues ? `<div><span class="lk">Cues</span> ${esc(e.cues)}</div>` : ""}${e.why ? `<div><span class="lk">Why</span> ${esc(e.why)}</div>` : ""}${e.source ? `<div><span class="lk">Source</span> ${esc(e.source)}</div>` : ""}${where.length ? `<div><span class="lk">In</span> ${esc(where.join(", "))}</div>` : ""}</div></details>`;
    }
    box.innerHTML = html;
  }

  // The box above the session: one line from you opens a chat that edits the two files this
  // pane reads. The pane picks the change up on its next poll.
  function askPrompt(text) {
    const date = F.sel || todayYmd();
    const { sess } = sessionFor(date);
    const L = ["Change my training for " + date + " (" + nice(date) + "). What I said: \"" + text + "\"", ""];
    if (sess) {
      L.push("Session " + sess.id + " \"" + (sess.name || sess.id) + "\". Its slots on that day (slot -> what it holds now):");
      for (const x of slots(sess, date)) L.push("- " + x.slot + " -> " + x.name + (x.sets ? " " + x.sets + "x" + (x.reps || "") : ""));
    } else L.push("No session is planned that day.");
    L.push("", "Files:", "- Program: " + F.programPath, "- Log: " + F.logPath, "", "How to apply it:",
      "- Swapping one exercise for another: append one line per swap to the log: {\"ts\": \"<now, ISO with offset>\", \"date\": \"" + date + "\", \"session\": \"" + (sess ? sess.id : "<id>") + "\", \"type\": \"swap\", \"slot\": \"<slot>\", \"from\": \"<what it holds now>\", \"to\": \"<new exercise>\"}. A swap sticks for that session from this date on; another swap undoes it. Prefer something from program.library with the same pattern and quality.",
      "- Sets, reps, notes, adding or dropping a movement: edit that session in the program. Follow program.rules.",
      "- Which session falls on which day: program.schedule (\"mon\": \"<session id>\").",
      "- Never rewrite or delete old log lines.",
      "If it's about pain or an injury, say so plainly and pick the safer option. HQ reloads both files by itself. Tell me in 2 lines what changed.");
    return L.join("\n");
  }

  function wire() {
    $("fit-views").addEventListener("click", (e) => { const b = e.target.closest("button[data-view]"); if (b) { F.view = b.dataset.view; renderView(); } });
    $("fit-lib-q").addEventListener("input", (e) => { F.libQ = e.target.value; renderLibList(); });
    $("fit-lib-chips").addEventListener("click", (e) => {
      const b = e.target.closest(".lchip");
      if (!b) return;
      const k = b.dataset.lf === "quality" ? "libQuality" : "libPattern";
      F[k] = F[k] === b.dataset.v ? "" : b.dataset.v;
      renderLibrary();
    });
    $("fit-strip").addEventListener("click", (e) => {
      const d = e.target.closest(".day");
      if (!d) return;
      F.sel = d.dataset.date; render();
    });
    const card = $("fit-session");
    card.addEventListener("change", (e) => {
      if (e.target.id === "fit-pick" && e.target.value) { F.pick[F.sel] = e.target.value; render(); }
      if (e.target.dataset.swap != null) swapTo(+e.target.dataset.swap, e.target.value, e.target);
    });
    card.addEventListener("input", (e) => {
      const row = e.target.closest(".setrow");
      if (row) {
        const { sess } = sessionFor(F.sel);
        const ex = slots(sess, F.sel)[+row.dataset.ex];
        F.drafts[F.sel + "|" + sess.id + "|" + ex.name + "|" + row.dataset.set] = { weight: row.querySelector("input.w").value, reps: row.querySelector("input.r").value, rpe: row.querySelector("input.e").value };
        row.classList.remove("bad");
      }
      if (e.target.id === "fit-note") { const { sess } = sessionFor(F.sel); if (sess) F.note[F.sel + "|" + sess.id] = e.target.value; }
    });
    card.addEventListener("keydown", (e) => {
      if (e.key === "Enter" && e.target.closest(".setrow")) { e.preventDefault(); logSet(e.target.closest(".setrow")); }
    });
    card.addEventListener("click", (e) => {
      const b = e.target.closest("[data-act]");
      if (!b) return;
      const { sess } = sessionFor(F.sel);
      const act = b.dataset.act;
      if (act === "dg") { F.dgOpen[b.dataset.n] = !F.dgOpen[b.dataset.n]; renderSession(todayYmd()); }
      else if (act === "log") logSet(b.closest(".setrow"));
      else if (act === "add" && sess) { const ex = slots(sess, F.sel)[+b.dataset.ex]; const k = F.sel + "|" + sess.id + "|" + ex.name; F.extra[k] = (F.extra[k] || 0) + 1; renderSession(todayYmd()); }
      else if (act === "feel" && sess) { const k = F.sel + "|" + sess.id; F.feel[k] = F.feel[k] === +b.dataset.v ? 0 : +b.dataset.v; renderSession(todayYmd()); }
      else if (act === "finish") finish();
    });
    $("fit-ask").addEventListener("submit", (e) => {
      e.preventDefault();
      const q = $("fit-ask-q");
      const text = q.value.trim();
      if (!text) { q.focus(); return; }
      const p = askPrompt(text);
      if (!p || !window.HQOpenChat) return;
      q.value = "";
      window.HQOpenChat(p);
    });
    $("fit-review").addEventListener("click", () => {
      const p = "Review my last 2 weeks of training and give me feedback. Today is " + todayYmd() + ".\n\nProgram: " + F.programPath + "\nLog: " + F.logPath;
      if (window.HQOpenChat) window.HQOpenChat(p);
    });
  }

  window.Fitness = {
    show() {
      F.visible = true;
      load();
      clearInterval(F.timer);
      F.timer = setInterval(poll, 4000);
    },
    hide() { F.visible = false; clearInterval(F.timer); },
    // for QA
    _: { render, askPrompt, waveFor, target, trend, repsGuess, rowsOn, slots, library, pickFor },
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", wire); else wire();
})();
