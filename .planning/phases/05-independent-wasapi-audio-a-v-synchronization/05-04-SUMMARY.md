---
phase: 05-independent-wasapi-audio-a-v-synchronization
plan: 04
subsystem: app-ui-audio
tags: [wasapi, audio-ui, meters, hot-plug, coordinator, egui]
dependency_graph:
  requires:
    - "05-03 (Multi-pipe FFmpeg muxing, QpcAudioPacer, RecordingSessionConfig audio fields)"
  provides:
    - "Coordinator lifecycle management of AudioCaptureManager on the COM MTA worker thread"
    - "60 Hz lock-free AudioTelemetrySnapshot updates and WASAPI hot-plug endpoint refresh"
    - "Complete Audio Settings view and compact audio mode/meters on Recording and Dashboard"
  affects:
    - "Phase 6 (Compression & History) and Phase 7 (UI Polish)"
tech_stack:
  added: []
  patterns:
    - "tokio::sync::Notify driven by wasapi::DeviceEventCallbacks for non-blocking hot-plug endpoint refresh"
    - "60 Hz (16 ms) lock-free telemetry_snapshot() polling with change-detection before AppSnapshot write"
    - "Shared render_audio_meter_bar and render_compact_audio_summary in src/ui/mod.rs with zero windows/wasapi UI imports"
key_files:
  created: []
  modified:
    - "src/app.rs"
    - "src/ui/mod.rs"
    - "src/ui/audio.rs"
    - "src/ui/recording.rs"
    - "src/ui/dashboard.rs"
decisions:
  - "Only write AppSnapshot.audio_telemetry and call notify_ui when telemetry_snapshot() actually changed, avoiding unnecessary 60 Hz UI repaints during silence."
  - "Keep mute toggles and microphone gain slider interactive during active recording (applied atomically in-place by AudioCaptureManager::apply_settings), while locking device endpoint, enable/disable, sample rate, and output mode."
metrics:
  duration: "~6m"
  completed: "2026-11-25"
  status: complete
  commits: 1
  plan_head_before: "cfedaca538342d133b5e2f0b06f30487a722f55b"
  plan_head_after: "212a8dbbbf50f300994f45d331541c846940edb8"
---

# Phase 5 Plan 4: Coordinator & Audio UI Integration Summary

Wired `AudioCaptureManager` into `src/app.rs` on the COM MTA worker thread and implemented the **Audio** view (`src/ui/audio.rs`) plus compact audio mode and live Peak/RMS meters on **Recording** (`src/ui/recording.rs`) and **Dashboard** (`src/ui/dashboard.rs`), with zero `windows` or `wasapi` imports in `src/ui/*`.

## Tasks Completed

1. **Task 1 & Task 2: Coordinator `AudioCaptureManager` integration and Audio/Recording/Dashboard UI (`212a8db`)**
   - **`src/app.rs`**:
     - Instantiated `AudioCaptureManager` inside `run_coordinator_loop` on the COM MTA worker, enumerated initial `playback_devices` and `mic_devices`, and registered `start_device_watcher` via `tokio::sync::Notify` to refresh endpoints on hot-plug/removal/default-device changes.
     - Added 60 Hz (`16 ms`) `audio_telemetry_tick` reading `audio_manager.telemetry_snapshot()` and updating `AppSnapshot.audio_telemetry` when changed.
     - Handled `UiAction::RefreshAudioDevices` -> `UiCommand::RefreshAudioDevices`, reconfigured `audio_manager.apply_settings(&current_settings.audio)` on `SaveSettings`, attached `attach_recording_streams(audio_mode)` into `RecordingSessionConfig` on `StartRecording`/`RetrySoftwareRecording`, detached on stop/failure/completion, and called `audio_manager.shutdown()` on coordinator exit.
     - Updated `ui_action_translates_to_coordinator_command_over_bounded_channel` to cover `UiAction::RefreshAudioDevices`.
   - **`src/ui/mod.rs`**:
     - Added `UiAction::RefreshAudioDevices`, `audio_health_badge`, `render_audio_meter_bar` (stereo L/R dB Peak/RMS bars), and `render_compact_audio_summary`.
   - **`src/ui/audio.rs`**:
     - Implemented playback & microphone endpoint `ComboBox` selectors (including `"System Default"` and `"Refresh Devices"`), enable/disable checkboxes, mute toggles, microphone gain slider (`0..=200%`), sample rate selector (`44100`/`48000 Hz`), all 5 `AudioOutputMode` radio options, live stereo Peak/RMS meters, and non-blocking `AudioStreamHealth` warning banner. Locked device/enable/sample-rate/mode changes while recording is active.
   - **`src/ui/recording.rs` & `src/ui/dashboard.rs`**:
     - Surfaced `render_compact_audio_summary` showing active audio mode, sample rate, mute/warning indicators, and live System Audio + Microphone Peak/RMS meters.

## Deviations from Plan

None - plan executed as written.

## Verification

- `Select-String -Path "src\ui\*.rs" -Pattern "use (windows|wasapi)"`: **0 matches**
- `cargo test --all-targets -j 1`: **95 passed, 0 failed** (`87` lib unit tests, `0` bin unit tests, `3` `ffmpeg_discovery_tests`, `5` `recording_pipeline` integration tests)
- `cargo clippy --all-targets -j 1 -- -D warnings`: **Passed with 0 warnings and 0 errors**

## Self-Check: PASSED

- Modified files verified on disk: `src/app.rs`, `src/ui/mod.rs`, `src/ui/audio.rs`, `src/ui/recording.rs`, `src/ui/dashboard.rs`.
- Commit verified in git history: `212a8db`.
