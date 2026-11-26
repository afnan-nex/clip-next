---
phase: 06-target-size-compression-engine-recording-history-metadata
plan: 04
subsystem: ui-coordinator-compression
tags: [egui, rfd, compression, history, tokio, mta-worker]
requires:
  - phase: 06-02
    provides: build_compression_passes, start_compression_job, CompressionJobHandle, CompressionResult
  - phase: 06-03
    provides: HistoryStore, JsonHistoryStore, HistoryEntry, HistoryCompressionState
provides:
  - CompressionJobState and CompressionSnapshot DTOs in src/utils/types.rs
  - UiAction and UiCommand variants for InspectMedia, StartCompression, CancelCompression, ClearCompressionResult
  - Coordinator wiring in src/app.rs for JsonHistoryStore (recording append + compression mark_compressed) and async FFprobe/FFmpeg compression jobs
  - Interactive Compression view in src/ui/compression.rs with STA rfd picker, FFprobe summary, 4-mode controls, live bitrate/size plan, progress/cancel, and tighter-retry banner
affects: [07-ui-polish-history]
tech-stack:
  added: []
  patterns:
    - "STA UI rfd::FileDialog picking -> UiAction::InspectMedia -> MTA Tokio ffprobe/ffmpeg worker -> AppSnapshot.compression polling"
    - "Automatic JsonHistoryStore::append on Completed recording and mark_compressed on Completed compression without mutating originals"
key-files:
  created: []
  modified:
    - src/utils/types.rs
    - src/utils/mod.rs
    - src/ui/mod.rs
    - src/ui/compression.rs
    - src/app.rs
key-decisions:
  - "Persisted CompressionUiState in src/ui/mod.rs and UniversalRecorderApp so mode, target size, container/codec selection, and output folder override survive view switches."
  - "Enforced container/codec compatibility in the Compression UI before constructing CompressionRequest, while re-validating input paths, BitratePlan feasibility, and disk space on the MTA coordinator."
requirements-completed:
  - CMP-01
  - CMP-02
  - CMP-03
  - CMP-04
  - HIS-01
metrics:
  duration: "~8m"
  completed: "2026-11-26T02:14:00Z"
  status: complete
  commits: 3
  plan_head_before: 02218aa5c8f879eeece721728504982946e81591
  plan_head_after: 9bf7ca7e598c04c2f0a82f9480ccc8e04328f068
  actuals:
    tokens: 16416
    tasks: 3
    commits: 3
---

# Phase 6 Plan 4: Compression UI, Coordinator Lifecycle & History Store Wiring Summary

**Wired the tested FFprobe/FFmpeg compression engine (`CMP-01`..`CMP-04`) and `JsonHistoryStore` (`HIS-01`) into `src/app.rs` and `src/ui/compression.rs`, preserving strict STA UI / MTA worker isolation with zero `windows`/`wasapi` imports in `src/ui/*`.**

## Performance

- **Duration:** ~8m
- **Tasks:** 3 / 3 automated tasks complete (Task 4 `checkpoint:human-verify` noted below for UAT)
- **Files modified:** 5

## Accomplishments

- **Task 1 (`ec166e2`):** Extended `src/utils/types.rs`, `src/utils/mod.rs`, and `src/ui/mod.rs` with `CompressionJobState`, `CompressionSnapshot`, `AppSnapshot.compression`, `UiCommand::{InspectMedia, StartCompression, CancelCompression, ClearCompressionResult}`, and matching `UiAction` variants, verified with `send_sync_dto_bounds`.
- **Task 2 (`84d7cc5`):** Wired `JsonHistoryStore::new(paths.history_json())` into `src/app.rs` `run_coordinator_loop`: completed recordings (`poll_active_recording` and `stop_recording_session`) append `HistoryEntry` metadata atomically, and completed compressions call `history_store.mark_compressed(...)`. Added async `handle_inspect_media`, `handle_start_compression`, `poll_active_compression` (100ms tick), `CancelCompression`, and `ClearCompressionResult`.
- **Task 3 (`9bf7ca7`):** Upgraded `src/ui/compression.rs` with `CompressionUiState` (in `src/ui/mod.rs`), STA-thread `rfd::FileDialog` video & output-folder pickers, FFprobe metadata summary (duration, resolution, FPS + `[VFR]` badge, codecs, original size, audio-only/error banner), 4-mode selector (`Target Size`, `Target Quality (CRF)`, `Reduce by %`, `Custom Bitrate`), MP4/MKV/WebM container-filtered codec selectors, live `calculate_bitrate_plan` preview with feasibility & disk-space warnings, `Start Compression` / `Cancel` + progress bar, and final size verification with one-click `Re-encode with Tighter Margin` retry when `exceeded_target` is true.

## Task Commits

1. **Task 1:** `ec166e2` — `feat(06-04): extend AppSnapshot, UiCommand, and UiAction DTOs for compression`
2. **Task 2:** `84d7cc5` — `feat(06-04): wire JsonHistoryStore and async compression lifecycle into coordinator`
3. **Task 3:** `9bf7ca7` — `feat(06-04): upgrade Compression view with rfd picker, 4 modes, live estimate, progress, and tighter-retry UI`

## Deviations from Plan

None - automated tasks executed as planned.

## Pending Manual Verification (Task 4 UAT)

Task 4 (`checkpoint:human-verify`) remains for interactive desktop UAT:
1. Launch `C:\Users\Admin\.cargo\bin\cargo.exe run`.
2. Open **Compression**, click `Browse Video...`, pick a recorded MP4/MKV file, and confirm FFprobe metadata renders without UI freeze.
3. Switch across all 4 compression modes (`Target Size`, `Target Quality (CRF)`, `Reduce by %`, `Custom Bitrate`) and verify live estimated size/bitrate and warnings update immediately.
4. Run a compression job, observe progress bar + completion size verification, confirm the original file is untouched, and verify `config/history.json` links the compressed output cleanly.

## Self-Check: PASSED

- `Select-String -Path "src\ui\*.rs" -Pattern "use (windows|wasapi)"`: 0 matches.
- `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1`: 121 passed, 0 failed (108 lib unit tests, 5 `compression_pipeline`, 3 `ffmpeg_discovery_tests`, 5 `recording_pipeline`).
- `C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`: 0 warnings, exit code 0.
- All 3 task commits (`ec166e2`, `84d7cc5`, `9bf7ca7`) are ancestors of `HEAD`.
