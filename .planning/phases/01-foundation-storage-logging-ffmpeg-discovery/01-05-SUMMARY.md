---
phase: 01-foundation-storage-logging-ffmpeg-discovery
plan: 05
subsystem: infra
tags: [rust, tokio, ffmpeg, ffprobe, encoder-probing, windows]
requires:
  - phase: 01-foundation-storage-logging-ffmpeg-discovery
    provides: "DiscoveryError, DiscoveryReport, EncoderCapability, EncoderStatus DTOs (01-02) and AppPaths strict bin/ resolution (01-03/01-04)"
provides:
  - "src/encoder/discovery.rs with concurrent CREATE_NO_WINDOW -version checks and 1-frame 256x256 null video/audio probes across all 15 v1 encoders"
  - "src/encoder/mod.rs exporting discovery module and probe_startup_tracer compatibility bridge for WalkingSkeletonApp"
  - "tests/ffmpeg_discovery_tests.rs integration suite proving real bundled FFmpeg 9.0.2 probing and strict zero-PATH failure"
affects: [01-06, 01-07, encoder, compression, ui]
actuals:
  tokens: 6690
  tasks: 2
  commits: 2
plan_head_before: d239d860e46eaac4a6bc356ee2fb3df2a5cbdaa1
plan_head_after: 11b14f9749cd98899ddfdcd3cc1233e634f7b83e
tech-stack:
  added: []
  patterns:
    - "Direct executable-relative tokio::process::Command invocation with CREATE_NO_WINDOW (0x0800_0000), Stdio::null/piped, .kill_on_drop(true), and 5s timeout"
    - "Concurrent 1-frame 256x256 null video/audio probing via tokio::task::JoinSet preserving deterministic PROBE_CANDIDATES order"
    - "Honest runtime encoder classification (Available / Unavailable + 1-line stderr diagnostic / TimedOut) without trusting ffmpeg -encoders"
key-files:
  created:
    - src/encoder/discovery.rs
    - tests/ffmpeg_discovery_tests.rs
  modified:
    - src/encoder/mod.rs
key-decisions:
  - "Used two tokio::spawn tasks for concurrent ffmpeg/ffprobe -version checks because tokio::join! requires the macros feature not enabled in Cargo.toml"
  - "Verified zero-PATH isolation in tests via TempDir AppPaths::resolve_with_exe_dir failure and canonical <exe_dir>/bin prefix assertions without unsafe process-wide env mutation"
patterns-established:
  - "Every v1 encoder candidate (software, NVENC, QSV, AMF, AAC, libopus) must pass a real 1-frame null encode probe to report EncoderStatus::Available"
  - "Unavailable encoders always populate a concise single-line stderr diagnostic on EncoderCapability"
requirements-completed: [FND-02]
coverage:
  - id: D1
    description: "Bundled bin/ffmpeg.exe and bin/ffprobe.exe -version verification and concurrent 1-frame 256x256 null video/audio encoder probing across all 15 v1 codecs using CREATE_NO_WINDOW and 5s timeout"
    requirement: FND-02
    verification:
      - kind: unit
        ref: "src/encoder/discovery.rs#tests::parses_ffmpeg_version_first_line,formats_concise_stderr_diagnostic,video_probe_args_enforce_256x256_and_single_frame"
        status: pass
      - kind: integration
        ref: "tests/ffmpeg_discovery_tests.rs#bundled_binaries_probe_reports_real_versions_and_software_encoders"
        status: pass
    human_judgment: false
  - id: D2
    description: "Strict executable-relative bin/ resolution and honest failure when bundled binaries are absent, with zero fallback to system PATH"
    requirement: FND-02
    verification:
      - kind: integration
        ref: "tests/ffmpeg_discovery_tests.rs#missing_bundled_binaries_fail_without_path_fallback,probe_startup_runs_without_system_path_env"
        status: pass
    human_judgment: false
duration: 3min
completed: 2026-11-25
status: complete
---

# Phase 1 Plan 05: Bundled FFmpeg/FFprobe Discovery & Runtime Encoder Probing Summary

**Implemented concurrent `CREATE_NO_WINDOW` bundled `ffmpeg.exe`/`ffprobe.exe` version verification and 1-frame `256x256` null video/audio runtime probing across all 15 v1 encoders (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`, NVENC, QSV, AMF, `aac`, `libopus`) with real 9.0.2 integration tests**

## Performance

- **Duration:** ~3 min
- **Started:** 2026-11-25T12:31:35Z
- **Completed:** 2026-11-25T12:34:30Z
- **Tasks:** 2
- **Files modified:** 3 (`src/encoder/discovery.rs`, `src/encoder/mod.rs`, `tests/ffmpeg_discovery_tests.rs`)

## Accomplishments

- Created `src/encoder/discovery.rs` with `CREATE_NO_WINDOW` (`0x0800_0000`), `PROBE_TIMEOUT` (5s), `PROBE_CANDIDATES` (15 v1 video/audio codecs), `build_video_probe_args` (`256x256`, `-frames:v 1`, `-f null -`), `build_audio_probe_args`, `run_binary_command` (`.kill_on_drop(true)`, no `PATH`, no `cmd /C`), `probe_binary_version`, and `probe_startup` using `tokio::task::JoinSet` to probe all candidates concurrently while preserving deterministic order.
- Updated `src/encoder/mod.rs` to export `pub mod discovery;` and `probe_startup` while keeping `probe_startup_tracer` delegating to `probe_startup` for `WalkingSkeletonApp` compatibility until Plan `01-06`.
- Created `tests/ffmpeg_discovery_tests.rs` verifying real bundled `bin/ffmpeg.exe` + `bin/ffprobe.exe` (`9.0.2`) under `ComMtaGuard::enter_mta()`, confirming `libx264`, `libx265`, `aac`, and `libopus` report `Available`, `Unavailable` encoders carry non-empty stderr diagnostics, and missing bundled binaries fail honestly without falling back to system `PATH`.

## Task Commits

Each task was committed atomically:

1. **Task 1: Implement encoder::discovery (version checks + concurrent 1-frame 256x256 video/audio probes with CREATE_NO_WINDOW)** - `1636f80` (`feat(01-05): implement encoder::discovery with concurrent 1-frame 256x256 probes`)
2. **Task 2: Create tests/ffmpeg_discovery_tests.rs integration tests against bundled 9.0.2 binaries and zero-PATH negative cases** - `11b14f9` (`test(01-05): add integration tests for bundled FFmpeg 9.0.2 discovery and zero-PATH isolation`)

## Files Created/Modified

- `src/encoder/discovery.rs` - `CREATE_NO_WINDOW`, `PROBE_TIMEOUT`, `PROBE_CANDIDATES`, `build_video_probe_args`, `build_audio_probe_args`, `run_binary_command`, `probe_binary_version`, `probe_startup`, and unit tests
- `src/encoder/mod.rs` - Exports `discovery` module and keeps `probe_startup_tracer` compatibility bridge
- `tests/ffmpeg_discovery_tests.rs` - Integration tests against real bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` (`9.0.2`) and `TempDir` zero-PATH negative cases

## Decisions Made

- Used two `tokio::spawn` tasks instead of `tokio::join!` for concurrent `ffmpeg`/`ffprobe` `-version` probing so `Cargo.toml` does not require adding the `tokio/macros` feature.
- Verified zero-`PATH` isolation using `TempDir` + `AppPaths::resolve_with_exe_dir` and canonical `<exe_dir>/bin/` prefix assertions rather than `unsafe` process-wide `std::env::remove_var("PATH")` in parallel tests.

## Deviations from Plan

None - plan executed as written.

## Issues Encountered

- Initial `cargo clippy` flagged `needless_lifetimes` on `build_video_probe_args` and `build_audio_probe_args`; elided the lifetimes before committing Task 1.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- `encoder::discovery::probe_startup` and `DiscoveryReport` are tested end-to-end against bundled `9.0.2` binaries and ready for Plan `01-06` UI integration.

## Self-Check: PASSED

- All 3 files (`src/encoder/discovery.rs`, `src/encoder/mod.rs`, `tests/ffmpeg_discovery_tests.rs`) exist on disk and are committed (`1636f80`, `11b14f9`).
- `cargo test --lib encoder::` exited 0 with 3/3 unit tests passing.
- `cargo test --test ffmpeg_discovery_tests` exited 0 with 3/3 integration tests passing.
- `cargo clippy --all-targets -- -D warnings` exited 0.

---
*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Completed: 2026-11-25*
