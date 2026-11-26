# Phase 7 Discussion Log

**Date:** 2026-11-26
**Phase:** 7 — Complete Native UI, Shortcuts & User Workflows
**Requirements:** HIS-02, UI-01, UI-02, UI-03

## Decisions Recorded

1. **Keyboard Shortcuts (`UI-03`):**
   - Selected: In-app `egui` keyboard shortcuts (`F9` Start/Stop, `F10` Pause/Resume, `Ctrl+1..7` views, `Ctrl+T` Dark/Light theme, `Esc` close modal) without adding `global-hotkey` or `tray-icon` crates (`D-01`).
2. **Recording History Missing Files & Delete (`HIS-02`):**
   - Selected: Mark missing/moved files with `"Missing on disk"` badge, disable Open/Play/Compress/Rename while allowing `"Locate"` or `"Remove entry"`, and require explicit confirmation modal before Delete (`D-03`, `D-04`).
3. **Shell Actions (`HIS-02`):**
   - Selected: Run shell actions off the UI thread via coordinator (`ShellExecuteW` / `opener` for Open/Play and `explorer.exe /select,<validated_path>` without `cmd.exe` interpolation) (`D-05`).
4. **Settings & Live Telemetry Scope (`UI-01`, `UI-02`, `UI-03`):**
   - Selected: Wire full **Settings** view + complete **Dashboard**/**Recording** live telemetry (growing file size, live/dropped FPS, resolution, disk space, elapsed timer) (`D-06`, `D-07`).
