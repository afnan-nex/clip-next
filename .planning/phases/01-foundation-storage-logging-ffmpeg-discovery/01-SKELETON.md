# Walking Skeleton — Universal Recorder (Clip Next)

**Phase:** 1
**Generated:** 2026-11-25

## Capability Proven End-to-End

> Launching Universal Recorder opens a standalone Windows x64 `egui`/`eframe` (`wgpu` DX12, Dark theme) desktop shell with 7-view left sidebar navigation on the COM STA UI thread, initializes daily non-blocking diagnostic logs and portable-first `config/settings.json` storage with output disk guards, and runs a COM MTA background Tokio probe against executable-relative bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` to surface live verified encoder capabilities in the UI without system `PATH` or internet dependencies.

## Architectural Decisions

| Decision | Choice | Rationale |
|---|---|---|
| GUI Framework & Renderer | `eframe` + `egui` + `egui_extras` `0.37.0` (`wgpu` DX12 default, `persistence` -> `config/ui_state.ron`, `default_fonts`, `accesskit`, `Theme::Dark` default) | Zero Electron/WebView2 or remote/CDN assets (`D-03`, `D-04`), HiDPI Windows support, and future DX12/GPU preview interop. |
| COM Threading Model | Main `eframe`/`winit` UI thread stays pure COM STA (`OleInitialize`); worker threads explicitly enter COM/WinRT MTA (`ComMtaGuard` / `WinrtMtaGuard`) | Prevents `RPC_E_CHANGED_MODE` panics, preserves `rfd` `IFileDialog` STA compatibility, and isolates blocking OS/subprocess work (`FND-01`). |
| Storage & Path Resolution | Portable-first `<exe_dir>` (`config/`, `logs/`, `recordings/`, `temp/`) with `%LOCALAPPDATA%\UniversalRecorder\` fallback (`D-05`), atomic `.tmp.<pid>` + `rename` `settings.json`, `GetDiskFreeSpaceExW` disk guard | Supports both portable `.zip` / `cargo run` workspaces and read-only `Program Files` installs without UAC errors (`FND-03`, `FND-04`). |
| Logging & Diagnostics | `tracing` + `tracing-subscriber` (`EnvFilter`) + `tracing-appender` daily rolling `.log` + `non_blocking` `WorkerGuard` owned by `run_app()` + panic hook | Guarantees zero UI/media disk stalls while flushing buffered logs on clean `run_and_return: true` exit (`FND-04`). |
| Bundled Media Engine | `Gyan.dev` `9.0.2-essentials` GPL static `bin/ffmpeg.exe` + `bin/ffprobe.exe` + `bin/licenses/` (`D-01`, `D-02`), `CREATE_NO_WINDOW` (`0x0800_0000`), 1-frame `256x256` null encode probes | Retains `libx264`/`libx265` software fallback & 2-pass compression, eliminates false `ffmpeg -encoders` positives, and prevents console flashes (`FND-02`). |
| UI / Backend Contract | Unidirectional `crossbeam-channel` `UiCommand` + immutable/shared `AppSnapshot` + `ctx.request_repaint()` on change | Keeps `ui/` strictly presentation-only (`App::update()` never blocks or imports `windows` COM/subprocess APIs). |
| Directory & Crate Layout | Dual `src/lib.rs` + `src/main.rs` (`universal-recorder`, Rust `1.95+`, Edition `2024`, `x86_64-pc-windows-msvc`) with acyclic `utils`, `storage`, `encoder`, `app`, `ui` modules | Enables both standalone GUI binary execution and `tests/*.rs` integration tests against internal modules. |

## Stack Touched in Phase 1

- [x] Project scaffold (`Cargo.toml`, `.gitignore`, `scripts/setup-ffmpeg.ps1`, Rust `1.95+` MSVC + VS 2022 `VCTools`/Windows SDK, `bin/` staging)
- [x] Navigation — 7-view left vertical sidebar (`NavView`: `Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`)
- [x] Persistence & Diagnostics — atomic read/write of `config/settings.json`, daily rolling `logs/universal-recorder.YYYY-MM-DD.log`, output writability + `GetDiskFreeSpaceExW` check
- [x] UI <-> Background Worker — non-blocking `UiCommand`/`AppSnapshot` flow triggering bundled `bin/ffmpeg.exe` + `bin/ffprobe.exe` startup capability probes and settings saves
- [x] Local full-stack run — `cargo check --all-targets`, `cargo test --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo run`, and `cargo build --release` without system FFmpeg on `PATH`

## Out of Scope (Deferred to Later Slices)

- Window/display `EnumWindows`, `DWMWA_CLOAKED`, UWP child PID/icon resolution, and UIPI elevation probing (Phase 2)
- WGC (`CreateFreeThreaded`), DXGI Desktop Duplication, timeout-sandboxed `PrintWindow` minimized probing, 6-state freshness detector, and single-slot `PreviewSlot` texture rendering (Phase 3)
- 9-state `RecordingState` machine, bounded frame pool, QPC CFR pacer, overlapped video pipe writer, MP4/MKV encoding, and MKV crash recovery (Phase 4)
- Independent WASAPI loopback & microphone capture, silence synthesis, `rubato` resampling, meters, hot-unplug recovery, and 5 audio modes (Phase 5)
- `ffprobe` metadata parsing, target-size bitrate calculation, 2-pass/multipass compression engine, and `history.json` store (Phase 6)
- Complete interactive 7-view desktop workflows, keyboard shortcuts, and Recording History file actions (Phase 7)
- GPU `ID3D11VideoProcessor` BGRA-to-NV12 conversion, 30+ minute soak tests, and Inno Setup / portable ZIP + `docs/ffmpeg-licensing.md` packaging (Phase 8)

## Subsequent Slice Plan

Each later phase adds one vertical slice on top of this skeleton without altering its architectural decisions:

- Phase 2: Window & Display Enumeration — off-UI Win32/DWM window & monitor listing inside `Capture Sources`
- Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation — WGC/DXGI/PrintWindow capture, 6-state freshness telemetry, and live `PreviewSlot`
- Phase 4: Video Recording Pipeline & Crash-Safe Muxing — bounded CFR recording pipeline to MP4/MKV over overlapped video named pipes
- Phase 5: Independent WASAPI Audio & A/V Synchronization — dual-stream loopback + mic capture, QPC alignment, meters, and 5 audio modes
- Phase 6: Target-Size Compression Engine & Recording History Metadata — FFprobe inspection, overhead bitrate math, 4-mode compression, and `history.json`
- Phase 7: Complete Native UI, Shortcuts & User Workflows — full 7-view UI, shortcuts, themes, and Recording History actions
- Phase 8: GPU Pipeline Optimization, Soak Verification & Standalone Packaging — GPU NV12 conversion, 30+ min soak tests, and portable/installer release builds
