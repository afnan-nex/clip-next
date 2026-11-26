# Milestones

## v1.0 Universal Recorder (Clip Next) v1.0 (Shipped: 2026-11-26)

**Phases completed:** 8 phases, 31 plans, 42 tasks

**Key accomplishments:**
- Staged SHA256-verified Gyan.dev FFmpeg/FFprobe 9.0.2-essentials, configured `Cargo.toml` (Edition 2024, 17 crates), and verified Rust 1.100.0 + VS 2022 Build Tools + Windows 11 SDK
- Implemented and unit-tested the acyclic `src/utils/` foundation (`errors`, `types`, `com`, `clock`, `logging`, `mod`) alongside compiling `src/lib.rs` and Windows GUI subsystem `src/main.rs` crate roots
- Implemented and verified the end-to-end Walking Skeleton tracer slice (`AppPaths` portable/AppData resolution, `CREATE_NO_WINDOW` 1-frame `libx264` startup probe, `eframe` `wgpu` Dark 7-view shell on COM STA, and dedicated COM MTA Tokio worker)
- Implemented and unit-tested `storage::paths` (portable-first + `SHGetKnownFolderPath` `%LOCALAPPDATA%` layout, strict `<exe_dir>/bin/` lookup, Win32 `GetDiskFreeSpaceExW` disk guard) and `storage::config` (5-section `AppSettings` schema, atomic temp-rename persistence with Defender backoff retries, and corrupt JSON backup recovery)
- Implemented concurrent `CREATE_NO_WINDOW` bundled `ffmpeg.exe`/`ffprobe.exe` version verification and 1-frame `256x256` null video/audio runtime probing across all 15 v1 encoders (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`, NVENC, QSV, AMF, `aac`, `libopus`) with real 9.0.2 integration tests
- Replaced the Walking Skeleton UI stub with the production `UniversalRecorderApp` COM STA/MTA coordinator bridge (`src/app.rs`) and `src/ui/` presentation shell (`mod.rs`, `dashboard.rs`, `settings.rs`) wired into `src/lib.rs`
- Completed all 7 modular `src/ui/` views (`recording`, `sources`, `audio`, `compression`, `history`, `dashboard`, `settings`), finalized `src/ui/mod.rs` routing, and passed the full `check`, `test`, `clippy -- -D warnings`, `--release`, and stripped-`PATH` verification gate
- Win32 `EnumWindows` + `EnumDisplayMonitors` tracer slice with `Send + Sync` POD source DTOs, `Entire Desktop` union rect math, and UTF-16 decoding
- `DWMWA_CLOAKED` ghost filtering, UWP `ApplicationFrameWindow` child PID resolution, `DWMWA_EXTENDED_FRAME_BOUNDS` shadow-free dimensions, UIPI elevation detection, and RAII-guarded `HICON`->RGBA32 extraction
- Off-UI MTA `spawn_blocking` enumeration, 2.5s auto-refresh, `Closed / Missing` selection stability, bounded 256-entry `TextureHandle` icon cache, `Displays & Monitors` cards, 6-column `Application Windows` table, and `Dashboard` active source card
- Implemented the Phase 3 tracer slice: `windows 0.62.2` WGC/D3D11/DXGI/Xps feature flags, 6-state `CaptureStatus` and `CaptureMetrics` DTOs, capacity-1 `<=960x540` `PreviewSlot`, and `WgcWindowCapture` (`CreateFreeThreaded`, `B8G8R8A8UIntNormalized`, D-04 border/cursor guards).
- Implemented adapter-matched `DxgiDisplayCapture` with `ACCESS_LOST` backoff and WGC monitor fallback, 500 ms timeout-sandboxed `PrintWindow(PW_RENDERFULLCONTENT)` minimized-window probing (zero `BitBlt`), `FrameFreshnessMonitor` (1.5s minimized probe / 2.5s `Frozen` thresholds, FNV-1a hash, luma black-frame detection), and 6-state `compatibility.rs` status mapping.
- Wired `CaptureManagerHandle` into the `src/app.rs` MTA coordinator and rendered the non-blocking single-slot `egui::TextureHandle::set` live preview, 6-state `CaptureStatus` badge, live telemetry metrics, Disable/Enable Preview toggle, and inline Restore Window button on both Dashboard and Capture Sources.
- 9-state recording lifecycle, monotonic QPC CFR pacer with Pause/Resume offset tracking, overlapped Windows named-pipe video writer (`\\.\pipe\ur_video_<pid>_<seq>`) verified end-to-end against bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe`, and extended DTOs/settings.
- MP4/MKV 6-preset FFmpeg argument builder with HW->SW fallback (`presets.rs`), non-overwriting `.part.<ext>` atomic rename and `-c copy` crash recovery (`recovery.rs`), and full `RecordingSessionHandle` orchestration (`recorder/mod.rs`) verified against bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe`.
- Implemented asynchronous `bin/ffprobe.exe` media inspection with a 5-tier duration cascade (`CMP-01`) and deterministic `V = 8(S - O)/T - A` overhead-budgeted bitrate planning (`CMP-02`).
- Implemented the asynchronous 4-mode, 3-container (MP4/MKV/WebM) FFmpeg 9.0.2 compression preset builders (`CMP-03`) and `CompressionJobHandle` runner with `-progress pipe:1` streaming, `CancellationToken` cleanup, HW-to-SW 2-pass fallback, `.part.<ext>` atomic non-overwriting rename, and final byte-size verification (`CMP-04`).
- SQLite-ready `HistoryStore` trait and atomic `JsonHistoryStore` persisted at `AppPaths::history_json()` with corrupt JSON quarantine recovery.
- D3D11 Video Processor (`ID3D11VideoDevice`/`VideoProcessorBlt`) BGRA-to-NV12 GPU converter with BT.709 CPU fallback (`bgra_to_nv12_bt709`) and end-to-end `PipePixelFormat` (`Nv12`/`Bgra`) wiring through `QpcCfrPacer`, `NamedPipeVideoWriter`, `presets`, and `RecordingSessionHandle`.
- Format-aware NV12 freshness monitoring and BT.709 preview downscaling paired with `D3D11VideoConverter` GPU BGRA-to-NV12 conversion (and per-frame CPU BT.709 fallback) across `WgcWindowCapture`, `DxgiDisplayCapture`, `CaptureManagerHandle`, and `src/app.rs`.
- Automated multi-stream NV12 + Combined audio soak harness (`tests/soak_endurance.rs`) verified `0 B` post-warmup private memory growth, `3.33 ms` A/V drift, bounded drop-oldest queue saturation, audio silence synthesis, and MKV crash recovery.
- Embedded multi-resolution Windows icon, `PerMonitorV2` DPI / `asInvoker` UAC manifest, and `winresource` version metadata into release builds, documented Gyan.dev `FFmpeg 9.0.2-essentials` GPLv3 compliance, and built both `dist/UniversalRecorder-win64-portable.zip` (81.29 MB) and `dist/UniversalRecorder-win64-setup.exe` (59.31 MB).

---
