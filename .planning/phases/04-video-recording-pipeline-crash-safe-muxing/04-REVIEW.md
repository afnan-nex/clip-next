---
phase: 04-video-recording-pipeline-crash-safe-muxing
reviewed: 2026-11-25T17:25:00Z
depth: standard
files_reviewed: 16
files_reviewed_list:
  - src/app.rs
  - src/capture/mod.rs
  - src/lib.rs
  - src/recorder/mod.rs
  - src/recorder/pacer.rs
  - src/recorder/pipe_writer.rs
  - src/recorder/presets.rs
  - src/recorder/recovery.rs
  - src/recorder/state.rs
  - src/storage/config.rs
  - src/storage/paths.rs
  - src/ui/dashboard.rs
  - src/ui/mod.rs
  - src/ui/recording.rs
  - src/utils/mod.rs
  - src/utils/types.rs
findings:
  critical: 1
  warning: 8
  info: 4
  total: 13
status: issues_found
---

# Phase 4: Code Review Report

**Reviewed:** 2026-11-25T17:25:00Z
**Depth:** standard
**Files Reviewed:** 16
**Status:** issues_found

## Summary

Reviewed all 16 source files added or modified in Phase 4 (`git diff f6cffbd..HEAD`, excluding `.planning/` artifacts and `tests/recording_pipeline.rs` from issue reporting). Note: `C:/Users/Admin/.gemini/antigravity/gsd-core/references/necessity-review.md` was unreadable (file does not exist), so necessity assessment is omitted from this report.

The Phase 4 implementation has a clean overall architecture: discrete `ffmpeg.exe` argument construction without shell interpolation, `first_pipe_instance(true)` outbound-only named pipes, bounded drop-oldest frame queues (`2..=16`), 9-state lifecycle validation, and atomic `.part.<ext>` finalization. However, adversarial review uncovered **1 Critical** deadlock bug in `NamedPipeVideoWriter::stop()` when FFmpeg stalls, **8 Warnings** covering minimized-window geometry locking, uncancelled startup blocking shutdown, QPC pacer busy-spinning/drift, pause-state UI lag, 0-byte stop recovery, closed-channel task leaks, Windows `rename` TOCTOU overwrite risk, and custom-resolution UI state bugs, plus **4 Info** code-quality items.

## Narrative Findings (AI reviewer)

## Critical Issues

### CR-01: Potential Deadlock / Infinite Hang in `NamedPipeVideoWriter::stop` When `ffmpeg.exe` Stalls

**File:** `src/recorder/pipe_writer.rs:342-373, 394-412`
**Issue:** `NamedPipeVideoWriter::stop()` calls `self.queue.close()` and then awaits `self.writer_task` (`handle.await`) **without any timeout** before reaching the 15-second `FFMPEG_STOP_GRACE_TIMEOUT` on `child.wait()`. Inside `run_pipe_writer_loop`, `server.write_all(&frame).await` and `server.flush().await` will block indefinitely if `ffmpeg.exe` hangs or stops draining the pipe (for example, a GPU driver stall in NVENC/QSV/AMF or disk I/O stall) once the kernel pipe buffer fills. Because `writer_task` never returns, the 15-second grace timeout and `child.kill()` are never reached, hanging both Stop and application exit (`UniversalRecorderApp::drop` -> `worker_handle.join()`).
**Fix:**
```rust
if let Some(handle) = self.writer_task.take() {
    match tokio::time::timeout(Duration::from_secs(5), handle).await {
        Ok(Ok(Err(err))) => {
            tracing::warn!(pipe = %self.pipe_name, error = %err, "pipe writer loop ended with error");
        }
        Ok(Err(err)) => {
            tracing::warn!(pipe = %self.pipe_name, error = %err, "pipe writer task panicked");
        }
        Err(_) => {
            tracing::warn!(pipe = %self.pipe_name, "pipe writer drain timed out; closing pipe server");
            // Abort handle if retained via AbortHandle, or race with child.kill()
        }
        Ok(Ok(Ok(()))) => {}
    }
}
```
Retaining an `AbortHandle` (or `tokio::select!` with `abort()`) ensures `NamedPipeServer` is dropped on timeout before awaiting `FFMPEG_STOP_GRACE_TIMEOUT` and `child.kill()`.

## Warnings

### WR-01: Minimized Window Capture With Preview Disabled Locks Pipe Geometry to Minimized Bounds

**File:** `src/app.rs:650-664, 727`
**Issue:** When `preview_enabled` is `false` (no active `CaptureManagerHandle` before recording starts), `metrics.source_width` and `metrics.source_height` are `0`. `resolve_source_dimensions()` falls back to `win.bounds.width` and `win.bounds.height`. For a minimized Win32 window, `GetWindowRect` returns iconified bounds (typically `160x28` or `0x0`, clamped to `2x2`). `RecordingSessionHandle::start` locks `pipe_w x pipe_h` to those bounds for the entire session, so even if the window is restored or `PrintWindow` delivers full-resolution frames, `normalize_bgra_frame` center-crops all frames to `160x28` or `2x2`.
**Fix:** When `metrics.source_width < 2` for a window source (especially when `win.is_minimized` is true), either query `GetWindowPlacement` (`rcNormalPosition`) for the window's restored dimensions or start capture and wait briefly for the first valid frame's dimensions before spawning `NamedPipeVideoWriter`.

### WR-02: `RecordingSessionHandle::start` Blocks Coordinator Loop and App Shutdown Without Cancellation

**File:** `src/app.rs:353-362, 545-570, 752` and `src/recorder/pipe_writer.rs:221-233`
**Issue:** `start_recording_session` awaits `RecordingSessionHandle::start(config)` inline inside `run_coordinator_loop` without a `CancellationToken`. If an encoder hangs during pipe initialization, `NamedPipeVideoWriter::start` waits up to `PIPE_CONNECT_TIMEOUT` (5s) per encoder in `encoder_chain`. During this time, `run_coordinator_loop` cannot process `UiCommand::Shutdown`, so closing the app blocks the main thread in `UniversalRecorderApp::drop` (`worker_handle.join()`) for up to 5s per encoder.
**Fix:** Pass `cancel_token.clone()` into `RecordingSessionHandle::start` / `NamedPipeVideoWriter::start` and include `_ = cancel_token.cancelled()` in the startup `tokio::select!`, killing `child` and returning early if cancelled.

### WR-03: `QpcCfrPacer` Busy-Spins on Moderate Stalls and Drops Time on >4-Frame Stalls

**File:** `src/recorder/pacer.rs:154, 238-243, 258-264` and `src/recorder/mod.rs:403-408`
**Issue:**
1. `frame_interval_hns = (10_000_000u64 / fps as u64).max(1)` truncates non-integer intervals (e.g., 60 FPS -> `166_666` HNS instead of `166_666.67`, drifting ~14.4 ms/hour).
2. When `now_hns` is 1–4 intervals past `next_tick_hns`, `poll_tick` advances `next_tick_hns` by only 1 interval, leaving `next_tick_hns <= now_hns`. `time_until_next_tick` then returns `Duration::ZERO`, causing `spawn_pacer_thread` to skip `std::thread::sleep` and busy-loop emitting burst duplicate frames.
3. When a stall exceeds 4 intervals, `next_tick_hns` jumps to `now_hns + frame_interval_hns` without emitting frames for the skipped duration, causing rawvideo CFR stream duration (`emitted_frames / fps`) to diverge from `active_elapsed_hns` (creating A/V desync risk once audio is muxed in Phase 5).
**Fix:** Compute tick deadlines from `session_start_hns + paused_accum_hns + (emitted_frames * 10_000_000) / fps as u64` to eliminate cumulative truncation drift, and align stall handling with audio PTS or cap catch-up cleanly without zero-sleep busy-spinning.

### WR-04: `Pause`/`Resume` State Lag in `AppSnapshot` and Unsynchronized `paused_flag`

**File:** `src/recorder/mod.rs:323-336` and `src/app.rs:571-592`
**Issue:** `RecordingSessionHandle::pause()` and `resume()` flip `paused_flag` immediately and send `SessionCommand::Pause`/`Resume` over `cmd_tx`, but do not update `status.telemetry.state`. Immediately afterward, `app.rs` calls `session.status()` and `apply_recording_status()`, which reads the stale state (`Recording` instead of `Paused`) until the next 200ms `telemetry_tick`. Additionally, `paused_flag` is mutated even if the session is already `Stopping`/`Completed` and rejects the state transition.
**Fix:** Update `status.telemetry.state` under `status.lock()` inside `pause()`/`resume()` (checking `transition_to` first) and only update `paused_flag` when the state transition succeeds.

### WR-05: Stopping Before First Frame Emitted Triggers `Recovering` -> `Failed` With 0-Byte `.part` File

**File:** `src/recorder/mod.rs:553-582`
**Issue:** If the user stops a recording before any frame is written to the pipe (or `ffmpeg.exe` exits non-zero on 0-frame input), `report.success` is `false`. `run_session_loop` falls through to `Recovering`, invokes `recover_partial_recording` on a 0-byte `.part` file, and transitions to `Failed` while leaving a 0-byte `.part.<ext>` file on disk.
**Fix:** When `stop_requested` is `true` and `report.frames_written == 0` (and `.part` is empty/0 bytes), remove the empty `.part` file instead of running `ffmpeg` recovery and transition with a clear non-recovery status.

### WR-06: Dropping `RecordingSessionHandle` Without `stop()` Leaks `run_session_loop` and `ffmpeg.exe`

**File:** `src/recorder/mod.rs:435-451`
**Issue:** In `run_session_loop`, the `Some(cmd) = cmd_rx.recv()` branch silently disables itself if `cmd_tx` is dropped (`recv()` returns `None`). If `RecordingSessionHandle` is dropped without calling `stop()`, the session loop, `ur-pacer` thread, and `ffmpeg.exe` continue running until FFmpeg exits on its own.
**Fix:** Match `maybe_cmd = cmd_rx.recv()` and on `None` set `stop_requested = true` and `break;` so cleanup runs deterministically.

### WR-07: Windows `std::fs::rename` TOCTOU Overwrite Window and `saturating_add` Infinite Loop in `recovery.rs`

**File:** `src/recorder/recovery.rs:65-72, 91-98`
**Issue:** `finalize_atomic_rename` checks `if final_path.exists()` and then calls `std::fs::rename(part_path, &target)`. On Windows, `std::fs::rename` uses `MOVEFILE_REPLACE_EXISTING`, so if another process creates `target` in the TOCTOU window between `exists()` and `rename()`, `rename()` silently overwrites it. Additionally, `next_available_path` increments `suffix` with `saturating_add(1)`, which would loop infinitely if `u32::MAX` were ever reached.
**Fix:** On Windows, use `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` (retrying with the next `_N` suffix on `ERROR_ALREADY_EXISTS`), and return an `io::Error` if `suffix` reaches `u32::MAX`.

### WR-08: Custom Resolution Input Buffer Stale / Disappears Mid-Typing in `src/ui/recording.rs`

**File:** `src/ui/recording.rs:456-487`
**Issue:** `recording_custom_res_buf` in `egui` temporary storage is never cleared when switching back to a preset resolution, so re-selecting `Custom (WxH)` restores stale text. Furthermore, if the user types a string that matches a preset in `RESOLUTION_OPTIONS` (e.g., `"1280x720"`), `settings.recording.resolution` updates immediately and hides the Custom WxH text box mid-edit.
**Fix:** Clear `buf_id` when a preset resolution is selected, and commit custom resolution edits only on `resp.lost_focus()` or Enter (or keep the custom input visible while custom mode is active).

## Info

### IN-01: Duplicated FFmpeg Input-Side Argument Construction

**File:** `src/recorder/pipe_writer.rs:155-180` and `src/recorder/presets.rs:248-285`
**Issue:** `NamedPipeVideoWriter::start` manually builds the same 23 input-side FFmpeg flags (`-hide_banner` through `-color_range tv`) as `build_ffmpeg_recording_args`, while `build_ffmpeg_recording_args` is only exercised in tests.
**Fix:** Extract a shared `build_ffmpeg_input_args` helper or pass the full argument vector from `build_ffmpeg_recording_args` into `NamedPipeVideoWriter::start`.

### IN-02: Case-Sensitive UI Lookup for `video_codec` and `format`

**File:** `src/ui/recording.rs:257-263, 351-355`
**Issue:** `VIDEO_CODECS` and `HW_PREFERENCES` match with `==` instead of canonicalizing aliases (`"hevc"`, `"x265"`, uppercase strings) supported by `VideoCodec::from_setting`, causing raw setting strings to appear in ComboBox labels if `settings.json` was edited externally.
**Fix:** Match using `eq_ignore_ascii_case` or `VideoCodec::from_setting` / `ContainerFormat::from_setting`.

### IN-03: High-Frequency `status.lock()` Contention and Per-Tick Frame Clones in `ur-pacer`

**File:** `src/recorder/mod.rs:392-401` and `src/recorder/pacer.rs:249-251`
**Issue:** `spawn_pacer_thread` locks `status` on every ~10ms iteration just to update `elapsed_ms`, and `QpcCfrPacer::poll_tick` clones `last_frame` before `normalize_bgra_frame` copies it again into `normalized.to_vec()`.
**Fix:** Track `elapsed_ms` via an `AtomicU64` (or update on emitted ticks) and normalize directly from a borrowed/shared frame reference.

### IN-04: `NamedPipeVideoWriter` Background Tasks Not Aborted on Drop

**File:** `src/recorder/pipe_writer.rs:115-126` and `src/recorder/mod.rs:245-254`
**Issue:** If `NamedPipeVideoWriter` is dropped without calling `stop()` (e.g., if `spawn_pacer_thread` fails), `writer_task`, `stdout_task`, and `stderr_task` are detached rather than aborted, and `paths.part_path` is left on disk when `spawn_pacer_thread` fails.
**Fix:** Implement `Drop` for `NamedPipeVideoWriter` to abort remaining `JoinHandle`s, and remove `paths.part_path` on `spawn_pacer_thread` error.

---

_Reviewed: 2026-11-25T17:25:00Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
