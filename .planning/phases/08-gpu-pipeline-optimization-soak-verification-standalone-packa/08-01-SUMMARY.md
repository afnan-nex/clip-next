---
phase: 08-gpu-pipeline-optimization-soak-verification-standalone-packa
plan: 01
subsystem: capture-gpu-pipeline
tags: [d3d11, video-processor, nv12, bgra, bt709, named-pipe, ffmpeg, rec-05]
dependency_graph:
  requires: []
  provides:
    - D3D11VideoConverter
    - PipePixelFormat
    - copy_d3d11_staging_nv12
    - bgra_to_nv12_bt709
    - normalize_nv12_frame
    - normalize_capture_frame
  affects:
    - src/capture/mod.rs
    - src/capture/backend.rs
    - src/recorder/pacer.rs
    - src/recorder/presets.rs
    - src/recorder/pipe_writer.rs
    - src/recorder/mod.rs
tech_stack:
  added: []
  patterns:
    - "ID3D11VideoDevice / ID3D11VideoContext::VideoProcessorBlt BGRA->NV12 GPU conversion with ID3D11VideoContext1 BT.709 color space configuration"
    - "Explicit ManuallyDrop::drop(&mut stream.pInputSurface) immediately after VideoProcessorBlt to prevent per-frame COM reference leaks"
    - "PipePixelFormat::Nv12 (12 bpp) with automatic PipePixelFormat::Bgra (32 bpp) fallback on unsupported adapters"
key_files:
  created:
    - src/capture/gpu_convert.rs
  modified:
    - src/capture/backend.rs
    - src/capture/mod.rs
    - src/capture/display_capture.rs
    - src/capture/window_capture.rs
    - src/recorder/pacer.rs
    - src/recorder/presets.rs
    - src/recorder/pipe_writer.rs
    - src/recorder/mod.rs
    - tests/recording_pipeline.rs
decisions:
  - "Probe DXGI_FORMAT_NV12 VideoProcessor output support once at RecordingSessionHandle startup; when supported, set pipe_w=out_w and pipe_h=out_h so FFmpeg skips redundant CPU -vf scale"
  - "Retain RawCaptureFrame::new_bgra and RawCaptureFrame::new_nv12 constructors alongside pixel_format: PipePixelFormat so all existing capture producers remain clean"
status: complete
commits: 2
plan_head_before: 581c3c72a8662aefd7b2581a69cc07b72d077e2e
plan_head_after: 07440f946539765b22c58142f04dd68741be39c0
metrics:
  tasks: 2
  completed_date: "2026-11-26"
---

# Phase 08 Plan 01: D3D11 Video Processor BGRA-to-NV12 Converter & PipePixelFormat Summary

**One-liner:** D3D11 Video Processor (`ID3D11VideoDevice`/`VideoProcessorBlt`) BGRA-to-NV12 GPU converter with BT.709 CPU fallback (`bgra_to_nv12_bt709`) and end-to-end `PipePixelFormat` (`Nv12`/`Bgra`) wiring through `QpcCfrPacer`, `NamedPipeVideoWriter`, `presets`, and `RecordingSessionHandle`.

## Tasks Completed

| Task | Name | Commit | Key Files |
| ---- | ---- | ------ | --------- |
| 1 | End-to-end D3D11 Video Processor BGRA-to-NV12 converter and PipePixelFormat tracer slice (D-01, D-02) | `1bf6729` | `src/capture/gpu_convert.rs`, `src/capture/backend.rs`, `src/capture/mod.rs`, `src/capture/display_capture.rs`, `src/capture/window_capture.rs`, `tests/recording_pipeline.rs` |
| 2 | Wire PipePixelFormat (Nv12 / Bgra) through pacer, presets, NamedPipeVideoWriter, and RecordingSessionHandle (D-01, D-02) | `07440f9` | `src/recorder/pacer.rs`, `src/recorder/presets.rs`, `src/recorder/pipe_writer.rs`, `src/recorder/mod.rs` |

## Verification Results

- `cargo test --lib capture::gpu_convert -j 1`: **4 passed, 0 failed** (`copy_staging_nv12_handles_padded_row_pitch`, `copy_staging_nv12_rejects_invalid_and_odd_inputs`, `bgra_to_nv12_bt709_produces_expected_luma_and_chroma`, `d3d11_video_processor_probe_and_smoke_convert`).
- `cargo test --lib recorder -j 1`: **24 passed, 0 failed** (including `normalize_nv12_frame_handles_exact_and_resized_frames`, `normalize_capture_frame_converts_unexpected_bgra_on_nv12_pipe`, `recording_args_respect_pipe_pixel_format`, `gpu_nv12_sets_pipe_dimensions_to_output_and_falls_back_to_bgra`).
- `cargo test --lib -j 1`: **131 passed, 0 failed**.
- `cargo clippy --all-targets -j 1 -- -D warnings`: **0 warnings, exit code 0**.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Updated `RawCaptureFrame` struct initializers in capture callers and integration test**
- **Found during:** Task 1
- **Issue:** Adding `pixel_format: PipePixelFormat` to `RawCaptureFrame` broke existing struct literal initializers in `display_capture.rs`, `window_capture.rs`, `capture/mod.rs`, `recorder/pacer.rs`, and `tests/recording_pipeline.rs`.
- **Fix:** Updated all 8 initializers to use `RawCaptureFrame::new_bgra(...)`.
- **Commit:** `1bf6729`

## Self-Check: PASSED

- `src/capture/gpu_convert.rs`: FOUND
- Commits `1bf6729`, `07440f9`: FOUND in `HEAD`
