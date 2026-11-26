---
phase: 04-video-recording-pipeline-crash-safe-muxing
plan: 02
subsystem: recorder
tags: [rust, ffmpeg, mp4, mkv, presets, hw-fallback, recovery, atomic-rename]
requires:
  - phase: 04-video-recording-pipeline-crash-safe-muxing
    plan: 01
    provides: RecordingState (9 states), QpcCfrPacer, RecordingFrameSlot, NamedPipeVideoWriter
  - phase: 01-foundation-storage-ffmpeg-discovery
    provides: DiscoveryReport, EncoderStatus, AppPaths, validate_output_directory
provides:
  - ContainerFormat (Mp4/Mkv), VideoCodec (H264/H265/Av1), 6-tier QualityPreset FFmpeg arg builder & HW->SW fallback chain
  - Non-overwriting unique filename allocation, .part.<ext> atomic rename, and -err_detect ignore_err -c copy crash recovery
  - RecordingSessionHandle orchestrating full 9-state recording, pause/resume QPC continuity, startup HW->SW fallback, and crash recovery
affects: [04-03, 05-wasapi-audio]
tech-stack:
  added: []
  patterns:
    - "Pre-frame and first-frame startup HW->SW encoder fallback in RecordingSessionHandle"
    - "Same-directory .part.<ext> write -> finalize_atomic_rename on Completed; Recovering -> -c copy on unexpected exit"
key-files:
  created:
    - src/recorder/presets.rs
    - src/recorder/recovery.rs
  modified:
    - src/recorder/mod.rs
    - src/recorder/pipe_writer.rs
    - tests/recording_pipeline.rs
key-decisions:
  - "Handled FFmpeg rawvideo startup encoder failures both pre-connect/post-connect (120ms health check) and on first-frame init (out_time_us == 0 in run_session_loop) because FFmpeg probes input frames before opening the output encoder"
  - "Exposed NamedPipeVideoWriter::ffmpeg_pid() and RecordingSessionHandle::ffmpeg_pid() for diagnostics and crash-recovery integration testing"
metrics:
  duration: "~7m"
  completed_date: "2026-11-25"
  tasks: 3
  commits: 3
status: complete
---

# Phase 4 Plan 2: Presets, Crash-Safe Muxing & Session Orchestration Summary

**MP4/MKV 6-preset FFmpeg argument builder with HW->SW fallback (`presets.rs`), non-overwriting `.part.<ext>` atomic rename and `-c copy` crash recovery (`recovery.rs`), and full `RecordingSessionHandle` orchestration (`recorder/mod.rs`) verified against bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe`.**

## Performance

- **Duration:** ~7 min
- **Tasks:** 3/3 completed
- **Files created:** 2 (`src/recorder/presets.rs`, `src/recorder/recovery.rs`)
- **Files modified:** 3 (`src/recorder/mod.rs`, `src/recorder/pipe_writer.rs`, `tests/recording_pipeline.rs`)
- **Tests:** 64 unit tests (13 in `recorder::*`) + 3 `ffmpeg_discovery_tests` + 4 `recording_pipeline` integration tests (**71 passed, 0 failed**)
- **Lint:** `cargo clippy --all-targets -j 1 -- -D warnings` passed with 0 warnings

## Accomplishments

1. **Task 1 (`a279471`):** Implemented `src/recorder/presets.rs`:
   - `ContainerFormat` (`Mp4`, `Mkv`), `VideoCodec` (`H264`, `H265`, `Av1`), `validate_container_codec` (rejecting MP4+AV1), and `resolve_encoder_chain` ordered by `hardware_encoding` (`"auto"`, `"nvenc"`, `"qsv"`, `"amf"`, `"software"`) with software fallback (`libx264`/`libx265`/`libaom-av1`) always at the tail.
   - `build_ffmpeg_output_args` and `build_ffmpeg_recording_args` generating discrete FFmpeg arguments across all 6 `QualityPreset` tiers (`VeryLow`..`VeryHigh` + `Custom` clamped CRF `1..=51` or bitrate), explicit BT.709 color metadata, `-g <fps * 2>`, optional Lanczos scaling, `av1_amf` valid preset mapping (`quality`/`high_quality`), and crash-safe muxer flags (`+frag_keyframe+empty_moov+default_base_moof` / `matroska`).
2. **Task 2 (`f90a6fa`):** Implemented `src/recorder/recovery.rs`:
   - `allocate_unique_recording_paths` and `allocate_unique_recording_paths_with_stem` generating non-overwriting `Recording_YYYY-MM-DD_HH-MM-SS[_N].<ext>` and sibling `.part.<ext>` paths.
   - `finalize_atomic_rename` checking destination existence before `std::fs::rename` so existing recordings are never overwritten.
   - Async `recover_partial_recording` running `ffmpeg.exe -hide_banner -y -err_detect ignore_err -i <part> -c copy <recovered>` with `CREATE_NO_WINDOW` and 30s timeout, preserving `.part.<ext>` on failure and logging structured diagnostics.
3. **Task 3 (`6a0932f`):** Wired `RecordingSessionHandle` in `src/recorder/mod.rs` and expanded `tests/recording_pipeline.rs`:
   - Orchestrates storage pre-check, unique `.part.<ext>` allocation, `ur-pacer` thread, `NamedPipeVideoWriter`, 9-state lifecycle transitions, startup HW->SW fallback (both pre-frame and first-frame init), Pause/Resume QPC offset continuity, atomic finalization, and mid-recording `Recovering` flow with `can_retry_software` flag.
   - Added 3 real bundled-FFmpeg integration tests in `tests/recording_pipeline.rs` covering MKV Pause/Resume, bogus HW encoder -> `libx264` fallback, and mid-stream `taskkill` -> MKV recovery verified via `ffprobe.exe`.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] First-frame FFmpeg encoder init failure handling**
- **Found during:** Task 3 (`startup_hw_encoder_failure_falls_back_to_software_libx264`)
- **Issue:** When reading `-f rawvideo` from a named pipe, `ffmpeg.exe` opens the pipe and blocks waiting for the first frame before validating `-c:v <encoder>`, so `NamedPipeVideoWriter::start` returned `Ok` before FFmpeg rejected `bogus_nvenc`.
- **Fix:** Added a 120ms post-connect health check in `NamedPipeVideoWriter::start` AND added automatic fallback re-launch in `run_session_loop` when FFmpeg exits during encoder init (`progress.out_time_us == 0`) with remaining fallback encoders.
- **Files modified:** `src/recorder/pipe_writer.rs`, `src/recorder/mod.rs`
- **Commit:** `6a0932f`

## Self-Check: PASSED

- [x] `src/recorder/{presets,recovery,mod,pipe_writer}.rs` and `tests/recording_pipeline.rs` exist and compile cleanly
- [x] `cargo clippy --all-targets -j 1 -- -D warnings` passed with 0 warnings
- [x] `cargo test --all-targets -j 1` passed (71/71 tests)
- [x] `04-02-SUMMARY.md` created

## Notes for Wave 3

- `RecordingSessionHandle::start(RecordingSessionConfig)` is ready to be wired into `src/app.rs` (`StartRecording`, `PauseRecording`, `ResumeRecording`, `StopRecording`, `RetrySoftwareRecording`) alongside `CaptureManagerHandle` frame-sink attachment (`handle.frame_slot()`).
- Remember Pitfall 1 from `04-RESEARCH.md`: on `StartRecording`, ensure `CaptureManagerHandle` is active even if `preview_enabled == false`, and detach the recording frame slot on `Completed`/`Failed`.
