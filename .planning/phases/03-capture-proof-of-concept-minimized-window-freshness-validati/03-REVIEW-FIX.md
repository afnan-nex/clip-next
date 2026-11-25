---
phase: 03-capture-proof-of-concept-minimized-window-freshness-validati
fixed_at: 2026-11-25T16:46:30Z
review_path: .planning/phases/03-capture-proof-of-concept-minimized-window-freshness-validati/03-REVIEW.md
iteration: 1
findings_in_scope: 6
fixed: 6
skipped: 0
status: all_fixed
---

# Phase 3: Code Review Fix Report

**Fixed at:** 2026-11-25T16:46:30Z
**Source review:** `.planning/phases/03-capture-proof-of-concept-minimized-window-freshness-validati/03-REVIEW.md`
**Iteration:** 1
**Verification environment:** Isolated worktree (`gsd-reviewfix/03-64336`) for per-finding checks/clippy, followed by full `cargo test --all-targets -j 1` (51 unit + 3 integration tests) and `cargo clippy --all-targets -j 1 -- -D warnings` in the main checkout after fast-forward.

**Summary:**
- Findings in scope: 6 (`CR-01`, `WR-01`, `WR-02`, `WR-04`, `WR-05`, `IN-03`)
- Fixed: 6
- Skipped: 0

## Fixed Issues

### CR-01: Unbounded thread and GDI/DIB handle leak when `PrintWindow` times out on a hung minimized window

**Files modified:** `src/capture/minimized_capture.rs`, `src/capture/frame_monitor.rs`
**Commit:** `515f95b`
**Applied fix:** Added a global `PROBE_IN_FLIGHT` `AtomicBool` guard with RAII reset on thread exit (`ProbeInFlightGuard`) in `probe_with_timeout_guarded` so at most one `ur-printwindow-probe` thread can be in flight at a time, and added `probe_blocked_until_restore` latching in `FrameFreshnessMonitor` on `MinimizedProbeOutcome::TimedOut` or `Hung` (resetting only on restore or a fresh non-black WGC frame). Added unit tests `repeated_probe_while_in_flight_does_not_spawn_second_thread` and `timed_out_or_hung_probe_latches_until_restore_or_fresh_frame`.

### WR-02: Minimized `PrintWindow` probe never triggers if WGC keeps emitting duplicate or black frames

**Files modified:** `src/capture/mod.rs`
**Commit:** `7cd4f4f`
**Applied fix:** Extracted `maybe_probe_minimized` and invoked it after `monitor.on_frame(...)` in the `Ok(mut frame)` arm as well as in the `Err(RecvTimeoutError::Timeout)` arm.

### WR-01: Early `?` exit in `run_wgc_monitor_fallback` skips WinRT `Close()` and event-token removal

**Files modified:** `src/capture/display_capture.rs`
**Commit:** `6307a81`
**Applied fix:** Added an RAII `WgcFallbackTeardown` drop guard around `StartCapture()` and the frame loop to guarantee `RemoveFrameArrived`, `RemoveClosed`, `session.Close()`, and `frame_pool.Close()` always run on exit, and replaced `?` inside `TryGetNextFrame()` with `let Ok(...) = ... else { continue; };`.

### WR-04: `pool_size` updated before `frame_pool.Recreate(...)` succeeds in `run_wgc_monitor_fallback`

**Files modified:** `src/capture/display_capture.rs`
**Commit:** `6307a81`
**Applied fix:** Updated `pool_size` and cleared `staging_cache` only inside the `Ok(())` branch of `frame_pool.Recreate(...)`.

### WR-05: Unhandled `.expect(...)` on worker thread spawn in capture backends

**Files modified:** `src/capture/backend.rs`, `src/capture/window_capture.rs`, `src/capture/display_capture.rs`, `src/capture/mod.rs`
**Commit:** `061b77e`
**Applied fix:** Added `CaptureStopHandle::stopped(...)` and handled `thread::Builder::spawn` `Err` in `WgcWindowCapture::start`, `DxgiDisplayCapture::start`, and `CaptureManagerHandle::start` by logging an error, reporting `CaptureStatus::Interrupted`, and returning a stopped handle without panicking.

### IN-03: Unchecked `i32` subtraction for `WINDOWPLACEMENT::rcNormalPosition`

**Files modified:** `src/capture/minimized_capture.rs`
**Commit:** `40a246b`
**Applied fix:** Replaced `rect.right - rect.left` and `rect.bottom - rect.top` with `saturating_sub`, rejected non-positive dimensions, and clamped valid dimensions to `1..=MAX_PROBE_DIMENSION`.

---

_Fixed: 2026-11-25T16:46:30Z_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
