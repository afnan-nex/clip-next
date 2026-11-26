---
phase: 07-complete-native-ui-shortcuts-user-workflows
plan: 02
subsystem: coordinator-and-shortcuts
tags: [shortcuts, history-coordinator, shell-actions, disk-telemetry, egui]
dependency_graph:
  requires:
    - 07-01 (HistoryStore extensions, src/storage/shell.rs, RecordingTelemetry fields)
  provides:
    - HistoryEntryStatus & AppSnapshot.history_entries (off-UI-thread file_exists)
    - HistoryFilter, HistoryUiState, and History/Shell/Logs UiAction & UiCommand variants
    - egui_wants_keyboard_input()-guarded keyboard shortcuts (F9, F10, Ctrl+1..7, Ctrl+T, Esc)
    - MTA coordinator handlers for History CRUD, Win32 shell open/reveal, OpenLogsFolder, and live disk refresh
  affects:
    - src/ui/history.rs (Phase 7 Wave 3 History view)
    - src/ui/settings.rs (Phase 7 Wave 3 Settings & OpenLogsFolder)
    - src/ui/dashboard.rs & src/ui/recording.rs (Phase 7 Wave 3 live disk & telemetry)
tech_stack:
  added: []
  patterns:
    - Pure ShortcutInput / dispatch_shortcut_intent helper decoupled from egui::Context for unit testing
    - Non-blocking spawn_blocking coordinator handlers for shell_open_path, shell_reveal_in_explorer, and HistoryStore mutations
    - Periodic 1s (5x 200ms tick) disk space refresh during active recording
key_files:
  created: []
  modified:
    - src/utils/types.rs
    - src/utils/mod.rs
    - src/ui/mod.rs
    - src/app.rs
decisions:
  - "Used egui 0.37.0 Context::egui_wants_keyboard_input() to guard F9/F10/Ctrl+1..7/Ctrl+T while allowing Esc to dismiss open modals and notices."
  - "Re-exported HistoryEntryStatus from src/utils/mod.rs and passed history_ui into render_active_view with a temporary let _ = history_ui; on the RecordingHistory arm so Wave 2 compiles cleanly without touching src/ui/history.rs."
metrics:
  duration: 5m
  completed_date: 2026-11-26
  status: complete
  actuals:
    tokens: 9500
    tasks: 2
    commits: 2
plan_head_before: e07bd0e4bafeb3431aaee9c2926ae141390d2240
plan_head_after: f8cbccb01fde98d8c3fafdbed9d462de29da7ed9
---

# Phase 7 Plan 02: Coordinator, History/Shell Wiring & Shortcuts Summary

Extended `AppSnapshot`, `UiCommand`, `UiAction`, and `HistoryUiState`, and wired `egui_wants_keyboard_input()`-guarded in-app keyboard shortcuts (`F9`, `F10`, `Ctrl+1..7`, `Ctrl+T`, `Esc`), off-UI-thread History/Shell/Logs coordinator handlers, async `file_exists` snapshot hydration, and periodic live disk-space refresh during active recording.

## Tasks Completed

1. **Task 1 (`auto`): Extend `AppSnapshot`, `UiCommand`, `UiAction`, and `HistoryUiState`** — `bfbd1f9`
   - Added `HistoryEntryStatus { entry, file_exists }` and `AppSnapshot.history_entries` in `src/utils/types.rs` (re-exported in `src/utils/mod.rs`).
   - Added `RefreshHistory`, `OpenHistoryFile`, `OpenHistoryFolder`, `PlayHistoryFile`, `RenameHistoryEntry`, `DeleteHistoryEntry`, `RelinkHistoryEntry`, and `OpenLogsFolder` to `UiCommand` and `UiAction` (`CompressHistoryEntry` on `UiAction`).
   - Added `HistoryFilter` and `HistoryUiState` in `src/ui/mod.rs` and updated `render_active_view` to accept `history_ui: &mut HistoryUiState`.

2. **Task 2 (`auto`, `tdd="true"`): Wire keyboard shortcuts, History/Shell/Logs coordinator handlers, and live disk-space refresh in `src/app.rs`** — `f8cbccb`
   - Implemented pure `ShortcutInput` / `dispatch_shortcut_intent` and `handle_keyboard_shortcuts` in `src/app.rs` (`F9` Start/Stop, `F10` Pause/Resume, `Ctrl+1..7` views, `Ctrl+T` theme toggle + `SaveSettings`, `Esc` modal/notice dismiss even when text input has focus).
   - Wired `CompressHistoryEntry` to switch to `NavView::Compression`, clear `output_dir_override`, and dispatch `UiCommand::InspectMedia`.
   - Added `refresh_history_snapshot` (newest-first sort + off-UI-thread `file_exists` check) called on startup, recording completion/stop, compression completion, and History mutations.
   - Wired `OpenHistoryFile`, `PlayHistoryFile`, `OpenHistoryFolder`, `OpenLogsFolder`, `RenameHistoryEntry`, `DeleteHistoryEntry`, and `RelinkHistoryEntry` via `tokio::task::spawn_blocking` on the MTA coordinator.
   - Added 5-tick (~1s) periodic `run_disk_validation` inside `poll_active_recording`.
   - Added 5 unit tests in `app::tests` (8 total tests passing).

## Verification Results

- `cargo test --lib app::tests` — 8 passed, 0 failed
- `cargo check --all-targets -j 1` — passed with 0 errors
- `cargo clippy --all-targets -j 1 -- -D warnings` — passed with 0 warnings

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Re-exported `HistoryEntryStatus` in `src/utils/mod.rs` and added `egui_wants_keyboard_input()`**
- **Found during:** Tasks 1 and 2
- **Issue:** `src/utils/mod.rs` explicitly re-exports `types` symbols, and `egui 0.37.0` names the text-focus check `egui_wants_keyboard_input()` rather than `wants_keyboard_input()`.
- **Fix:** Added `HistoryEntryStatus` to `src/utils/mod.rs` and used `ctx.egui_wants_keyboard_input()` in `read_shortcut_input`.
- **Files modified:** `src/utils/mod.rs`, `src/app.rs`
- **Commits:** `bfbd1f9`, `f8cbccb`

## Self-Check: PASSED

- Modified files verified on disk (`src/utils/types.rs`, `src/utils/mod.rs`, `src/ui/mod.rs`, `src/app.rs`).
- Commits `bfbd1f9` and `f8cbccb` verified in git history.
