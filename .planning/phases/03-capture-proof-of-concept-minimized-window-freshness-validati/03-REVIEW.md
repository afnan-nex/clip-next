---
phase: 03-capture-proof-of-concept-minimized-window-freshness-validati
reviewed: 2026-11-25T16:41:00Z
depth: standard
files_reviewed: 14
files_reviewed_list:
  - Cargo.toml
  - src/utils/types.rs
  - src/capture/backend.rs
  - src/capture/preview.rs
  - src/capture/window_capture.rs
  - src/capture/display_capture.rs
  - src/capture/minimized_capture.rs
  - src/capture/frame_monitor.rs
  - src/capture/compatibility.rs
  - src/capture/mod.rs
  - src/app.rs
  - src/ui/mod.rs
  - src/ui/dashboard.rs
  - src/ui/sources.rs
findings:
  critical: 1
  warning: 5
  info: 3
  total: 9
status: issues_found
---

# Phase 3: Code Review Report

**Reviewed:** 2026-11-25T16:41:00Z
**Depth:** standard
**Files Reviewed:** 14
**Status:** issues_found

## Summary

Reviewed all Phase 3 capture, freshness-monitoring, preview, and UI integration changes (`git diff bfbd6dd..HEAD`, 14 source files in scope) for correctness, COM/WinRT lifetime safety, D3D11/GDI resource management, UI responsiveness, ASVS L1 security, and code quality. Note: `~/.gemini/antigravity/gsd-core/references/necessity-review.md` was not present/readable in this environment, so necessity classification is omitted.

Overall, the Phase 3 architecture is well-structured: COM/WinRT MTA initialization (`WinrtMtaGuard`/`ComMtaGuard`), GDI RAII guards (`ScreenDcGuard`/`MemDcGuard`/`BitmapGuard`/`SelectGuard`), checked staging-buffer arithmetic (`copy_d3d11_staging_bgra`), capacity-1 `PreviewSlot` overwriting, and non-blocking `ui`/`ur-mta-worker` separation are all solid. However, adversarial review identified **1 Critical** resource-exhaustion issue, **5 Warnings**, and **3 Info** items that should be addressed.

## Narrative Findings (AI reviewer)

### Critical Issues

### CR-01: Unbounded thread and GDI/DIB handle leak when `PrintWindow` times out on a hung minimized window

**File:** `src/capture/minimized_capture.rs:47-68, 72-102` and `src/capture/frame_monitor.rs:257-275, 306-311`
**Issue:** `probe_with_timeout` intentionally spawns an isolated `ur-printwindow-probe` thread and returns `MinimizedProbeOutcome::TimedOut` after 500 ms without joining the worker thread. However, `FrameFreshnessMonitor::should_probe_minimized` only throttles by `now_hns - last_probe_qpc_hns >= MINIMIZED_PROBE_THRESHOLD_HNS` (1.5s) and does not disable or back off probing after `MinimizedProbeOutcome::TimedOut`. If a minimized target window responds to `WM_NULL` in `SendMessageTimeoutW` but blocks inside `PrintWindow(PW_RENDERFULLCONTENT)` for >500 ms, `CaptureManagerHandle` will spawn a new leaked OS thread every 1.5 seconds indefinitely, each holding a `ScreenDC`, `MemDC`, and up to `7680x7680x4` (~235 MB) `CreateDIBSection` bitmap—risking GDI handle exhaustion and out-of-memory crashes.
**Fix:**
```rust
// In FrameFreshnessMonitor: track `probe_blocked_until_restore: bool`
// Set to `true` in `on_minimized_probe_result` on `MinimizedProbeOutcome::TimedOut` (or after N consecutive timeouts),
// reset to `false` when `!is_minimized`, and return `false` in `should_probe_minimized` while set.
// Additionally, guard `probe_with_timeout` with a static `AtomicUsize` in-flight counter so a new
// `ur-printwindow-probe` thread is never spawned while a previous hung probe thread is still active.
```

### Warnings

### WR-01: Early `?` exit in `run_wgc_monitor_fallback` skips WinRT `Close()` and event-token removal

**File:** `src/capture/display_capture.rs:432, 448-450, 470-473`
**Issue:** Inside the `while let Ok(frame) = frame_pool.TryGetNextFrame()` loop in `run_wgc_monitor_fallback`, `frame.ContentSize()?`, `frame.Surface()?`, `surface.cast()?`, and `access.GetInterface()?` propagate errors with `?`. Any transient frame error (such as `RO_E_CLOSED` during display disconnect or resolution change) exits `run_wgc_monitor_fallback` immediately, bypassing `frame_pool.RemoveFrameArrived`, `item.RemoveClosed`, `session.Close()`, and `frame_pool.Close()`. Leaving `Direct3D11CaptureFramePool` unclosed can retain the `FrameArrived` callback delegate and `wake_tx` sender.
**Fix:** Replace `?` inside the `TryGetNextFrame()` loop with `let Ok(...) = ... else { continue; };` (matching `src/capture/window_capture.rs:247-278`), or wrap `session` and `frame_pool` in a `Drop` guard that always removes tokens and calls `Close()`.

### WR-02: Minimized `PrintWindow` probe never triggers if WGC keeps emitting duplicate or black frames

**File:** `src/capture/mod.rs:141-198`
**Issue:** `monitor.should_probe_minimized(...)` and `probe_minimized_window(win.id)` are only called inside the `Err(RecvTimeoutError::Timeout)` arm of `frame_rx.recv_timeout(Duration::from_millis(80))`. If WGC continues delivering frames (e.g., repeated identical frames or black frames at 30–60 FPS) while the window is minimized, `recv_timeout` always returns `Ok(frame)` and never hits `Timeout`. Consequently, `PrintWindow` fallback is never attempted and the status jumps straight to `CaptureStatus::Frozen` at 2.5s.
**Fix:** Extract the minimized probe check so it also runs after `monitor.on_frame(...)` in the `Ok(mut frame)` arm whenever `monitor.should_probe_minimized(clock.now_hns(), is_minimized)` is `true`.

### WR-03: `DisplayTarget::EntireDesktop` silently captures only the primary monitor

**File:** `src/capture/display_capture.rs:149-156`
**Issue:** `resolve_target_hmonitor` maps `DisplayTarget::EntireDesktop` to `MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)`, which resolves only the primary monitor's `HMONITOR`. On multi-monitor systems, selecting "Entire Desktop" (whose UI card displays full virtual-desktop dimensions) silently captures only the primary monitor.
**Fix:** Implement multi-monitor virtual desktop compositing for `DisplayTarget::EntireDesktop`, or clearly surface in the UI/compatibility metadata that `EntireDesktop` currently captures the primary monitor only.

### WR-04: `pool_size` updated before `frame_pool.Recreate(...)` succeeds in `run_wgc_monitor_fallback`

**File:** `src/capture/display_capture.rs:437-446`
**Issue:** `pool_size = content_size` and `staging_cache = None` are assigned unconditionally before `let _ = frame_pool.Recreate(...)`. If `Recreate` fails, `pool_size` becomes out of sync with the actual frame pool dimensions and subsequent frames at that size will not retry `Recreate`.
**Fix:** Only update `pool_size` and clear `staging_cache` when `frame_pool.Recreate(...)` returns `Ok(())`, matching `src/capture/window_capture.rs:257-268`.

### WR-05: Unhandled `.expect(...)` on worker thread spawn in capture backends

**File:** `src/capture/mod.rs:83`, `src/capture/window_capture.rs:110`, `src/capture/display_capture.rs:131`
**Issue:** `CaptureManagerHandle::start`, `WgcWindowCapture::start`, and `DxgiDisplayCapture::start` call `.expect("failed to spawn ... thread")` on the `ur-mta-worker` coordinator thread. If OS thread creation fails, the entire coordinator thread panics instead of reporting `CaptureStatus::Interrupted`.
**Fix:** Return `std::io::Result<Self>` from `start(...)` or handle `thread::Builder::spawn` errors by emitting `CaptureStatus::Interrupted` and returning a stopped handle.

### Info

### IN-01: Unused classification helpers in `src/capture/compatibility.rs`

**File:** `src/capture/compatibility.rs:15-45`
**Issue:** `classify_static_window_status` and `classify_minimized_probe_status` are only invoked in `#[cfg(test)]` unit tests and have no production callers.
**Fix:** Either wire `classify_static_window_status` into initial source selection in `src/app.rs` or remove the unused helpers if `FrameFreshnessMonitor` owns all status transitions.

### IN-02: Duplicated D3D11/WGC setup, session options, and staging copy logic

**File:** `src/capture/window_capture.rs:138-219, 345-370` and `src/capture/display_capture.rs:355-495, 497-547`
**Issue:** Both modules duplicate D3D11 device creation, `SetMultithreadProtected(true)`, `CreateDirect3D11DeviceFromDXGIDevice`, `ApiInformation` session option configuration, and staging texture creation/mapping.
**Fix:** Extract shared D3D11/WGC helpers into `src/capture/backend.rs` (or a shared submodule).

### IN-03: Unchecked `i32` subtraction for `WINDOWPLACEMENT::rcNormalPosition`

**File:** `src/capture/minimized_capture.rs:165-166`
**Issue:** `(rect.right - rect.left)` and `(rect.bottom - rect.top)` use unchecked `i32` subtraction.
**Fix:** Use `rect.right.saturating_sub(rect.left).clamp(0, MAX_PROBE_DIMENSION)` and `rect.bottom.saturating_sub(rect.top).clamp(0, MAX_PROBE_DIMENSION)`.

---

_Reviewed: 2026-11-25T16:41:00Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
