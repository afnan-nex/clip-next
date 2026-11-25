---
phase: 05-independent-wasapi-audio-a-v-synchronization
fixed_at: 2026-11-25T18:50:10Z
review_path: .planning/phases/05-independent-wasapi-audio-a-v-synchronization/05-REVIEW.md
iteration: 1
findings_in_scope: 6
fixed: 6
skipped: 0
status: all_fixed
---

# Phase 5: Code Review Fix Report

**Fixed at:** 2026-11-25T18:50:10Z
**Source review:** `.planning/phases/05-independent-wasapi-audio-a-v-synchronization/05-REVIEW.md`
**Iteration:** 1

**Summary:**
- Findings in scope: 6 (`CR-01`, `WR-01`, `WR-02`, `WR-03`, `WR-04`, plus requested `IN-02`; `IN-01` and `IN-03` were left out of scope per fix targets)
- Fixed: 6
- Skipped: 0

**Verification Environment:**
- Per-fix `cargo check` and initial `cargo clippy` ran in the isolated git worktree (`gsd-reviewfix/05-67524`).
- Full `cargo test --all-targets -j 1` (87 lib unit tests + 3 discovery tests + 5 recording pipeline integration tests = 95 passed, 0 failed), `cargo clippy --all-targets -j 1 -- -D warnings` (0 warnings), and UI import check (`Select-String -Path "src\ui\*.rs" -Pattern "use (windows|wasapi)"` = 0 matches) ran in the main checkout after fast-forward merge (`2e12318`).

## Fixed Issues

### CR-01: Disabling an audio stream permanently terminates its WASAPI worker thread

**Files modified:** `src/audio/capture.rs`, `src/audio/mod.rs`
**Commit:** `f0a922e`
**Applied fix:** Added `SessionExit::Disabled` so `run_active_capture_session` stops the WASAPI client and returns `Err(SessionExit::Disabled)` instead of `Ok(())` when `!shared.is_enabled()`. Handled `Err(SessionExit::Disabled)` in `run_wasapi_worker_loop` by resetting `backoff_ms` and continuing the outer loop into the idle-wait branch. Also added `AudioCaptureWorkerHandle::is_finished()` and updated `AudioCaptureManager::apply_settings` to respawn any finished worker handle.

### WR-04: `backoff_ms` is not reset after a healthy WASAPI capture session

**Files modified:** `src/audio/capture.rs`
**Commit:** `f0a922e`
**Applied fix:** Passed `backoff_ms: &mut u64` into `run_active_capture_session` and reset `*backoff_ms = RECOVERY_BACKOFF_MIN_MS` immediately after `audio_client.start_stream()` succeeds.

### WR-01: `SaveSettings` can respawn audio workers during an active recording and persists unclamped settings

**Files modified:** `src/app.rs`, `src/audio/mod.rs`
**Commit:** `3d4d424`
**Applied fix:** Added `AudioCaptureManager::apply_live_controls` for mute/gain-only updates without respawning workers or detaching recording SPSC producers. Updated `CoordinatorCommand::SaveSettings` to clamp `new_settings.audio` in place before persisting `current_settings`, call `apply_live_controls` when `active_recording.is_some()`, and apply full `audio_manager.apply_settings(&current_settings.audio)` after recording stops in `poll_active_recording` and `stop_recording_session`.

### WR-02: Synchronous WASAPI COM enumeration and disk I/O run on the single-threaded coordinator loop

**Files modified:** `src/app.rs`, `src/ui/audio.rs`
**Commit:** `045df5c`
**Applied fix:** Converted `refresh_audio_devices` to `async` using `tokio::task::spawn_blocking` with `ComMtaGuard::enter_mta()`. Offloaded `storage::save_atomic` and `storage::validate_output_directory` in `CoordinatorCommand::SaveSettings` to `tokio::task::spawn_blocking`. Updated the microphone gain slider in `src/ui/audio.rs` to emit `SaveSettings` on `drag_stopped()` or non-drag `changed()` rather than every drag frame.

### WR-03: Unchecked audio pipe connect at startup and sequential drain timeouts in `NamedPipeVideoWriter::stop`

**Files modified:** `src/recorder/pipe_writer.rs`
**Commit:** `01d07c4`, `2e12318`
**Applied fix:** Added per-audio-pipe `oneshot` connect status channels checked non-blockingly after `server.connect()` and the 120 ms post-connect probe (avoiding deadlocks with FFmpeg's sequential input opening while surfacing audio pipe connect failures). Bounded `NamedPipeVideoWriter::stop` across video and audio pipe writer tasks using a single shared `drain_deadline = Instant::now() + PIPE_WRITER_DRAIN_TIMEOUT` via `tokio::time::timeout_at`.

### IN-02: `linear_to_meter_fraction` does not guard `NaN` inputs

**Files modified:** `src/ui/mod.rs`
**Commit:** `9cda850`
**Applied fix:** Added an early `if !linear.is_finite() { return (0.0, -60.0); }` guard in `linear_to_meter_fraction`.

---

_Fixed: 2026-11-25T18:50:10Z_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
