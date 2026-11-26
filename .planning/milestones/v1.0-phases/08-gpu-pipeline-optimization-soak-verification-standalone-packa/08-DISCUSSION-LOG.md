# Phase 8 Discussion Log

**Date:** 2026-11-26
**Phase:** 8 — GPU Pipeline Optimization, Soak Verification & Standalone Packaging
**Requirements:** REC-05, FND-05

## Decisions Recorded

1. **GPU BGRA-to-NV12 Strategy (`REC-05`):**
   - Selected: D3D11 Video Processor (`ID3D11VideoContext::VideoProcessorBlt`) for GPU BGRA-to-NV12 conversion & scaling (cutting raw pipe bandwidth 62.5%), with automatic fallback to BGRA on unsupported GPUs/errors (`D-01`, `D-02`).
2. **Soak & Endurance Verification (`REC-05`):**
   - Selected: Configurable Rust soak & benchmark harness (fast automated endurance test in `cargo test` + `#[ignore]` 30-minute full soak test) verifying flat bounded memory, `<50 ms` QPC A/V drift, and crash/audio recovery (`D-03`).
3. **Windows Metadata & Subsystem (`FND-05`):**
   - Selected: `build.rs` with `winresource (0.1.31)` embedding app icon, `FileVersion`/`ProductVersion`, `PerMonitorV2` DPI manifest, and `asInvoker` UAC, plus release-mode `windows_subsystem = "windows"` (`D-04`).
4. **Distribution Artifacts (`FND-05`):**
   - Selected: `docs/ffmpeg-licensing.md`, `packaging/build-portable.ps1` (self-contained `.zip` with `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/`, `docs/`), and `packaging/UniversalRecorder.iss` (Inno Setup 6 installer script) (`D-05`).
