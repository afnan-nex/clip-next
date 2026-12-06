# ClipNext — Cross-Platform Clipboard Manager

ClipNext is a local-first, cross-platform desktop clipboard manager built with the **ArtCraft Cross-Platform Rust Architecture** (Tauri 2.x + Rust core + React/TypeScript UI).

## Features

- **Automatic Clipboard Capture**: Monitors the system clipboard in the background and saves copied text, URLs, code snippets (with language detection), and PNG images.
- **Instant Search & Filtering**: Search by content, title, or language hint, and filter by type (`Text`, `URL`, `Code`, `Image`), pinned status, or folder.
- **Pin Frequently Used Items**: Pin important clips so they stay at the top and are preserved when clearing unpinned history.
- **Folder Organization**: Create and delete folders, move clips between folders, and view per-folder clip counts.
- **Keyboard Shortcuts to Paste Snippets**:
  - Global window toggle: `Ctrl+Shift+V` (Windows/Linux) or `Cmd+Shift+V` (macOS)
  - Quick paste inside window: `Enter` or `Ctrl/Cmd+1..9`
  - Custom global snippet shortcuts: assign any global shortcut (e.g. `CmdOrControl+Alt+1`) to paste a saved snippet directly.

## Architecture

- [`crates/app-core`](crates/app-core): Platform-independent domain models, content classifier, SQLite persistence (`rusqlite` bundled), repositories, and `ClipboardService`.
- [`crates/app-platform`](crates/app-platform): Cross-platform OS abstractions for app data paths (`directories`), clipboard read/write (`arboard`), and native paste simulation (`SendInput` on Windows, `wtype`/`xdotool` on Linux, `osascript` on macOS).
- [`src-tauri`](src-tauri): Tauri 2.x desktop shell, system tray, global shortcut registration, background clipboard watcher, and thin typed IPC commands.
- [`ui-web`](ui-web): React 19 + TypeScript + Tailwind CSS frontend with TypeScript bindings generated from Rust via `ts-rs`.

## Development

```bash
# Install frontend dependencies and build UI
npm --prefix ui-web install
npm --prefix ui-web run build

# Run Rust tests (also regenerates ui-web/src/bindings/)
cargo test --workspace

# Run Tauri in development mode
cargo tauri dev
```

See [docs/architecture.md](docs/architecture.md), [docs/installation.md](docs/installation.md), and [docs/platform-support.md](docs/platform-support.md) for details.
