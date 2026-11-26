---
phase: 08-gpu-pipeline-optimization-soak-verification-standalone-packa
plan: 02
subsystem: capture-gpu-pipeline
tags: [d3d11, video-processor, nv12, bt709, preview, frame-monitor, wgc, dxgi, rec-05]
dependency_graph:
  requires:
    - "08-01"
  provides:
    - analyze_nv12_frame
    - FrameFreshnessMonitor::on_frame_with_format
    - downscale_nv12_to_rgba
    - CaptureManagerHandle::set_gpu_convert_target
  affects:
    - src/capture/frame_monitor.rs
    - src/capture/preview.rs
    - src/capture/window_capture.rs
    - src/capture/display_capture.rs
    - src/capture/mod.rs
    - src/app.rs
tech_stack:
  added: []
  patterns:
    - "Format-aware FrameFreshnessMonitor and PreviewSlot dispatch on PipePixelFormat (Bgra | Nv12)"
    - "Lazy per-worker D3D11VideoConverter initialization with one-time warning and per-frame CPU bgra_to_nv12_bt709 fallback"
    - "Dynamic GpuConvertTarget activation on recording start and restoration to BGRA preview mode on stop"
key_files:
  created: []
  modified:
    - src/capture/frame_monitor.rs
    - src/capture/preview.rs
    - src/capture/window_capture.rs
    - src/capture/display_capture.rs
    - src/capture/mod.rs
    - src/app.rs
decisions:
  - "On D3D11VideoConverter initialization or VideoProcessorBlt failure mid-session, log a one-time warning, clear the converter, and fall back to CPU bgra_to_nv12_bt709 so the active -pix_fmt nv12 pipe never aborts"
  - "Share capture_texture_frame helper between DXGI Desktop Duplication and WGC monitor fallback in display_capture.rs"
status: complete
commits: 2
plan_head_before: 73c6082dff895895e1273a697095eef23587a2ef
plan_head_after: 3528e528130edd736b5a626603c90795364b9cef
metrics:
  tasks: 2
  completed_date: "2026-11-26"
---

# Phase 08 Plan 02: Capture Backends, Freshness/Preview Dispatch & Coordinator GPU NV12 Wiring Summary

**One-liner:** Format-aware NV12 freshness monitoring and BT.709 preview downscaling paired with `D3D11VideoConverter` GPU BGRA-to-NV12 conversion (and per-frame CPU BT.709 fallback) across `WgcWindowCapture`, `DxgiDisplayCapture`, `CaptureManagerHandle`, and `src/app.rs`.

## Tasks Completed

| Task | Name | Commit | Key Files |
| ---- | ---- | ------ | --------- |
| 1 | Add NV12 frame freshness analysis and NV12-to-RGBA preview downscaling | `a8993eb` | `src/capture/frame_monitor.rs`, `src/capture/preview.rs` |
| 2 | Integrate D3D11VideoConverter into WgcWindowCapture, DxgiDisplayCapture, CaptureManagerHandle, and App coordinator (D-01, D-02) | `3528e52` | `src/capture/window_capture.rs`, `src/capture/display_capture.rs`, `src/capture/mod.rs`, `src/app.rs` |

## Verification Results

- `cargo test --lib capture::frame_monitor -j 1`: **5 passed, 0 failed** (including `analyze_nv12_frame_detects_black_and_distinct_frames`).
- `cargo test --lib capture::preview -j 1`: **5 passed, 0 failed** (including `downscale_nv12_converts_bt709_colors_and_rejects_short_buffer`).
- `cargo test --lib -j 1`: **133 passed, 0 failed**.
- `cargo clippy --all-targets -j 1 -- -D warnings`: **0 warnings, exit code 0**.
- Verified `src/ui/*.rs` contains zero `windows` or `wasapi` crate imports.

## Deviations from Plan

None - plan executed as written.

## Self-Check: PASSED

- `src/capture/frame_monitor.rs`, `src/capture/preview.rs`, `src/capture/window_capture.rs`, `src/capture/display_capture.rs`, `src/capture/mod.rs`, `src/app.rs`: FOUND
- Commits `a8993eb`, `3528e52`: FOUND in `HEAD`
