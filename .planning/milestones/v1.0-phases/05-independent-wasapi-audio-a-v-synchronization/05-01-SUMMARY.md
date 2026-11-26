---
phase: 05-independent-wasapi-audio-a-v-synchronization
plan: 01
subsystem: audio
tags: [wasapi, rubato, audioadapter-buffers, ringbuf, bytemuck, com-mta, peak-rms, resampling]
dependency_graph:
  requires: []
  provides:
    - "AudioOutputMode, AudioDeviceInfo, AudioMeterLevel, AudioStreamHealth, AudioTelemetrySnapshot POD DTOs"
    - "Extended AudioSettings with clamp_validated() and effective_output_mode()"
    - "WASAPI playback/microphone endpoint enumeration, default fallback resolution, and hot-plug watcher"
    - "Lock-free AtomicAudioMeters and apply_gain_and_mute() soft-clipping processor"
    - "normalize_to_stereo_f32() and rubato 5.1.0 StereoResampler"
  affects:
    - "Phase 5 Wave 2 (WASAPI capture loop, QPC audio pacer, multi-pipe FFmpeg muxer)"
    - "Phase 5 Wave 3 (Audio UI controls, compact Dashboard/Recording meters)"
tech_stack:
  added:
    - "wasapi 0.27.0"
    - "rubato 5.1.0"
    - "audioadapter-buffers 5.1.1 (resolved 5.2.0)"
    - "ringbuf 0.6.0"
    - "bytemuck 1.25.2"
  patterns:
    - "COM MTA initialization via wasapi::initialize_mta() isolated from STA UI thread"
    - "Lock-free AtomicU32 f32::to_bits/from_bits audio meters for 60 Hz UI polling"
    - "Zero-allocation steady-state resampling via rubato::Fft + InterleavedSlice::new/new_mut"
key_files:
  created:
    - "src/audio/mod.rs"
    - "src/audio/devices.rs"
    - "src/audio/meters.rs"
    - "src/audio/resampler.rs"
  modified:
    - "Cargo.toml"
    - "Cargo.lock"
    - "src/lib.rs"
    - "src/app.rs"
    - "src/storage/config.rs"
    - "src/utils/mod.rs"
    - "src/utils/types.rs"
decisions:
  - "Used InterleavedSlice::new_mut (audioadapter-buffers 5.2.0) instead of InterleavedSliceMut for rubato 5.1.0 output buffer adaptation."
  - "Added AudioSettings::clamp_validated() in load_or_default_at() so untrusted JSON values for microphone_gain_percent (0..=200) and sample_rate ({44100, 48000}) are sanitized on load."
  - "Re-exported new audio POD DTOs from src/utils/mod.rs and added initial AppSnapshot / UiCommand::RefreshAudioDevices match arms in src/app.rs so the entire crate compiles cleanly."
metrics:
  duration: "~10m"
  completed: "2026-11-25"
status: complete
commits: 4
plan_head_before: "49e70b7037dae7218201dbba6fe75ae119e562a2"
plan_head_after: "70ec97f56a84d3592fb90d96d6ea27cf0a06aa12"
---

# Phase 5 Plan 1: WASAPI Audio Dependencies, DTOs, Enumeration, Meters, and Resampler Summary

Added pre-approved WASAPI/resampling/ringbuf crates (`wasapi 0.27.0`, `rubato 5.1.0`, `audioadapter-buffers 5.1.1`, `ringbuf 0.6.0`, `bytemuck 1.25.2`), POD audio DTOs, `AudioSettings` extensions, WASAPI endpoint enumeration/hot-plug watcher, lock-free `AtomicAudioMeters`, and `rubato::Fft` stereo resampling.

## Tasks Completed

1. **Task 1 (Tracer Slice): Audio crates, DTOs, `AudioSettings`, and WASAPI endpoint enumeration** (`86afd4c`)
   - Added `wasapi`, `rubato`, `audioadapter-buffers`, `ringbuf`, and `bytemuck` to `Cargo.toml`.
   - Added `AudioOutputMode` (all 5 modes), `AudioDeviceInfo`, `AudioMeterLevel`, `AudioStreamHealth`, `AudioTelemetrySnapshot`, `AppSnapshot` audio fields, and `UiCommand::RefreshAudioDevices` in `src/utils/types.rs` and re-exported in `src/utils/mod.rs`.
   - Extended `AudioSettings` in `src/storage/config.rs` with `audio_output_mode`, `system_audio_muted`, `microphone_muted`, `microphone_gain_percent`, `clamp_validated()`, and `effective_output_mode()` while preserving `PartialEq, Eq` and backward-compatible JSON deserialization.
   - Implemented `src/audio/devices.rs` (`ensure_mta`, `enumerate_playback_devices`, `enumerate_microphone_devices`, `resolve_endpoint`, `start_device_watcher`).
2. **Task 2: Lock-free `AtomicAudioMeters` and gain/soft-clipping processor** (`8d78c08`)
   - Implemented `AtomicAudioMeters` (`update_from_stereo_interleaved`, `decay`, `reset`, `snapshot`) using `AtomicU32` (`Relaxed`) and `apply_gain_and_mute()` with `0..=200%` gain clamping, `tanh` soft-clipping, non-finite sanitization, and `[-1.0, 1.0]` hard clamping.
3. **Task 3: Channel normalization and `rubato 5.1.0` stereo resampler** (`cf9fbde`)
   - Implemented `normalize_to_stereo_f32()` for mono, stereo, and multichannel (5.1) interleaved `f32` PCM.
   - Implemented `StereoResampler` wrapping `Option<rubato::Fft<f32>>` with `InterleavedSlice::new` / `new_mut` and zero-distortion bypass when `in_rate == out_rate`.
4. **Clippy & Verification Polish** (`70ec97f`)
   - Switched `chunks_exact(2)` to `as_chunks::<2>().0` in `meters.rs` and `resampler.rs` for zero warnings under `cargo clippy --all-targets -j 1 -- -D warnings`.

## Verification

- `cargo test -j 1 --lib audio`: **10 passed, 0 failed** (covers `audio::devices::tests`, `audio::meters::tests`, `audio::resampler::tests`, and `storage::config::tests::audio_settings_clamping_and_effective_mode`).
- `cargo clippy --all-targets -j 1 -- -D warnings`: **Passed with 0 errors** (only a default manifest note for `ringbuf`, which is consumed in Wave 2).

## Deviations from Plan

- **Crate API adjustment (`audioadapter-buffers 5.2.0`):** `InterleavedSliceMut` is not a separate struct in `audioadapter_buffers::direct`; `InterleavedSlice::new_mut` provides the mutable adapter.
- **`wasapi 0.27.0` callback signatures:** `register_notification_callback` returns `DeviceEventRegistration`, `set_default_device_callback` passes `(direction, role, Option<String>)`, and `get_device_collection` / `get_default_device_for_role` take `Direction` / `Role` by value.
- **Cross-file compile alignment (`src/app.rs`, `src/utils/mod.rs`):** Initialized the new `AppSnapshot` fields and added a placeholder `UiCommand::RefreshAudioDevices` arm in `src/app.rs` so `--all-targets` builds cleanly prior to Wave 3 coordinator wiring.

## Observations for Wave 2

- `wasapi 0.27.0` and `rubato 5.1.0` + `audioadapter-buffers 5.2.0` + `ringbuf 0.6.0` are resolved in `Cargo.lock` and ready for `capture.rs`, `pacer.rs`, and `pipe_writer.rs`.
- Remember to use `cargo ... -j 1` on this Windows host for `--all-targets` builds to avoid `os error 1455`.

## Self-Check: PASSED

- Created files verified on disk: `src/audio/mod.rs`, `src/audio/devices.rs`, `src/audio/meters.rs`, `src/audio/resampler.rs`.
- Commits verified in git history: `86afd4c`, `8d78c08`, `cf9fbde`, `70ec97f`.
