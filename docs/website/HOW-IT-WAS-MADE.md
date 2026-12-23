# How the My HQ site was made

It's a plain static site: HTML, CSS and JavaScript. No framework, no build step, no tracking.

## Files in `site/`

| File | Job |
|---|---|
| `index.html` | All the words and sections |
| `site.css` | The look. Colors and sizes are at the top, under `:root` |
| `site.js` | The clickable app demo, the hand-off examples, the permission example, the copy button |
| `ascii.js` | The moving ASCII art |
| `seed.js` | Sample entries for the demo tabs |
| `tabs/` | Four starter tabs from the app, running for real inside the demo |
| `install.ps1` | The one-line installer |
| `_headers` | Tells Netlify to serve `install.ps1` as plain text |
| `assets/` | Fonts, screenshots, exercise photos |

## The idea

The app is made of tabs, so every section of the page is a folder tab. The demo at the top runs the app's own starter tabs instead of a picture of them.

## Color

| Color | Value | Job |
|---|---|---|
| Amber | `#f0a63a` | The main color. It comes from the app |
| Near-black | `#161412` | Text and dark sections. Also from the app |
| Home dark | `#0d0c0c` | First section only. Fades to dark ember `#3b140b`. The ring edges there are gold, `#ffc65c`, and the Download button is the teal blue |
| Orange | `#ff6d2a` | Where amber fades to |
| Teal blue | `#007c93` | The accent |

It's a cool color on a page that is nearly all warm, so it stands out. It started as a royal blue, but royal blue next to orange looks like the Florida Gators, so it moved toward teal. It's darker than amber, which keeps the two from buzzing against each other. To change it, edit `--blue`, `--blue-2` (hover) and `--deep` (the dark end) in `site.css`. The ASCII art reads `--blue` by itself.

It marks the things you press (download, copy, the picked hand-off, the plus signs), the exercise that's playing, the section about permissions, and thin lines in the ASCII art. Every section has a little. Keep it small, or the download button stops standing out.

## Fonts

TeX Gyre Heros is a free Helvetica. Windows doesn't have Helvetica and swaps in Arial, so the site brings its own. The dotted headings are Bitcount. The licenses are in `assets/fonts/`. The files are cut down to save space, so a new symbol may need a fresh copy of the font.

## The ASCII art

`ascii.js` draws small 3D shapes on the graphics card (WebGL2), then swaps each patch of the picture for the character whose shape fits it best. That matching idea comes from Alex Harri's ASCII rendering work (github.com/alexharri/website), with ideas from github.com/ertdfgcvb/play.core.

- Each shape has its own small shader program. All eight in one program froze the first load for about 6 seconds on Intel graphics. Don't merge them back.
- The color sets are in `PAL` at the top of the file: `home`, `paper`, `ink`, `blue`, `amber`. A section picks one with `data-pal`.
- The gym figures come from the photos in `assets/cut/`, which had their backgrounds removed with rembg.
- The rings in the first section run edge to edge, and their thin outer edge is the accent. They go quiet behind the words: `a.quiet` in `measure()` lists which ones. If you add text to the first section, add it there too.
- "Pause motion" at the top of the page stops it.

## Skills and tools used

- The Taste Skill for Claude (`design-taste-frontend`, github.com/Leonxlnx/taste-skill) for the layout direction and the checks. Not included here, since it's someone else's work.
- Playwright for the browser tests, through `tools/qa.py`.
- Netlify's MCP for publishing (`.mcp.json`).
- Exercise photos: free-exercise-db, public domain.
