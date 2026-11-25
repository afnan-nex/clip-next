---
phase: 01-foundation-storage-logging-ffmpeg-discovery
plan: 07
subsystem: ui
tags: [rust, eframe, egui, egui_extras, ffmpeg, release, verification]

requires:
  - phase: 01-foundation-storage-logging-ffmpeg-discovery
    provides: "UniversalRecorderApp, UiAction, ui::dashboard, ui::settings (01-06)"
provides:
  - "src/ui/recording.rs bound to AppSettings.recording with codec readiness badges and atomic SaveSettings"
  - "src/ui/sources.rs with Capture Sources table layout and honest Phase 2/3 scope card"
  - "src/ui/audio.rs bound to AppSettings.audio with atomic SaveSettings and Phase 5 WASAPI scope card"
  - "src/ui/compression.rs bound to AppSettings.compression with atomic SaveSettings and Phase 6 scope card"
  - "src/ui/history.rs displaying resolved recordings_dir and temp_dir with Phase 6/7 scope card"
  - "Finalized 7-view src/ui/mod.rs router with zero inline fallback arms"
  - "Release binary target/release/universal-recorder.exe with staged target/release/bin/{ffmpeg.exe,ffprobe.exe,licenses/}"
affects: [capture, audio, encoder, compression, history, ui]

actuals:
  tokens: 7322
  tasks: 2
  commits: 2
plan_head_before: c884d33d8058e202c4f4270a16c1aa2cdbd6eb36
plan_head_after: 246f4850609827c571f8851ace8a244d4218d3a2

tech-stack:
  added: []
  patterns:
    - "All 7 NavView variants dispatch to dedicated src/ui/* modules returning Vec<UiAction> with zero windows COM/subprocess imports or blocking I/O"
    - "Recording Settings annotates video codec options (h264, h265->hevc, av1) with live hardware/software readiness counts from AppSnapshot.discovery"

key-files:
  created:
    - src/ui/recording.rs
    - src/ui/sources.rs
    - src/ui/audio.rs
    - src/ui/compression.rs
    - src/ui/history.rs
  modified:
    - src/ui/mod.rs

key-decisions:
  - "Mapped RecordingSettings.video_codec 'h265' to DiscoveryReport encoder codec_family 'hevc' when computing hardware/software readiness labels"

patterns-established:
  - "Every editable settings view (settings, recording, audio, compression) emits UiAction::SaveSettings on widget change and via explicit Save button"

requirements-completed: [FND-01, FND-02, FND-03, FND-04]

coverage:
  - id: D1
    description: "All 7 modular src/ui/ views (dashboard, sources, audio, recording, compression, history, settings) wired in src/ui/mod.rs with zero blocking I/O or windows COM/subprocess imports"
    requirement: FND-01
    verification:
      - kind: unit
        ref: "cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings"
        status: pass
    human_judgment: false
  - id: D2
    description: "Recording Settings, Audio Settings, and Compression views edit and persist AppSettings sections atomically via UiAction::SaveSettings; Capture Sources and Recording History surface Phase 2/6/7 readiness and resolved directories"
    requirement: FND-03
    verification:
      - kind: unit
        ref: "cargo test --all-targets"
        status: pass
    human_judgment: false
  - id: D3
    description: "Release binary target/release/universal-recorder.exe built with target/release/bin/{ffmpeg.exe,ffprobe.exe} staged and ffmpeg_discovery_tests passing with system FFmpeg stripped from PATH"
    requirement: FND-02
    verification:
      - kind: integration
        ref: "cargo build --release && cargo test --test ffmpeg_discovery_tests (stripped PATH)"
        status: pass
    human_judgment: false
  - id: D4
    description: "Visual eframe GUI launch, 7-view navigation, Dark/Light theme persistence, STA rfd folder picker, and clean shutdown log flush"
    requirement: FND-04
    verification: []
    human_judgment: true
    rationale: "Native GPU DX12 GUI rendering, native IFileDialog modal interaction, and visual inspection for zero console flashes require human UAT"

duration: 5min
completed: 2026-11-25
status: complete
---

# Phase 1 Plan 07: Remaining 5 UI Views & Phase 1 Release Gate Summary

**Completed all 7 modular `src/ui/` views (`recording`, `sources`, `audio`, `compression`, `history`, `dashboard`, `settings`), finalized `src/ui/mod.rs` routing, and passed the full `check`, `test`, `clippy -- -D warnings`, `--release`, and stripped-`PATH` verification gate**

## Performance

- **Duration:** ~5 min
- **Started:** 2026-11-25T12:39:22Z
- **Completed:** 2026-11-25T12:44:00Z
- **Tasks:** 2
- **Files modified:** 6 (`src/ui/recording.rs`, `src/ui/sources.rs`, `src/ui/audio.rs`, `src/ui/compression.rs`, `src/ui/history.rs`, `src/ui/mod.rs`)

## Accomplishments

- Created `src/ui/recording.rs` bound to `settings.recording` (container `mp4`/`mkv`, codec `h264`/`h265`/`av1` with probed HW/SW readiness annotations from `snapshot.discovery`, FPS `15`/`24`/`30`/`60`, resolution `original`/`1920x1080`/`1280x720`, cursor visibility, read-only output directory summary, and `UiAction::SaveSettings`).
- Created `src/ui/sources.rs` with the `Capture Sources` header controls, `egui_extras::TableBuilder` columns (`Title`, `Process`, `PID`, `Dimensions`, `State`, `Compatibility`), and honest Phase 2/3 scope card (`SRC-01`..`SRC-03`).
- Created `src/ui/audio.rs` bound to `settings.audio` (`system_audio_enabled`, `microphone_enabled`, device readouts, `separate_audio_tracks`, `sample_rate` `44100`/`48000` Hz) emitting `UiAction::SaveSettings` alongside an honest Phase 5 WASAPI scope card (`AUD-01`..`AUD-06`).
- Created `src/ui/compression.rs` bound to `settings.compression` (`default_mode`, `target_size`, `target_unit`, `audio_bitrate`) emitting `UiAction::SaveSettings` alongside an honest Phase 6 scope card (`CMP-01`..`CMP-04`).
- Created `src/ui/history.rs` displaying resolved `snapshot.recordings_dir` and `snapshot.temp_dir` paths alongside an honest Phase 6/7 scope card (`HIS-01`, `HIS-02`).
- Finalized `src/ui/mod.rs` so all 7 `NavView` arms dispatch cleanly to their dedicated modules with zero inline fallback arms.
- Verified `scripts/setup-ffmpeg.ps1`, `cargo check --all-targets`, `cargo test --all-targets` (17 unit + 3 integration = 20 passed), `cargo clippy --all-targets -- -D warnings`, `cargo build --release`, and `cargo test --test ffmpeg_discovery_tests` with system FFmpeg stripped from `PATH`.

## Task Commits

Each task was committed atomically:

1. **Task 1: Implement Recording Settings, Capture Sources, and Audio Settings views and route them in src/ui/mod.rs** - `0571c60` (`feat(01-07): add recording, sources, and audio UI views`)
2. **Task 2: Implement Compression and Recording History views, finalize src/ui/mod.rs routing, and pass full Phase 1 Clippy, Test, and No-PATH Release Gate** - `246f485` (`feat(01-07): add compression and history views and finalize 7-view router`)

## Files Created/Modified

- `src/ui/recording.rs` - Recording Settings view bound to `AppSettings.recording`
- `src/ui/sources.rs` - Capture Sources view with Phase 2/3 enumeration readiness
- `src/ui/audio.rs` - Audio Settings view bound to `AppSettings.audio` with Phase 5 WASAPI boundary
- `src/ui/compression.rs` - Compression view bound to `AppSettings.compression` with Phase 6 boundary
- `src/ui/history.rs` - Recording History view displaying resolved `recordings_dir` and `temp_dir`
- `src/ui/mod.rs` - Finalized 7-view exports and `NavView` dispatch

## Decisions Made

- Mapped `RecordingSettings.video_codec` `"h265"` to `DiscoveryReport` encoder `codec_family` `"hevc"` when computing hardware/software readiness labels in `src/ui/recording.rs`.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## End-of-Phase Human Verification Checklist (`/gsd-verify-work`)

Recorded from Task 2 `<human-check>` under `workflow.human_verify_mode = end-of-phase`:

- **What was built:** Standalone Windows x64 `universal-recorder.exe` (`target/release/universal-recorder.exe` with staged `target/release/bin/ffmpeg.exe` and `ffprobe.exe`).
- **How to verify:**
  1. Launch `target\release\universal-recorder.exe` directly from File Explorer or a terminal with no system FFmpeg on `PATH`; confirm zero flashing console windows appear.
  2. Verify the window opens in Dark theme with the 7-view left sidebar (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) and click through all 7 views smoothly without UI stutter.
  3. On `Settings` and `Dashboard`, confirm `ffmpeg.exe` and `ffprobe.exe` version `9.0.2` appear, `libx264` and `libx265` show `Available`, and GPU encoders (`NVENC`/`QSV`/`AMF`) reflect actual hardware truth rather than false positives.
  4. Toggle Light/Dark theme and select/validate an output folder via the native `Browse...` dialog; verify `DiskCheckStatus` reports writable + available space.
  5. Close the application cleanly, confirm `config/settings.json`, `config/ui_state.ron`, and `logs/universal-recorder.YYYY-MM-DD.log` exist and are non-empty, then relaunch to confirm theme and output folder persisted.
- **Expected:** Window opens cleanly offline without console flashes, switches all 7 views smoothly, displays verified encoder capabilities and disk space, persists settings atomically across restart, and flushes daily logs on exit.

## Next Phase Readiness

- Phase 1 foundation, storage, logging, FFmpeg discovery, and 7-view UI shell are complete and verified in both debug and release builds, ready for `/gsd-verify-work` and Phase 2 (Window & Display Enumeration).

## Self-Check: PASSED

- All 6 files (`src/ui/recording.rs`, `src/ui/sources.rs`, `src/ui/audio.rs`, `src/ui/compression.rs`, `src/ui/history.rs`, `src/ui/mod.rs`) exist on disk and are committed (`0571c60`, `246f485`).
- `target/release/universal-recorder.exe`, `target/release/bin/ffmpeg.exe`, and `target/release/bin/ffprobe.exe` exist on disk.
- `cargo check --all-targets` exited 0.
- `cargo test --all-targets` exited 0 (17 lib unit tests + 3 integration tests passing).
- `cargo clippy --all-targets -- -D warnings` exited 0 with zero warnings.
- `cargo build --release` exited 0.
- `cargo test --test ffmpeg_discovery_tests` exited 0 (3/3 passing) in a subshell with external FFmpeg stripped from `PATH`.

---
*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Completed: 2026-11-25*
