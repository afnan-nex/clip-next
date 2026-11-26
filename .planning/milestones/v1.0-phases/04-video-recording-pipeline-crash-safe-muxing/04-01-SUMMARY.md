---
phase: 04-video-recording-pipeline-crash-safe-muxing
plan: 01
subsystem: recorder
tags: [rust, tokio, named-pipe, qpc, cfr, ffmpeg, bgra, bt709]
requires:
  - phase: 01-foundation-storage-ffmpeg-discovery
    provides: AppPaths bundled ffmpeg/ffprobe resolution and AppSettings persistence
  - phase: 03-live-capture-preview-window-recovery
    provides: RawCaptureFrame and QpcClock monotonic HNS timing
provides:
  - 9-state RecordingState lifecycle machine with transition validation and RecordingTelemetry
  - QpcCfrPacer with Pause/Resume QPC offset tracking, even-dimension scaling, and RecordingFrameSlot
  - Overlapped NamedPipeVideoWriter feeding bundled ffmpeg.exe with concurrent stdout/stderr draining and pipe-EOF stop
  - Extended AppSnapshot, UiCommand, and backward-compatible RecordingSettings DTOs
affects: [04-02, 04-03, 05-wasapi-audio]
tech-stack:
  added: []
  patterns:
    - "Capacity-1 RecordingFrameSlot -> QpcCfrPacer -> BoundedPipeQueue drop-oldest -> NamedPipeServer"
    - "tokio::select! racing NamedPipeServer::connect() against child.wait() and 5s startup timeout"
    - "Direct Command::args invocation with CREATE_NO_WINDOW and BT.709 color tags"
key-files:
  created:
    - src/recorder/mod.rs
    - src/recorder/state.rs
    - src/recorder/pacer.rs
    - src/recorder/pipe_writer.rs
    - tests/recording_pipeline.rs
  modified:
    - src/lib.rs
    - src/storage/paths.rs
    - src/utils/types.rs
    - src/utils/mod.rs
    - src/storage/config.rs
    - src/app.rs
key-decisions:
  - "Defined RecordingState, QualityPreset, and RecordingTelemetry in src/recorder/state.rs (zero windows types) and re-exported in src/utils/types.rs and src/utils/mod.rs"
  - "Used std::sync::Mutex<VecDeque<Vec<u8>>> + tokio::sync::Notify for BoundedPipeQueue (capacity clamped 2..=16) so pacer push_drop_oldest is non-blocking"
  - "Extended is_cargo_target_dir in src/storage/paths.rs to recognize Cargo's target/.../out/ integration test binary directory"
metrics:
  duration: "~8m"
  completed_date: "2026-11-25"
  tasks: 2
  commits: 3
status: complete
---

# Phase 4 Plan 1: Video Recording Pipeline Tracer Summary

**9-state recording lifecycle, monotonic QPC CFR pacer with Pause/Resume offset tracking, overlapped Windows named-pipe video writer (`\\.\pipe\ur_video_<pid>_<seq>`) verified end-to-end against bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe`, and extended DTOs/settings.**

## Performance

- **Duration:** ~8 min
- **Tasks:** 2/2 completed
- **Files created:** 5
- **Files modified:** 6
- **Tests:** 58 unit tests + 3 `ffmpeg_discovery_tests` + 1 `recording_pipeline` integration test (62 passed, 0 failed)
- **Lint:** `cargo clippy --all-targets -j 1 -- -D warnings` passed with 0 warnings

## Accomplishments

1. **Task 1 (`7f9dcad`):** Implemented `src/recorder/{mod,state,pacer,pipe_writer}.rs` and `tests/recording_pipeline.rs`:
   - `RecordingState` (all 9 states: `Idle`, `Initializing`, `Recording`, `Paused`, `Stopping`, `Finalizing`, `Completed`, `Failed`, `Recovering`) with `label()`, `is_active()`, and `can_transition_to()` / `transition_to()`.
   - `QualityPreset` (`VeryLow`, `Low`, `Balanced`, `High`, `VeryHigh`, `Custom`) and `RecordingTelemetry`.
   - `QpcCfrPacer`, `RecordingFrameSlot` (capacity-1), `validate_fps` (`1..=120`), `compute_target_dimensions` (aspect-ratio-preserving even dimensions), and `normalize_bgra_frame` (mid-recording resize center-crop/pad).
   - `NamedPipeVideoWriter` using `tokio::net::windows::named_pipe::ServerOptions` (`first_pipe_instance(true)`, `access_outbound(true)`, `access_inbound(false)`), `CREATE_NO_WINDOW`, `-progress pipe:1 -nostats`, BT.709 tags, concurrent `stdout`/`stderr` reader tasks, 5s connect race against `child.wait()`, and clean pipe-EOF stop with 15s grace timeout.
   - Verified end-to-end with bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` in `tests/recording_pipeline.rs`.
2. **Task 2 (`a655af1`):** Extended `src/utils/types.rs` (`AppSnapshot` recording telemetry/recovery fields + `UiCommand` recording variants + `Send + Sync` bounds), `src/storage/config.rs` (`quality_preset`, `custom_crf`, `custom_bitrate_kbps` with `#[serde(default)]`), and `src/app.rs` (`initial_snapshot` and `UiCommand` stubs for Wave 2).

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Cargo `out/` directory recognition in `AppPaths::resolve()`**
- **Found during:** Task 1 (`tests/recording_pipeline.rs` execution)
- **Issue:** Integration test executables under Cargo's `target/debug/build/universal-recorder/<hash>/out/` were not matched by `is_cargo_target_dir()`, causing `AppPaths::resolve()` to fail finding `bin/ffmpeg.exe`.
- **Fix:** Added `|| n.eq_ignore_ascii_case("out")` to `is_cargo_target_dir()` in `src/storage/paths.rs`.
- **Files modified:** `src/storage/paths.rs`
- **Commit:** `7f9dcad`

**2. [Rule 1 - Bug] Scratch buffer zeroing in `normalize_bgra_frame`**
- **Found during:** Task 1 (`recorder::pacer::tests::normalize_bgra_frame_handles_resize_pad_and_crop`)
- **Issue:** `Vec::resize` preserved old bytes in the reused scratch prefix when growing from `2x2` to `4x4`.
- **Fix:** Switched to `scratch.clear(); scratch.resize(target_bytes, 0);`.
- **Files modified:** `src/recorder/pacer.rs`
- **Commit:** `7f9dcad`

## Self-Check: PASSED

- [x] `src/recorder/{mod,state,pacer,pipe_writer}.rs` and `tests/recording_pipeline.rs` exist and compile cleanly
- [x] `cargo clippy --all-targets -j 1 -- -D warnings` passed
- [x] `cargo test --all-targets -j 1` passed (62/62 tests)
- [x] `04-01-SUMMARY.md` created

## Notes for Wave 2

- `src/app.rs` currently handles `StartRecording | PauseRecording | ResumeRecording | StopRecording | RetrySoftwareRecording` with a debug trace stub; Wave 2 (`04-02` / `04-03`) should replace this with `RecordingSessionHandle` orchestration, `presets.rs`, `recovery.rs`, and `CaptureManagerHandle` frame-sink wiring.
