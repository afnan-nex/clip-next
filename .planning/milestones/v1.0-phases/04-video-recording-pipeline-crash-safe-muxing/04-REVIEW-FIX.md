---
phase: 04-video-recording-pipeline-crash-safe-muxing
fixed_at: 2026-11-25T17:35:00Z
review_path: .planning/phases/04-video-recording-pipeline-crash-safe-muxing/04-REVIEW.md
iteration: 1
findings_in_scope: 9
fixed: 9
skipped: 0
status: all_fixed
---

# Phase 4: Code Review Fix Report

**Fixed at:** 2026-11-25T17:35:00Z
**Source review:** `.planning/phases/04-video-recording-pipeline-crash-safe-muxing/04-REVIEW.md`
**Iteration:** 1

**Summary:**
- Findings in scope: 9 (1 Critical, 8 Warning; plus `IN-04` `Drop` abort guard paired with `CR-01`)
- Fixed: 9
- Skipped: 0

**Verification Environment:**
- Per-fix compilation checks (`cargo check --lib -j 1`) and `cargo clippy --all-targets -j 1 -- -D warnings` ran in isolated worktree `.agents/worktrees/rf-04-1795627476` before fast-forwarding `main`.
- Final full verification ran in the main checkout after fast-forwarding `main`:
  - `cargo clippy --all-targets -j 1 -- -D warnings`: passed (0 warnings)
  - `cargo test --all-targets -j 1`: passed (`68` unit tests in `src/lib.rs`, `3` integration tests in `tests/ffmpeg_discovery_tests.rs`, `4` integration tests in `tests/recording_pipeline.rs` — `75` passed, `0` failed)
  - `Select-String -Path "src\ui\*.rs" -Pattern "use windows"`: `0` matches

## Fixed Issues

### CR-01: Potential Deadlock / Infinite Hang in `NamedPipeVideoWriter::stop` When `ffmpeg.exe` Stalls (plus `IN-04` Drop Guard)

**Files modified:** `src/recorder/pipe_writer.rs`
**Commit:** `50fe6ef`
**Applied fix:** Bounded `self.writer_task` drain in `NamedPipeVideoWriter::stop()` with `PIPE_WRITER_DRAIN_TIMEOUT` (3 seconds); on timeout, aborted and awaited `handle` to drop the `NamedPipeServer` before proceeding to `FFMPEG_STOP_GRACE_TIMEOUT` and `child.kill()`. Implemented `Drop` for `NamedPipeVideoWriter` to abort background tasks (`writer_task`, `stdout_task`, `stderr_task`) and `start_kill()` any remaining `ffmpeg.exe` child. Added unit test `stop_completes_within_timeout_when_pipe_reader_stalls`.

### WR-01: Minimized Window Capture With Preview Disabled Locks Pipe Geometry to Minimized Bounds

**Files modified:** `src/capture/mod.rs`, `src/app.rs`
**Commit:** `aec069a`
**Applied fix:** Added `crate::capture::query_window_normal_dimensions(window_id)` using `GetWindowPlacement` (`rcNormalPosition`) inside `src/capture/mod.rs` (keeping `windows` crate isolated from `src/ui/*`). Updated `resolve_source_dimensions` in `src/app.rs` to query normal bounds when `metrics` has no valid frame dimensions and a window is minimized or has iconified bounds.

### WR-02: `RecordingSessionHandle::start` Blocks Coordinator Loop and App Shutdown Without Cancellation

**Files modified:** `src/recorder/pipe_writer.rs`, `src/recorder/mod.rs`, `src/app.rs`
**Commit:** `c14dcdb`
**Applied fix:** Added `NamedPipeVideoWriter::start_with_cancel` and `RecordingSessionHandle::start_with_cancel` accepting a `CancellationToken` (while preserving `start` wrappers for existing callers). Included `cancel_token.cancelled()` in both `server.connect()` and the 120ms post-connect health check, killing `ffmpeg.exe` and aborting the encoder fallback chain immediately on shutdown. Wired `cancel_token` from `run_coordinator_loop` -> `start_recording_session` -> `RecordingSessionHandle::start_with_cancel`.

### WR-03: `QpcCfrPacer` Busy-Spins on Moderate Stalls and Drops Time on >4-Frame Stalls

**Files modified:** `src/recorder/pacer.rs`, `src/recorder/mod.rs`, `tests/recording_pipeline.rs`
**Commits:** `8b1d068`, `7ef2bf4`
**Applied fix:** Replaced cumulative integer-division `frame_interval_hns` additions with exact rational frame-index deadlines (`anchor_hns + (delta_frames * 10_000_000) / fps`). Added `poll_tick_catchup` so moderate stalls emit due duplicate frames and advance `next_tick_hns` strictly past `now_hns` (eliminating zero-sleep busy-spinning) while extreme stalls beyond `max_catchup` re-anchor cleanly. Updated `spawn_pacer_thread` to use `poll_tick_catchup` and updated `tests/recording_pipeline.rs` to advance with exact rational 15 FPS timestamps. Added unit tests `rational_tick_deadlines_eliminate_60fps_cumulative_drift` and `stall_catchup_advances_next_tick_past_now_without_busyspin`.

### WR-04, WR-05, WR-06: Pause State Sync, 0-Frame Stop Cleanup, and Dropped-Handle Shutdown

**Files modified:** `src/recorder/mod.rs`
**Commit:** `6e25bc4`
**Applied fix:**
- **WR-04:** `RecordingSessionHandle::pause()` and `resume()` now validate and apply `guard.telemetry.state.transition_to(...)` under `status.lock()` before updating `paused_flag`, eliminating UI state lag and preventing `paused_flag` mutation in invalid states.
- **WR-05:** When `stop_requested` is `true` with `report.frames_written == 0 && !report.success`, `run_session_loop` deletes the empty `.part` file and transitions cleanly to `Completed` with `output_path = None` and an informative notice instead of triggering `Recovering` -> `Failed`.
- **WR-06:** `run_session_loop` now treats `cmd_rx.recv() == None` (dropped `RecordingSessionHandle`) and `cancel_token.cancelled()` as stop signals so `ur-pacer` and `ffmpeg.exe` never leak. Also cleans up `paths.part_path` if `spawn_pacer_thread` fails.

### WR-07: Windows `std::fs::rename` TOCTOU Overwrite Window and `saturating_add` Infinite Loop in `recovery.rs`

**Files modified:** `src/recorder/recovery.rs`
**Commit:** `999e20b`
**Applied fix:** Bounded `next_available_path` to `MAX_UNIQUE_PATH_ATTEMPTS` (`10_000`), returning `io::ErrorKind::AlreadyExists` if exhausted. Replaced `exists()` + `std::fs::rename` in `finalize_atomic_rename` with non-overwriting `std::fs::hard_link` + `remove_file` (and `OpenOptions::new().write(true).create_new(true)` fallback on `Unsupported`/`CrossesDevices`), retrying `_2.._10000` on `AlreadyExists`.

### WR-08: Custom Resolution Input Buffer Stale / Disappears Mid-Typing in `src/ui/recording.rs`

**Files modified:** `src/ui/recording.rs`
**Commit:** `5db85e2`
**Applied fix:** Added explicit `recording_custom_res_mode` temp state so selecting `Custom (WxH)` keeps the custom input visible even if a typed value matches a preset, commits preset-matching values on `lost_focus()` / `Enter`, and clears `recording_custom_res_buf` when switching back to a preset resolution.

---

_Fixed: 2026-11-25T17:35:00Z_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
