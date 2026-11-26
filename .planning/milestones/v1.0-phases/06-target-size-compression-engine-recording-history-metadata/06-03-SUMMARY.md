---
phase: 06-target-size-compression-engine-recording-history-metadata
plan: 03
subsystem: storage
tags: [rust, serde, json, history, atomic-io]
requires: []
provides:
  - "AppPaths::history_json() resolving to config_dir/history.json"
  - "HistoryStore trait (load_all, append, mark_compressed)"
  - "HistoryEntry and HistoryCompressionState DTOs"
  - "Mutex-serialized atomic JsonHistoryStore with corrupt backup recovery"
affects:
  - "Phase 6 compression job completion history linking"
  - "Phase 7 Recording History UI"
tech-stack:
  added: []
  patterns:
    - "Atomic temp-file (.tmp.<pid>.<seq>) + sync_all + 3-retry rename persistence"
    - "Corrupt JSON quarantine to history.corrupt.<YYYYMMDD-HHMMSS>.json"
key-files:
  created:
    - src/storage/history.rs
  modified:
    - src/storage/paths.rs
    - src/storage/mod.rs
key-decisions:
  - "Serialize JsonHistoryStore read-modify-write cycles behind an internal std::sync::Mutex<()> and use atomic sibling temp-file + sync_all + 3-retry rename."
  - "Match source_path case-insensitively on Windows in mark_compressed while preserving all original HistoryEntry fields and inserting a standalone compressed entry if no prior record exists."
patterns-established:
  - "HistoryStore trait boundary decouples callers from JSON vs future SQLite backend."
requirements-completed:
  - HIS-01
duration: 2m
completed: 2026-11-25
status: complete
actuals:
  tokens: 8580
  tasks: 2
  commits: 2
plan_head_before: f0f9691cacca1cc53225184e960098e168e436bf
plan_head_after: 41c442fbd81ec3b99442b515cef25a4790baafc4
---

# Phase 06 Plan 03: Recording History Metadata Store Summary

**SQLite-ready `HistoryStore` trait and atomic `JsonHistoryStore` persisted at `AppPaths::history_json()` with corrupt JSON quarantine recovery.**

## Performance

- **Duration:** 2 min
- **Started:** 2026-11-25T20:59:45Z
- **Completed:** 2026-11-25T21:01:45Z
- **Tasks:** 2
- **Files modified:** 3

## Accomplishments

- Added `AppPaths::history_json()` in `src/storage/paths.rs` returning `config_dir.join("history.json")` in both Portable and LocalAppData modes.
- Implemented `HistoryStore` trait, `HistoryEntry`, `HistoryCompressionState`, and `JsonHistoryStore` in `src/storage/history.rs` with `Mutex`-serialized read-modify-write cycles, sibling `.tmp.<pid>.<seq>` + `sync_all()` + 3-retry `fs::rename`, and `history.corrupt.<YYYYMMDD-HHMMSS>.json` quarantine recovery.
- Re-exported `HistoryCompressionState`, `HistoryEntry`, `HistoryStore`, and `JsonHistoryStore` from `src/storage/mod.rs`.

## Task Commits

Each task was committed atomically:

1. **Task 1: Implement HistoryStore trait, HistoryEntry DTO, and atomic JsonHistoryStore** - `b4f39dc` (feat)
2. **Task 2: Re-export history types from storage module** - `41c442f` (feat)

## Files Created/Modified

- `src/storage/history.rs` - `HistoryStore` trait, `HistoryEntry`, `HistoryCompressionState`, `JsonHistoryStore`, and 4 unit tests.
- `src/storage/paths.rs` - Added `AppPaths::history_json()`.
- `src/storage/mod.rs` - Exported `pub mod history;` and re-exported `HistoryCompressionState`, `HistoryEntry`, `HistoryStore`, `JsonHistoryStore`.

## Decisions Made

- Used `#[serde(tag = "status", rename_all = "snake_case")]` on `HistoryCompressionState` and `#[serde(default)]` on `HistoryEntry` for forward-compatible JSON persistence.
- On `mark_compressed`, matched existing entries by `file_path` (case-insensitive on Windows) from most recent to oldest, updating only `compression` without mutating or deleting original metadata, or appending a standalone compressed entry if the source was not previously recorded.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- `HistoryStore` and `JsonHistoryStore` are ready for Phase 6 compression job completion wiring and Phase 7 Recording History UI.

## Self-Check: PASSED

- `src/storage/history.rs`: FOUND
- `src/storage/paths.rs`: FOUND
- `src/storage/mod.rs`: FOUND
- Commit `b4f39dc`: FOUND
- Commit `41c442f`: FOUND
- `cargo test --lib storage::history`: 4 passed, 0 failed
- `cargo clippy --all-targets -j 1 -- -D warnings`: 0 warnings
