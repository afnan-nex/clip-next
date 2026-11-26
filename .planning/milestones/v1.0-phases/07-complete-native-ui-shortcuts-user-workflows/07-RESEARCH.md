# Phase 7: Complete Native UI, Shortcuts & User Workflows - Research

**Researched:** 2026-11-26
**Domain:** Native Windows x64 `egui`/`eframe` Desktop UI, Win32 Shell Actions, History File Management & Live Telemetry
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Implement responsive in-app `egui` keyboard shortcuts (`F9` Start/Stop recording, `F10` Pause/Resume recording, `Ctrl+1..7` view navigation, `Ctrl+T` Dark/Light theme toggle, `Esc` dismiss modal/dialog, suppressed cleanly when a text input has focus) without adding `global-hotkey` or `tray-icon` crates.
- **D-02:** Support full Dark and Light theme switching (`settings.general.theme`) applied cleanly across all 7 views, status badges, and tables with zero remote assets or CDNs.
- **D-03:** Upgrade **Recording History** (`src/ui/history.rs`) with search/filter, structured table (`egui_extras::TableBuilder`), and all 6 actions: `Open file`, `Open containing folder`, `Play recording`, `Compress` (pre-populating the Compression view source path and switching view + triggering FFprobe inspection), `Rename` (inline/modal validation preventing path traversal, illegal Windows filename chars, or overwriting existing files, updating both disk file and `history.json`), and `Delete` (requiring explicit confirmation modal with choice of deleting file + entry or removing entry only).
- **D-04:** Detect missing/moved files asynchronously off the UI thread (`file_exists` status on snapshot entries), surface a clear `"Missing on disk"` badge, disable `Open`/`Play`/`Compress`/`Rename` when missing, and allow `"Locate"` (via STA `rfd` picker) or `"Remove entry"`.
- **D-05:** Execute OS shell actions off the UI thread via the coordinator (`ShellExecuteW` `"open"` / `opener` for `Open file` & `Play recording`, and `explorer.exe /select,<validated_path>` via discrete args—never `cmd.exe /c` shell interpolation—for `Open containing folder`).
- **D-06:** Ensure **Dashboard** and **Recording** views both display complete live telemetry: selected source, live preview + compatibility status, audio devices/meters, output format/destination, `Start`/`Pause`/`Stop` controls, elapsed timer, live/dropped FPS, captured resolution, live growing output file size (`.part.<ext>` / final bytes), and available disk space.
- **D-07:** Wire the full **Settings** view (`src/ui/settings.rs`): General (`ThemeMode` Dark/Light, language, start minimized), Output Directory (`rfd` folder picker + `GetDiskFreeSpaceExW` free space), Compression defaults (`safety_margin_percent`, default container/mode), Advanced (`preview_enabled` toggle, Open logs folder), and an in-app Keyboard Shortcuts reference card—all with zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact `HistoryStore` extension methods (`rename_entry`, `remove_entry`, `relink_path`) and `explorer.exe /select,` / `ShellExecuteW` helper module placement (`src/storage/shell.rs` or `src/storage/history.rs`).
- Exact UI layout refinements across the 7 views while keeping zero blocking logic in `egui` render functions.

### Deferred Ideas (OUT OF SCOPE)
- System-wide global hotkeys & system tray icon (`global-hotkey` / `tray-icon` — post-v1)
- GPU-assisted BGRA-to-NV12 conversion, 30+ minute soak verification, and portable ZIP / Inno Setup packaging (`REC-05`, `FND-05`, Phase 8)
</user_constraints>

## Project Constraints (from GEMINI.md)

- **Language & UI:** Rust with `egui`/`eframe` — native, lightweight, zero CDN/remote asset dependencies.
- **Windows APIs:** `windows` crate (`0.62.2`) for Win32/Shell/Filesystem APIs; zero `windows` crate imports inside `src/ui/*`.
- **Reliability & Safety:** Non-blocking STA UI thread, all disk/shell/probe operations offloaded to the COM MTA Tokio coordinator thread via `UiAction` → `CoordinatorCommand` → `AppSnapshot`, never silently overwrite existing files, validate all paths/arguments without shell injection (`cmd.exe /c` forbidden).
- **Offline & Privacy:** Full core functionality with zero internet connectivity and zero remote telemetry.
- **Engineering Gate:** Run `cargo check`, `cargo test`, and `cargo clippy -- -D warnings` after milestones.

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| **HIS-02** | User can browse Recording History and perform Open file, Open containing folder, Play recording, Compress, Rename, and Delete (with confirmation) actions | `JsonHistoryStore` extension (`rename_entry`, `remove_entry`, `relink_path`), Win32 `ShellExecuteW` + `explorer.exe /select,` helper in `src/storage/`, async `file_exists` refresh, `egui_extras::TableBuilder` + confirmation/rename modals in `src/ui/history.rs` |
| **UI-01** | Application provides all 7 clean rectangular navigation views (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) with resizable window and zero blocking logic inside UI render functions | All 7 views already wired in `NavView::ALL` (`src/utils/types.rs:108-116`) and `render_active_view` (`src/ui/mod.rs:717-754`); Phase 7 upgrades `history.rs`, `settings.rs`, `dashboard.rs`, `recording.rs`, and `app.rs` over `UiAction`/`UiCommand`/`AppSnapshot` |
| **UI-02** | Dashboard and Recording screen show selected source, live preview, compatibility status, audio devices/meters, format/destination, Start/Pause/Stop controls, timer, current/dropped FPS, captured resolution, live file size, and available disk space | Extend `RecordingTelemetry` (`src/recorder/state.rs:183-193`) with `width`/`height` and `file_size_bytes` polled from `std::fs::metadata(&paths.part_path)` off UI thread; refresh `disk_status` during recording ticks; surface all fields in `dashboard.rs` & `recording.rs` |
| **UI-03** | Application supports Dark and Light themes, keyboard shortcuts, and native file/folder pickers without remote assets or CDNs | `apply_theme` (`src/ui/mod.rs:179-201`) + `semantic_colors` (`src/ui/mod.rs:204-220`) already support Dark/Light; add `ctx.wants_keyboard_input()`-guarded shortcut handler in `UniversalRecorderApp::ui` (`src/app.rs:360`); complete `settings.rs` controls + STA `rfd` pickers |
</phase_requirements>

## Summary

Phase 7 completes the native Windows x64 user experience on top of the validated capture, audio, recording, compression, and persistence engines built in Phases 1–6. Every required external crate is already present in `Cargo.toml` — `eframe 0.37.0`, `egui 0.37.0`, `egui_extras 0.37.0`, `rfd 0.18.0`, and `windows 0.62.2` with `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`, and `Win32_Storage_FileSystem` already enabled `[VERIFIED: Cargo.toml:19-49]`. Zero new dependencies are needed; `ShellExecuteW` and `explorer.exe /select,<path>` eliminate the need for `opener`.

Two important in-repo findings shape Phase 7 implementation:
1. **Live growing file size & resolution gap:** In `src/recorder/mod.rs:642-646`, `RecordingTelemetry.bytes_written` currently stores `writer.bytes_written().max(progress.total_size_bytes)` where `writer.bytes_written()` counts *raw uncompressed BGRA pipe bytes* (`src/recorder/pipe_writer.rs:710`), not the encoded `.part.<ext>` file size on disk. Additionally, `RecordingTelemetry` (`src/recorder/state.rs:183-193`) lacks `width` and `height`. Adding `file_size_bytes: u64` (polled via `std::fs::metadata(&paths.part_path).map(|m| m.len()).unwrap_or(0)` off the UI thread) plus `width: u32` and `height: u32` gives `Dashboard` and `Recording` accurate live file size and captured resolution without touching the UI thread.
2. **`egui 0.37.0` `eframe::App::ui` signature:** `UniversalRecorderApp` implements `fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame)` (`src/app.rs:360`), where `let ctx = ui.ctx().clone();`. In-app keyboard shortcuts (`F9`, `F10`, `Ctrl+1..7`, `Ctrl+T`, `Esc`) belong in a dedicated helper called from `UniversalRecorderApp::ui` gated by `!ctx.wants_keyboard_input()` (except `Esc` to dismiss an open modal/dialog).

**Primary recommendation:** Implement a dedicated `src/storage/shell.rs` (filename validation + `ShellExecuteW` + `explorer.exe /select,`), extend `HistoryStore` (`rename_entry`, `remove_entry`, `relink_path`) and `AppSnapshot` (`history_entries` with `file_exists: bool`), fix `RecordingTelemetry` to report real `.part` disk size + captured resolution, and upgrade `history.rs`, `settings.rs`, `dashboard.rs`, `recording.rs`, and `app.rs` shortcut dispatch.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Keyboard shortcut capture & modal state | Browser / Client (`src/app.rs`, `src/ui/*`) | — | `egui` UI thread owns input focus (`ctx.wants_keyboard_input()`) and modal open/close state |
| Theme switching & 7-view layout | Browser / Client (`src/ui/*`) | Storage (`config/settings.json`) | `apply_theme` updates `egui::Context` visuals immediately; `SaveSettings` persists `ThemeMode` asynchronously |
| History actions (`Rename`, `Delete`, `Locate`) & `file_exists` checks | API / Backend (`src/app.rs` MTA coordinator) | Database / Storage (`src/storage/history.rs`) | Disk I/O, `fs::rename`, `fs::remove_file`, and `history.json` atomic writes must never run on the STA UI thread |
| OS shell actions (`Open file`, `Play`, `Open folder`, `Open logs`) | API / Backend (`src/storage/shell.rs` invoked by coordinator) | — | Keeps `windows` crate imports out of `src/ui/*` (`D-07`) and keeps `ShellExecuteW`/process spawn off UI thread (`D-05`) |
| Live `.part` file size & disk space polling | API / Backend (`src/recorder/mod.rs`, `src/app.rs` `telemetry_tick`) | — | `std::fs::metadata` and `GetDiskFreeSpaceExW` run on the 200ms coordinator tick and publish into `AppSnapshot` |
| Native file/folder pickers (`rfd`) | Browser / Client (`src/ui/settings.rs`, `src/ui/history.rs`, `src/ui/compression.rs`) | — | Win32 `IFileDialog` requires COM STA (`main.rs` UI thread) `[VERIFIED: src/ui/settings.rs:68-73]` |

## Standard Stack

### Core (All Already in `Cargo.toml` — Zero New Crates)

| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `eframe` + `egui` + `egui_extras` | `0.37.0` | Native Windows GUI, `TableBuilder` for History/Encoders, Dark/Light `Visuals`, keyboard input | Already pinned in `Cargo.toml:19-21` `[VERIFIED: Cargo.toml:19-21]` |
| `windows` | `0.62.2` | `ShellExecuteW` (`Win32_UI_Shell`), `SW_SHOWNORMAL` (`Win32_UI_WindowsAndMessaging`), `GetDiskFreeSpaceExW` (`Win32_Storage_FileSystem`) | Already enabled in `Cargo.toml:24-49` `[VERIFIED: Cargo.toml:38,47-48]` |
| `rfd` | `0.18.0` | Native STA file/folder pickers (Output Directory, Locate missing history file) | Already in `Cargo.toml:65` `[VERIFIED: Cargo.toml:65]` |
| `tokio` + `tokio-util` | `1.54.1` / `0.7.20` | Async MTA coordinator, `telemetry_tick`, `CancellationToken` | Already in `Cargo.toml:52-53` `[VERIFIED: Cargo.toml:52-53]` |

### Package Legitimacy Audit

Phase 7 installs **zero** new external packages (`D-01`, `D-05`, `Cargo.toml` already includes `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`, `Win32_Storage_FileSystem`, `rfd 0.18.0`, and `egui_extras 0.37.0`).

## Architecture Patterns

### System Architecture Diagram

```
[STA UI Thread: UniversalRecorderApp::ui (src/app.rs)]
  ├── Input: egui::Context::input() -> Shortcut Dispatch (!wants_keyboard_input)
  ├── Render: sidebar + active view (src/ui/{dashboard,sources,audio,recording,compression,history,settings}.rs)
  │     └── Native STA Pickers: rfd::FileDialog (Output dir, Locate missing file)
  │     └── Emits: Vec<UiAction>
  ▼
[UiAction -> CoordinatorCommand (mpsc::Sender, non-blocking try_send)]
  ▼
[MTA Coordinator: run_coordinator_loop (src/app.rs)]
  ├── History Ops: JsonHistoryStore::{load_all, rename_entry, remove_entry, relink_path}
  │     └── Async file_exists check -> AppSnapshot.history_entries
  ├── Shell Ops: src/storage/shell.rs (ShellExecuteW "open", explorer.exe /select,<path>)
  ├── Compress Handoff: UiAction::CompressHistoryEntry -> set CompressionUiState + NavView::Compression + InspectMedia
  ├── Telemetry Tick (200ms): poll RecordingSessionHandle + std::fs::metadata(.part) + periodic GetDiskFreeSpaceExW
  ▼
[Arc<RwLock<AppSnapshot>>] ──(read clone per frame)──► [STA UI Thread]
```

### Pattern 1: Off-UI Shell Actions & Safe Rename Validation (`HIS-02`, `D-05`)
**What:** Isolate all OS shell launches and filename validation in `src/storage/shell.rs` (zero `windows` imports in `src/ui/*`).
- **`open_file_or_folder(path: &Path)`:** Verify `path.exists()` first. Convert to null-terminated UTF-16 (`OsStr::encode_wide().chain(once(0))`) and call `unsafe { ShellExecuteW(None, w!("open"), PCWSTR(wide.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) }` `[VERIFIED: windows-0.62.2\src\Windows\Win32\UI\Shell\mod.rs:4368]`. Check `(hinst.0 as isize) > 32`; otherwise return a descriptive `Err`.
- **`open_containing_folder(path: &Path)`:** Canonicalize or validate `path` exists, then spawn `std::process::Command::new("explorer.exe").arg(format!("/select,{}", path.display()))` with `.creation_flags(0x0800_0000)` (`CREATE_NO_WINDOW` if needed, though `explorer.exe` is GUI) — discrete argument, never `cmd.exe /c` `[CITED: Microsoft Docs / explorer.exe CLI]`. If `path` is a directory (e.g., `Open logs folder` in Settings), call `open_file_or_folder(logs_dir)`.
- **`validate_safe_filename(new_stem_or_name: &str, expected_ext: &str) -> Result<String, String>`:**
  - Trim whitespace; reject empty.
  - Reject path separators/traversal: `/`, `\`, `..`, `:`.
  - Reject illegal Windows filename characters: `<`, `>`, `:`, `"`, `/`, `\`, `|`, `?`, `*`, and ASCII control chars (`c < ' '`).
  - Reject trailing `.` or space (Windows strips them silently).
  - Reject Windows reserved device names (case-insensitive, with or without extension): `CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`.
  - Preserve the original file extension (`expected_ext`) if the user omits it, or validate it matches/is safe; never overwrite an existing destination (`if dest_path.exists() { return Err(...) }`).

### Pattern 2: Live Growing File Size, Resolution & Disk Space (`UI-02`, `D-06`)
**What:** Expose real-time encoded file size and captured resolution in `RecordingTelemetry` (`src/recorder/state.rs:183-193`) and update them off the UI thread.
- Add `pub width: u32`, `pub height: u32`, and `pub file_size_bytes: u64` to `RecordingTelemetry`.
- In `src/recorder/mod.rs`:
  - Populate `width: out_w`, `height: out_h` on session start (`src/recorder/mod.rs:156-157`).
  - On the 50ms `poll_interval.tick()` (`src/recorder/mod.rs:640-648`), query `std::fs::metadata(&paths.part_path).map(|m| m.len()).unwrap_or(0)` and store `file_size_bytes: part_size.max(progress.total_size_bytes)` (keeping `bytes_written` for raw pipe diagnostics if needed, or updating `RecordingTelemetry` consumers to display `file_size_bytes`).
- In `src/app.rs` `poll_active_recording`: every ~1s (5 ticks of 200ms `telemetry_tick`), refresh `snapshot.disk_status` via `validate_output_directory` / `available_disk_bytes` so available disk space updates live during long recordings.
- In `src/ui/dashboard.rs` and `src/ui/recording.rs`: display `"{}x{}"` (`width`, `height`), `format_bytes(tel.file_size_bytes)` (live growing `.part.<ext>` size), `tel.encoded_fps`, `tel.dropped_frames`, `format_elapsed_ms(tel.elapsed_ms)`, selected output format/destination, and `snapshot.disk_status` available space.

### Pattern 3: `egui 0.37.0` Keyboard Shortcuts & Theme Polish (`UI-01`, `UI-03`, `D-01`, `D-02`)
**What:** Handle in-app shortcuts cleanly inside `UniversalRecorderApp::ui` (`src/app.rs:360`) without interfering with `TextEdit` typing.
- Check `let wants_text = ctx.wants_keyboard_input();` before reading `ctx.input(|i| ...)`.
- **`Esc`:** Always allow dismissing active UI modals (History Rename/Delete modal, Recording Notice banner) even if a modal `TextEdit` has focus!
- **When `!wants_text`:**
  - `F9`: If `snapshot.recording_state.is_active()` (specifically `Recording | Paused`) → `UiAction::StopRecording`; else if `can_start_recording(&snapshot)` → `UiAction::StartRecording`.
  - `F10`: If `snapshot.recording_state == RecordingState::Recording` → `UiAction::PauseRecording`; else if `Paused` → `UiAction::ResumeRecording`.
  - `Ctrl+1`..`Ctrl+7` (`i.modifiers.command` + `Key::Num1`..`Key::Num7`): Switch `self.current_view` to `NavView::ALL[0..7]` (`Dashboard` .. `Settings`).
  - `Ctrl+T` (`i.modifiers.command` + `Key::T`): Toggle `self.settings.general.theme` between `ThemeMode::Dark` and `ThemeMode::Light`, call `ui::apply_theme(&ctx, self.settings.general.theme)`, and emit `UiAction::SaveSettings`.
- **Theme Polish:** `apply_theme` (`src/ui/mod.rs:179-201`) and `semantic_colors` (`src/ui/mod.rs:204-220`) already handle Dark and Light contrast. Ensure all new badges (`Missing on disk`, `Compressed`, `Not Compressed`) and table rows in `history.rs` use `semantic_colors(ui)` rather than hardcoded colors.

### Pattern 4: Recording History Table, Missing-File Handling & Compress Handoff (`HIS-02`, `D-03`, `D-04`)
**What:** Replace the stub `src/ui/history.rs` with `HistoryUiState` + `egui_extras::TableBuilder` + Rename/Delete modals.
- **Snapshot DTO:** Add `HistoryEntryStatus { pub entry: HistoryEntry, pub file_exists: bool }` and `pub history_entries: Vec<HistoryEntryStatus>` to `AppSnapshot` (`src/utils/types.rs:396-428`). Refresh on startup, after recording/compression completion, and on `RefreshHistory` / `Rename` / `Delete` / `Relink` commands in `src/app.rs` (sorted newest-first by `recorded_at_utc`).
- **Search/Filter:** Filter in-memory on `HistoryUiState.search_query` (matching `filename`, `format`, `encoder`) and optional filter (All / Compressed / Missing).
- **6 Actions + Missing-File Recovery:**
  - When `file_exists == true`: `Open` (`OpenHistoryFile`), `Folder` (`OpenHistoryFolder`), `Play` (`PlayHistoryFile`), `Compress` (sets `current_view = NavView::Compression`, clears `compression_ui.output_dir_override`, emits `UiAction::InspectMedia(entry.file_path)`), `Rename` (opens Rename modal), `Delete` (opens Delete confirmation modal with `"Delete file & entry"` vs `"Remove entry only"`).
  - When `file_exists == false`: Show `"Missing on disk"` badge (`warn_color`/`err_color`), disable `Open`/`Play`/`Compress`/`Rename`, and show `"Locate..."` (STA `rfd::FileDialog::new().pick_file()` → `UiAction::RelinkHistoryEntry { id, new_path }`) and `"Remove"` (`UiAction::DeleteHistoryEntry { id, delete_file: false }`).

### Pattern 5: Complete Settings View (`src/ui/settings.rs`, `D-07`)
**What:** Extend `src/ui/settings.rs` (currently 246 lines) to expose all `AppSettings` sections:
1. **General:** `ThemeMode` (Dark/Light), `language` (`"en"` display/selector), `start_minimized` checkbox (`settings.general.start_minimized`).
2. **Output Directory & Disk Guard:** Existing STA `rfd` folder picker + `Validate Disk Space` + `GetDiskFreeSpaceExW` readout.
3. **Compression Defaults:** `default_mode`, `target_size` + `target_unit`, `audio_bitrate`, `safety_margin_percent` (`settings.compression`).
4. **Advanced & Diagnostics:** `preview_enabled` checkbox (emitting `UiAction::SetPreviewEnabled` + `SaveSettings`), `hardware_encoding` preference, and `"Open Logs Folder"` button (emitting `UiAction::OpenLogsFolder` handled by coordinator via `shell::open_file_or_folder`).
5. **Keyboard Shortcuts Reference Card:** Read-only `egui::Grid` listing `F9`, `F10`, `Ctrl+1..7`, `Ctrl+T`, `Esc`.

### Anti-Patterns to Avoid
- **Running `std::fs::metadata`, `fs::rename`, `fs::remove_file`, or `ShellExecuteW` inside `src/ui/*`:** Violates `UI-01` and `D-07`. Always emit `UiAction` and execute on the MTA coordinator.
- **Using `cmd.exe /c start` for shell actions:** Enables command injection on filenames containing `&`, `|`, `%`, or quotes. Use `ShellExecuteW` and `explorer.exe` with discrete args.
- **Using `rfd::FileDialog` on the MTA coordinator thread:** Win32 `IFileDialog` requires COM STA (`RPC_E_CHANGED_MODE` on MTA). Always invoke `rfd` from `src/ui/*` on the `eframe` UI thread.
- **Handling `F9`/`F10`/`Ctrl+T` when `ctx.wants_keyboard_input()` is true:** Breaks typing in search boxes, rename modals, and custom bitrate/path fields.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Native file/folder pickers | Custom Win32 `IFileOpenDialog` COM wrappers | `rfd::FileDialog` (`0.18.0`) | Already in `Cargo.toml` and tested in `settings.rs` / `compression.rs` |
| Structured scrollable tables | Manual `egui::Grid` column width math | `egui_extras::TableBuilder` (`0.37.0`) | Built-in striped rows, resizable columns, header/body separation |
| Shell file association launch | `cmd.exe /c start "" <path>` | `windows::Win32::UI::Shell::ShellExecuteW` | Zero shell interpolation, native Win32 file association handling |
| Disk free space query | Parsing `wmic` or `fsutil` stdout | `crate::storage::validate_output_directory` (`GetDiskFreeSpaceExW`) | Already implemented and tested in `src/storage/paths.rs:258-284` |

## Common Pitfalls

### Pitfall 1: `RecordingTelemetry.bytes_written` Shows Raw Pipe Bytes Instead of Encoded File Size
**What goes wrong:** `src/recorder/mod.rs:642-646` sets `bytes_written = writer.bytes_written().max(progress.total_size_bytes)`. Since `writer.bytes_written()` counts raw BGRA frames (~250 MB/s at 1080p30), the UI displays gigabytes within seconds instead of the actual encoded `.part.<ext>` size.
**How to avoid:** Add `file_size_bytes: u64` (and `width: u32`, `height: u32`) to `RecordingTelemetry`, populated from `std::fs::metadata(&paths.part_path).map(|m| m.len()).unwrap_or(0)` on the coordinator/session poll tick.

### Pitfall 2: Windows `fs::rename` Fails Across Volumes or Overwrites Silently
**What goes wrong:** `std::fs::rename(old, new)` overwrites an existing file on some platforms or fails if destination already exists; also `Rename` in History must keep the file in the same directory and reject existing filenames.
**How to avoid:** Validate `new_filename` with `validate_safe_filename`, construct `new_path = old_path.with_file_name(&validated_name)`, check `!new_path.exists()` before renaming, rename on disk first, and only then update `history.json` atomically via `JsonHistoryStore::rename_entry`.

### Pitfall 3: `explorer.exe /select,` With Non-Normalized or Missing Paths
**What goes wrong:** Passing a non-existent path or forward-slash-mixed path to `explorer.exe /select,<path>` opens `Documents` or `This PC` silently instead of selecting the file.
**How to avoid:** Verify `path.exists()` before spawning `explorer.exe`, and format the discrete argument as `format!("/select,{}", path.display())` (no extra quotes inside the arg string when using `Command::arg`, as Rust's Windows `Command` quotes arguments containing spaces automatically).

### Pitfall 4: `eframe::App::ui` vs Legacy `update`
**What goes wrong:** `egui`/`eframe 0.37.0` uses `fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame)` (`src/app.rs:360`), not `fn update(&mut self, ctx: &egui::Context, ...)`.
**How to avoid:** Obtain `let ctx = ui.ctx().clone();` inside `UniversalRecorderApp::ui` and pass `&ctx` to the keyboard shortcut handler.

## Code Examples

### Win32 `ShellExecuteW` & `explorer.exe /select,` (`src/storage/shell.rs`)
```rust
// Verified signature: windows 0.62.2 Win32::UI::Shell::ShellExecuteW
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

pub fn shell_open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let hinst = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst.0 as isize) > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed with code {}", hinst.0 as isize))
    }
}

pub fn shell_reveal_in_explorer(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("File does not exist: {}", path.display()));
    }
    Command::new("explorer.exe")
        .arg(format!("/select,{}", path.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to launch explorer.exe: {e}"))
}
```

### Keyboard Shortcut Guard (`src/app.rs`)
```rust
let wants_text = ctx.wants_keyboard_input();
if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
    // Dismiss active modal or recording notice even if a modal TextEdit has focus
}
if !wants_text {
    if ctx.input(|i| i.key_pressed(egui::Key::F9)) { /* Start/Stop */ }
    if ctx.input(|i| i.key_pressed(egui::Key::F10)) { /* Pause/Resume */ }
    if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::T)) { /* Toggle theme */ }
    // Ctrl+1..7 -> NavView::ALL[0..7]
}
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| `eframe::App::update(&mut self, ctx, frame)` | `eframe::App::ui(&mut self, ui, frame)` | `eframe 0.37.0` | Shortcut handler reads `ui.ctx()` inside `UniversalRecorderApp::ui` (`src/app.rs:360`) |
| `opener` crate for file launch | `windows::Win32::UI::Shell::ShellExecuteW` + `explorer.exe /select,` | Phase 7 | Zero extra crates; `Win32_UI_Shell` is already enabled in `Cargo.toml` |

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| — | All claims in this research were verified against in-repo files (`Cargo.toml`, `src/app.rs`, `src/storage/history.rs`, `src/recorder/mod.rs`, `src/ui/*`) and local `windows 0.62.2` / `egui 0.37.0` crate sources. | — | None |

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| Rust / Cargo (`x86_64-pc-windows-msvc`) | Build & unit tests | ✓ | `rustc 1.100.0` / `cargo 1.100.0` | — |
| `windows 0.62.2` (`Win32_UI_Shell`, `Win32_Storage_FileSystem`) | `ShellExecuteW`, `GetDiskFreeSpaceExW` | ✓ | `0.62.2` (in `Cargo.toml`) | — |
| `egui` / `eframe` / `egui_extras` | 7-view UI, shortcuts, `TableBuilder` | ✓ | `0.37.0` (in `Cargo.toml`) | — |

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `cargo test` (`#[test]`, `tempfile 3.27.0`) |
| Config file | `Cargo.toml` (unit tests in `src/**/*.rs`, integration tests in `tests/*.rs`) |
| Quick run command | `cargo test --lib` |
| Full suite command | `cargo test` and `cargo clippy -- -D warnings` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| **HIS-02** | `HistoryStore::rename_entry`, `remove_entry`, `relink_path` atomic persistence & missing-file preservation | unit | `cargo test --lib storage::history::tests` | ✅ (extend `src/storage/history.rs`) |
| **HIS-02** | `validate_safe_filename` rejects traversal (`..`, `/`, `\`), illegal chars, reserved names (`CON`, `NUL`), and existing collisions | unit | `cargo test --lib storage::shell::tests` | ❌ Wave 0 (`src/storage/shell.rs`) |
| **HIS-02** | `shell_reveal_in_explorer` / `shell_open_path` reject non-existent paths without spawning processes | unit | `cargo test --lib storage::shell::tests` | ❌ Wave 0 (`src/storage/shell.rs`) |
| **UI-01** | `UiAction` → `CoordinatorCommand` translation for all new History/Settings/Shell actions | unit | `cargo test --lib app::tests` | ✅ (extend `src/app.rs`) |
| **UI-02** | `RecordingTelemetry` exposes `file_size_bytes`, `width`, `height` & `format_bytes` / `format_elapsed_ms` formatting | unit | `cargo test --lib recorder::state::tests` | ✅ (extend `src/recorder/state.rs`) |
| **UI-03** | Shortcut dispatch helper (`F9`, `F10`, `Ctrl+1..7`, `Ctrl+T`, `Esc`) & `wants_keyboard_input` suppression | unit | `cargo test --lib app::tests` | ✅ (extend `src/app.rs`) |

### Sampling Rate
- **Per task commit:** `cargo test --lib`
- **Per wave merge:** `cargo check --all-targets && cargo test --lib && cargo clippy -- -D warnings`
- **Phase gate:** Full `cargo test` + `cargo clippy -- -D warnings` green before `/gsd-verify-work`

### Wave 0 Gaps
- [ ] `src/storage/shell.rs` — unit tests for `validate_safe_filename`, reserved Windows device names, path traversal rejection, and non-existent path rejection in `shell_open_path` / `shell_reveal_in_explorer`.

## Security Domain

### Applicable ASVS Categories (Level 1)

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Local offline desktop utility; no user accounts |
| V3 Session Management | no | Local single-user desktop process |
| V4 Access Control | yes | Respect OS file/folder permissions; never elevate privileges |
| V5 Input Validation | yes | Strict `validate_safe_filename` (reject `..`, `/`, `\`, `:`, `*?\"<>|`, Windows reserved names `CON`/`PRN`/`AUX`/`NUL`/`COM1..9`/`LPT1..9`); never overwrite existing files on rename; discrete `Command` args (no `cmd.exe /c`) |
| V6 Cryptography | no | No cryptographic operations in Phase 7 |

### Known Threat Patterns for Rust Win32 Desktop UI + Shell Actions

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Command injection via `cmd.exe /c` on filenames with `&`, `|`, `%` | Tampering / Elevation | Use `ShellExecuteW` directly and `Command::new("explorer.exe").arg(format!("/select,{}", path.display()))` with discrete arg |
| Path traversal (`../../`) on History Rename | Tampering | Reject `/`, `\`, `..`, `:` in `validate_safe_filename` and construct target via `old_path.with_file_name(validated)` |
| Silent data loss on Rename or Delete | Integrity | Check `!dest.exists()` before rename; require explicit confirmation modal before `Delete` with separate `"Delete file & entry"` vs `"Remove entry only"` actions |
| UI thread freeze during disk/shell I/O | Availability | Offload `fs::rename`, `fs::remove_file`, `fs::metadata`, `GetDiskFreeSpaceExW`, and `ShellExecuteW` to the MTA coordinator thread |

## Sources

### Primary (HIGH confidence)
- `Cargo.toml` — verified `eframe 0.37.0`, `egui 0.37.0`, `egui_extras 0.37.0`, `rfd 0.18.0`, `windows 0.62.2` (`Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`, `Win32_Storage_FileSystem`)
- `src/app.rs` — verified `UniversalRecorderApp::ui`, `CoordinatorCommand`, `telemetry_tick`, `run_coordinator_loop`
- `src/storage/history.rs`, `src/storage/config.rs`, `src/storage/paths.rs` — verified `HistoryStore`, `JsonHistoryStore`, `AppSettings`, `validate_output_directory`
- `src/recorder/mod.rs`, `src/recorder/state.rs` — verified `RecordingTelemetry` and `writer.bytes_written()` vs `part_path` size gap
- `src/ui/mod.rs`, `src/ui/history.rs`, `src/ui/settings.rs`, `src/ui/dashboard.rs`, `src/ui/recording.rs`, `src/ui/compression.rs` — verified current UI implementation
- `windows-0.62.2\src\Windows\Win32\UI\Shell\mod.rs:4368` — verified `ShellExecuteW` signature

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all crates and `windows` feature flags already verified in `Cargo.toml`
- Architecture: HIGH — all coordinator/snapshot/UI boundaries directly observed in `src/app.rs` and `src/ui/*`
- Pitfalls: HIGH — `bytes_written` raw-pipe vs `.part` size gap and `eframe::App::ui` signature directly observed in code

**Research date:** 2026-11-26
**Valid until:** 2026-12-26 (30 days; stable local dependencies)
