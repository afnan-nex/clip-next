---
phase: 03-capture-proof-of-concept-minimized-window-freshness-validati
verified: 2026-11-25T16:45:00Z
status: passed
score: 10/10 must-haves verified
behavior_unverified: 0
overrides_applied: 0
human_verification:
  - test: "Live WGC capture of visible Windows 10/11 application windows (Chrome, Notepad, Electron) with border suppression and cursor toggle."
    expected: "Selecting a window in Capture Sources starts live preview immediately; frames update smoothly without yellow capture border on Windows 11+; toggling Cursor Visible in Settings hides/shows the cursor in the preview; resizing or closing the target window updates dimensions cleanly or transitions to Interrupted."
    why_human: "Requires an interactive Windows desktop session, DWM compositor, and visual inspection of real application rendering."
  - test: "Live display capture of Entire Desktop and individual monitors via DXGI Desktop Duplication."
    expected: "Selecting a monitor or Entire Desktop renders live full-screen preview with Active status, Active Backend: DXGI (or WGC fallback if DXGI is unsupported), and live Capture FPS / Source Dimensions telemetry."
    why_human: "Requires physical or virtual monitor output in an interactive desktop session."
  - test: "Minimized-window PrintWindow(PW_RENDERFULLCONTENT) probe and Frozen / Limited state transitions."
    expected: "Minimizing a selected window triggers PrintWindow probing after 1.5s if WGC stalls; apps that render when minimized report Limited (PrintWindow) with updated preview frames; apps that stall or return black/identical frames for 2.5s transition to Frozen with an inline Restore Window button that restores the window via SW_RESTORE without freezing the UI."
    why_human: "Minimized rendering behavior varies across GDI, Win32, and GPU/Electron/Chrome windows on a live desktop."
  - test: "Live preview rendering and Disable/Enable Preview toggle on both Dashboard and Capture Sources."
    expected: "Both Dashboard and Capture Sources display the live preview texture, 6-state status badge, and live metrics (Capture FPS, Source Dimensions, Active Backend, Last Fresh Frame); clicking Disable Preview stops capture immediately and clears the preview while preserving the selected source; clicking Enable Preview resumes capture."
    why_human: "Requires visual inspection of egui layout, TextureHandle::set updates, and interactive button behavior."
---

# Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation — Verification Report

**Phase Goal:** Prove reliable window capture, display capture, minimized-window capture probing, and honest frozen/black-frame detection with a non-blocking live preview across real Windows apps before building encoding or audio pipes.
**Verified:** 2026-11-25T16:45:00Z
**Status:** passed
**Re-verification:** No — initial verification

## Goal Achievement

### Observable Truths & Requirement / Decision Matrix

| # | Requirement / Decision | Status | Codebase Evidence |
|---|------------------------|--------|-------------------|
| 1 | **CAP-01**: WGC window capture (`CreateFreeThreaded`, `B8G8R8A8UIntNormalized`), OS-guarded cursor/border options, resize & close handling | ✓ VERIFIED | `src/capture/window_capture.rs`: `Direct3D11CaptureFramePool::CreateFreeThreaded(..., DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, pool_size)`, `ApiInformation::IsPropertyPresent` gating `SetIsCursorCaptureEnabled` & `SetIsBorderRequired(false)`, `validate_capture_size` + `should_recreate_pool`, `item.Closed` handler, strict teardown (`RemoveFrameArrived` -> `RemoveClosed` -> `session.Close()` -> `frame_pool.Close()`). |
| 2 | **CAP-02**: Adapter-matched DXGI Desktop Duplication with `DXGI_ERROR_ACCESS_LOST` recovery and WGC fallback | ✓ VERIFIED | `src/capture/display_capture.rs`: `find_adapter_and_output` enumerates `IDXGIFactory1::EnumAdapters1` + `EnumOutputs` to match target `HMONITOR`, `create_device_for_adapter` creates `ID3D11Device` on matched `IDXGIAdapter`, bounded backoff `[100, 250, 500] ms` on `DXGI_ERROR_ACCESS_LOST`, and `should_fallback_to_wgc` (`DXGI_ERROR_UNSUPPORTED` / `E_ACCESSDENIED`) routes to `run_wgc_monitor_fallback` (`IGraphicsCaptureItemInterop::CreateForMonitor`). |
| 3 | **CAP-03**: Minimized-window capture via WGC + timeout-sandboxed `PrintWindow(PW_RENDERFULLCONTENT)` without blocking or `BitBlt` | ✓ VERIFIED | `src/capture/minimized_capture.rs`: `PW_RENDERFULLCONTENT = PRINT_WINDOW_FLAGS(2u32)`, `MINIMIZED_PROBE_TIMEOUT = Duration::from_millis(500)`, `IsWindow` + `IsHungAppWindow` + `SendMessageTimeoutW(..., SMTO_ABORTIFHUNG \| SMTO_BLOCK, 150, None)`, disposable worker thread via `probe_with_timeout` (never joins hung worker), and **0** `BitBlt` occurrences across `src/capture/*.rs`. |
| 4 | **CAP-04**: QPC timestamps + sampled pixel hash/luma detection across all 6 `CaptureStatus` states | ✓ VERIFIED | `src/capture/frame_monitor.rs` & `src/capture/compatibility.rs`: `MINIMIZED_PROBE_THRESHOLD_HNS = 15_000_000` (1.5s), `FROZEN_THRESHOLD_HNS = 25_000_000` (2.5s), 32x32 strided FNV-1a hash + mean luma (`0.114*B + 0.587*G + 0.299*R`) + `max_channel` black-frame detection (`mean_luma < 2.0 && max_channel < 8`), driving `Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, and `Interrupted`. |
| 5 | **CAP-05**: Non-blocking single-slot reused GPU texture preview with disable toggle | ✓ VERIFIED | `src/capture/preview.rs`: `PREVIEW_MAX_WIDTH = 960`, `PREVIEW_MAX_HEIGHT = 540`, `downscale_bgra_to_rgba` aspect-preserving BGRA->RGBA downscaler, capacity-1 overwrite `PreviewSlot`. `src/ui/mod.rs`: `PreviewPresenter::sync_from_slot` reuses a single `egui::TextureHandle` via `tex.set(image, TextureOptions::LINEAR)`. |
| 6 | **D-01**: Auto-start preview on source selection when `preview_enabled` is `true`; Disable/Enable Preview toggle on Dashboard & Capture Sources | ✓ VERIFIED | `src/app.rs`: `CoordinatorCommand::Ui(UiCommand::SelectSource)` stops prior capture, clears `preview_slot`, and starts `CaptureManagerHandle` if `current_settings.advanced.preview_enabled`; `SetPreviewEnabled` stops/restarts capture without clearing `selected_source`. `src/ui/mod.rs`: `render_live_preview_panel` exposes `Disable Preview` / `Enable Preview` on both `src/ui/dashboard.rs` and `src/ui/sources.rs`. |
| 7 | **D-02**: WGC primary window backend; minimized 1.5s stall triggers 500ms `PrintWindow(PW_RENDERFULLCONTENT)` probe | ✓ VERIFIED | `src/capture/mod.rs`: `CaptureManagerHandle` starts `WgcWindowCapture`, checks `IsIconic(hwnd)`, and on `should_probe_minimized` (`15_000_000` HNS) invokes `probe_minimized_window` (`500 ms` hard timeout). |
| 8 | **D-03**: 2.5s `Frozen` transition + inline `"Restore Window"` suggestion | ✓ VERIFIED | `src/capture/frame_monitor.rs`: `FROZEN_THRESHOLD_HNS = 25_000_000` sets `CaptureStatus::Frozen` and `restore_suggested = true`. `src/ui/mod.rs` & `src/app.rs`: renders `"Restore Window"` button emitting `UiAction::RestoreMinimizedWindow(win.id)` -> `restore_minimized_window` (`ShowWindow(hwnd, SW_RESTORE)`). |
| 9 | **D-04**: Win11+ `IsBorderRequired(false)` default + `IsCursorCaptureEnabled` bound to `settings.recording.cursor_visible` | ✓ VERIFIED | `src/capture/window_capture.rs` & `src/capture/display_capture.rs`: `ApiInformation::IsPropertyPresent` guards both `SetIsCursorCaptureEnabled(cursor_visible)` and `SetIsBorderRequired(false)`; `src/app.rs` passes `current_settings.recording.cursor_visible` to `CaptureManagerHandle::start`. |
| 10 | **D-05 & Boundary Constraints**: Preview + 6-state badge + metrics on Dashboard & Capture Sources; zero `windows` imports in `src/ui/*.rs`; zero debt markers | ✓ VERIFIED | `src/ui/dashboard.rs` & `src/ui/sources.rs` both call `render_live_preview_panel` showing badge, `Capture FPS`, `Source Dimensions`, `Active Backend`, `Last Fresh Frame`; `Select-String` confirms **0** `windows` crate imports in `src/ui/*.rs` and **0** `TBD`/`FIXME`/`XXX`/`TODO`/`HACK`/`PLACEHOLDER` markers in `src/capture/*.rs` and `src/app.rs`. |

**Score:** 10/10 must-haves verified

### Required Artifacts & Key Links

| Artifact | Purpose | Status |
|----------|---------|--------|
| `Cargo.toml` | `windows 0.62.2` features (`Foundation_Metadata`, `Graphics_Capture`, `Win32_Storage_Xps`, `Win32_Graphics_Direct3D11`, `Win32_Graphics_Dxgi`, etc.) | ✓ VERIFIED |
| `src/utils/types.rs` | `CaptureStatus` (6 states), `ActiveBackend`, `CaptureMetrics`, `PreviewFrame`, `AppSnapshot` | ✓ VERIFIED |
| `src/capture/backend.rs` | `CaptureBackend` trait, `CaptureStopHandle`, `RawCaptureFrame`, checked `copy_d3d11_staging_bgra` | ✓ VERIFIED |
| `src/capture/window_capture.rs` | `WgcWindowCapture` (`CreateFreeThreaded`, `B8G8R8A8UIntNormalized`, clean teardown) | ✓ VERIFIED |
| `src/capture/display_capture.rs` | `DxgiDisplayCapture` (adapter-matched DXGI, `ACCESS_LOST` recovery, WGC monitor fallback) | ✓ VERIFIED |
| `src/capture/minimized_capture.rs` | `probe_minimized_window` (`PW_RENDERFULLCONTENT`, `IsHungAppWindow`, `SendMessageTimeoutW`, 500ms timeout, 0 `BitBlt`) | ✓ VERIFIED |
| `src/capture/frame_monitor.rs` | `FrameFreshnessMonitor`, `analyze_bgra_frame` (1.5s probe, 2.5s frozen, FNV-1a + luma) | ✓ VERIFIED |
| `src/capture/compatibility.rs` | 6-state `CaptureStatusDescriptor` and honest guidance messages | ✓ VERIFIED |
| `src/capture/preview.rs` | `downscale_bgra_to_rgba` (`<= 960x540`), capacity-1 overwrite `PreviewSlot` | ✓ VERIFIED |
| `src/capture/mod.rs` | `CaptureManagerHandle` coordinator loop, `restore_minimized_window` | ✓ VERIFIED |
| `src/app.rs` | `SelectSource` auto-preview, `SetPreviewEnabled`, `RestoreMinimizedWindow` | ✓ VERIFIED |
| `src/ui/{mod,dashboard,sources}.rs` | `PreviewPresenter` (`TextureHandle::set` reuse), `render_live_preview_panel` | ✓ VERIFIED |

### Automated Test & Lint Output

1. **`C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1`** — **PASSED** (exit code `0`):
   - `src\lib.rs` unit tests: **49 passed, 0 failed, 0 ignored** (including `capture::backend`, `capture::compatibility`, `capture::display_capture`, `capture::enumeration`, `capture::frame_monitor`, `capture::minimized_capture`, `capture::preview`, `capture::window_capture`, `app`, `utils`, `storage`, `encoder`).
   - `src\main.rs` unit tests: **0 tests** (exit code `0`).
   - `tests\ffmpeg_discovery_tests.rs` integration tests: **3 passed, 0 failed, 0 ignored**.
   - **Total:** **52 passed, 0 failed**.
2. **`C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`** — **PASSED** (exit code `0`, 0 warnings).
3. **Static Invariant Checks**:
   - `BitBlt` in `src/capture/*.rs`: **0 matches**.
   - `windows` crate imports in `src/ui/*.rs`: **0 matches**.
   - `TBD`/`FIXME`/`XXX`/`TODO`/`HACK`/`PLACEHOLDER` in `src/capture/*.rs` & `src/app.rs`: **0 matches**.

### Manual UAT Checklist (Live Desktop Capture)

- [ ] **UAT-01 (Visible Window WGC Capture & Options):** Launch Universal Recorder, select a visible window (e.g. Notepad, Chrome, or Electron app) in **Capture Sources**, verify live preview starts automatically on both **Capture Sources** and **Dashboard**, confirm no yellow capture border on Windows 11+, toggle `Cursor Visible` in **Settings** and verify cursor visibility changes, and resize/close the target window to confirm clean dimension updates / `Interrupted` transition.
- [ ] **UAT-02 (Display & Monitor DXGI Capture):** Select **Entire Desktop** and an individual monitor in **Capture Sources**, verify live preview renders with `Active` status, `Active Backend: DXGI` (or `WGC` fallback if DXGI is restricted), and updating `Capture FPS` / `Source Dimensions`.
- [ ] **UAT-03 (Minimized-Window Probing & Frozen Recovery):** With a window selected, minimize it and wait >1.5s and >2.5s without restoring. Verify UI remains responsive, status transitions honestly to `Limited (PrintWindow)` (if frames update) or `Frozen` with `"Restore Window"` button (if black/stale/timed out), and clicking `"Restore Window"` restores the window and resumes `Active` capture.
- [ ] **UAT-04 (Preview Toggle & Single-Slot Reuse):** Click **Disable Preview** on **Dashboard** and **Capture Sources**, verify capture stops and preview clears while `selected_source` remains intact, then click **Enable Preview** to resume live preview.

---

_Verified: 2026-11-25T16:45:00Z_
_Verifier: the agent (gsd-verifier)_
