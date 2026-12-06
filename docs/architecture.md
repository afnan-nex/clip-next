# ClipNext Architecture

ClipNext follows **Track B (`tauri-hybrid`)** of the ArtCraft Cross-Platform Rust Architecture.

## Crate & Layer Boundaries

1. **`app-core`** (`crates/app-core`)
   - Pure Rust domain models (`ClipItem`, `ClipKind`, `Folder`, `SearchQuery`, `AppStats`, `PasteOutcome`).
   - TypeScript bindings exported automatically to `ui-web/src/bindings/` via `ts-rs`.
   - Local SQLite persistence (`rusqlite` with `bundled` feature) with WAL mode, foreign keys, and schema migrations (`PRAGMA user_version`).
   - Content deduplication via SHA-256 hashing (`content_hash`).
   - Automatic text classification (`classifier.rs`) for `Url`, `Code` (JSON, HTML, SQL, Rust, TypeScript, Python, Shell), and `Text`.

2. **`app-platform`** (`crates/app-platform`)
   - `AppPaths`: Resolves OS-standard local data, config, database, and image directories using `directories::ProjectDirs`.
   - `ClipboardProvider` (`ArboardClipboardProvider`): Cross-platform text and RGBA/PNG image clipboard read/write via `arboard` and `image`.
   - `PasteSimulator` (`NativePasteSimulator`): Isolated per-OS paste keystroke simulation (`windows.rs`, `linux.rs`, `macos.rs`).

3. **`src-tauri`** (`src-tauri`)
   - Thin async Tauri commands in `commands.rs` delegating to `app-core` and `app-platform`.
   - Background `tokio` clipboard watcher polling every 500ms and emitting `clips-changed` events.
   - System tray icon and global shortcut management via `tauri-plugin-global-shortcut`.

4. **`ui-web`** (`ui-web`)
   - React 19 + TypeScript (strict mode) + Vite + Tailwind CSS.
   - Zero business logic or SQL; communicates exclusively via typed Tauri `invoke` calls.
