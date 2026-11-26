---
phase: 03-capture-proof-of-concept-minimized-window-freshness-validati
plan: 01
subsystem: capture
tags: [wgc, d3d11, preview, winrt, windows-crate]
dependency_graph:
  requires:
    - 02-01 (enumeration DTOs, WindowId, QpcClock, WinrtMtaGuard)
  provides:
    - 6-state CaptureStatus, ActiveBackend, CaptureMetrics, PreviewFrame DTOs
    - CaptureBackend trait, RawCaptureFrame, CaptureStopHandle, checked copy_d3d11_staging_bgra
    - Capacity-1 PreviewSlot and <=960x540 aspect-preserving BGRA->RGBA downscaler
    - WgcWindowCapture (CreateFreeThreaded, B8G8R8A8UIntNormalized, D-04 border/cursor guards)
  affects:
    - 03-02 (DXGI display capture, PrintWindow minimized probe, frame_monitor)
    - 03-03 (App coordinator capture lifecycle, Dashboard & Capture Sources preview UI)
tech_stack:
  added:
    - windows 0.62.2 features (Foundation_Metadata, Graphics_Capture, Graphics_DirectX, Graphics_DirectX_Direct3D11, Win32_Graphics_Direct3D, Win32_Graphics_Direct3D11, Win32_Graphics_Dxgi, Win32_Graphics_Dxgi_Common, Win32_Storage_Xps, Win32_System_WinRT_Direct3D11, Win32_System_WinRT_Graphics_Capture)
  patterns:
    - Dedicated WinrtMtaGuard thread for CreateFreeThreaded WGC
    - Zero-lock FrameArrived callback signaling bounded(1) crossbeam wake channel
    - Checked RowPitch staging copy and capacity-1 overwrite PreviewSlot
key_files:
  created:
    - src/capture/backend.rs
    - src/capture/preview.rs
    - src/capture/window_capture.rs
  modified:
    - Cargo.toml
    - src/utils/types.rs
    - src/utils/mod.rs
    - src/app.rs
    - src/capture/mod.rs
decisions:
  - Added ID3D11Multithread::SetMultithreadProtected(true) on the WGC D3D11 device so CreateFreeThreaded FrameArrived callbacks and worker thread staging copies are thread-safe.
  - Updated AppSnapshot::initial_snapshot and UiCommand match in src/app.rs with default values / placeholder arms so the crate compiles cleanly ahead of Wave 3 coordinator integration.
metrics:
  duration: ~7m
  completed_date: "2026-11-25"
status: complete
commits: 3
plan_head_before: 1bfe3048933b9693cbf7f271b6d13b65f7c8bc72
plan_head_after: 2ba3fb9473b4942bc7081f4b2bd6d143bd9dcaea
actuals:
  tokens: 9445
  tasks: 3
  commits: 3
---

# Phase 3 Plan 1: WGC Window Capture, 6-State DTOs & PreviewSlot Summary

**Implemented the Phase 3 tracer slice: `windows 0.62.2` WGC/D3D11/DXGI/Xps feature flags, 6-state `CaptureStatus` and `CaptureMetrics` DTOs, capacity-1 `<=960x540` `PreviewSlot`, and `WgcWindowCapture` (`CreateFreeThreaded`, `B8G8R8A8UIntNormalized`, D-04 border/cursor guards).**

## Accomplishments

- **Task 1 (`fb93979`):** Enabled all required `windows 0.62.2` capture features in `Cargo.toml` with zero new external crates; added `CaptureStatus` (6 states), `ActiveBackend`, `CaptureMetrics`, `PreviewFrame`, and `UiCommand::{SetPreviewEnabled, RestoreMinimizedWindow}` to `src/utils/types.rs` (+ `src/utils/mod.rs`); implemented `CaptureBackend`, `RawCaptureFrame`, `CaptureStopHandle`, and checked `copy_d3d11_staging_bgra` in `src/capture/backend.rs`; implemented aspect-preserving `<=960x540` BGRA->RGBA downscaler and capacity-1 `PreviewSlot` in `src/capture/preview.rs`.
- **Task 2 (`2c6d520`):** Implemented `WgcWindowCapture` in `src/capture/window_capture.rs` using `WinrtMtaGuard::enter_mta()`, `D3D11_CREATE_DEVICE_BGRA_SUPPORT`, `ID3D11Multithread::SetMultithreadProtected(true)`, `CreateFreeThreaded` (`B8G8R8A8UIntNormalized`), `ApiInformation::IsPropertyPresent`-guarded `IsCursorCaptureEnabled` / `IsBorderRequired(false)`, zero-lock `FrameArrived` (`bounded(1)` wake), `ContentSize` resize `Recreate`, `item.Closed` handling, and strict teardown order (`RemoveFrameArrived`/`RemoveClosed` -> `session.Close()` -> `frame_pool.Close()`).
- **Task 3 (`2ba3fb9`):** Wired public module exports and UI-safe DTO re-exports in `src/capture/mod.rs` and resolved a `clippy::useless_vec` lint in `src/capture/backend.rs`.

## Verification

- `C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -- -D warnings`: **PASSED** (0 warnings, 0 errors).
- `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1`: **PASSED** (`39` unit tests in `src/lib.rs`, `0` in `src/main.rs`, `3` integration tests in `tests/ffmpeg_discovery_tests.rs` — `42` total passed, `0` failed).
  - *Note for Wave 2:* Running `cargo test --all-targets` with default parallelism on this host hit Windows paging-file `os error 1455` during simultaneous multi-target linking; passing `-j 1` (or running `--lib` separately) links cleanly.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Updated `src/app.rs` for new `AppSnapshot` fields and `UiCommand` variants**
- **Found during:** Task 1
- **Issue:** Adding `capture_status`, `capture_metrics`, and `preview_enabled` to `AppSnapshot` and `SetPreviewEnabled` / `RestoreMinimizedWindow` to `UiCommand` caused exhaustive struct/match compile errors in `src/app.rs`.
- **Fix:** Initialized the new fields in `UniversalRecorderApp::initial_snapshot` and added placeholder match arms in the coordinator loop (full capture lifecycle wiring is scoped to Wave 3 / `03-03-PLAN.md`).
- **Files modified:** `src/app.rs`
- **Commit:** `fb93979`

**2. [Rule 1 - Bug] Adjusted test input in `aspect_preserving_downscale_math`**
- **Found during:** Task 1 verification
- **Issue:** `800x600` has height `600 > 540` (`PREVIEW_MAX_HEIGHT`), so it downscales to `720x540` rather than remaining unscaled.
- **Fix:** Kept `800x600 -> (720, 540)` as a height-constrained 4:3 test and used `640x480 -> (640, 480)` for the no-upscale assertion.
- **Files modified:** `src/capture/preview.rs`
- **Commit:** `fb93979`

## Self-Check: PASSED

- Created files exist: `src/capture/backend.rs`, `src/capture/preview.rs`, `src/capture/window_capture.rs`
- Commits verified on `main`: `fb93979`, `2c6d520`, `2ba3fb9`
- `cargo clippy --all-targets -- -D warnings` and `cargo test --all-targets -j 1` passed after final code edit.
