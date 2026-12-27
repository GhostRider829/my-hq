# My HQ

**Website: https://ghostrider829.github.io/my-hq/**

A desktop home for [Claude Code](https://code.claude.com/docs). Talk to it in a normal window instead of a terminal, run your projects, log your training, see your usage, and **add your own tabs by describing them**. It can also run on your phone over Tailscale (tested in a phone-sized browser, not yet on a real phone).

![A tab of your own next to the built-in ones](docs/img/tab-planner.png)

It is a small native app (Tauri, plain HTML/CSS/JS, no telemetry, no account of its own). It uses the Claude login you already have. MIT licensed. Made by Eddie Acosta.

## What is in it

| Tab | Does |
|---|---|
| **Talk** | Claude Code chats: several at once, model and effort pickers, attachments, images shown in the chat, approvals, question cards, search through old chats, continue any of them. Gemini models work too, through Google's Antigravity CLI. |
| **Agents** | A channel for each area of work, with Claude or other command-line agents answering in it. Computer only, not the phone. |
| **Projects** | Group chats with files and instructions. Add your code folders and start or open them with one click. |
| **Fitness** | A training program with a set logger, week view, history and an exercise library with pictures. Swap in your own program, or tell Claude to write one. |
| **Usage** | Your Claude plan limits, when they reset, and the settings new chats start with. Cards for Codex and Gemini limits (not yet tried with signed-in accounts). |
| **+** | Your own tabs. Pick a starting point (blank, planner, study, board, tracker), say what you want, and Claude builds it in front of you. |
| **System** | Phone access, tab order, theme, approvals, paths. |

`Ctrl+K` finds anything. A global hotkey (shown in System) opens HQ from anywhere.

## Install (Windows)

1. **Install Claude Code and sign in.** In PowerShell: `irm https://claude.ai/install.ps1 | iex`, then run `claude` once and log in. You need a Claude plan that includes Claude Code.
2. **Download the My HQ installer from [the latest release](https://github.com/GhostRider829/my-hq/releases/latest) and run it.** `x64` for most computers, `arm64` for Snapdragon ones. Windows may say "Windows protected your PC" because the app is not signed: press **More info**, then **Run anyway**. If you would rather not trust a file, build it yourself (below).
3. Open My HQ. The first page shows five things you could hand off: pick one and try it, or skip. (System has it again later.) If it cannot find Claude Code, or you are not signed in, Talk says so at the top. The path can be set in **System**.

![The first page: five things you could hand off, with an example of each](docs/img/intro.png)

The installers have never been run on a clean computer. The app itself has been tested, the installing has not. If yours fails, please open an issue and say what it showed.

Your data lives in `MyHQ` in your home folder. Uninstalling leaves it there.

Mac and Linux: the code has the pieces, but nobody has run it there yet. Treat it as an experiment.

## Make your own tab

Press **+**, give it a name, choose a starting point and write what it should do:

> A list of books I want to read, with a rating and a status. Show what I'm reading now at the top.

A chat opens, Claude writes the tab, and it appears in the list. Afterwards, **Change it** at the top of the tab does the same for edits. With no description you get the starting point as it is, with no Claude use at all.

A tab is a folder with an `index.html`, so you can also write it by hand. See **[docs/TABS.md](docs/TABS.md)**. To share one, send the folder. Your friend adds it under **System, Edit tabs**.

## Get it on your phone

About ten minutes, once, with the free app Tailscale. Step by step: **[docs/PHONE.md](docs/PHONE.md)**.

## What to know before you trust it

- **Claude Code can change files and run commands on your computer.** HQ starts in "Auto" approvals: routine work runs by itself and risky actions stop. Switch to "Ask me every time" in System if you prefer.
- **A paired phone has the same power as sitting at the computer.** Only pair your own. Forget a lost one in System, Phone.
- **Custom tabs are locked in.** They run in a sandbox with no access to HQ or your files, and web requests are blocked. Anything more (asking Claude, a folder, a website) is listed for you to approve, and asked again if the list changes. Still, read what a tab from someone else asks for: a tab that may read a folder *and* reach a website can send one to the other. The browser engine also has a peer-to-peer feature (WebRTC) that a sandbox cannot fully block, so a tab written to be hostile could still send out what it can read. Only give folders to tabs you trust.
- **Pictures from the web load when you click them,** and links to files in a reply only open documents. Programs and scripts are shown in their folder instead.
- The local server listens on `127.0.0.1` only and needs a key.

## Optional: dictation

The microphone button appears when [whisper.cpp](https://github.com/ggml-org/whisper.cpp/releases) is on the computer. Speech is turned into text locally. Put these two files in place and restart HQ:

- `%LOCALAPPDATA%\whisper.cpp\Release\whisper-cli.exe` (from a whisper.cpp release zip)
- `%LOCALAPPDATA%\whisper.cpp\Release\ggml-base.en.bin` (from the [model list](https://huggingface.co/ggerganov/whisper.cpp/tree/main))

Or set `HQ_WHISPER` to the folder that holds them.

## Build it yourself

You need [Rust](https://rustup.rs), Node 20 or newer and, on Windows, the "Desktop development with C++" part of the Visual Studio Build Tools.

```
npm ci
npx tauri build
```

The installers land in `src-tauri/target/release/bundle`. To work on the interface in a browser, with the real core behind it:

```
npm run dev-ui          # then open http://127.0.0.1:1430
cd src-tauri && cargo test --release
```

`npm run dev-ui` uses your real chats and has no sign-in, so stop it when you are done.

| Where | What |
|---|---|
| `src/` | The interface. No build step, no framework. |
| `src-tauri/src/core.rs` | Every command. The window and the phone both go through it. |
| `src-tauri/src/bridge.rs` | Runs the `claude` program and reads its stream. |
| `src-tauri/src/ustabs.rs` | Custom tabs: folders, permissions, storage. |
| `src-tauri/src/web.rs`, `phone.rs` | The local server, pairing, Tailscale. |
| `templates/` | The starting points for tabs, the kit they use, and the guide Claude reads. |

## Credits

Exercise photos: [src/ex-img/CREDITS.md](src/ex-img/CREDITS.md) (one is CC BY-SA 4.0, the rest public domain). The local server is [tiny_http](https://github.com/tiny-http/tiny-http) 0.12.0 with one fix, in `src-tauri/vendor/tiny_http` (MIT or Apache 2.0). My HQ is not made or endorsed by Anthropic.

## More from me

[Notch for Windows](https://github.com/GhostRider829/notch-for-windows): approve Claude Code from the top of your screen. [Tapglass](https://github.com/GhostRider829/tapglass): your iPhone in a window on Windows (beta).

## Website

The landing page is live at https://ghostrider829.github.io/my-hq/ and lives in `site/` (plain HTML, no build step). Preview, test and publish steps: [docs/website/PUBLISHING.md](docs/website/PUBLISHING.md).

## Made by

[Eddie Acosta](https://github.com/GhostRider829) and [Sergio](https://github.com/sergiomurtinhod-ai).
