---
phase: 03-capture-proof-of-concept-minimized-window-freshness-validati
plan: 02
subsystem: capture
tags: [dxgi, wgc, printwindow, freshness, luma, fnv1a, windows-crate]
dependency_graph:
  requires:
    - 03-01 (CaptureBackend, RawCaptureFrame, copy_d3d11_staging_bgra, 6-state CaptureStatus, CaptureMetrics, PreviewSlot)
    - 02-01 (WindowId, DisplayTarget, QpcClock, WinrtMtaGuard)
  provides:
    - DxgiDisplayCapture (adapter-matched DXGI Desktop Duplication, ACCESS_LOST backoff recovery, WGC CreateForMonitor fallback)
    - probe_minimized_window & probe_with_timeout (500ms isolated PrintWindow(PW_RENDERFULLCONTENT) probe, zero BitBlt)
    - FrameFreshnessMonitor (QPC 1.5s minimized probe / 2.5s Frozen thresholds, 32x32 FNV-1a hash, mean luma black-frame detector)
    - compatibility.rs (6-state CaptureStatus guidance and static/probe classification)
  affects:
    - 03-03 (App coordinator capture lifecycle, minimized probe orchestration, Dashboard & Capture Sources preview/status UI)
tech_stack:
  added: []
  patterns:
    - Adapter-matched D3D11 device creation via IDXGIFactory1::EnumAdapters1 + D3D_DRIVER_TYPE_UNKNOWN
    - Isolated disposable std::thread with bounded(1) recv_timeout(500ms) for cross-process PrintWindow(PW_RENDERFULLCONTENT)
    - Strided 32x32 FNV-1a pixel hash + ITU-R BT.601 luma check with visible-vs-minimized stale anchor separation
key_files:
  created:
    - src/capture/display_capture.rs
    - src/capture/minimized_capture.rs
    - src/capture/frame_monitor.rs
    - src/capture/compatibility.rs
  modified:
    - src/capture/mod.rs
decisions:
  - Separated stale_since_qpc_hns from last_fresh_qpc_hns on visible-to-minimized transitions so prior idle visible time does not prematurely trigger 1.5s probe or 2.5s Frozen immediately upon minimizing.
  - Defined PW_RENDERFULLCONTENT as PRINT_WINDOW_FLAGS(2u32) in minimized_capture.rs because windows 0.62.2 only emits PW_CLIENTONLY.
metrics:
  duration: ~5m
  completed_date: "2026-11-25"
status: complete
commits: 3
plan_head_before: be17913c44541335437d56d7b4f23360f3b3597a
plan_head_after: 56897acab4e4ef419a0b43e9846b1f9a3532508d
actuals:
  tokens: 14269
  tasks: 3
  commits: 3
---

# Phase 3 Plan 2: DXGI Display Capture, Sandboxed PrintWindow Probe & Frame Freshness Monitor Summary

**Implemented adapter-matched `DxgiDisplayCapture` with `ACCESS_LOST` backoff and WGC monitor fallback, 500 ms timeout-sandboxed `PrintWindow(PW_RENDERFULLCONTENT)` minimized-window probing (zero `BitBlt`), `FrameFreshnessMonitor` (1.5s minimized probe / 2.5s `Frozen` thresholds, FNV-1a hash, luma black-frame detection), and 6-state `compatibility.rs` status mapping.**

## Accomplishments

- **Task 1 (`ca9bd3b`):** Implemented `DxgiDisplayCapture` in `src/capture/display_capture.rs` with `IDXGIFactory1::EnumAdapters1` -> `EnumOutputs` `HMONITOR` matching, `D3D_DRIVER_TYPE_UNKNOWN` device creation, `DXGI_ERROR_WAIT_TIMEOUT` idle-desktop heartbeat, `DXGI_ERROR_ACCESS_LOST` bounded backoff recovery (`100ms`, `250ms`, `500ms`), and automatic fallback to WGC `CreateForMonitor` on `DXGI_ERROR_UNSUPPORTED` / `E_ACCESSDENIED`.
- **Task 2 (`65b8046`):** Implemented `probe_minimized_window` and `probe_with_timeout` in `src/capture/minimized_capture.rs` with `IsWindow` / `IsHungAppWindow` / `SendMessageTimeoutW(150ms)` pre-flight guards, `GetWindowPlacement` normal-rect sizing, RAII GDI cleanup, `PW_RENDERFULLCONTENT = PRINT_WINDOW_FLAGS(2u32)`, 500 ms `recv_timeout` without joining hung threads, and zero `BitBlt` usage.
- **Task 3 (`56897ac`):** Implemented `FrameFreshnessMonitor` (`src/capture/frame_monitor.rs`) with strided 32x32 FNV-1a pixel hashing, mean luma black-frame detection (`mean_luma < 2.0 && max_channel < 8`), `1.5s` (`15_000_000` HNS) minimized probe trigger, `2.5s` (`25_000_000` HNS) `Frozen` + `restore_suggested` threshold, and `src/capture/compatibility.rs` covering all 6 `CaptureStatus` states; exported all modules from `src/capture/mod.rs`.

## Verification

- `C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`: **PASSED** (0 warnings, 0 errors).
- `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1`: **PASSED** (`49` unit tests in `src/lib.rs`, `0` in `src/main.rs`, `3` integration tests in `tests/ffmpeg_discovery_tests.rs` — `52` total passed, `0` failed).
- `Select-String -Path "src\capture\*.rs" -Pattern "BitBlt"`: **0 matches**.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Anchored `stale_since_qpc_hns` on visible-to-minimized transitions**
- **Found during:** Task 3 (`minimized_probe_at_1_5s_and_frozen_at_2_5s_while_visible_stays_active`)
- **Issue:** When a visible window sat idle for >2.5s and was then minimized, falling back to `last_fresh_qpc_hns` from before minimization caused `should_probe_minimized` and `Frozen` to fire immediately instead of waiting 1.5s / 2.5s after minimization.
- **Fix:** Detected `!was_minimized && is_minimized` in `on_frame` and `on_idle_tick` to anchor `stale_since_qpc_hns` at the minimization timestamp.
- **Files modified:** `src/capture/frame_monitor.rs`
- **Commit:** `56897ac`

## Observations for Wave 3 (`03-03-PLAN.md`)

- `DxgiDisplayCapture::start` and `WgcWindowCapture::start` share the exact same signature (`(target, cursor_visible, frame_tx, status_tx) -> Self`) and implement `CaptureBackend`.
- `FrameFreshnessMonitor` is ready to run inside the Wave 3 capture coordinator loop, calling `should_probe_minimized` on idle ticks and dispatching `probe_minimized_window` off-loop or on a worker before feeding `on_minimized_probe_result` + `PreviewSlot::publish`.

## Self-Check: PASSED

- Created files exist: `src/capture/display_capture.rs`, `src/capture/minimized_capture.rs`, `src/capture/frame_monitor.rs`, `src/capture/compatibility.rs`
- Commits verified on `main`: `ca9bd3b`, `65b8046`, `56897ac`
- `cargo clippy --all-targets -j 1 -- -D warnings` and `cargo test --all-targets -j 1` passed after final code edit.
