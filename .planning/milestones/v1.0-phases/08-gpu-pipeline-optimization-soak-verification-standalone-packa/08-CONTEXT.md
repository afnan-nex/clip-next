# Phase 8: GPU Pipeline Optimization, Soak Verification & Standalone Packaging — Context

**Gathered:** 2026-11-26
**Status:** Ready for planning
**Requirements:** REC-05, FND-05

<domain>
## Phase Boundary

Optimize sustained high-resolution / 60 FPS capture throughput via GPU-assisted BGRA-to-NV12 conversion and scaling (`ID3D11VideoDevice` / `ID3D11VideoContext::VideoProcessorBlt`) with automatic fallback to CPU/BGRA when unsupported or hardware sessions exhaust; verify sustained endurance reliability (flat bounded memory, `<50 ms` QPC A/V drift, audio hot-unplug resilience, and crash recovery); embed Windows x64 executable metadata (`winresource` icon, version info, `PerMonitorV2` DPI awareness, `asInvoker` UAC, release `windows_subsystem = "windows"`); and ship self-contained portable `.zip` and Inno Setup installer packaging with complete FFmpeg GPL/LGPL license disclosures (`bin/licenses/`, `docs/ffmpeg-licensing.md`).
</domain>

<decisions>
## Implementation Decisions

### GPU BGRA-to-NV12 Pipeline & Fallback (`REC-05`)
- **D-01:** Implement a D3D11 Video Processor (`ID3D11VideoDevice` / `ID3D11VideoContext::VideoProcessorBlt`) converter that transforms captured BGRA `ID3D11Texture2D` frames into tightly packed NV12 (`Y` + interleaved `UV`) planes at target recording dimensions on the capture GPU (reducing raw named-pipe bandwidth by 62.5%: 12 bpp vs 32 bpp) and feeds FFmpeg with `-f rawvideo -pix_fmt nv12`.
- **D-02:** Automatically fall back cleanly to the existing BGRA rawvideo path if D3D11 Video Processor initialization or `VideoProcessorBlt` is unsupported on the adapter/driver or fails at runtime, without crashing or aborting capture/recording.

### Soak & Endurance Verification (`REC-05`)
- **D-03:** Build a configurable Rust soak & benchmark integration harness (`tests/soak_endurance.rs`) containing both a fast automated endurance test (running in normal `cargo test`) and an `#[ignore]` 30+ minute full-duration soak test, verifying flat bounded RSS/working-set memory, `<50 ms` QPC A/V drift, bounded drop-oldest queue stability, audio invalidation silence synthesis, and crash-recovery checks offline with bundled `bin/ffmpeg.exe`.

### Windows Metadata & Standalone Packaging (`FND-05`)
- **D-04:** Add `build.rs` using `winresource` (`0.1.31`) + an embedded Windows `.ico` and application manifest (`PerMonitorV2` DPI awareness, `asInvoker` UAC, Windows 10/11 compatibility GUIDs, `FileVersion`/`ProductVersion`), and gate `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in `src/main.rs` so release builds launch with zero console window flash.
- **D-05:** Create `docs/ffmpeg-licensing.md` (documenting bundled `Gyan.dev` `9.0.2-essentials` GPLv3 / LGPL notices and source-offer compliance alongside `bin/licenses/`), `packaging/build-portable.ps1` (building a self-contained `UniversalRecorder-win64-portable.zip` containing `UniversalRecorder.exe`, `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/`, `docs/ffmpeg-licensing.md`, and `assets/`), and `packaging/UniversalRecorder.iss` (Inno Setup 6 LZMA2 installer script).

### the agent's Discretion
- Exact D3D11 video processor staging texture reuse & `NV12` `RowPitch` packing layout (`src/capture/gpu_convert.rs`).
- Exact `build-portable.ps1` verification checks (e.g. verifying `ffmpeg.exe`, `ffprobe.exe`, `bin/licenses/`, `docs/ffmpeg-licensing.md`, and optional `ISCC.exe` detection).
</decisions>

<canonical_refs>
## Canonical References

- `prd.txt` — §3.13 (Performance & GPU Optimization), §15 (Packaging, Licensing & Distribution), §20 (Testing & Soak Acceptance)
- `.planning/REQUIREMENTS.md` — `REC-05`, `FND-05`
- `.planning/ROADMAP.md` — Phase 8 Goal & Success Criteria
- `GEMINI.md` — Stack (`winresource = "0.1.31"`, `Inno Setup 6.x`, GPL license rules)
- `src/capture/backend.rs`, `src/capture/window_capture.rs`, `src/capture/display_capture.rs` — D3D11 capture & staging copy
- `src/recorder/pipe_writer.rs`, `src/recorder/presets.rs` — Raw video pipe pixel format & FFmpeg args
</canonical_refs>

<deferred>
## Deferred Ideas

- Post-v1: zero-copy `ID3D11Texture2D` -> `AV_HWDEVICE_TYPE_D3D11VA` C-FFI encoder rewrite, macOS/Linux ports, system-wide global hotkeys/tray.
</deferred>
