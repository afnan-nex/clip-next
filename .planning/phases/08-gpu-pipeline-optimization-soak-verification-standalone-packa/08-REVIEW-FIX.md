---
phase: 08-gpu-pipeline-optimization-soak-verification-standalone-packa
fixed_at: 2026-11-26T10:09:35Z
review_path: .planning/phases/08-gpu-pipeline-optimization-soak-verification-standalone-packa/08-REVIEW.md
iteration: 1
findings_in_scope: 4
fixed: 4
skipped: 0
status: all_fixed
---

# Phase 8: Code Review Fix Report

**Fixed at:** 2026-11-26T10:09:35Z
**Source review:** `.planning/phases/08-gpu-pipeline-optimization-soak-verification-standalone-packa/08-REVIEW.md`
**Iteration:** 1

**Summary:**
- Findings in scope (`CR-01`, `WR-01`, `WR-02`, `WR-04`): 4
- Fixed: 4
- Skipped: 0
- Note: `WR-03` and `IN-01`..`IN-03` were outside the requested `<fix_targets>` scope.

## Fixed Issues

### CR-01: `tests/soak_endurance.rs` is untracked and missing from commit `bbdf6a1` (plus stray root artifacts)

**Files modified:** `tests/soak_endurance.rs` (staged and committed), `C` and `C.cutree` (deleted)
**Commit:** `0f0151e`
**Applied fix:** Removed the stray untracked root files `C` and `C.cutree`, staged `tests/soak_endurance.rs`, and committed it cleanly to `main`.

### WR-01: WGC CPU fallback `CopyResource` assumes `src_tex` dimensions match `frame.ContentSize()`

**Files modified:** `src/capture/window_capture.rs`
**Commit:** `a58671a`
**Applied fix:** Queried `src_tex.GetDesc(&mut src_desc)` and clamped `(w, h)` to `(copy_w, copy_h) = (w.min(src_desc.Width), h.min(src_desc.Height))` (skipping zero-area frames). Passed `(copy_w, copy_h)` to `D3D11VideoConverter::convert_bgra_texture_to_nv12`, allocated the CPU staging texture at `(copy_w, copy_h)`, and replaced `CopyResource` with `CopySubresourceRegion` using a clamped `D3D11_BOX` (`0..copy_w`, `0..copy_h`).

### WR-02: `normalize_capture_frame` emits a blank/black BGRA frame on `(Bgra, Nv12)` format mismatch

**Files modified:** `src/recorder/pacer.rs`
**Commits:** `fe81c79`, `441082a`
**Applied fix:** Replaced the zero-filled black-frame fallback in `normalize_capture_frame` for `(PipePixelFormat::Bgra, PipePixelFormat::Nv12)` with `nv12_to_bgra_into`, performing BT.709 limited-range NV12-to-BGRA conversion with center-crop/pad alignment into `scratch`. Added unit test `normalize_capture_frame_converts_unexpected_nv12_on_bgra_pipe` verifying non-black BGRA output.

### WR-04: Hardcoded developer path in `build-portable.ps1`

**Files modified:** `packaging/build-portable.ps1`
**Commit:** `f898f08`
**Applied fix:** Updated `packaging/build-portable.ps1` to resolve `cargo` via `Get-Command cargo -ErrorAction SilentlyContinue` first, falling back to `Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"` if `cargo` is not on `PATH`.

## Verification

- **Isolated worktree (`gsd-reviewfix/08-58664`):**
  - `cargo check --lib -j 1` after `WR-01`: passed.
  - `cargo test --lib recorder::pacer -j 1` after `WR-02`: 9 passed, 0 failed.
  - PowerShell `[System.Management.Automation.Language.Parser]::ParseFile` on `packaging/build-portable.ps1` after `WR-04`: passed.
- **Main checkout (after fast-forward merge and worktree teardown):**
  - `cargo test --all-targets -j 1`: passed (134 unit tests + 5 `compression_pipeline` + 3 `ffmpeg_discovery_tests` + 5 `recording_pipeline` + 1 `soak_endurance` passed; 1 long-running `soak_30_min_endurance` ignored as expected).
  - `cargo clippy --all-targets -j 1 -- -D warnings`: passed with zero warnings.

---

_Fixed: 2026-11-26T10:09:35Z_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
