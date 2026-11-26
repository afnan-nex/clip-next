---
phase: 06-target-size-compression-engine-recording-history-metadata
plan: 01
subsystem: compression
tags: [ffprobe, ffmpeg, bitrate, compression, windows]
requires:
  - phase: 01-foundation-bundled-ffmpeg-storage
    provides: AppPaths bundled bin/ffprobe.exe & bin/ffmpeg.exe, validate_output_directory (GetDiskFreeSpaceExW), AppSettings atomic persistence
provides:
  - src/compression/{mod,probe,bitrate}.rs (CMP-01, CMP-02)
  - CompressionSettings::safety_margin_percent (default 2.0%)
  - tests/compression_pipeline.rs real ffprobe.exe + ffmpeg.exe integration tests
affects: [06-02, 06-03, 07-ui-polish-history]
tech-stack:
  added: []
  patterns:
    - "5-tier FFprobe duration cascade (format.duration -> stream.duration -> tags.DURATION -> nb_frames/avg_fps -> -count_packets)"
    - "V = 8(S - O)/T - A with container overhead (MP4 0.8%, MKV 0.6%, WebM 1.0%) + clamped safety_margin_percent"
    - "CREATE_NO_WINDOW + kill_on_drop(true) + discrete Command::args"
key-files:
  created:
    - src/compression/mod.rs
    - src/compression/probe.rs
    - src/compression/bitrate.rs
    - tests/compression_pipeline.rs
  modified:
    - src/storage/config.rs
    - src/lib.rs
    - src/app.rs
    - src/ui/mod.rs
key-decisions:
  - "Removed Eq (kept PartialEq) on CompressionSettings, AppSettings, CoordinatorCommand, and UiAction because safety_margin_percent is f32."
  - "Used decimal MB (10^6) and GB (10^9) in TargetSizeUnit to match PRD §6.3 and OS file-size expectations."
metrics:
  duration: "~4m 27s"
  completed: "2026-11-26T01:59:13Z"
status: complete
commits: 3
plan_head_before: 2a183b20e2750d2c08df91106407cd597c4e5fc8
plan_head_after: a5057cd60194944e398fdee8d9ec8c0761595d8c
actuals:
  tokens: 13155
  tasks: 3
  commits: 3
---

# Phase 6 Plan 1: FFprobe Inspection & Target-Size Bitrate Engine Summary

**Implemented asynchronous `bin/ffprobe.exe` media inspection with a 5-tier duration cascade (`CMP-01`) and deterministic `V = 8(S - O)/T - A` overhead-budgeted bitrate planning (`CMP-02`).**

## Performance

- **Duration:** ~4m 27s
- **Started:** 2026-11-26T01:54:46Z
- **Completed:** 2026-11-26T01:59:13Z
- **Tasks:** 3 / 3
- **Files created/modified:** 8

## Accomplishments

- Added `src/compression/mod.rs` with `CompressionError`, `TargetSizeUnit`, `CompressionMode`, `TargetContainer`, `TargetVideoCodec`, `TargetAudioCodec`, `MediaProbeSummary`, `CompressionRequest`, `BitratePlan`, and `CompressionResult`, and exposed `pub mod compression;` in `src/lib.rs`.
- Implemented `src/compression/probe.rs` with `validate_media_input_path()` (rejecting empty, NUL/control-character, and non-file paths), `probe_media()` invoking bundled `bin/ffprobe.exe` with `CREATE_NO_WINDOW` and `kill_on_drop(true)`, 5-tier duration resolution (`format.duration` -> `stream.duration` -> `tags.DURATION` -> `nb_frames / avg_fps` -> `-count_packets`), VFR detection (`> 2%` divergence between `r_frame_rate` and `avg_frame_rate`), missing-audio handling, and `attached_pic` cover-art filtering for audio-only rejection.
- Implemented `src/compression/bitrate.rs` with `V = 8(S - O)/T - A`, container overhead (`Mp4` 0.8%, `Mkv` 0.6%, `WebM` 1.0%) + clamped `safety_margin_percent` (default `2.0%` in `CompressionSettings`), all 4 compression modes (`TargetSize`, `ReduceByPercentage`, `CustomBitrate`, `TargetQuality`), feasibility warnings (`< 150 kbps`, `<= 0 kbps`, `target >= source`), and `preflight_output_disk()` wrapping `storage::validate_output_directory` (`GetDiskFreeSpaceExW`).
- Added 11 unit tests (`compression::probe::tests` + `compression::bitrate::tests`) and 2 real `bin/ffmpeg.exe` + `bin/ffprobe.exe` integration tests (`tests/compression_pipeline.rs`), all passing with zero `clippy` warnings.

## Task Commits

1. **Task 1 (tracer):** `6028cb5` — `feat(06-01): add FFprobe inspection and target-size bitrate tracer`
2. **Task 2:** `a667dec` — `test(06-01): complete FFprobe 5-tier duration, VFR, no-audio, and audio-only tests`
3. **Task 3:** `a5057cd` — `test(06-01): add bitrate math, feasibility warnings, and disk preflight tests`

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Removed `Eq` derive on `CoordinatorCommand` and `UiAction`**
- **Found during:** Task 1 compilation
- **Issue:** `CoordinatorCommand` (`src/app.rs`) and `UiAction` (`src/ui/mod.rs`) contain `SaveSettings(Box<AppSettings>)` and previously derived `Eq`, which failed to compile once `CompressionSettings::safety_margin_percent: f32` was added.
- **Fix:** Changed `#[derive(Debug, Clone, PartialEq, Eq)]` to `#[derive(Debug, Clone, PartialEq)]` on `CoordinatorCommand` and `UiAction` (alongside `CompressionSettings` and `AppSettings`).
- **Files modified:** `src/app.rs`, `src/ui/mod.rs`
- **Commit:** `6028cb5`

## Self-Check: PASSED

- All created files (`src/compression/mod.rs`, `src/compression/probe.rs`, `src/compression/bitrate.rs`, `tests/compression_pipeline.rs`) exist on disk.
- All 3 task commits (`6028cb5`, `a667dec`, `a5057cd`) are ancestors of `HEAD`.
- `cargo test -j 1 --lib compression` (11/11 passed), `cargo test -j 1 --test compression_pipeline` (2/2 passed), and `cargo clippy --all-targets -j 1 -- -D warnings` (0 warnings) all succeeded after the final edit.
