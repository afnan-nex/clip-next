---
phase: 03-capture-proof-of-concept-minimized-window-freshness-validati
plan: 03
subsystem: ui-and-coordinator
tags: [egui, texture-handle, preview-slot, capture-manager, wgc, dxgi, printwindow]
dependency_graph:
  requires:
    - 03-01 (WgcWindowCapture, PreviewSlot, 6-state CaptureStatus, CaptureMetrics)
    - 03-02 (DxgiDisplayCapture, probe_minimized_window, FrameFreshnessMonitor, compatibility.rs)
  provides:
    - CaptureManagerHandle and restore_minimized_window in src/capture/mod.rs
    - Coordinator lifecycle for SelectSource auto-preview, SetPreviewEnabled, RestoreMinimizedWindow, and Shutdown in src/app.rs
    - PreviewPresenter (single reused egui::TextureHandle via TextureHandle::set), capture_status_badge, and render_live_preview_panel on Dashboard and Capture Sources
  affects:
    - Phase 3 UAT verification
    - Phase 4+ recording pipeline integration
tech_stack:
  added: []
  patterns:
    - Dedicated ur-capture-manager thread bridging CaptureBackend + FrameFreshnessMonitor + PreviewSlot + AppSnapshot
    - Single reused egui::TextureHandle (TextureHandle::set) synced from capacity-1 PreviewSlot on STA UI thread
    - Zero windows crate imports in src/ui/*
key_files:
  created: []
  modified:
    - src/capture/mod.rs
    - src/app.rs
    - src/ui/mod.rs
    - src/ui/dashboard.rs
    - src/ui/sources.rs
decisions:
  - Kept restore_minimized_window (ShowWindow(SW_RESTORE)) inside src/capture/mod.rs so src/app.rs and src/ui/* remain free of direct Win32 HWND calls.
  - Persisted Disable/Enable Preview toggle changes into settings.json via coalesced pending_save so settings.advanced.preview_enabled stays consistent across restarts.
metrics:
  duration: ~4m
  completed_date: "2026-11-25"
status: complete
commits: 2
plan_head_before: b7230f5344fdd07f844adbf2389ac0d2057657b7
plan_head_after: 82f6f7eb6646b63e29f64b169bc0e2851ac37153
actuals:
  tokens: 8184
  tasks: 2
  commits: 2
---

# Phase 3 Plan 3: Coordinator Capture Lifecycle & Live Preview UI Summary

**Wired `CaptureManagerHandle` into the `src/app.rs` MTA coordinator and rendered the non-blocking single-slot `egui::TextureHandle::set` live preview, 6-state `CaptureStatus` badge, live telemetry metrics, Disable/Enable Preview toggle, and inline Restore Window button on both Dashboard and Capture Sources.**

## Accomplishments

- **Task 1 (`dd90ba2`):** Implemented `CaptureManagerHandle` and `restore_minimized_window` in `src/capture/mod.rs` to orchestrate `WgcWindowCapture` / `DxgiDisplayCapture`, `FrameFreshnessMonitor`, `IsIconic` polling + `probe_minimized_window` dispatch (`D-02`), capacity-1 `PreviewSlot` publishing (`D-05`), and `AppSnapshot` updates; wired `SelectSource` auto-preview (`D-01`, `D-04`), `SetPreviewEnabled`, `RestoreMinimizedWindow`, and clean `Shutdown` into `src/app.rs` with unit tests for `translate_action` and initial snapshot fields.
- **Task 2 (`82f6f7e`):** Added `PreviewPresenter` (`TextureHandle::set` reuse), `capture_status_badge` (all 6 `CaptureStatus` states), and `render_live_preview_panel` (`Disable/Enable Preview` toggle, `Restore Window` button when `Frozen`, `Capture FPS`, `Source Dimensions`, `Active Backend`, `Last Fresh Frame`) in `src/ui/mod.rs`; integrated into `Dashboard` (`compact = false`) and `Capture Sources` (`compact = true`) and synced `PreviewPresenter` from `PreviewSlot` in `UniversalRecorderApp::ui`.

## Verification

- `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1`: **PASSED** (`49` unit tests in `src/lib.rs`, `0` in `src/main.rs`, `3` integration tests in `tests/ffmpeg_discovery_tests.rs` — `52` total passed, `0` failed).
- `C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`: **PASSED** (0 warnings, 0 errors).
- `Select-String -Path "src\ui\*.rs" -Pattern "windows"`: **PASSED** (zero `windows` crate imports in `src/ui/*`).

## Deviations from Plan

None - plan executed as written.

## Self-Check: PASSED

- Modified files verified: `src/capture/mod.rs`, `src/app.rs`, `src/ui/mod.rs`, `src/ui/dashboard.rs`, `src/ui/sources.rs`
- Commits verified on `main`: `dd90ba2`, `82f6f7e`
- All tests, clippy, and UI boundary checks passed after final code edit.
