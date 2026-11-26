# Phase 7: Complete Native UI, Shortcuts & User Workflows — Context

**Gathered:** 2026-11-26
**Status:** Ready for planning
**Requirements:** HIS-02, UI-01, UI-02, UI-03

<domain>
## Phase Boundary

Deliver all 7 responsive, clean rectangular navigation views (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) with Dark/Light theme switching, in-app keyboard shortcuts, native STA `rfd` file/folder pickers, complete live recording telemetry on `Dashboard` and `Recording` (growing output file size, live/dropped FPS, resolution, timer, available disk space, audio meters/devices, preview), and full **Recording History** browsing & file actions (`Open file`, `Open containing folder`, `Play recording`, `Compress`, `Rename`, `Delete` with confirmation, plus missing/moved file handling) over non-blocking `UiCommand`/`AppSnapshot` boundaries with zero remote assets or CDNs.

GPU-assisted BGRA-to-NV12 conversion, 30+ minute soak verification, and standalone ZIP/installer packaging belong to Phase 8 (`REC-05`, `FND-05`).
</domain>

<decisions>
## Implementation Decisions

### Keyboard Shortcuts & Themes (`UI-03`)
- **D-01:** Implement responsive in-app `egui` keyboard shortcuts (`F9` Start/Stop recording, `F10` Pause/Resume recording, `Ctrl+1..7` view navigation, `Ctrl+T` Dark/Light theme toggle, `Esc` dismiss modal/dialog, suppressed cleanly when a text input has focus) without adding `global-hotkey` or `tray-icon` crates.
- **D-02:** Support full Dark and Light theme switching (`settings.general.theme`) applied cleanly across all 7 views, status badges, and tables with zero remote assets or CDNs.

### Recording History Actions & Missing-File Handling (`HIS-02`)
- **D-03:** Upgrade **Recording History** (`src/ui/history.rs`) with search/filter, structured table (`egui_extras::TableBuilder`), and all 6 actions: `Open file`, `Open containing folder`, `Play recording`, `Compress` (pre-populating the Compression view source path and switching view + triggering FFprobe inspection), `Rename` (inline/modal validation preventing path traversal, illegal Windows filename chars, or overwriting existing files, updating both disk file and `history.json`), and `Delete` (requiring explicit confirmation modal with choice of deleting file + entry or removing entry only).
- **D-04:** Detect missing/moved files asynchronously off the UI thread (`file_exists` status on snapshot entries), surface a clear `"Missing on disk"` badge, disable `Open`/`Play`/`Compress`/`Rename` when missing, and allow `"Locate"` (via STA `rfd` picker) or `"Remove entry"`.
- **D-05:** Execute OS shell actions off the UI thread via the coordinator (`ShellExecuteW` `"open"` / `opener` for `Open file` & `Play recording`, and `explorer.exe /select,<validated_path>` via discrete args—never `cmd.exe /c` shell interpolation—for `Open containing folder`).

### Live Recording Telemetry & Settings View (`UI-01`, `UI-02`, `UI-03`)
- **D-06:** Ensure **Dashboard** and **Recording** views both display complete live telemetry: selected source, live preview + compatibility status, audio devices/meters, output format/destination, `Start`/`Pause`/`Stop` controls, elapsed timer, live/dropped FPS, captured resolution, live growing output file size (`.part.<ext>` / final bytes), and available disk space.
- **D-07:** Wire the full **Settings** view (`src/ui/settings.rs`): General (`ThemeMode` Dark/Light, language, start minimized), Output Directory (`rfd` folder picker + `GetDiskFreeSpaceExW` free space), Compression defaults (`safety_margin_percent`, default container/mode), Advanced (`preview_enabled` toggle, Open logs folder), and an in-app Keyboard Shortcuts reference card—all with zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact `HistoryStore` extension methods (`rename_entry`, `remove_entry`, `relink_path`) and `explorer.exe /select,` / `ShellExecuteW` helper module placement (`src/storage/shell.rs` or `src/storage/history.rs`).
- Exact UI layout refinements across the 7 views while keeping zero blocking logic in `egui` render functions.
</decisions>

<canonical_refs>
## Canonical References

- `prd.txt` — §3.11–3.12 (Recording History Actions & 7-View Desktop UI), §13 (AppSettings), §18 (Keyboard Shortcuts & Themes)
- `.planning/REQUIREMENTS.md` — `HIS-02`, `UI-01`, `UI-02`, `UI-03`
- `.planning/ROADMAP.md` — Phase 7 Goal & Success Criteria
- `src/storage/history.rs` — `HistoryStore`, `JsonHistoryStore`, `HistoryEntry`
- `src/recorder/mod.rs` — `RecordingTelemetry` (live FPS, dropped frames, bytes written / growing `.part` size, active path)
- `src/ui/` — `mod.rs`, `dashboard.rs`, `sources.rs`, `audio.rs`, `recording.rs`, `compression.rs`, `history.rs`, `settings.rs`
</canonical_refs>

<deferred>
## Deferred Ideas

- System-wide global hotkeys & system tray icon (`global-hotkey` / `tray-icon` — post-v1)
- GPU-assisted BGRA-to-NV12 conversion, 30+ minute soak verification, and portable ZIP / Inno Setup packaging (`REC-05`, `FND-05`, Phase 8)
</deferred>
