# How to build an HQ tab

A tab is one folder here:

```
tabs/<id>/
  tab.json     name, icon, description, permissions
  index.html   the page
  data/        what the tab saved (HQ writes it; the page cannot load it as a file)
```

Extra files (CSS, JS, images, fonts) can sit next to `index.html`. Load them with relative paths. HQ watches the folder and reloads the tab when a file changes, so there is no build step and nothing to restart. The same tab also runs on the user's phone, at about 390 px wide.

## tab.json

```json
{
  "name": "Plants",
  "icon": "M12 21v-9 M12 12c0-4 3-6 7-6 0 4-3 6-7 6z",
  "description": "What to water and when.",
  "permissions": { "claude": false, "folders": [], "hosts": [] }
}
```

- `icon`: the `d` of one SVG path, drawn as a 1.7 px outline on a 24 x 24 grid.
- `permissions`: leave empty unless the tab needs one. The user approves the list once, and again whenever it changes.
  - `claude: true` lets the tab call `hq.ask`. It uses the user's own Claude plan.
  - `folders: [{ "path": "~/Documents/Notes", "write": false }]` lets it read a folder. `write: true` lets it save text files there. It must be inside the home folder. Private folders (home itself, dot folders, AppData, HQ's own) are refused.
  - `hosts: ["api.open-meteo.com"]` exact host names it may call over https.

HQ shows the tab's name and description above the page, so do not repeat them as a heading.

## What the page can and cannot do

It runs in a sandboxed frame. These do not work, so do not write them:

- `fetch`, `XMLHttpRequest`, WebSockets, WebRTC and any script, font, style or image from the internet. Put libraries in the folder, or use `hq.fetch`.
- `localStorage`, `sessionStorage`, cookies, IndexedDB. Use `hq.save`.
- `alert`, `confirm`, `prompt`, `window.open`, downloads. Use `<dialog>` or text on the page.

## The `hq` object

HQ adds it to the page before your scripts. Everything that returns something returns a promise and rejects with a readable message.

| Call | Does |
|---|---|
| `hq.load(key)` | The saved value, or `null`. Keys are letters, digits, `-`, `_`. |
| `hq.save(key, value)` | Saves JSON to `data/<key>.json`, up to 2 MB. |
| `hq.live(key, f)` | Calls `f(value)` now, and again when another device (the phone) saves that key. Use this over `load`. |
| `hq.ask(prompt, { model, system })` | One answer as text. `haiku` by default, or `sonnet`, `opus`. No tools, no memory. |
| `hq.files.list(path)` / `read(path)` / `write(path, text)` | Text files in approved folders. Full paths or `~/...`. |
| `hq.fetch(url, { method, headers, body })` | `{ ok, status, type, text, json() }` from an approved host. |
| `hq.chat(text)` | Opens a chat in HQ with the text typed in. The user decides whether to send it. |
| `hq.open(url)` | Opens a website after the user confirms. Plain `<a href="https://...">` does the same. |
| `hq.theme`, `hq.onTheme(f)` | `"dark"` or `"light"`, and a call when it changes. The kit CSS already follows it. |
| `hq.h(tag, props, ...children)` | Builds an element. Strings become text, never HTML. |
| `hq.id()`, `hq.day(offset, from)`, `hq.daysUntil(day)`, `hq.niceDay(day)` | A fresh id, and `YYYY-MM-DD` days in the user's time zone. |

A working pattern:

```html
<div id="list"></div>
<form id="add" class="row"><input class="grow" name="name" required><button class="primary">Add</button></form>
<script>
let D = { plants: [] };
const save = () => { draw(); return hq.save("plants", D); };
function draw() {
  list.replaceChildren(...D.plants.map((p) => hq.h("div", { class: "item" }, hq.h("span", { class: "grow" }, p.name))));
}
add.onsubmit = (e) => { e.preventDefault(); D.plants.push({ id: hq.id(), name: add.elements.name.value }); add.reset(); save(); };
hq.live("plants", (v) => { D = v || D; draw(); });
</script>
```

## Looks

The kit styles plain elements to match HQ in dark and light. Colors are variables: `--ground --raised --surface --line --ink --ink-2 --ink-3 --muted --sig --ok --danger --info`. Use them instead of fixed colors. Classes: `card row stack grow cols item chip (warn ok bad) muted small empty done scroll`, and `button.primary .danger .quiet`.

Amber (`--sig`) means "now" or "needs you". Keep it rare.

## Before you say it is ready

1. Everything typed survives closing and reopening the tab.
2. User text goes in as text (`hq.h` or `textContent`), never through `innerHTML`.
3. The empty state says what to do first.
4. It works at 390 px wide with no sideways scroll, and buttons are at least 44 px tall there.
5. An `hq` call that fails says so on the page. HQ shows uncaught errors above the tab, with a button that sends them to you.
6. Do not touch files in another tab's folder, and never edit `data/` while the tab is open unless the user asked.
