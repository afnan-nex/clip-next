---
phase: 04-video-recording-pipeline-crash-safe-muxing
plan: 03
subsystem: ui-and-coordinator
tags: [rust, egui, capture, recorder, coordinator, ui]
requires:
  - phase: 04-video-recording-pipeline-crash-safe-muxing
    plan: 02
    provides: RecordingSessionHandle, RecordingSessionConfig, presets, and crash recovery
provides:
  - Non-blocking RecordingFrameSlot forwarding in CaptureManagerHandle independent of preview_enabled
  - Coordinator Start/Pause/Resume/Stop/RetrySoftwareRecording lifecycle in src/app.rs
  - Full Phase 4 Recording view and compact Dashboard recording controls with zero windows imports in src/ui/*
affects: [05-wasapi-audio, 06-compression-history, 07-ui-polish]
tech-stack:
  added: []
  patterns:
    - "CaptureManagerHandle::set_recording_sink / start_with_recording_sink decouples RecordingFrameSlot from PreviewSlot::is_enabled()"
    - "MTA coordinator 200ms telemetry tick polls RecordingSessionHandle::status() and cleans up on completion"
    - "Shared UI helpers (recording_state_badge, format_elapsed_ms, render_recording_notice_banner) keep Recording and Dashboard consistent"
key-files:
  created: []
  modified:
    - src/capture/mod.rs
    - src/app.rs
    - src/ui/mod.rs
    - src/ui/recording.rs
    - src/ui/dashboard.rs
key-decisions:
  - "Added set_recording_sink and start_with_recording_sink on CaptureManagerHandle so already-running preview capture attaches without restarting WGC/DXGI, and preview-disabled recording starts CaptureManagerHandle seamlessly"
  - "Enforced MP4+AV1 UI guard in src/ui/recording.rs by hiding AV1 when MP4 is selected and resetting AV1 to H.264 when switching container to MP4"
metrics:
  duration: "~8m"
  completed_date: "2026-11-25"
  tasks: 2
  commits: 2
status: complete
---

# Phase 4 Plan 3: Recording Coordinator & Desktop UI Summary

**End-to-end wiring from `CaptureManagerHandle` -> `RecordingFrameSlot` (including preview-disabled recording and minimized `PrintWindow` frames) through `RecordingSessionHandle` in `src/app.rs` to the full Phase 4 Recording view and compact Dashboard controls with zero `windows` crate imports in `src/ui/*`.**

## Performance

- **Duration:** ~8 min
- **Tasks:** 2/2 completed
- **Files created:** 0
- **Files modified:** 5 (`src/capture/mod.rs`, `src/app.rs`, `src/ui/mod.rs`, `src/ui/recording.rs`, `src/ui/dashboard.rs`)
- **Tests:** 65 lib unit tests + 3 `ffmpeg_discovery_tests` + 4 `recording_pipeline` integration tests (**72 passed, 0 failed**)
- **Lint:** `cargo clippy --all-targets -j 1 -- -D warnings` passed with 0 warnings
- **Boundary check:** `Select-String -Path "src\ui\*.rs" -Pattern "use windows"` returned 0 matches

## Accomplishments

1. **Task 1 (`0acbac9`):** Wired `CaptureManagerHandle` -> `RecordingFrameSlot` and `RecordingSessionHandle` in `src/capture/mod.rs` and `src/app.rs`:
   - Added `CaptureManagerHandle::start_with_recording_sink` and `CaptureManagerHandle::set_recording_sink`, forwarding both live `RawCaptureFrame`s and minimized `PrintWindow` probe frames non-blockingly to `RecordingFrameSlot` even when `preview_slot.is_enabled() == false`.
   - Translated all 6 recording `UiAction` variants (`StartRecording`, `PauseRecording`, `ResumeRecording`, `StopRecording`, `RetrySoftwareRecording`, `DismissRecordingNotice`) to `CoordinatorCommand` in `src/app.rs`.
   - Managed `active_recording: Option<RecordingSessionHandle>` inside `run_coordinator_loop` with a 200ms telemetry poll tick, preview-disabled capture startup/teardown, `SetPreviewEnabled(false)` preservation during active recordings, and clean `StopRecording` / `Shutdown` finalization.
   - Added `capture::tests::recording_sink_receives_frames_independently_of_preview` and expanded `app::tests::ui_action_translates_to_coordinator_command_over_bounded_channel`.
2. **Task 2 (`2cf7256`):** Implemented Phase 4 Recording and Dashboard UI in `src/ui/{mod,recording,dashboard}.rs`:
   - Added `recording_state_badge` (all 9 states), `format_elapsed_ms` (`HH:MM:SS`), `can_start_recording`, and `render_recording_notice_banner` in `src/ui/mod.rs`.
   - Updated `src/ui/recording.rs` with Session Control bar (`Start Recording`, `Pause`/`Resume`, `Stop`, 9-state badge, elapsed timer, live encoded FPS, dropped frames, active encoder, output path), disk-space pre-check warning, crash-recovery/fallback notice banner (`Retry with Software Encoder`), and active-locked configuration selectors (MP4/MKV, H.264/H.265/AV1, 6 quality presets with custom CRF/bitrate, HW encoder preference, 15/24/30/60/custom FPS, Original/1080p/720p/custom `WxH` resolution, and `cursor_visible`).
   - Added compact Recording Control bar and notice banner to `src/ui/dashboard.rs`.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Replaced deprecated `egui::Id::new` with `ui.make_persistent_id`**
- **Found during:** Task 2 (`cargo clippy --all-targets -j 1 -- -D warnings`)
- **Issue:** `egui::Id::new` is deprecated in `egui 0.37.0`, causing `-D warnings` to fail.
- **Fix:** Switched to `ui.make_persistent_id("recording_custom_res_buf")` in `src/ui/recording.rs`.
- **Files modified:** `src/ui/recording.rs`
- **Commit:** `2cf7256`

## Self-Check: PASSED

- [x] `src/capture/mod.rs`, `src/app.rs`, `src/ui/mod.rs`, `src/ui/recording.rs`, `src/ui/dashboard.rs` exist and compile cleanly
- [x] `cargo test --all-targets -j 1` passed (72/72 tests)
- [x] `cargo clippy --all-targets -j 1 -- -D warnings` passed with 0 warnings
- [x] `Select-String -Path "src\ui\*.rs" -Pattern "use windows"` returned 0 matches
- [x] `04-03-SUMMARY.md` created
