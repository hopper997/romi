# Romi

<p align="center">
  <img src="icon/Romi.png" width="128" alt="Romi">
</p>

<p align="center"><b>Copy once, find it forever.</b></p>

<p align="center">A clipboard history tool for macOS and Windows, living in your menu bar / system tray · Rust + gpui</p>

<p align="center"><a href="README.zh-CN.md">简体中文</a> · <b>English</b></p>

---

Romi keeps everything you copy on your own machine. `⌘⇧C` opens the list at your cursor, and one click
puts an entry back on the system clipboard. Native formats are stored and written back verbatim, so
formatted text, images, and files copied in Finder paste back as the real thing.

It runs on **macOS (menu bar) and Windows (system tray)** as a single native binary: no Dock icon,
no background service to manage, roughly 30 MB of memory while idle, and data in one local SQLite file.

## Features

- **Lossless rich content** — native platform format names and raw bytes are stored as-is and written
  back as-is, **never converted**. Formatted text from Word / Lark / a browser, images, and files copied
  in Finder paste back as the real thing, not flattened to plain text or reduced to a filename.
- **Three entry kinds**: text / image / files. Image rows carry a thumbnail; file entries are compared by
  their path set, not by filename text.
- **Sensitive content is never recorded** — passwords copied from password managers or browser
  password pages are skipped automatically: they never enter the history and never touch the disk.
- **Pinning** — keep frequent entries on top; pinned items don't count against the retention limit and
  survive "clear history".
- **Search** — case-insensitive, matching entry titles (the first 200 characters of the content).
- **Dark / light** — follows the system, or switch manually. The warm-amber accent is used only for the
  selected row's left rail, the pin icon, and the `⏎` keycap: under 3% of the screen.
- **Chinese & English UI** — follows the system language by default: Chinese systems get Chinese, every
  other system language gets English. You can also switch manually on the panel's Settings page.
- **Retention limit** of 100 / 200 / 300 / 500 entries, 200 by default.
- **Launch at login** — one toggle in Settings and Romi starts with your system; you can always see it
  and turn it off in the system's own settings.
- **No Dock icon** — on macOS it appears only in the menu bar (`LSUIElement` + `Accessory` activation policy).
- **Light on memory** — a measured **28 MB** physical footprint while idling in the menu bar,
  106 MB peak (`vmmap` physical footprint, Apple Silicon / macOS 27). Drawing the list reads only
  title / kind; BLOBs are read just for the selected entry and the hover tip.
- **Local-first** — no account, no network requests, no telemetry. All data lives in one SQLite file.

## Screenshots

| History popup (⌘⇧C) | Tray panel · Recent | Tray panel · Settings |
|:---:|:---:|:---:|
| ![History popup](imgs/popup-en.png) | ![Tray panel recent page](imgs/panel-recent-en.png) | ![Tray panel settings page](imgs/panel-settings-en.png) |

## Install

Grab the package for your platform from **[Releases](https://github.com/hopper997/romi/releases/latest)**:

| Platform | File |
|---|---|
| macOS (Apple Silicon) | `Romi-vX.Y.Z-macOS-arm64.zip` |
| Windows x64 | `romi-vX.Y.Z-windows-x64.exe` |

Pushing a `v*` tag makes CI create the Release with both packages attached. For a specific build's
intermediate artifacts, use the Artifacts of that run on
[Actions](https://github.com/hopper997/romi/actions) (`romi-macos-arm64` / `romi-windows-x64`).

### macOS: you have to allow the first launch

The CI `.app` carries an **ad-hoc signature only, with no notarization**, so Gatekeeper blocks it.
You only need to allow it once:

1. Unzip, drag `Romi.app` into Applications, and double-click it once (it will be blocked).
2. Open **System Settings → Privacy & Security**, scroll to "Romi was blocked…", click **Open Anyway**.
3. Or strip the quarantine flag in one command:
   ```bash
   xattr -dr com.apple.quarantine /Applications/Romi.app
   ```

**Since macOS 15, "right-click → Open" no longer bypasses Gatekeeper.** Use one of the two paths above.

### macOS: pasting files needs folder access

Romi needs access to the folder a file lives in, otherwise **pasting produces nothing**.
The first reuse of a file from Desktop, Documents, Downloads, a removable volume or a network volume
triggers a system prompt — click **Allow**.

A clipboard history can hold paths from anywhere, so per-folder grants won't cover everything.
**Granting Full Disk Access is recommended**:

1. **System Settings → Privacy & Security → Full Disk Access**
2. Click **`+`**, pick `Romi.app`, turn the switch on
3. **Quit Romi and open it again** — the grant does not apply to an already-running process

### Windows: the SmartScreen prompt

An unsigned exe triggers "Windows protected your PC": click **More info → Run anyway**.
A signature is being applied for — see [Signing](#signing).

## Usage

| Action | macOS | Windows |
|---|---|---|
| Open the history list (at the cursor) | `⌘⇧C` | `Ctrl+Shift+C` |
| Copy the selected entry | `⏎` or click it | `⏎` or click it |
| Pin / unpin | `⌘P` | `Ctrl+P` |
| Delete an entry | `⌘⌫` | `Ctrl+Del` (`Ctrl+⌫` also works) |
| Toggle dark / light | `⌘⇧L` | `Ctrl+Shift+L` |
| Dismiss | `Esc` or click outside | `Esc` or click outside |

**Selection follows the mouse — there is no keyboard cursor.** Whichever row the pointer is over is the
one `⏎` / `⌘P` / `⌘⌫` act on. Move the pointer to the search field and the selection stays on the last row
you pointed at.

Rows with a truncated title show the full text after hovering for 500 ms (capped at 500 characters).

**Tray icon**: either mouse button opens the custom-drawn panel (a "Recent" page with 5 entries and a
"Settings" page); click again to dismiss. Clear history / toggle theme / retention limit / quit all live
in the panel.
The UI language follows the system by default (Chinese systems → Chinese, everything else → English).
The "Language" row on the Settings page switches between 中文 and English at any time — the change takes
effect immediately and is remembered.

## Privacy & data

| What | macOS | Windows |
|---|---|---|
| Database | `~/Library/Application Support/romi/romi.sqlite` | `%APPDATA%\romi\romi.sqlite` |
| Logs | `logs/romi-YYYY-MM-DD.log` in the same directory | same |

- One history entry = one `items` row (title / kind / timestamps / copy count) plus several `contents`
  rows (one BLOB per representation).
- A single representation larger than **32 MB** is not stored.
- One log file per day, only the last 7 days kept. Logs record **ids / kinds / format names / byte counts
  / entry counts only** — clipboard bodies, entry titles, and search terms never reach the log. A privacy
  filter hit records just the marker and format name.
- `Info` level by default; `ROMI_DEBUG=1` raises it to `Debug`.
- Restoring from history **does not count as a new copy**: no timestamp refresh, no inflated copy count,
  no list reordering.
- The launch-at-login state is **not stored in the database**; it is queried from the system every time,
  since you may have turned it off in System Settings yourself.

## Building from source

```bash
cargo build --release
cargo test          # pure-logic unit tests; never touch the real clipboard or GUI
```

Assembling the macOS `.app`, the Windows build constraints, and icon generation are all in
**[packaging/README.md](packaging/README.md)** (Chinese).
Windows **cannot be cross-compiled from macOS** — gpui's release build needs the Windows SDK's `fxc.exe`,
so use CI or a Windows machine.

A few self-check entry points (synthetic key events can't be delivered into this process on macOS, so
hotkeys and tray clicks can't be automated):

```bash
ROMI_DEBUG=1 ROMI_PANEL=1 cargo run          # open the tray panel right at startup
ROMI_DEBUG=1 ROMI_PANEL=settings cargo run   # open it on the Settings page
ROMI_DEBUG=1 ROMI_POPUP=1 cargo run          # open the history popup right at startup
ROMI_THEME=dark cargo run                    # override the theme temporarily, without writing to the db
```

## Signing

- **macOS**: not signed yet — allow the first launch as described under [Install](#install).
- **Windows**: a free open-source signature (SignPath Foundation) is being applied for. Until it lands,
  SmartScreen will prompt; click **More info → Run anyway**.

## License

MIT — see [LICENSE](LICENSE).

## Architecture

```
clipboard::capture()  →  Vec<(format, bytes)>   ← every platform difference stops here
store::preview()      →  Preview::{Text,Image,Files} → derived kind() / title() columns
store::History        →  hash dedup / touch / insert / trim / in-memory list
db::{items,contents}  →  one entry = one items row + several contents rows (one BLOB per representation)
ui::Popup             →  draws the list from title/kind only; reads BLOBs just for the selected entry
```

The core invariant: **store native platform format names and raw bytes, write them back verbatim, never
convert.** `store` and `ui` only ever see `(format, bytes)` and know nothing about platform concepts;
every platform special case lives in the single file `clipboard.rs` and never leaks out.

Layering details, platform pitfalls, and measured gpui API differences are in
**[CLAUDE.md](CLAUDE.md)** (Chinese; doubles as context for AI collaborators).

## Inspiration

Romi's interaction model borrows from [Maccy](https://maccy.app)
([p0deje/Maccy](https://github.com/p0deje/Maccy))
