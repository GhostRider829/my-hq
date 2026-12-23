# The My HQ website

`site/` is the whole website: plain HTML, CSS and JavaScript, no build step. Design rules are in `DESIGN-RULES.md`, how each part works in `HOW-IT-WAS-MADE.md`.

## Preview

```
python -m http.server 8765 --bind 127.0.0.1 --directory site
```

Open http://127.0.0.1:8765. Don't open `index.html` by double-clicking: the gym artwork and the install command need a real address.

## Test

```
python -m pip install playwright
python -m playwright install chromium
python -X utf8 tools/qa.py site
```

It checks 1280 and 400 px and prints one PASS line, or only the failures. If you edit `site/ascii.js`, also load the page once in a fresh browser profile, since shaders are cached.

## Publish

Publish only `site/`, never the whole repo. Netlify serves `site/install.ps1` as plain text through `site/_headers`.

```
npx -y netlify-cli login
npx -y netlify-cli deploy --no-build --dir site
```

That gives a draft address. Add `--prod` to make it live. Afterwards run `python -X utf8 tools/qa.py https://<the address>` and check that `/install.ps1` shows as text.

## When a new app version is released

`install.ps1` always installs the newest release, so it needs no change. These parts of `site/index.html` are typed by hand: the three download links (search for `v1.1.1`) and the version and download size under "What you're installing".
