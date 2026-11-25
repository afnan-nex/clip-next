---
phase: 05-independent-wasapi-audio-a-v-synchronization
reviewed: 2026-11-25T18:42:00Z
depth: standard
files_reviewed: 20
files_reviewed_list:
  - Cargo.toml
  - src/app.rs
  - src/audio/capture.rs
  - src/audio/devices.rs
  - src/audio/meters.rs
  - src/audio/mod.rs
  - src/audio/pacer.rs
  - src/audio/resampler.rs
  - src/lib.rs
  - src/recorder/mod.rs
  - src/recorder/pipe_writer.rs
  - src/recorder/presets.rs
  - src/storage/config.rs
  - src/ui/audio.rs
  - src/ui/dashboard.rs
  - src/ui/mod.rs
  - src/ui/recording.rs
  - src/utils/mod.rs
  - src/utils/types.rs
  - tests/recording_pipeline.rs
findings:
  critical: 1
  warning: 4
  info: 3
  total: 8
status: issues_found
---

# Phase 5: Code Review Report

**Reviewed:** 2026-11-25T18:42:00Z
**Depth:** standard
**Files Reviewed:** 20
**Status:** issues_found

## Summary

Reviewed all 20 Phase 5 source and test files changed in `0f23f11..HEAD` covering independent WASAPI loopback/microphone capture (`src/audio/*`), `ringbuf`/`rubato` buffering and resampling, `QpcAudioPacer` and multi-pipe `NamedPipeVideoWriter` integration (`src/recorder/*`), coordinator wiring (`src/app.rs`), and audio UI controls/meters (`src/ui/*`).

Note: `necessity-review.md` was not present at the expected reference path, so necessity assessment (`necessity:`) was omitted from this review.

Overall, COM MTA initialization (`ensure_mta()` on dedicated worker threads), `ringbuf` non-blocking SPSC drop-oldest behavior (`try_lock()` + `vacant_len()`), `rubato` `FixedSync::Input` buffering, discrete FFmpeg CLI argument construction (no shell interpolation or device-name pipe interpolation), and `AudioSettings::clamp_validated()` are well structured. However, one **Critical** lifecycle bug permanently kills a WASAPI worker thread when a stream is disabled and re-enabled, and four **Warnings** cover active-recording settings races, synchronous COM/disk I/O on the coordinator loop, multi-pipe drain/connect handling, and backoff reset.

## Narrative Findings (AI reviewer)

## Critical Issues

### CR-01: Disabling an audio stream permanently terminates its WASAPI worker thread

**File:** `src/audio/capture.rs:409-413`, `src/audio/capture.rs:527-530`, `src/audio/mod.rs:69-103`
**Issue:** When a stream is disabled at runtime (`shared.set_enabled(false)`), `run_active_capture_session` stops the WASAPI stream and returns `Ok(())` (`src/audio/capture.rs:527-530`). In `run_wasapi_worker_loop` (`src/audio/capture.rs:409-413`), `Ok(())` breaks out of the worker loop and exits the thread permanently, even though `stop_flag` is still `false`. If the user later re-enables system audio or microphone without changing the device ID or sample rate, `AudioCaptureManager::apply_settings` (`src/audio/mod.rs:81-84`, `98-103`) only calls `set_enabled(true)` on the dead worker handle, so live meters and recording capture never resume.
**Fix:**
```rust
enum SessionExit {
    Disabled,
    DeviceInvalidated(String),
    RecoverableError(String),
}
```
Return `Err(SessionExit::Disabled)` when `!shared.is_enabled()` in `run_active_capture_session`, and handle `Err(SessionExit::Disabled)` in `run_wasapi_worker_loop` by continuing the `while !stop_flag.load(Ordering::Relaxed)` loop (entering the `!shared.is_enabled()` idle-wait branch) rather than breaking.

## Warnings

### WR-01: `SaveSettings` can respawn audio workers during an active recording and persists unclamped settings

**File:** `src/app.rs:677-688`, `src/audio/mod.rs:64-104`
**Issue:** `CoordinatorCommand::SaveSettings` unconditionally calls `audio_manager.apply_settings(&current_settings.audio)` (`src/app.rs:680`). If a `SaveSettings` command with a changed device ID or sample rate arrives while `active_recording.is_some()`, `apply_settings` stops and respawns the `AudioCaptureWorkerHandle`, which starts with `recording_producer = None` and silently orphans the active `RecordingSessionHandle`'s `HeapCons<f32>` (leaving the recording with silence). Additionally, `storage::save_atomic(&settings_path, &new_settings)` (`src/app.rs:688`) writes the unclamped `new_settings` instead of `current_settings` (clamped at line 679).
**Fix:** When `active_recording.is_some()`, avoid respawning workers on device/sample-rate changes (apply only live `muted` / `gain_percent` updates and defer device/rate respawn until recording stops), and pass `&current_settings` to `storage::save_atomic`.

### WR-02: Synchronous WASAPI COM enumeration and disk I/O run on the single-threaded coordinator loop

**File:** `src/app.rs:688-708`, `src/app.rs:1147-1177`, `src/ui/audio.rs:228-240`
**Issue:** `refresh_audio_devices` (`src/app.rs:1147-1177`) calls `enumerate_playback_devices()` and `enumerate_microphone_devices()` synchronously on the `ur-mta-worker` `current_thread` Tokio runtime (on startup, manual refresh, and every `hotplug_notify` event). A slow or stalled audio driver COM property query will block `poll_active_recording`, `StopRecording`, and 60 Hz audio telemetry updates. Likewise, dragging the microphone gain slider (`src/ui/audio.rs:228-240`) emits `SaveSettings` on every change, triggering synchronous `save_atomic` (`sync_all` + `rename`) and `run_disk_validation` on the coordinator thread.
**Fix:** Offload `enumerate_playback_devices` / `enumerate_microphone_devices` to `tokio::task::spawn_blocking` (entering COM MTA with `ComMtaGuard::enter_mta()`, matching `run_source_enumeration`), and debounce `SaveSettings` disk writes or move `save_atomic` / `run_disk_validation` to `spawn_blocking`.

### WR-03: Unchecked audio pipe connect at startup and sequential drain timeouts in `NamedPipeVideoWriter::stop`

**File:** `src/recorder/pipe_writer.rs:400-411`, `src/recorder/pipe_writer.rs:584-622`
**Issue:** In `start_with_audio_cancel`, startup only awaits `server.connect()` for the video pipe and sleeps 120 ms (`src/recorder/pipe_writer.rs:413-488`), without checking whether `audio_writer_tasks` actually connected. In `NamedPipeVideoWriter::stop` (`src/recorder/pipe_writer.rs:584-622`), `writer_task` and each task in `audio_writer_tasks` are awaited sequentially with `PIPE_WRITER_DRAIN_TIMEOUT` (3 s each), which can stack up to 9 s of drain delay if all three pipes stall.
**Fix:** Drain `writer_task` and `audio_writer_tasks` concurrently (e.g., via `tokio::join!` / `futures::future::join_all`) so the maximum drain wait is bounded to 3 s, and monitor audio pipe connection failures during startup.

### WR-04: `backoff_ms` is not reset after a healthy WASAPI capture session

**File:** `src/audio/capture.rs:399-448`
**Issue:** `backoff_ms` starts at `RECOVERY_BACKOFF_MIN_MS` (250 ms) and doubles up to `RECOVERY_BACKOFF_MAX_MS` (2000 ms) on `DeviceInvalidated` or `RecoverableError`, but is never reset back to 250 ms after a session successfully opens and streams. A later disconnect after hours of healthy operation will immediately wait 2000 ms on its first retry.
**Fix:** Reset `backoff_ms = RECOVERY_BACKOFF_MIN_MS` whenever `run_active_capture_session` successfully starts streaming (e.g., pass `&mut backoff_ms` or reset on session start).

## Info

### IN-01: Step discontinuity in `apply_gain_and_mute` soft-clipping knee

**File:** `src/audio/meters.rs:105-109`
**Issue:** `if scaled.abs() > 0.95 { scaled.tanh() } else { scaled }` has a jump discontinuity at `0.95` because `0.95_f32.tanh() ≈ 0.740`.
**Fix:** Shape the knee continuously above `0.95` (e.g., `scaled.signum() * (0.95 + 0.05 * ((scaled.abs() - 0.95) / 0.05).tanh())`).

### IN-02: `linear_to_meter_fraction` does not guard `NaN` inputs

**File:** `src/ui/mod.rs:479-486`
**Issue:** `linear.clamp(0.0, 1.0)` propagates `NaN` if a non-finite value ever reaches `render_audio_meter_bar`.
**Fix:** Return `(0.0, -60.0)` early when `!linear.is_finite()`.

### IN-03: `NamedPipeVideoWriter` shares `bytes_written` across video and audio pipes

**File:** `src/recorder/pipe_writer.rs:399`, `src/recorder/mod.rs:646`
**Issue:** Video and audio pipe writer loops both increment `bytes_written`, which `run_session_loop` compares with `progress.total_size_bytes` (`bytes.max(progress.total_size_bytes)`), causing `telemetry.bytes_written` to report raw uncompressed pipe bytes rather than encoded output size while recording.
**Fix:** Prefer `progress.total_size_bytes` when `> 0` for encoded file size telemetry, or track video/audio pipe bytes separately.

---

_Reviewed: 2026-11-25T18:42:00Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
