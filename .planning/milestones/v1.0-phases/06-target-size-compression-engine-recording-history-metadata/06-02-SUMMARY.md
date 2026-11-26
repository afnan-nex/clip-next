---
phase: 06-target-size-compression-engine-recording-history-metadata
plan: 02
subsystem: compression
tags: [ffmpeg, two-pass, multipass, compression, atomic-rename, cancellation]
requires:
  - phase: 06-01
    provides: MediaProbeSummary, CompressionRequest, BitratePlan, CompressionResult, CompressionError
  - phase: 04-recording-pipeline-crash-recovery
    provides: finalize_atomic_rename and next_available_path in src/recorder/recovery.rs
provides:
  - src/compression/presets.rs (CMP-03 4-mode MP4/MKV/WebM 2-pass SW & multipass HW builders)
  - src/compression/job.rs (CMP-03, CMP-04 async CompressionJobHandle, progress, cancellation, HW->SW fallback, atomic rename, size verification)
  - tests/compression_pipeline.rs real bin/ffmpeg.exe 2-pass MP4/MKV/WebM, non-overwrite, and cancellation integration tests
affects: [06-03, 07-ui-polish-history]
tech-stack:
  added: []
  patterns:
    - "Standard FFmpeg -pass 1/-pass 2 -passlogfile inside per-job temp_dir/compress_<pid>_<seq>/ (avoids Windows -x265-params colon bug)"
    - "Drop-guarded per-job passlog and .part.<ext> cleanup on completion, error, or CancellationToken abort"
    - "Concurrent stderr drain alongside -progress pipe:1 stdout streaming"
key-files:
  created:
    - src/compression/presets.rs
    - src/compression/job.rs
  modified:
    - src/compression/mod.rs
    - src/recorder/recovery.rs
    - tests/compression_pipeline.rs
key-decisions:
  - "Exposed next_available_path as pub in src/recorder/recovery.rs so compression jobs reuse the exact same _N suffixing logic as recordings."
  - "Used a Drop guard (JobCleanupGuard) for per-job compress_<pid>_<seq>/ passlog directories and unfinalized .part.<ext> files."
metrics:
  duration: "~4m"
  completed: "2026-11-26T02:06:00Z"
  status: complete
  commits: 3
  plan_head_before: 702a6422a1ee4d31e17be3201c2424a792a2a550
  plan_head_after: 910ab84eb864cd4e146844daad3b46a0eb06ebef
  actuals:
    tokens: 20020
    tasks: 3
    commits: 3
---

# Phase 6 Plan 2: Two-Pass / Multipass Compression Engine & Size Verification Summary

**Implemented the asynchronous 4-mode, 3-container (MP4/MKV/WebM) FFmpeg 9.0.2 compression preset builders (`CMP-03`) and `CompressionJobHandle` runner with `-progress pipe:1` streaming, `CancellationToken` cleanup, HW-to-SW 2-pass fallback, `.part.<ext>` atomic non-overwriting rename, and final byte-size verification (`CMP-04`).**

## Performance

- **Duration:** ~4m
- **Tasks:** 3 / 3
- **Files created/modified:** 5

## Accomplishments

- Created `src/compression/presets.rs` with container/codec compatibility validation (`Mp4` -> H.264/H.265 + AAC; `Mkv` -> H.264/H.265/VP9/AV1 + AAC/Opus; `WebM` -> VP9/AV1 + Opus), `DiscoveryReport`-backed `resolve_video_encoder` + `software_fallback_encoder`, and `build_compression_passes` supporting all 4 modes (`TargetSize`, `ReduceByPercentage`, `CustomBitrate`, `TargetQuality`) using `-pass 1`/`-pass 2 -passlogfile` (never `-x265-params` with Windows drive-letter colons) for software encoders and native multipass/VBR flags (`-rc vbr -multipass fullres` / `-look_ahead 1` / `-rc vbr_peak`) for hardware encoders.
- Created `src/compression/job.rs` with `CompressionJobHandle`, `CompressionProgress`, `CompressionJobConfig`, and `start_compression_job`: allocates per-job `temp_dir/compress_<pid>_<seq>/` passlog directories and `.part.<ext>` paths, spawns `bin/ffmpeg.exe` with `CREATE_NO_WINDOW` and `kill_on_drop(true)`, drains `stderr` concurrently while parsing `-progress pipe:1` (`out_time_us`, `progress=end`), handles `CancellationToken` aborts cleanly, automatically falls back from failed hardware encoders to software 2-pass, finalizes via `finalize_atomic_rename`, and verifies final output byte size (`exceeded_target` + `suggested_tighter_margin_percent`).
- Extended `tests/compression_pipeline.rs` with 3 real `bin/ffmpeg.exe` integration tests covering 2-pass MP4 (`libx264` + `aac`), MKV (`libx265` + `libopus`), and WebM (`libvpx-vp9` + `libopus`), atomic non-overwriting `_2` suffixing + `exceeded_target` verification, and mid-encode cancellation cleanup.

## Task Commits

1. **Task 1:** `26d2664` — `feat(06-02): add FFmpeg 9.0.2 2-pass software and multipass hardware preset builders`
2. **Task 2:** `e78b171` — `feat(06-02): implement async CompressionJobHandle with progress, cancellation, HW fallback, and size check`
3. **Task 3:** `910ab84` — `test(06-02): add real FFmpeg 9.0.2 2-pass MP4/MKV/WebM, non-overwrite, and cancellation tests`

## Deviations from Plan

None - plan executed as written (widened `next_available_path` visibility to `pub` in `src/recorder/recovery.rs` to reuse existing `_N` filename allocation).

## Self-Check: PASSED

- `src/compression/presets.rs`, `src/compression/job.rs`, `src/compression/mod.rs`, `src/recorder/recovery.rs`, and `tests/compression_pipeline.rs` exist and compile cleanly.
- All 3 task commits (`26d2664`, `e78b171`, `910ab84`) are ancestors of `HEAD`.
- `cargo test -j 1 --lib compression` (17/17 passed), `cargo test -j 1 --test compression_pipeline` (5/5 passed), and `cargo clippy --all-targets -j 1 -- -D warnings` (0 warnings) all succeeded after the final edit.
