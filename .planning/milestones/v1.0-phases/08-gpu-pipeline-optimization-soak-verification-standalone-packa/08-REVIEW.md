---
phase: 08-gpu-pipeline-optimization-soak-verification-standalone-packa
reviewed: 2026-11-26T10:05:00Z
depth: standard
files_reviewed: 20
files_reviewed_list:
  - Cargo.toml
  - build.rs
  - docs/ffmpeg-licensing.md
  - packaging/UniversalRecorder.iss
  - packaging/app.manifest
  - packaging/build-portable.ps1
  - src/app.rs
  - src/capture/backend.rs
  - src/capture/display_capture.rs
  - src/capture/frame_monitor.rs
  - src/capture/gpu_convert.rs
  - src/capture/mod.rs
  - src/capture/preview.rs
  - src/capture/window_capture.rs
  - src/recorder/mod.rs
  - src/recorder/pacer.rs
  - src/recorder/pipe_writer.rs
  - src/recorder/presets.rs
  - tests/recording_pipeline.rs
  - tests/soak_endurance.rs
findings:
  critical: 1
  warning: 4
  info: 3
  total: 8
status: issues_found
---

# Phase 8: Code Review Report

**Reviewed:** 2026-11-26T10:05:00Z
**Depth:** standard
**Files Reviewed:** 20 (19 tracked in `git diff 6b3fe19..HEAD` + untracked `tests/soak_endurance.rs`)
**Status:** issues_found

## Summary

Reviewed all Phase 8 source, test, build, manifest, licensing, and packaging changes (`6b3fe19..HEAD` plus working-tree `tests/soak_endurance.rs`). Note: `~/.gemini/antigravity/gsd-core/references/necessity-review.md` was unreadable (file does not exist), so necessity classification (`necessity:`) is omitted from this report.

Overall, the D3D11 Video Processor BGRA-to-NV12 converter (`src/capture/gpu_convert.rs`), NV12 pitch/even-dimension handling, `PipePixelFormat` pipeline wiring, and GPLv3/manifest/packaging setup are well-structured and compile cleanly (`cargo test --test soak_endurance --no-run` succeeded). However, one critical repository defect (`tests/soak_endurance.rs` was left untracked and omitted from commit `bbdf6a1`, alongside stray `C` and `C.cutree` files) and four warnings (WGC `CopyResource` dimension mismatch risk on resize, black-frame emission on transient `Bgra`/`Nv12` format mismatch, soak harness bypassing `D3D11VideoConverter`, and hardcoded developer/version strings in packaging scripts) must be addressed.

## Narrative Findings (AI reviewer)

## Critical Issues

### CR-01: `tests/soak_endurance.rs` is untracked and missing from commit `bbdf6a1` (plus stray root artifacts)

**File:** `tests/soak_endurance.rs:1`
**Issue:** Commit `bbdf6a1` (`test(08-03): add automated multi-stream NV12 and A/V sync soak harness tests/soak_endurance.rs ...`) only committed `08-03-SUMMARY.md`. `git status -u` shows `tests/soak_endurance.rs` is still untracked in the working tree (along with stray untracked files `C` and `C.cutree` in the repository root). Any clean checkout or CI run will lack the Phase 8 soak endurance tests entirely.
**Fix:**
```bash
git add tests/soak_endurance.rs
git commit -m "test(08-03): commit soak_endurance integration test suite"
rm C C.cutree
```

## Warnings

### WR-01: WGC CPU fallback `CopyResource` assumes `src_tex` dimensions match `frame.ContentSize()`

**File:** `src/capture/window_capture.rs:359-375`
**Issue:** `staging_tex` is allocated using `(w, h)` from `frame.ContentSize()`, and `d3d_context.CopyResource(staging, &src_tex)` is called directly. In WGC, when a window resizes, `ContentSize()` can differ from the underlying `ID3D11Texture2D` pool surface dimensions (`D3D11_TEXTURE2D_DESC::Width/Height`) until `Recreate` takes effect on subsequent frames. D3D11 `CopyResource` requires exact dimension equality and silently becomes a no-op on mismatch, causing `Map` to read stale or zeroed staging memory. Similarly, if `ContentSize()` temporarily exceeds `src_tex` dimensions, `VideoProcessorSetStreamSourceRect` in `D3D11VideoConverter::convert_bgra_texture_to_nv12` (`src/capture/window_capture.rs:328`) can fail.
**Fix:** Query `src_tex.GetDesc(&mut tex_desc)` and clamp `(w, h)` to `(tex_desc.Width.min(w), tex_desc.Height.min(h))`, or allocate `staging_tex` at `(tex_desc.Width, tex_desc.Height)` and copy the valid region with `CopySubresourceRegion`.

### WR-02: `normalize_capture_frame` emits a blank/black BGRA frame on `(Bgra, Nv12)` format mismatch

**File:** `src/recorder/pacer.rs:213-219`
**Issue:** If `expected_format` is `PipePixelFormat::Bgra` and an in-flight `PipePixelFormat::Nv12` frame arrives (for example, during teardown/transition when `set_gpu_convert_target(None)` is called), `normalize_capture_frame` discards the pixel data and fills `scratch` with all zeros (`0x00`), injecting a black flash frame into the recording.
**Fix:** Either convert NV12 to BGRA in `normalize_capture_frame` or return `Option<&'a [u8]>` so `QpcCfrPacer` skips/retains the last valid frame instead of writing a zeroed frame.

### WR-03: Soak harness bypasses `D3D11VideoConverter` and capture backends

**File:** `tests/soak_endurance.rs:230-263`
**Issue:** `run_soak_session` feeds CPU-synthesized `RawCaptureFrame::new_nv12` frames directly into `RecordingSessionHandle::frame_slot()`. It does not exercise `D3D11VideoConverter`, `WgcWindowCapture`, `DxgiDisplayCapture`, or `CaptureManagerHandle`, so D3D11 COM reference management, `VideoProcessorBlt`, and staging texture reuse are not covered by the memory-growth soak check (`MAX_POST_WARMUP_PRIVATE_DELTA_BYTES`).
**Fix:** Add a GPU soak path (gated on `probe_nv12_video_processor_support()`) that drives `D3D11VideoConverter::convert_bgra_texture_to_nv12` across sustained frames and asserts bounded `PrivateUsage` / `WorkingSetSize`.

### WR-04: Hardcoded developer path in `build-portable.ps1` and unparameterized version in packaging files

**File:** `packaging/build-portable.ps1:12`
**Issue:** `$CargoExe = "C:\Users\Admin\.cargo\bin\cargo.exe"` hardcodes a machine-specific user directory before falling back to `Get-Command cargo`. Additionally, `packaging/app.manifest:4` (`version="0.1.0.0"`) and `packaging/UniversalRecorder.iss:5` (`#define MyAppVersion "0.1.0"`) hardcode the version rather than deriving it from `Cargo.toml` (unlike `build.rs:6`).
**Fix:** Resolve `cargo` via `Get-Command cargo` first (falling back to `$env:USERPROFILE\.cargo\bin\cargo.exe`), and pass/read the version from `Cargo.toml` during packaging.

## Info

### IN-01: `D3D11VideoConverter` pipeline VRAM remains allocated after recording stops until capture stops

**File:** `src/capture/window_capture.rs:313-357`
**Issue:** When `gpu_target` transitions back to `None` after recording stops (`src/app.rs:1384`), `video_converter` (holding `nv12_rt` and `nv12_staging` textures) remains cached inside `run_wgc_window_loop` and `run_display_capture_loop` (`src/capture/display_capture.rs:582`) until the capture session ends.
**Fix:** Set `video_converter = None;` (and `*video_converter = None;` in `display_capture.rs`) when `target_opt.is_none()`.

### IN-02: `verify_mkv_crash_recovery` tests a cleanly closed MKV rather than a truncated `.part.mkv`

**File:** `tests/soak_endurance.rs:372-398`
**Issue:** `verify_mkv_crash_recovery` generates a `.part.mkv` via a normal `ffmpeg.exe` exit (which writes trailing Matroska cues/duration) before calling `recover_partial_recording`. While this exercises the remuxer, it does not test recovery of a mid-stream truncated file.
**Fix:** Optionally truncate the generated `.part.mkv` by a small tail (or kill `ffmpeg.exe` mid-write) to verify true crash recovery.

### IN-03: Manifest, `build.rs`, and GPLv3 compliance verified

**File:** `packaging/app.manifest:1-31`
**Issue:** `packaging/app.manifest`, `build.rs`, `docs/ffmpeg-licensing.md`, `Cargo.toml`, `packaging/UniversalRecorder.iss`, and `packaging/build-portable.ps1` are consistent on `asInvoker`, `PerMonitorV2`, `amd64`, and GPLv3 §6 written source offer (`FFmpeg 9.0.2-essentials_build-www.gyan.dev`, commit `946fcce07b`, with `bin/licenses/ffmpeg-LICENSE.txt` and `bin/licenses/ffmpeg-README.txt` present and staged).
**Fix:** No action required beyond `WR-04`.

---

_Reviewed: 2026-11-26T10:05:00Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
