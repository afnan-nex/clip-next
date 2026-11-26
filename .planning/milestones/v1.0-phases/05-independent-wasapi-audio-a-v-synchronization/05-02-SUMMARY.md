---
phase: 05-independent-wasapi-audio-a-v-synchronization
plan: 02
subsystem: audio
tags: [wasapi, com-mta, ringbuf, qpc, audio-pacer, device-recovery, bytemuck]
dependency_graph:
  requires:
    - "05-01 (devices, meters, resampler, AudioOutputMode, AudioTelemetrySnapshot)"
  provides:
    - "AudioCaptureWorkerHandle and AudioStreamSharedState for independent COM MTA loopback & mic capture"
    - "AUDCLNT_E_DEVICE_INVALIDATED classification and bounded exponential backoff recovery (250 ms -> 2000 ms)"
    - "QpcAudioPacer for QPC-anchored 20 ms stereo f32le pacing, silence synthesis, and pause/resume continuity"
    - "AudioCaptureManager coordinating live monitoring and recording ringbuf::HeapRb SPSC consumers"
  affects:
    - "Phase 5 Wave 3 (multi-pipe FFmpeg muxing, coordinator wiring, Audio UI controls)"
tech_stack:
  added: []
  patterns:
    - "Event-driven WASAPI capture with 20 ms timeout so loopback idle periods never block shutdown"
    - "Non-blocking try_lock() SPSC push into bounded ringbuf::HeapRb<f32> dropping overflow rather than stalling"
    - "QPC-anchored sample-position pacing with pause_started_hns / anchor_hns shifting matching QpcCfrPacer"
key_files:
  created:
    - "src/audio/capture.rs"
    - "src/audio/pacer.rs"
  modified:
    - "src/audio/mod.rs"
decisions:
  - "Used AudioStreamSharedState::push_recording_samples_nonblocking() with Mutex::try_lock() on the real-time WASAPI thread so attaching/detaching recording consumers never stalls audio capture."
  - "Provided both allocating next_chunk_bytes() and zero-allocation poll_chunk_into() on QpcAudioPacer for ergonomic tests and steady-state pipe feeding."
metrics:
  duration: "~5m"
  completed: "2026-11-25"
  status: complete
  commits: 2
  plan_head_before: "a3ef50b2fba3b6c95482c78cb6b925d90067eedf"
  plan_head_after: "83300e326d94874c442d220a27632b62ebe6f530"
---

# Phase 5 Plan 2: Independent WASAPI Capture Workers & QPC Audio Pacer Summary

Implemented dedicated COM MTA WASAPI loopback and microphone capture workers with non-crashing `AUDCLNT_E_DEVICE_INVALIDATED` recovery, lock-free `ringbuf::HeapRb` SPSC transfer, `QpcAudioPacer` silence synthesis and pause/resume sync, and `AudioCaptureManager`.

## Tasks Completed

1. **Task 1: WASAPI loopback and microphone MTA capture workers (`7de0da2`)**
   - Implemented `src/audio/capture.rs` with `AudioCaptureWorkerHandle`, `AudioStreamSharedState`, `AudioStreamKind` (`SystemLoopback` / `Microphone`), `WasapiErrorClass`, `classify_wasapi_error`, `next_recovery_backoff_ms`, and `decode_pcm_bytes_to_f32` (`f32`, `f64`, `i8`, `i16`, `i24`, `i32`).
   - Uses `wasapi::initialize_mta()` on dedicated worker threads (`ur-audio-sys`, `ur-audio-mic`), `StreamMode::EventsShared { autoconvert: true, buffer_duration_hns }`, and `event_handle.wait_for_event(20)` so `AUDCLNT_S_BUFFER_EMPTY` / idle periods decay meters cleanly without blocking shutdown.
   - Handles `AUDCLNT_BUFFERFLAGS_SILENT` cleanly and recovers from `AUDCLNT_E_DEVICE_INVALIDATED` (`0x88890004`) by setting `AudioStreamHealth::DisconnectedRecovering` + warning and retrying with bounded `250 ms -> 2000 ms` exponential backoff.
   - Added 3 unit tests (`device_invalidated_classification_and_backoff_bounds`, `decode_pcm_bytes_handles_f32_i16_and_i24`, `shared_state_nonblocking_ringbuf_drops_overflow_without_panic`).

2. **Task 2: `QpcAudioPacer` and `AudioCaptureManager` (`83300e3`)**
   - Implemented `src/audio/pacer.rs` with `QpcAudioPacer` producing fixed 20 ms stereo `f32le` chunks (`7680` bytes at 48 kHz, `7056` bytes at 44.1 kHz) via `bytemuck::cast_slice`, padding any `ringbuf` deficit with `0.0_f32` silence, and draining `ringbuf` while shifting `anchor_hns` across pause/resume.
   - Updated `src/audio/mod.rs` with `AudioCaptureManager` (`new`, `apply_settings`, `telemetry_snapshot`, `attach_recording_streams`, `detach_recording_streams`, `shutdown`).
   - Added 3 unit tests (`synthesizes_exact_zeroed_f32le_chunks_when_ringbuf_empty`, `pause_drains_ringbuf_and_resume_shifts_anchor_without_burst`, `audio_capture_manager_exposes_telemetry_and_attaches_detaches_consumers`).

## Verification

- `cargo test -j 1 --lib audio`: **16 passed, 0 failed** (3 in `audio::capture`, 2 in `audio::pacer`, 1 in `audio::tests`, plus 10 from Wave 1).
- `cargo clippy --all-targets -j 1 -- -D warnings`: **Passed with 0 warnings and 0 errors**.

## Deviations from Plan

None - plan executed as written.

## Observations for Wave 3

- `AudioCaptureManager::attach_recording_streams(mode)` returns `RecordingAudioConsumers { system, mic }` ready to be consumed by `QpcAudioPacer` instances feeding `\\.\pipe\ur_audio_sys_<pid>_<seq>` and `\\.\pipe\ur_audio_mic_<pid>_<seq>` in `src/recorder/pipe_writer.rs` / `src/recorder/mod.rs`.
- `AudioCaptureManager::telemetry_snapshot()` and `apply_settings(&settings)` are non-blocking and ready to be wired into `src/app.rs` for 60 Hz `AppSnapshot` updates and live Audio UI controls.

## Self-Check: PASSED

- Created/modified files verified on disk: `src/audio/capture.rs`, `src/audio/pacer.rs`, `src/audio/mod.rs`.
- Commits verified in git history: `7de0da2`, `83300e3`.
