---
phase: 07-complete-native-ui-shortcuts-user-workflows
plan: 01
subsystem: storage-and-telemetry
tags: [win32-shell, history-store, recording-telemetry, security-validation]
dependency_graph:
  requires: []
  provides:
    - src/storage/shell.rs (validate_safe_filename, shell_open_path, shell_reveal_in_explorer)
    - HistoryStore::{rename_entry, remove_entry, relink_path}
    - RecordingTelemetry::{width, height, file_size_bytes}
  affects:
    - src/app.rs (Phase 7 Wave 2 coordinator wiring)
    - src/ui/history.rs (Phase 7 Wave 2 history actions)
    - src/ui/dashboard.rs & src/ui/recording.rs (Phase 7 Wave 2 telemetry display)
tech_stack:
  added: []
  patterns:
    - Win32 ShellExecuteW("open") and discrete-arg explorer.exe /select,<path> off UI thread
    - Atomic JSON persistence with pre-rename existence and filename safety checks
    - Non-UI .part metadata polling for live encoded file size
key_files:
  created:
    - src/storage/shell.rs
  modified:
    - src/storage/mod.rs
    - src/storage/history.rs
    - src/recorder/state.rs
    - src/recorder/mod.rs
decisions:
  - "Isolated Win32 ShellExecuteW and explorer.exe /select, helpers in src/storage/shell.rs so src/ui/* keeps zero windows crate imports."
  - "Polled std::fs::metadata(&paths.part_path) on the 50ms session tick for file_size_bytes rather than overloading raw pipe bytes_written."
metrics:
  duration: 3m
  completed_date: 2026-11-26
status: complete
actuals:
  tokens: 4200
  tasks: 2
  commits: 2
plan_head_before: e5327aa8461c47f806fde8145780e9739fc25786
plan_head_after: fdedce11839404dcca8464ed4def22d8bfc98046
---

# Phase 7 Plan 01: Backend Storage, Shell & Telemetry Foundations Summary

Safe Win32 shell/Explorer helpers (`src/storage/shell.rs`), atomic `HistoryStore` `rename_entry`/`remove_entry`/`relink_path` operations (`src/storage/history.rs`), and live `.part` `file_size_bytes` + captured `width`/`height` telemetry (`src/recorder/state.rs`, `src/recorder/mod.rs`).

## Tasks Completed

1. **Task 1 (`tracer`): `src/storage/shell.rs` + `src/storage/mod.rs`** — `62e38db`
   - Implemented `validate_safe_filename` rejecting empty names, path traversal (`..`, `/`, `\`, `:`), illegal Windows characters, trailing dots/spaces, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`, `LPT1..9`).
   - Implemented `shell_open_path` using `ShellExecuteW` (`"open"`) and `shell_reveal_in_explorer` using discrete-arg `explorer.exe /select,<path>`, both verifying `path.exists()` before launching.
   - Re-exported `shell_open_path`, `shell_reveal_in_explorer`, and `validate_safe_filename` from `src/storage/mod.rs`.
   - Added 5 unit tests in `storage::shell::tests` (all passing).

2. **Task 2 (`auto`, `tdd="true"`): `HistoryStore` extensions & `RecordingTelemetry` fields** — `fdedce1`
   - Added `rename_entry`, `remove_entry`, and `relink_path` to `HistoryStore` and implemented them on `JsonHistoryStore` under `write_lock` with atomic `history.json` writes and no-overwrite collision checks.
   - Added `width: u32`, `height: u32`, and `file_size_bytes: u64` to `RecordingTelemetry`.
   - Updated `RecordingSessionHandle` to initialize `width`/`height` from `out_w`/`out_h` and poll `std::fs::metadata(&paths.part_path)` on the 50ms tick (plus finalization and recovery size updates).
   - Added unit tests in `storage::history::tests` (3 new tests, 7 total) and `recorder::state::tests` (1 new test, 4 total).

## Verification Results

- `cargo test --lib storage` — 19 passed, 0 failed
- `cargo test --lib recorder::state::tests` — 4 passed, 0 failed
- `cargo clippy --all-targets -j 1 -- -D warnings` — 0 warnings, 0 errors

## Deviations from Plan

None - plan executed as written.

## Self-Check: PASSED

- Created/modified files verified on disk (`src/storage/shell.rs`, `src/storage/mod.rs`, `src/storage/history.rs`, `src/recorder/state.rs`, `src/recorder/mod.rs`).
- Commits `62e38db` and `fdedce1` verified in git history.
