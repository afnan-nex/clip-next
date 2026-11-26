---
phase: 07-complete-native-ui-shortcuts-user-workflows
plan: 03
subsystem: native-ui-views
tags: [egui, egui_extras, history, settings, dashboard, recording, ui]
dependency_graph:
  requires:
    - 07-02 (AppSnapshot.history_entries, HistoryUiState, History/Shell/Logs UiAction & coordinator)
  provides:
    - Complete Recording History view with TableBuilder, search/filter, 6 actions, modals, and missing-file relink/remove
    - Complete Settings view covering General, Output Dir, Compression defaults, Advanced/Logs, and Keyboard Shortcuts card
    - Complete live telemetry on Dashboard and Recording views (live/dropped FPS, captured resolution, growing .part file size, format/destination, disk space)
  affects:
    - Phase 8 Verification & Polish (all 7 desktop views complete)
tech_stack:
  added: []
  patterns:
    - Pure presentation views in src/ui/* emitting UiAction intents with zero windows/wasapi imports and zero direct std::fs calls
    - STA rfd::FileDialog invocation strictly on UI thread for Output Directory browse and Missing History Entry relink
    - egui::Id::unique(...) for modal egui::Window IDs (egui 0.37.0 deprecation compliance)
key_files:
  created: []
  modified:
    - src/ui/mod.rs
    - src/ui/history.rs
    - src/ui/settings.rs
    - src/ui/dashboard.rs
    - src/ui/recording.rs
decisions:
  - "Used egui::Id::unique(...) for Rename and Delete egui::Window modals to satisfy egui 0.37.0 deprecation lints under clippy -D warnings."
metrics:
  duration: 4m
  completed_date: 2026-11-26
  status: complete
  actuals:
    tokens: 9200
    tasks: 2
    commits: 2
plan_head_before: 70b532c25699acccbab3c4f2e4db47fc64cbf2ae
plan_head_after: 8b0638914e10f180a66a2db2e96aaa015251f963
---

# Phase 7 Plan 03: Recording History, Complete Settings & Live Telemetry Summary

Implemented the complete Recording History view (`src/ui/history.rs`), expanded Settings (`src/ui/settings.rs`), and added live telemetry (resolution, growing `.part` file size, dropped frames, format/destination, available disk space) to Dashboard (`src/ui/dashboard.rs`) and Recording (`src/ui/recording.rs`), passing all 136 tests and `clippy -- -D warnings`.

## Tasks Completed

1. **Task 1 (`auto`): Build complete Recording History view (`src/ui/history.rs`) and wire `history_ui` in `src/ui/mod.rs`** — `dfc8bc1`
   - Wired `history::render(ui, snapshot, history_ui)` in `src/ui/mod.rs`.
   - Implemented in-memory search (`filename`, `format`, `encoder`) and `HistoryFilter` (`All`, `Compressed`, `Not Compressed`, `Missing`) + `"Refresh"` button (`UiAction::RefreshHistory`).
   - Rendered `egui_extras::TableBuilder` with columns for File (with `"[Missing on disk]"` badge when `!item.file_exists`), Recorded, Duration, Resolution / FPS, Size, Status (`Compressed (-X%)` / `Not Compressed`), and Actions.
   - Implemented all 6 actions (`Open`, `Folder`, `Play`, `Compress`, `Rename` modal, `Delete` confirmation modal separating `"Delete File & Entry"` vs `"Remove Entry Only"`) and missing-file recovery (`Locate...` via STA `rfd::FileDialog` -> `UiAction::RelinkHistoryEntry` and `Remove` -> `UiAction::DeleteHistoryEntry { delete_file: false }`).

2. **Task 2 (`auto`): Complete Settings view (`src/ui/settings.rs`) and live telemetry on Dashboard & Recording (`src/ui/dashboard.rs`, `src/ui/recording.rs`)** — `8b06389`
   - Expanded `src/ui/settings.rs` with General (`ThemeMode`, `language`, `start_minimized`), Compression Defaults (`default_mode`, `target_size`, `target_unit`, `audio_bitrate`, `safety_margin_percent`), Advanced & Diagnostics (`preview_enabled` emitting `SetPreviewEnabled` + `SaveSettings`, `hardware_encoding`, `"Open Logs Folder"` emitting `OpenLogsFolder`), and Keyboard Shortcuts Reference Card (`F9`, `F10`, `Ctrl+1..7`, `Ctrl+T`, `Esc`).
   - Updated `src/ui/dashboard.rs` and `src/ui/recording.rs` to display live/dropped FPS, captured resolution (`width x height`), live growing `.part` `file_size_bytes`, output format/codec & destination, and available disk space from `snapshot.disk_status`.

## Verification Results

- `Select-String -Path "src\ui\*.rs" -Pattern "use (windows|wasapi)"` — 0 matches.
- `cargo test --all-targets -j 1` — 136 passed, 0 failed (`lib`: 123, `main`: 0, `compression_pipeline`: 5, `ffmpeg_discovery_tests`: 3, `recording_pipeline`: 5).
- `cargo clippy --all-targets -j 1 -- -D warnings` — passed with 0 warnings and 0 errors.

## Deviations from Plan

None - plan executed as written (using `egui::Id::unique` for modal window IDs in `egui 0.37.0`).

## Self-Check: PASSED

- Modified files verified on disk (`src/ui/mod.rs`, `src/ui/history.rs`, `src/ui/settings.rs`, `src/ui/dashboard.rs`, `src/ui/recording.rs`).
- Commits `dfc8bc1` and `8b06389` verified in git history.
