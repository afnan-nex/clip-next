---
phase: 08-gpu-pipeline-optimization-soak-verification-standalone-packa
plan: 03
subsystem: testing
tags: [soak, endurance, rss, av-sync, recovery, ffmpeg]
requires:
  - phase: 08-gpu-pipeline-optimization-soak-verification-standalone-packa
    provides: "GPU/CPU NV12 recording pipeline, PipePixelFormat, QpcAudioPacer, MKV recovery"
provides:
  - "tests/soak_endurance.rs automated multi-stream NV12/BGRA + Combined audio soak harness"
  - "#[ignore] soak_30_min_endurance 30-minute full soak test"
affects: [08-04]
tech-stack:
  added: []
  patterns:
    - "K32GetProcessMemoryInfo FFI in integration test to inspect PrivateUsage RSS without invalidating windows crate cache"
key-files:
  created:
    - tests/soak_endurance.rs
  modified: []
key-decisions:
  - "Query K32GetProcessMemoryInfo directly via kernel32 FFI in tests/soak_endurance.rs so Cargo.toml does not force full windows 0.62.2 recompilation"
patterns-established:
  - "Post-warmup PrivateUsage RSS delta <= 32 MiB and ffprobe stream A/V drift < 50 ms soak gates"
requirements-completed: [REC-05]
duration: 12min
completed: 2026-11-26
---

# Phase 8 Plan 03: Soak & Endurance Verification Summary

**Automated multi-stream NV12 + Combined audio soak harness (`tests/soak_endurance.rs`) verified `0 B` post-warmup private memory growth, `3.33 ms` A/V drift, bounded drop-oldest queue saturation, audio silence synthesis, and MKV crash recovery.**

## Performance

- **Duration:** 12 min
- **Tasks:** 1
- **Files created:** 1 (`tests/soak_endurance.rs`)

## Accomplishments
- Implemented `tests/soak_endurance.rs` with `soak_fast_multi_stream_bounded_memory_and_av_sync` (runs in normal `cargo test`) and `#[ignore] soak_30_min_endurance` (30+ minute soak).
- Measured post-warmup `PrivateUsage` delta = `0 bytes` (`priv_warmup=23805952`, `priv_end=23805952`), `video_s=5.0167`, `audio_s=5.0133`, `av_drift_ms=3.33 ms` (`< 50 ms`).
- Verified `BoundedPipeQueue` saturation drop-oldest behavior and `recover_partial_recording` MKV `-c copy` crash recovery.

## Deviations from Plan
- Declared `K32GetProcessMemoryInfo` (`kernel32`) in `tests/soak_endurance.rs` instead of adding `Win32_System_ProcessStatus` to `Cargo.toml`, keeping the `windows v0.62.2` cache intact while measuring the exact `PROCESS_MEMORY_COUNTERS_EX.PrivateUsage` metric.

## Next Phase Readiness
- Ready for Wave 4 (`08-04-PLAN.md` — `winresource 0.1.31` manifest/icon, `docs/ffmpeg-licensing.md`, `packaging/build-portable.ps1`, `packaging/UniversalRecorder.iss`).
