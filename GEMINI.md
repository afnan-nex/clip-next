<!-- GSD:project-start source:PROJECT.md -->

## Project

**Universal Recorder (Clip Next)**

Universal Recorder is a lightweight, native Windows x64 desktop recording application written in Rust (`egui`/`eframe`). It captures individual application windows (including experimental minimized-window capture with honest compatibility and frozen-frame detection) and entire displays, records system audio and microphone input independently via WASAPI, and bundles FFmpeg/FFprobe for standalone recording and target-file-size compression without OBS Studio or internet access.

**Core Value:** Reliably capture individual Windows application windows (with honest, verified status reporting—especially when attempting minimized-window capture) alongside synchronized audio, and compress recordings to a user-defined target file size without external dependencies.

### Constraints

- **Language & UI**: Rust with `egui`/`eframe` — native, lightweight, zero CDN/remote asset dependencies
- **Windows APIs**: `windows` crate for WGC, DXGI Desktop Duplication, PrintWindow compatibility probing, HWND enumeration, and WASAPI audio
- **Media pipeline**: Bundled `ffmpeg.exe` and `ffprobe.exe` invoked as managed subprocesses (raw video/PCM named pipes for live recording, two-pass/metadata CLI for compression); zero dependency on system FFmpeg or OBS
- **Reliability & Safety**: Bounded frame/audio queues (drop stale frames rather than unbounded memory growth), non-blocking UI thread, never silently overwrite existing recordings, validate all FFmpeg arguments/paths without shell injection
- **Offline & Privacy**: Full core functionality with zero internet connectivity and zero remote telemetry

<!-- GSD:project-end -->

<!-- GSD:stack-start source:research/STACK.md -->

## Technology Stack

## Recommended Stack

### Core Technologies

| Technology | Version | Purpose | Why Recommended | Confidence |
|------------|---------|---------|-----------------|------------|
| **Rust Toolchain** (`rustc` / `cargo`) | `1.95+` (Edition `2024`, `x86_64-pc-windows-msvc`) | Systems language & MSVC ABI compilation | Required by `eframe`/`egui 0.37.0` (MSRV `1.95+`, Edition `2024`) and exceeds `windows 0.62.2` MSRV (`1.82`); MSVC toolchain links cleanly with Windows SDK/COM/WinRT and `winresource`. | HIGH |
| **`eframe` + `egui`** (`egui_extras`) | `0.37.0` | Native immediate-mode desktop GUI & live preview rendering | Zero Electron/WebView2 overhead, no remote/CDN assets, built-in dark/light themes, crisp HiDPI support, and `wgpu` default renderer (`wgpu v30` -> DX12 on Windows 10/11). `egui_extras` provides structured tables (`TableBuilder`) for Capture Sources and Recording History. | HIGH |
| **`windows`** | `0.62.2` | Official Microsoft Win32, COM, and WinRT projections | Single unified binding for WGC (`Graphics.Capture`), DXGI Desktop Duplication (`IDXGIOutputDuplication`), `PrintWindow` compatibility probing, HWND enumeration + icons + `DWMWA_CLOAKED`, disk-space checks, and shell actions—without version conflicts or missing surface control. | HIGH |
| **`wasapi`** | `0.27.0` | Windows Audio Session API (WASAPI) loopback & mic capture | Safe idiomatic wrapper built directly on **`windows ^0.62.2`** (zero duplicate `windows` crate versions). Supports shared-mode event-driven mic capture, playback loopback capture, endpoint enumeration, QPC timestamps, and `DeviceEventCallbacks` (`IMMNotificationClient`) for disconnect/reconnect detection. | HIGH |
| **`rubato` + `audioadapter-buffers`** | `5.1.0` / `5.1.1` | Real-time audio sample rate conversion (SRC) | Allocation-free async/sync resampling for normalizing mismatched mic/loopback sample rates (e.g., 44.1 kHz -> 48 kHz) and compensating subtle clock drift between independent WASAPI audio streams. | HIGH |
| **`ringbuf`** | `0.6.0` | Lock-free SPSC FIFO ring buffers | Wait-free `Producer`/`Consumer` split lets WASAPI capture callbacks push PCM samples without heap allocations, locks, or blocking—critical to prevent audio buffer underruns/glitches. | HIGH |
| **Bundled `ffmpeg.exe` & `ffprobe.exe`** | `9.0.x` (Static `essentials` / `gpl`, e.g. `Gyan.dev` `release-essentials` or `BtbN` `win64-gpl`) | Subprocess media encoding, muxing, probing, and 2-pass target-size compression | Process isolation prevents FFmpeg panics/segfaults from crashing the GUI, eliminates C-FFI/LLVM build complexity on Windows, simplifies runtime hardware encoder probing (`nvenc`/`qsv`/`amf`), and cleanly isolates GPL binaries (`libx264`/`libx265`) from Rust code. | HIGH |

### Supporting Libraries

| Library | Version | Purpose | When to Use | Confidence |
|---------|---------|---------|-------------|------------|
| **`tokio`** | `1.54.1` | Async runtime, process orchestration, Windows named pipes | Always — use minimal features (`rt-multi-thread`, `process`, `io-util`, `sync`, `time`, `net`) to drive `ffmpeg.exe`/`ffprobe.exe` subprocesses, parse `-progress` streams, manage cancellation, and serve Windows named pipes (`tokio::net::windows::named_pipe::ServerOptions`). | HIGH |
| **`tokio-util`** | `0.7.20` | `CancellationToken` & async framing/codec helpers | Always — clean structured cancellation across recording/compression tasks and line-framed FFmpeg `stdout`/`stderr` progress reading. | HIGH |
| **`crossbeam-channel`** | `0.5.17` | Bounded synchronous MPMC/SPSC channels | Always — decouple non-async capture threads (WGC/DXGI/PrintWindow) and audio processing threads from the UI preview and encoder feeder using `bounded(N)` + drop-oldest stale-frame logic. | HIGH |
| **`serde` + `serde_json`** | `1.0.229` / `1.0.154` | Settings persistence, FFprobe JSON parsing, metadata | Always — serialize `config/settings.json` (`derive` feature), deserialize `ffprobe -print_format json` output, and store initial recording history metadata. | HIGH |
| **`tracing` + `tracing-subscriber` + `tracing-appender`** | `0.1.44` / `0.3.23` / `0.2.5` | Structured diagnostics & rolling file logs | Always — write daily rolling logs into `logs/` for post-mortem troubleshooting of WGC, WASAPI, and FFmpeg crashes without blocking the UI thread. | HIGH |
| **`anyhow` + `thiserror`** | `1.0.104` / `2.0.19` | Ergonomic error propagation vs typed domain errors | Always — use `thiserror` for structured capture/audio/encoder/compression error enums (driving UI recovery states) and `anyhow` at application orchestration boundaries. | HIGH |
| **`rfd`** | `0.17.0` | Native Windows file & folder dialogs | Always — pick output folders and compression source/target files using native Win32 `IFileDialog` with zero external runtime dependencies. | HIGH |
| **`bytemuck`** | `1.25.2` | Safe zero-copy pod slice casting | Always — cast `&[u32]`/`&[f32]`/`&[i16]` pixel & PCM sample buffers to `&[u8]` for named-pipe writes and `egui::ColorImage` preview uploads without extra copies. | HIGH |
| **`chrono`** | `0.4.42` | Human-readable timestamps & metadata dates | Always — format ISO-8601 `created_at` metadata and timestamped filenames (`serde` feature). **Never** use wall-clock `chrono` time for A/V sync; use `std::time::Instant` (`QueryPerformanceCounter`). | HIGH |
| **`opener`** | `0.9.0` | Safe file/URL opening via OS association | Recording History screen — implements `Play recording` / `Open file` safely without shell command injection; pair with `explorer.exe /select,<path>` (or Win32 `SHOpenFolderAndSelectItems`) for `Open containing folder`. | HIGH |
| **`image`** | `0.25.10` | Image decoding/resizing utilities | Optional/When Needed — useful for loading embedded UI icons/assets or offline thumbnail/downscale fallback when not doing direct BGRA->RGBA slice conversion. | HIGH |
| **`rusqlite`** | `0.43.0` | Embedded SQLite history database (`bundled` feature) | Phase 7+ (Recording History) — use when recording history grows beyond simple JSON (fast search, filtering, atomic metadata updates without rewriting a full JSON array); `bundled` statically compiles SQLite with zero DLL dependencies. | HIGH |
| **`global-hotkey` / `tray-icon`** | `0.10.0` / `0.26.1` | System-wide hotkeys & Windows system tray | Optional/Post-Core — add only if global Start/Pause/Stop hotkeys (while unfocused/minimized) or `start_minimized` tray behavior is prioritized in Settings/Polish phases. | HIGH |

### Build & Development Tools

| Tool / Crate | Version | Purpose | Notes |
|--------------|---------|---------|-------|
| **`winresource`** | `0.1.31` | `[build-dependencies]` Windows `.ico`, version info, and manifest embedding | Compiles resource script via MSVC `rc.exe` inside `build.rs`; embeds app icon, `FileVersion`/`ProductVersion`, `PerMonitorV2` DPI awareness, `asInvoker` UAC level, and Windows 10/11 compatibility GUIDs. |
| **`embed-manifest`** | `1.4` | Alternative/companion manifest-only `build.rs` crate | Use if you prefer maintaining a standalone `app.manifest` XML file separately from `winresource` icon/version metadata. |
| **Inno Setup** | `6.x` | Consumer `.exe` installer builder (LZMA2 compression) | **Primary installer choice** — solid LZMA2 compression shrinks bundled FFmpeg binaries substantially, supports clean `bin/` + `assets/` directory staging, Start Menu shortcuts, and uninstaller cleanup. |
| **WiX Toolset** (`wix`) | `v4` / `v5` | Enterprise `.msi` installer builder | Use **only** if corporate GPO/IT `.msi` deployment is required; more verbose XML for multi-directory FFmpeg bundling. |
| **7-Zip / PowerShell `Compress-Archive`** | Native / CI | Portable `.zip` distribution | Packages the self-contained `UniversalRecorder/` directory (`UniversalRecorder.exe`, `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/`, `assets/`) with zero installer requirement. |
| **Rust Tooling (`clippy`, `rustfmt`, `cargo-audit`)** | Bundled / latest | Linting, formatting, advisory auditing | Enforce `cargo check`, `cargo test`, `cargo clippy -- -D warnings` after every milestone per PRD engineering rules. |

## Required `Cargo.toml` Configuration & Windows Feature Flags

# GUI (default wgpu backend -> DX12 on Windows 10/11 + state persistence)

# Native Windows APIs (WGC, DXGI, PrintWindow, HWND enum, DWM, Pipes, Disk/Shell)

# Audio capture, loopback, lock-free ring buffer, and resampling

# Concurrency & Async Process / Named Pipe Orchestration

# Serialization, Logging, Errors, Dialogs, Utilities

# Add in Recording History phase (or from Phase 1 if choosing SQLite immediately over JSON history):

# rusqlite = { version = "0.43.0", features = ["bundled"] }

# Optional asset/thumbnail utilities:

# image = "0.25.10"

### Windows Feature Flag Mapping (Why Each Flag Exists)

| Subsystem | Required `windows` Features | Key APIs / Types Unlocked |
|-----------|-----------------------------|---------------------------|
| **Windows Graphics Capture (WGC)** | `Foundation`, `Graphics_Capture`, `Graphics_DirectX`, `Graphics_DirectX_Direct3D11`, `Win32_System_WinRT`, `Win32_System_WinRT_Direct3D11`, `Win32_System_WinRT_Graphics_Capture`, `Win32_Graphics_Direct3D`, `Win32_Graphics_Direct3D11`, `Win32_Graphics_Dxgi` | `GraphicsCaptureItem`, `GraphicsCaptureSession`, `Direct3D11CaptureFramePool`, `IGraphicsCaptureItemInterop::CreateForWindow` / `CreateForMonitor`, `CreateDirect3D11DeviceFromDXGIDevice`, `IDirect3DDxgiInterfaceAccess`, `ID3D11Texture2D`, `TypedEventHandler` |
| **DXGI Desktop Duplication** | `Win32_Graphics_Dxgi`, `Win32_Graphics_Dxgi_Common`, `Win32_Graphics_Direct3D11` | `CreateDXGIFactory1`, `IDXGIFactory2`, `IDXGIOutput1::DuplicateOutput`, `IDXGIOutputDuplication`, `DXGI_OUTDUPL_FRAME_INFO`, `DXGI_FORMAT_B8G8R8A8_UNORM` |
| **Window Enumeration & Metadata** | `Win32_UI_WindowsAndMessaging`, `Win32_System_Threading`, `Win32_Graphics_Dwm` | `EnumWindows`, `IsWindowVisible`, `IsIconic`, `GetWindowTextW`, `GetWindowThreadProcessId`, `GetWindowRect`, `GetClassNameW`, `GetIconInfo`, `SendMessageTimeoutW`, `OpenProcess`, `QueryFullProcessImageNameW`, `DwmGetWindowAttribute` (`DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`) |
| **Compatibility Fallback (`PrintWindow`)** | `Win32_Graphics_Gdi`, `Win32_UI_WindowsAndMessaging` | `PrintWindow` (`PW_RENDERFULLCONTENT`), `CreateCompatibleDC`, `CreateCompatibleBitmap`, `GetDIBits`, `DeleteDC`, `DeleteObject` |
| **Disk Space, Security & Pipes** | `Win32_Storage_FileSystem`, `Win32_System_Pipes`, `Win32_Security`, `Win32_UI_Shell`, `Win32_Foundation`, `Win32_System_Com` | `GetDiskFreeSpaceExW` (available storage validation), `CreateNamedPipeW` fallback/security attributes, `CoInitializeEx`, `ShellExecuteW` / folder reveal |

## Bundled FFmpeg/FFprobe & Packaging Decisions

### 1. FFmpeg Binary Selection & Licensing

- `ffmpeg.exe`: **217.27 MB**
- `ffprobe.exe`: **217.08 MB**
- Combined `full_build` executables: **~434 MB** uncompressed (bloated by niche libs like `libplacebo`, `whisper`, `libbluray`, `chromaprint`).
- **Why `essentials` / `win64-gpl` static:** Contains every codec required by the PRD (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`, `aac`, `libopus`, plus hardware encoder bridges `h264_nvenc`/`hevc_nvenc`/`av1_nvenc`, `h264_qsv`/`hevc_qsv`/`av1_qsv`, `h264_amf`/`hevc_amf`/`av1_amf`) in self-contained executables without external DLL management, at ~100–150 MB combined instead of 434 MB (and ~35 MB compressed inside Inno Setup / `.7z`).
- **Critical GPL Compliance Rule:** Both `libx264` and `libx265` are GPL-licensed, making the resulting `ffmpeg.exe`/`ffprobe.exe` binaries GPL. Running them as **separate managed subprocesses** (never C-FFI linking!) preserves license separation for Universal Recorder's own Rust codebase, **but** distributing the GPL FFmpeg binaries requires:
- **Alternative if closed-source/no-GPL-source-offer is required:** Ship **`BtbN` `win64-lgpl`** static/shared binaries, drop `libx264`/`libx265`, and encode H.264/HEVC/AV1 using hardware encoders (`nvenc`, `qsv`, `amf`, `h264_mf`/`hevc_mf`), `libvpx-vp9`, `libsvtav1`/`libaom-av1`, `aac`, and `libopus`.

### 2. Subprocess & Named Pipe Orchestration Pattern

- **Hide Console Windows:** Always attach `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW` via `std::os::windows::process::CommandExt`) when spawning `ffmpeg.exe` and `ffprobe.exe` from a GUI subsystem (`#![windows_subsystem = "windows"]`) app so Windows never flashes black terminal windows.
- **Named Pipe IPC (`tokio::net::windows::named_pipe::ServerOptions`):**
- **Progress & Probing:** Pass `-progress pipe:1 -nostats` to `ffmpeg.exe` for structured `key=value` progress (`out_time_us`, `fps`, `speed`, `total_size`, `progress=continue|end`) and `-v quiet -print_format json -show_format -show_streams` to `ffprobe.exe`.

## Alternatives Considered

| Recommended | Alternative | When to Use Alternative |
|-------------|-------------|-------------------------|
| **`eframe` (`wgpu` DX12 default)** | `eframe` with `glow` (OpenGL) | Use `glow` (`default-features = false, features = ["glow", "persistence", "default_fonts", "accesskit"]`) if targeting legacy GPUs/VMs without working DX12 drivers or minimizing baseline RAM (~30–55 MB working set vs ~130–176 MB for `wgpu` DX12). Note: `glow` lacks clean zero-copy D3D11 texture interop for future Phase 8 GPU preview optimization. |
| **`eframe` + `egui`** | `iced` / `slint` / `tauri` | Use `tauri` only if web UI + complex rich-text editors are required (violates zero-WebView/lightweight constraint); use `iced` or `slint` only if retained-mode declarative styling outweighs `egui`'s rapid tooling UI ergonomics and zero-boilerplate live texture updates. |
| **Raw `windows` (`0.62.2`) for WGC/DXGI/PrintWindow** | `windows-capture` (`2.0.1`) | Use `windows-capture` only for a quick single-backend WGC prototype that does not need `PrintWindow` fallback, custom HWND icon/cloaking enumeration, `IsBorderRequired` OS build fallback control, or unified `CaptureBackend` trait ownership across WGC + DXGI + PrintWindow. |
| **`wasapi` (`0.27.0`)** | `cpal` (`0.18.2`) or raw `windows` COM WASAPI | Use `cpal` only if cross-platform macOS/Linux audio support is added later (poor Windows loopback selection & disconnect callback ergonomics). Use raw `windows` COM audio only if you need undocumented/obscure COM flags `wasapi 0.27.0` does not expose. |
| **Bundled `ffmpeg.exe`/`ffprobe.exe` subprocesses** | `ffmpeg-next` / `rsmpeg` (Rust C-FFI bindings) | Use `rsmpeg`/`ffmpeg-next` only in a post-v1 rewrite if zero-copy GPU hardware frame feeding (`ID3D11Texture2D` -> `AV_HWDEVICE_TYPE_D3D11VA`) proves mandatory and subprocess pipe overhead becomes a proven bottleneck. |
| **`Inno Setup` + Portable `.zip`** | `WiX Toolset v4/v5` (`.msi`) or `cargo-packager` | Use `WiX v4/v5` if enterprise IT departments require `.msi` silent GPO deployment; evaluate `cargo-packager` if multi-OS installers are added later. |
| **`serde_json` -> `rusqlite` (`bundled`)** | JSON-only history forever | Keep JSON-only if history stays <500 items with zero search/filtering; switch to `rusqlite` in Phase 7 when recording history sorting, search, and crash-safe transactional metadata updates are needed. |

## What NOT to Use

| Avoid | Why | Use Instead |
|-------|-----|-------------|
| **Rust FFmpeg C-FFI crates (`ffmpeg-next`, `rsmpeg`, `ez-ffmpeg`) for v1** | Requires complex Windows LLVM/libclang + vcpkg/FFmpeg dev-SDK build environments, exposes unsafe raw C pointers/lifetimes, couples FFmpeg crashes directly to the GUI process, and forfeits clean GPL subprocess isolation for `libx264`/`libx265`. | Managed `ffmpeg.exe` / `ffprobe.exe` subprocesses via `tokio::process::Command` + Windows named pipes. |
| **`BitBlt` as a minimized-window capture backend** | `BitBlt` reads desktop-composited screen pixels; minimized or occluded windows produce black/desktop bleed-through rather than independent application content (explicitly prohibited by PRD 14.2). | **WGC** (`GraphicsCaptureItem`) primary + **`PrintWindow` (`PW_RENDERFULLCONTENT`)** compatibility probe with strict timeouts + frozen/black-frame freshness verification. |
| **`winapi` (`0.3.9`)** | Legacy, unmaintained, lacks WinRT projections needed for Windows Graphics Capture (`Windows.Graphics.Capture`) and modern Windows 10/11 APIs. | Microsoft's official `windows = "0.62.2"` crate. |
| **`winres` (original crate)** | Largely unmaintained relative to modern Windows SDK/manifest needs. | `winresource = "0.1.31"` (actively maintained drop-in replacement) + optional `embed-manifest = "1.4"`. |
| **`cargo-wix` for multi-binary FFmpeg apps** | Auto-generated templates struggle with nested `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/`, and `assets/` trees, forcing manual WiX XML rewrites anyway. | **Inno Setup** (for consumer `.exe` + LZMA2) or raw **WiX v4/v5** (only if `.msi` is required). |
| **MSIX packaging for v1** | App-container / VFS virtualization complicates portable relative directories (`bin/`, `recordings/`, `config/`, `logs/`) and arbitrary user-selected recording paths. | Standard Win32 portable `.zip` + **Inno Setup** `.exe` installer. |
| **`cpal` for Windows system loopback + device hot-swap** | Cross-platform abstraction hides WASAPI loopback semantics, exact QPC audio timestamps, and `IMMNotificationClient` device disconnect/default-change callbacks. | `wasapi = "0.27.0"` + `ringbuf = "0.6.0"` + `rubato = "5.1.0"`. |
| **Wall-clock time (`SystemTime` / `chrono::Utc::now`) for A/V sync** | Wall-clock jumps (NTP adjustments, sleep/wake, DST/manual clock edits) cause catastrophic A/V drift and negative duration math. | Monotonic `std::time::Instant` (QPC-backed) + WASAPI sample-position/QPC counters. |

## Stack Patterns by Variant

- Start with `eframe`, `windows` (WGC + DXGI + `PrintWindow` + HWND/DWM features), `crossbeam-channel`, `bytemuck`, and `tracing`.
- Defer `wasapi`/`rubato`/`ringbuf`, `rusqlite`, and `global-hotkey`/`tray-icon` until WGC/PrintWindow frame freshness detection is empirically proven across Chrome, Notepad, Electron, and GPU-accelerated windows.
- Gate `GraphicsCaptureSession::SetIsBorderRequired(false)` behind runtime interface probing (`IGraphicsCaptureSession3` / `ApiInformation` or graceful `E_NOINTERFACE` handling). Never assume border suppression succeeds on Windows 10 1903–20H2.
- Add `wgpu` fallback backends (`Backends::DX12 | Backends::GL`) or compile `eframe` with `glow` (`--no-default-features --features glow,persistence,default_fonts,accesskit`) and disable live preview during active recording (`preview_enabled: false`).

## Version Compatibility & Integration Pitfalls

| Package A | Compatible With | Notes |
|-----------|-----------------|-------|
| `eframe` / `egui` `0.37.0` | Rust `1.95+` (`edition = "2024"`), `wgpu v30` | Do **not** mix `egui 0.37` with older `egui_extras` (`0.31`/`0.33`); pin `egui`, `eframe`, and `egui_extras` to identical `0.37.0`. |
| `wasapi` `0.27.0` | `windows` `0.62.2` | `wasapi 0.27.0` depends directly on `windows ^0.62.2`, ensuring a single unified `windows` version in `Cargo.lock` (unlike older crates pinned to `0.58`/`0.61`). |
| `rubato` `5.1.0` | `audioadapter-buffers` `5.1.1` | `rubato 1.0+`–`5.x` replaced legacy `Vec<Vec<f32>>` APIs with `audioadapter`/`audioadapter-buffers`; do not follow pre-`1.0` (`0.15`/`0.16`) tutorials. |
| `rfd` `0.17.0` | Win32 UI thread (STA) | Win32 `IFileDialog` requires COM **STA** (`COINIT_APARTMENTTHREADED`). Always invoke `rfd` from the `eframe` UI thread or a dedicated STA thread—**never** from a `COINIT_MULTITHREADED` WGC/WASAPI worker thread (`RPC_E_CHANGED_MODE`). |
| `windows` `0.62.2` WGC + WinRT | COM/WinRT MTA (`RO_INIT_MULTITHREADED`) | Initialize WinRT (`RoInitialize(RO_INIT_MULTITHREADED)`) on dedicated capture worker threads, and avoid calling `CoInitializeEx(STA)` on capture/audio threads. |
| `tokio` `1.54.1` `named_pipe` | `windows` / FFmpeg subprocess | Use `tokio::net::windows::named_pipe::ServerOptions` with `first_pipe_instance(true)` and spawn `ffmpeg.exe` with `CREATE_NO_WINDOW` (`0x08000000`) to suppress console flashes. |

## Sources

- **Crates.io & Docs.rs (Verified via Search + `gsd-tools` Registry Legitimacy Check -> `HIGH`):**
- **Local Environment & FFmpeg Verification (`HIGH`):**

<!-- GSD:stack-end -->

<!-- GSD:conventions-start source:CONVENTIONS.md -->

## Conventions

Conventions not yet established. Will populate as patterns emerge during development.
<!-- GSD:conventions-end -->

<!-- GSD:architecture-start source:ARCHITECTURE.md -->

## Architecture

Architecture not yet mapped. Follow existing patterns found in the codebase.
<!-- GSD:architecture-end -->

<!-- GSD:skills-start source:skills/ -->

## Project Skills

No project skills found. Add skills to any of: `.agents/skills/`, `.agents/skills/`, `.cursor/skills/`, `.github/skills/`, or `.codex/skills/` with a `SKILL.md` index file.
<!-- GSD:skills-end -->

<!-- GSD:workflow-start source:GSD defaults -->

## GSD Workflow Enforcement

Before using Edit, Write, or other file-changing tools, start work through a GSD command so planning artifacts and execution context stay in sync.

Use these entry points:
- `/gsd-fast` for a trivial task inline, with no subagents and no PLAN.md
- `/gsd-quick` for small fixes, doc updates, and ad-hoc tasks
- `/gsd-debug` for investigation and bug fixing
- `/gsd-execute-phase` for planned phase work

Do not make direct repo edits outside a GSD workflow unless the user explicitly asks to bypass it.
<!-- GSD:workflow-end -->

<!-- GSD:profile-start -->

## Developer Profile

> Profile not yet configured. Run `/gsd-profile-user` to generate your developer profile.
> This section is managed by `generate-claude-profile` -- do not edit manually.
<!-- GSD:profile-end -->
