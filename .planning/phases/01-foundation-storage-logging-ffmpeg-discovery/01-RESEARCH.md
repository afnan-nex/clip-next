# Phase 1: Foundation, Storage, Logging & FFmpeg Discovery - Research

**Researched:** 2026-11-25
**Domain:** Native Windows x64 Rust (`egui`/`eframe` 0.37) Foundation, COM STA/MTA Isolation, Portable Storage, Structured Logging & Bundled FFmpeg Discovery
**Confidence:** HIGH (verified against crates.io registry API, `gsd-tools` package legitimacy gate, docs.rs documentation, local Windows 11 host environment probes, and local `ffmpeg 9.0.2` 1-frame encoder probes; Context7 MCP unavailable so API signatures cross-checked via `docs.rs` + `github.com/emilk/egui`)

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Bundle a **GPL static FFmpeg/FFprobe build** (`Gyan.dev` `release-essentials` or `BtbN` `win64-gpl`, `9.0.x`) rather than `win64-lgpl`, keeping `libx264` and `libx265` available for universal CPU encoding and accurate 2-pass target-size compression; pair with GPL license notices in `bin/licenses/` (`FND-05` packaging completed in Phase 8) — **Reversibility:** `costly` — switching to LGPL later removes `libx264`/`libx265` software encoding presets and requires updating codec fallback logic.
- **D-02:** Phase 1 setup automatically installs the **Rust `1.95+` (`x86_64-pc-windows-msvc`)** toolchain (required for `eframe 0.37.0` / Edition `2024`) and downloads/stages static `bin/ffmpeg.exe` + `bin/ffprobe.exe` into the workspace `bin/` directory (gitignored via `.gitignore` so executables are not committed to git) so `cargo check`, `cargo test`, `cargo clippy`, and `cargo run` execute end-to-end without relying on system `PATH`.
- **D-03:** Use `eframe`'s default **`wgpu` (DirectX 12)** backend (`persistence`, `default_fonts`, `accesskit`) — **Reversibility:** `reversible` via `Cargo.toml` feature flags (`glow` fallback if needed).
- **D-04:** Use a **left vertical navigation sidebar** inside the clean rectangular desktop shell covering all 7 views (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) with Dark theme default (`prd.txt` §7 & §13).
- **D-05:** Use a **portable-first with `%LOCALAPPDATA%` fallback** directory resolver: resolve `config/`, `logs/`, `recordings/`, and `temp/` relative to the executable directory whenever writable (portable `.zip` and `cargo run` dev builds), and automatically fall back to `%LOCALAPPDATA%\UniversalRecorder\` when running from a read-only directory such as `Program Files` — **Reversibility:** `costly` — path resolution underpins config, history, logs, and temp recovery paths across all modules.

### the agent's Discretion
- Exact crate minor/patch pinning (`Cargo.lock`), `tracing-appender` daily rotation filename format, initial sidebar width/styling tokens, and 1-frame startup probe timeout/staging test video parameters (`256x256` null encode) as long as `FND-01`..`FND-04` and `PITFALLS.md` safeguards are met.

### Deferred Ideas (OUT OF SCOPE)
None — discussion stayed within Phase 1 scope (`FND-05` final installer/license bundle remains in Phase 8).
</user_constraints>

## Project Constraints (from GEMINI.md)

Extracted verbatim/actionable directives from `GEMINI.md` [VERIFIED: GEMINI.md:11-17,188-199]:

- **Language & UI:** "Rust with `egui`/`eframe` — native, lightweight, zero CDN/remote asset dependencies"
- **Windows APIs:** "`windows` crate for WGC, DXGI Desktop Duplication, PrintWindow compatibility probing, HWND enumeration, and WASAPI audio"
- **Media pipeline:** "Bundled `ffmpeg.exe` and `ffprobe.exe` invoked as managed subprocesses (raw video/PCM named pipes for live recording, two-pass/metadata CLI for compression); zero dependency on system FFmpeg or OBS"
- **Reliability & Safety:** "Bounded frame/audio queues (drop stale frames rather than unbounded memory growth), non-blocking UI thread, never silently overwrite existing recordings, validate all FFmpeg arguments/paths without shell injection"
- **Offline & Privacy:** "Full core functionality with zero internet connectivity and zero remote telemetry"
- **GSD Workflow Enforcement:** "Before using Edit, Write, or other file-changing tools, start work through a GSD command so planning artifacts and execution context stay in sync... Do not make direct repo edits outside a GSD workflow unless the user explicitly asks to bypass it."
- **Engineering Rules (`prd.txt` §19):** Separate `ui`, `capture`, `audio`, `recorder`, `encoder`, `compression`, `storage`, `utils`; never put application logic or blocking calls inside `ui/` render functions; run `cargo check`, `cargo test`, `cargo clippy -- -D warnings` at milestone completion (`prd.txt:1151-1181`).

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| **FND-01** | "Application runs as a standalone Rust (`egui`/`eframe`) Windows x64 desktop binary with strict STA UI / MTA media thread isolation and zero OBS or internet dependency" `[VERIFIED: .planning/REQUIREMENTS.md:12]` | `eframe 0.37.0` (`wgpu` DX12, MSRV `1.95.0`, Edition `2024`) owns the main STA (`OleInitialize`) thread; explicit `utils::com::ComGuard` enforces `COINIT_MULTITHREADED` / `RO_INIT_MULTITHREADED` on worker threads; zero network dependencies; `NativeOptions::run_and_return: true` ensures clean shutdown. |
| **FND-02** | "Application discovers bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` relative to the executable, verifies versions and supported encoders (`libx264`, `libx265`, NVENC, Quick Sync, AMF) via 1-frame startup runtime probes, and never depends on system-installed FFmpeg" `[VERIFIED: .planning/REQUIREMENTS.md:13]` | `storage::paths` resolves `<exe_dir>/bin/ffmpeg.exe` & `ffprobe.exe` without `PATH` lookup; `encoder::discovery` spawns binaries directly with `CREATE_NO_WINDOW` (`0x08000000`), parses `-version`, and executes parallel timeout-guarded 1-frame `256x256` null probes on background MTA/Tokio thread. |
| **FND-03** | "Application persists user preferences atomically in `config/settings.json` via Serde (general, recording, audio, compression, advanced settings) and resolves devices dynamically" `[VERIFIED: .planning/REQUIREMENTS.md:14]` | `storage::config` models all 5 `prd.txt` §13 sections with `#[serde(default)]`, `"default"` dynamic device selection tokens, corrupt-file quarantine backup, and Windows NTFS atomic temp-file + `std::fs::rename` (`MoveFileExW` replace-existing) persistence. |
| **FND-04** | "Application writes structured diagnostic logs to `logs/` and validates output folder writability and available disk space before recording or compression" `[VERIFIED: .planning/REQUIREMENTS.md:15]` | `utils::logging` initializes `RollingFileAppender` (`Rotation::DAILY`, `.log` suffix) + `tracing_appender::non_blocking` returning `WorkerGuard` kept alive in `main()`; `storage::paths` validates directory writability via temp probe file + Win32 `GetDiskFreeSpaceExW` free-byte guard. |
</phase_requirements>

## Summary

Phase 1 establishes the compilable Rust x64 desktop workspace (`universal-recorder`), toolchain/binary staging, portable-first storage, structured logging, COM apartment discipline, and startup FFmpeg capability probing (`FND-01`..`FND-04`). While the architectural pattern is straightforward, direct host inspection revealed a critical execution precondition: **this machine currently lacks both Rust (`rustc`/`cargo`/`rustup`) and Visual Studio C++ Build Tools + Windows 10/11 SDK (`cl.exe`, `link.exe`, `rc.exe`, `Windows Kits\10`)**, and the shell runs non-elevated (`IsAdmin=False`). Installing `Rustlang.Rustup` works per-user without admin, whereas `Microsoft.VisualStudio.2022.BuildTools` (`VCTools` + Windows SDK) requires Administrator/UAC elevation — so Wave 0 planning must include an explicit human-verified or elevated prerequisite gate before `cargo check` can run.

Research against `eframe 0.37.0` and `windows 0.62.2` docs also surfaced three concrete compile/runtime traps to design around immediately: (1) `eframe 0.37.0` moved theme APIs out of `NativeOptions` onto `egui::Context` (`ctx.set_theme(egui::Theme::Dark)`), and `NativeOptions::persistence_path` expects a **RON file path** (e.g., `config/ui_state.ron`), not a directory; (2) during `cargo run` and `cargo test`, `std::env::current_exe()` points inside `target/debug/` or `target/debug/deps/` rather than the repo root, so executable-relative `bin/` resolution must support explicit path injection for tests and staging/mirroring into `target/<profile>/bin/` (with zero `PATH` fallback ever and zero `CARGO_MANIFEST_DIR` fallback in `--release` builds); and (3) `ffmpeg -encoders` falsely advertises `nvenc`/`amf` on this Intel-only Windows 11 machine (`Cannot load nvcuda.dll`, `DLL amfrt64.dll failed to open`), proving 1-frame runtime null probes (`exit == 0`) on a background thread are mandatory.

**Primary recommendation:** Stage `Gyan.dev` `ffmpeg-9.0.2-essentials_build.zip` (SHA256 verified) into gitignored `bin/`, bootstrap Rust `1.95+` (`x86_64-pc-windows-msvc`) + VS 2022 `VCTools`/Windows SDK, scaffold the acyclic `utils`/`storage`/`encoder::discovery`/`ui` crate layout, and run concurrent non-blocking 1-frame FFmpeg startup probes from a dedicated background thread bridged to `eframe` via `AppSnapshot` + `ctx.request_repaint()`.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Desktop window, sidebar nav, theme, status rendering (`ui/`, `app.rs`) | Presentation (Main Win32 STA Thread) | — | `winit`/`eframe` owns Win32 message pump & `OleInitialize` STA (`FND-01`); UI only reads immutable `AppSnapshot` and dispatches `UiCommand` without blocking. |
| COM apartment guards, typed errors, monotonic QPC clock (`utils/`) | Infrastructure (Thread-local / Shared Core) | — | Provides `ComGuard` (`COINIT_MULTITHREADED` / `RO_INIT_MULTITHREADED`) for worker threads, `AppError` hierarchy, and QPC time helpers with zero UI dependencies. |
| Rolling diagnostic log writer (`utils::logging`) | Background Worker Thread (`tracing-appender`) | Main (`WorkerGuard` ownership) | Offloads disk I/O via `tracing_appender::non_blocking` so UI/media threads never block on log writes; `main()` owns `WorkerGuard` for shutdown flush (`FND-04`). |
| Portable-first path resolution, settings, writability & disk guard (`storage/`) | Persistence Layer (Sync helper + Background init) | UI Settings Actions | Centralizes `AppPaths` (`exe_dir` vs `%LOCALAPPDATA%\UniversalRecorder`), atomic `settings.json` write-rename (`FND-03`), and `GetDiskFreeSpaceExW` validation (`FND-04`). |
| Bundled FFmpeg/FFprobe discovery & 1-frame encoder probe (`encoder::discovery`) | Background Worker Thread (MTA / Tokio) | Presentation (`AppSnapshot`) | Spawns `<exe_dir>/bin/ffmpeg.exe` & `ffprobe.exe` with `CREATE_NO_WINDOW` off the UI thread (`FND-02`), streaming discovered capability state back via snapshot + `request_repaint()`. |

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| **Rust Toolchain** | `1.95+` (Edition `2024`, `x86_64-pc-windows-msvc`) | Compiler & MSVC Windows linker target | Required MSRV for `eframe 0.37.0` (`[CITED: crates.io/crates/eframe]`) and matches `D-02` `[VERIFIED: 01-CONTEXT.md:20]`. |
| **`eframe` + `egui` + `egui_extras`** | `0.37.0` | Immediate-mode native GUI (`wgpu` DX12 default, persistence, accesskit) | Locked by `D-03`/`D-04`; zero WebView/CDN overhead; unified `0.37.0` release `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`windows`** | `0.62.2` | Official Microsoft Win32/COM/WinRT Rust projections | Required by `GEMINI.md`; single unified binding for `GetDiskFreeSpaceExW`, `SHGetKnownFolderPath`, `CoInitializeEx`, `RoInitialize` `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`Gyan.dev` FFmpeg Essentials** | `9.0.2` (static `essentials_build`) | Bundled `bin/ffmpeg.exe` + `bin/ffprobe.exe` (`libx264`, `libx265`, NVENC/QSV/AMF, VP9, AV1, AAC, Opus) | Locked by `D-01`; `9.0.2` essentials URL & SHA256 verified via `winget show Gyan.FFmpeg.Essentials` (`GPL-3.0`, ~3x smaller than `full_build`) `[VERIFIED: local winget show + local ffmpeg 9.0.2]`. |

### Supporting (Phase 1 Dependencies)
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| **`tokio`** | `1.54.1` | Async process orchestration (`process`, `rt-multi-thread`, `time`, `sync`, `io-util`, `net`) | Always — drives timeout-guarded `ffmpeg.exe`/`ffprobe.exe` probes in Phase 1 and async pipes/compression in Phases 4–6 `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`tokio-util`** | `0.7.20` | `CancellationToken` for clean background shutdown | Always — cancels background probes cleanly when window closes `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`crossbeam-channel`** | `0.5.17` | Bounded `UiCommand` and event channels | Always — non-blocking `try_send` / `try_recv` bridge between UI and coordinator `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`serde` + `serde_json`** | `1.0.229` / `1.0.154` | `config/settings.json` serialization (`derive`) | Always — `FND-03` config schema `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`tracing` + `tracing-subscriber` + `tracing-appender`** | `0.1.44` / `0.3.23` / `0.2.5` | Structured daily rolling logs + `env-filter` + non-blocking file writer | Always — `FND-04` diagnostic logs in `logs/` `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`anyhow` + `thiserror`** | `1.0.105` / `2.0.21` | Typed domain errors (`thiserror`) & app boundary context (`anyhow`) | Always — structured error enums (`StorageError`, `DiscoveryError`, `AppError`) `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`chrono`** | `0.4.45` | Human-readable timestamps for filenames, corrupt backups, metadata | Always — `serde` feature enabled; never use for A/V sync `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`rfd`** | `0.18.0` | Native Win32 `IFileDialog` folder picker (STA-only) | Optional in Phase 1 Settings stub or Phase 7; verified `OK` `[VERIFIED: crates.io API + gsd-tools OK]`. |
| **`tempfile`** (`[dev-dependencies]`) | `3.27.0` | Isolated temp directories for storage/discovery unit & integration tests | Always in tests — ensures deterministic cleanup without touching workspace dirs `[VERIFIED: crates.io API + gsd-tools OK]`. |

*(Defer `wasapi`, `rubato`, `audioadapter-buffers`, `ringbuf`, `rusqlite`, `opener`, `bytemuck` until Phases 3–7 so Phase 1 compiles rapidly with zero dead dependencies; add `winresource = "0.1.34"` in Phase 8 or once Windows SDK `rc.exe` is verified.)*

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| `Gyan.dev` `9.0.2` `essentials_build` | `BtbN/FFmpeg-Builds` `win64-gpl` | Both satisfy `D-01` GPL static requirements; `Gyan.dev` `9.0.2` has a verified `winget`/GitHub Release SHA256 matching the local `9.0.2` test baseline. |
| `eframe` `wgpu` DX12 (Locked `D-03`) | `eframe` `glow` (OpenGL) | Reversible via `Cargo.toml` feature swap if a user machine lacks DX12; keep `wgpu` default per `D-03`. |
| `SHGetKnownFolderPath` + env fallback | `directories` / `dirs` crate | Using `windows` `SHGetKnownFolderPath(&FOLDERID_LocalAppData, ...)` avoids adding extra path crates and honors Windows Known Folder redirection directly `[CITED: docs.rs/windows/0.62.2]`. |

**Installation (`Cargo.toml` for Phase 1):**
```toml
[package]
name = "universal-recorder"
version = "0.1.0"
edition = "2024"
rust-version = "1.95"

[dependencies]
eframe = { version = "0.37.0", default-features = false, features = ["wgpu", "persistence", "default_fonts", "accesskit"] }
egui = "0.37.0"
egui_extras = "0.37.0"

windows = { version = "0.62.2", features = [
    "Win32_Foundation",
    "Win32_Storage_FileSystem",
    "Win32_System_Com",
    "Win32_System_Performance",
    "Win32_System_WinRT",
    "Win32_UI_Shell",
] }

tokio = { version = "1.54.1", features = ["rt-multi-thread", "process", "io-util", "sync", "time", "net"] }
tokio-util = "0.7.20"
crossbeam-channel = "0.5.17"

serde = { version = "1.0.229", features = ["derive"] }
serde_json = "1.0.154"
tracing = "0.1.44"
tracing-subscriber = { version = "0.3.23", features = ["env-filter", "fmt"] }
tracing-appender = "0.2.5"
anyhow = "1.0.105"
thiserror = "2.0.21"
chrono = { version = "0.4.45", features = ["serde"] }
rfd = "0.18.0"

[dev-dependencies]
tempfile = "3.27.0"
```

**Version verification:** All crate versions above were queried live against `https://crates.io/api/v1/crates/<name>` on 2026-11-25 (`eframe`/`egui`/`egui_extras` `0.37.0`, `windows` `0.62.2`, `tokio` `1.54.1`, `tokio-util` `0.7.20`, `crossbeam-channel` `0.5.17`, `serde` `1.0.229`, `serde_json` `1.0.154`, `tracing` `0.1.44`, `tracing-subscriber` `0.3.23`, `tracing-appender` `0.2.5`, `anyhow` `1.0.105`, `thiserror` `2.0.21`, `chrono` `0.4.45`, `rfd` `0.18.0`, `tempfile` `3.27.0`). Note `eframe` uses `default-features = false` + explicit `"wgpu", "persistence", "default_fonts", "accesskit"` (avoiding Linux `wayland`/`x11` feature noise while preserving required Windows features `[CITED: docs.rs/crate/eframe/0.37.0]`). Note: verify during Wave 1 `cargo check` whether `eframe` on Windows needs `"clipboard"` or `"links"` in `features` if copy/hyperlink widgets are used `[ASSUMED]`.

## Package Legitimacy Audit

Executed `gsd-tools query package-legitimacy check --ecosystem crates` on 2026-11-25 for every Phase 1 crate (all clean):

| Package | Registry | Published | Weekly Downloads | Source Repo | Verdict | Disposition |
|---------|----------|-----------|------------------|-------------|---------|-------------|
| `eframe` | crates.io | 2021-01-04 | 707,859/wk | `github.com/emilk/egui/tree/main/crates/eframe` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `egui` | crates.io | 2020-05-30 | 847,311/wk | `github.com/emilk/egui` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `egui_extras` | crates.io | 2022-02-22 | 266,775/wk | `github.com/emilk/egui` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `windows` | crates.io | 2019-01-15 | 9,371,556/wk | `github.com/microsoft/windows-rs` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `tokio` | crates.io | 2016-07-01 | 25,526,752/wk | `github.com/tokio-rs/tokio` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `tokio-util` | crates.io | 2018-02-01 | 19,940,417/wk | `github.com/tokio-rs/tokio` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `crossbeam-channel` | crates.io | 2017-11-26 | 13,176,268/wk | `github.com/crossbeam-rs/crossbeam` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `serde` | crates.io | 2014-12-05 | 35,797,647/wk | `github.com/serde-rs/serde` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `serde_json` | crates.io | 2015-08-07 | 36,039,568/wk | `github.com/serde-rs/json` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `tracing` | crates.io | 2017-11-27 | 22,886,717/wk | `github.com/tokio-rs/tracing` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `tracing-subscriber` | crates.io | 2019-06-27 | 16,182,850/wk | `github.com/tokio-rs/tracing` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `tracing-appender` | crates.io | 2020-05-05 | 3,926,013/wk | `github.com/tokio-rs/tracing` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `anyhow` | crates.io | 2019-10-05 | 24,237,297/wk | `github.com/dtolnay/anyhow` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `thiserror` | crates.io | 2019-10-09 | 44,215,776/wk | `github.com/dtolnay/thiserror` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `rfd` | crates.io | 2020-11-27 | 1,693,020/wk | `github.com/PolyMeilex/rfd` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `chrono` | crates.io | 2014-11-20 | 20,002,364/wk | `github.com/chronotope/chrono` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |
| `tempfile` | crates.io | 2015-04-14 | 21,214,161/wk | `github.com/Stebalien/tempfile` | `OK` | Approved `[VERIFIED: crates.io + gsd-tools]` |

**Packages removed due to `[SLOP]` verdict:** none
**Packages flagged as suspicious `[SUS]`:** none

## Architecture Patterns

### System Architecture Diagram

```
  Process Launch (main.rs — Main Thread)
     │
     ├──► 1. AppPaths::resolve() [exe_dir writable? -> portable : %LOCALAPPDATA%\UniversalRecorder]
     │       ├── config/, logs/, recordings/, temp/ ensured
     │       └── bin/ffmpeg.exe + bin/ffprobe.exe resolved strictly relative to exe_dir
     │
     ├──► 2. utils::logging::init(&paths.logs_dir) ──► WorkerGuard kept alive in main()
     │                                                  (Non-blocking background writer thread)
     │
     ├──► 3. storage::config::load_or_default(&paths) ──► settings.json (fallback + backup if corrupt)
     │
     ├──► 4. Spawn Background Runtime / Worker Thread (utils::com::ComGuard::mta())
     │       ├── Runs tokio multi-thread runtime (workers initialized as COM MTA)
     │       └── Runs encoder::discovery::probe_startup(ffmpeg, ffprobe)
     │              ├── Checks ffmpeg.exe -version & ffprobe.exe -version (CREATE_NO_WINDOW)
     │              ├── Parallel 1-frame 256x256 null video probes (libx264, libx265, nvenc, qsv, amf)
     │              └── Writes AppSnapshot + wakes UI via ctx.request_repaint()
     │
     └──► 5. eframe::run_native(...) [Main Thread remains Win32 COM STA via winit OleInitialize]
             ├── NativeOptions { renderer: Wgpu, persistence_path: Some(config/ui_state.ron), run_and_return: true }
             ├── CreationContext sets Dark theme default + hands egui::Context to background bridge
             └── App::update() [non-blocking]:
                    ├── Polls AppSnapshot / DiskGuard status / DiscoveryReport
                    ├── Renders Left Sidebar (7 NavViews) + CentralPanel active view stub
                    └── Emits UiCommand (SaveSettings, CheckOutputPath, ReprobeFfmpeg) over bounded channel
```

### Recommended Project Structure (Phase 1 Scope)

Matches `.planning/research/ARCHITECTURE.md:67-143` and `prd.txt:643-733` acyclic layering (`ui/` -> `storage/` + `utils/` DTOs only; never importing `windows` COM/FFmpeg internals directly):

```
universal-recorder/
├── .gitignore                    # Excludes /target/, /bin/*.exe, /logs/, /temp/, /recordings/, /config/*.json
├── Cargo.toml
├── Cargo.lock
├── scripts/
│   └── setup-ffmpeg.ps1          # Downloads & verifies Gyan.dev 9.0.2 essentials into bin/ + bin/licenses/ + target/<profile>/bin/
├── bin/                          # Gitignored executables; bin/licenses/ holds GPL notices
│   ├── ffmpeg.exe
│   ├── ffprobe.exe
│   └── licenses/
└── src/
    ├── main.rs                   # #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")], logging guard, runtime + eframe launch
    ├── app.rs                    # Root eframe::App shell, UiCommand sender, AppSnapshot state, repaint wakeups
    ├── utils/
    │   ├── mod.rs
    │   ├── com.rs                # STA/MTA thread-apartment assertion & RAII ComGuard / WinrtGuard
    │   ├── clock.rs              # Monotonic QPC clock (100ns HNS) + Instant wrappers
    │   ├── errors.rs             # Domain errors via thiserror (StorageError, DiscoveryError, AppError)
    │   ├── logging.rs            # Rolling daily tracing_appender + non_blocking WorkerGuard
    │   └── types.rs              # WindowId(isize), NavView enum (7 views), AppSnapshot, UiCommand, DiscoveryReport
    ├── storage/
    │   ├── mod.rs
    │   ├── paths.rs              # AppPaths (portable-first + %LOCALAPPDATA%), strict bin/, writability & GetDiskFreeSpaceExW guard
    │   └── config.rs             # AppSettings (5 PRD sections), atomic temp-write + rename, corrupt backup, dynamic device tokens
    ├── encoder/
    │   ├── mod.rs
    │   └── discovery.rs          # Bundled ffmpeg/ffprobe resolution, CREATE_NO_WINDOW runner, version + 1-frame encoder probe
    └── ui/
        ├── mod.rs                # 7-view Left SidePanel navigation + Dark/Light theme application + shared status badges
        ├── dashboard.rs          # Dashboard stub showing FFmpeg readiness, resolved paths, output disk status
        ├── sources.rs            # Capture Sources placeholder view (Phase 2)
        ├── audio.rs              # Audio Settings placeholder view (Phase 5)
        ├── recording.rs          # Recording Settings view bound to settings.recording
        ├── compression.rs        # Compression placeholder view (Phase 6)
        ├── history.rs            # Recording History placeholder view (Phase 6/7)
        └── settings.rs           # Settings view (output dir check, theme toggle, portable/AppData mode info, encoder table)
```

### Pattern 1: Strict COM STA UI / COM MTA Worker Isolation (`utils::com`)
**What:** Let `winit`/`eframe` own `OleInitialize` (STA) on the main thread untouched (`FND-01`). Initialize every capture/audio/media worker thread explicitly into COM MTA via `CoInitializeEx(None, COINIT_MULTITHREADED)` (or `RoInitialize(RO_INIT_MULTITHREADED)` for WinRT capture threads in Phase 3) wrapped in an RAII guard.
**When to use:** Always on Windows threads that touch COM/WinRT/WASAPI/Shell APIs.
**Critical details verified in `windows 0.62.2`:**
- `CoInitializeEx(None, COINIT_MULTITHREADED)` returns `windows::core::HRESULT` (`S_OK = 0` or `S_FALSE = 1` both succeed and increment the thread's COM refcount, requiring a matching `CoUninitialize()` on drop; `RPC_E_CHANGED_MODE = 0x80010106` means the thread is already STA and **must fail/abort** worker setup without calling `CoUninitialize()`) `[CITED: docs.rs/windows/0.62.2 + learn.microsoft.com]`.
- For `tokio` multi-threaded runtime workers (if any async task ever calls COM), call `ComGuard::enter_mta()` inside `tokio::runtime::Builder::on_thread_start` / `on_thread_stop` OR better yet keep COM/WinRT calls exclusively on dedicated OS `std::thread` workers where apartment lifetime is 100% deterministic.
- Never call `CoInitializeEx(COINIT_MULTITHREADED)` before `eframe::run_native` on `main()`'s thread — doing so breaks `winit` OLE drag-and-drop and `rfd` `IFileDialog` with `RPC_E_CHANGED_MODE` `[CITED: github.com/rust-windowing/winit]`.

### Pattern 2: Portable-First `AppPaths` with `%LOCALAPPDATA%` Fallback & Disk Guards (`storage::paths`, `storage::config`)
**What:** Determine storage root at startup (`D-05`), enforce strict executable-relative `bin/` discovery (`FND-02`), persist `config/settings.json` atomically (`FND-03`), and validate output folder writability + available bytes (`FND-04`).
**How `AppPaths` resolves roots cleanly:**
1. **`bin_dir` (Executables):** Strictly `<exe_dir>/bin/`.
   - **Dev (`cargo run` / `cargo test`) subtlety:** When running via `cargo run`, `current_exe()` is `target/debug/universal-recorder.exe`; when running `cargo test`, it is `target/debug/deps/<test_exe>`. Staging script should hardlink/copy `<repo>/bin/*.exe` into `target/debug/bin/` and `target/release/bin/`. Additionally, ONLY under `#[cfg(debug_assertions)]`, if `<exe_dir>/bin/ffmpeg.exe` is absent and `<exe_dir>` is inside `target/`, allow checking `env!("CARGO_MANIFEST_DIR")/bin/`. **Never compile that fallback into `--release`, and never fall back to system `PATH`.**
   - Always test `AppPaths::from_exe_dir(custom_exe_dir)` directly in unit tests using `tempfile::TempDir`.
2. **`data_root` (`config/`, `logs/`, `recordings/`, `temp/`):**
   - Probe `<exe_dir>` writability by checking if `<exe_dir>` is NOT inside read-only protected paths AND attempting an atomic create-and-delete probe file (`.write_probe.<pid>`) inside `<exe_dir>` (or `<exe_dir>/config` if it exists).
   - If writable → Portable mode (`data_root = exe_dir`).
   - If `PermissionDenied` / read-only (e.g., `C:\Program Files\UniversalRecorder\`) → Installed mode: resolve `%LOCALAPPDATA%\UniversalRecorder\` via `SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, None)` (freeing `PWSTR` with `CoTaskMemFree`!) with `std::env::var_os("LOCALAPPDATA")` fallback `[CITED: docs.rs/windows/0.62.2]`.
3. **Atomic `settings.json` persistence (`storage::config`):**
   - Write serialized JSON to `config/settings.json.tmp.<pid>` (pretty-printed for human troubleshooting), `sync_all()` the file handle, drop handle, then `std::fs::rename(tmp, settings_path)` (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on Windows `[CITED: doc.rust-lang.org]`).
   - If Windows Defender/AV holds a transient read lock (`ErrorKind::PermissionDenied` or raw OS error 5/32), retry `rename` with short exponential backoff (e.g., 3 retries at 10ms/30ms/60ms) before returning `StorageError` `[ASSUMED]`.
   - If existing `settings.json` fails JSON parsing, copy it to `config/settings.corrupt.<timestamp>.json`, log `tracing::error!`, and return defaults instead of crashing.
4. **Output directory writability & free space (`FND-04`):**
   - Validate directory exists (or `create_dir_all` if user-configured path is creatable), perform an `OpenOptions::new().create_new(true).write(true)` temp probe file write + delete (confirming real ACL/read-only/Controlled-Folder-Access permission), and call `GetDiskFreeSpaceExW(path_pcwstr, Some(&mut free_bytes_to_caller), Some(&mut total_bytes), None)` `[CITED: docs.rs/windows/0.62.2]`.
   - Reject starting recording/compression when `free_bytes_to_caller < min_required_bytes` (e.g. configurable safety floor like 512 MB for recording or `estimated_output_bytes * 1.15` for compression).

### Pattern 3: Non-Blocking Diagnostic Logging with Guaranteed Flush (`utils::logging`)
**What:** Daily rolling logs in `<data_root>/logs/` written asynchronously so UI and media threads never wait on disk I/O (`FND-04`).
**How to configure `tracing-appender 0.2.5`:**
- Use `RollingFileAppender::builder().rotation(Rotation::DAILY).filename_prefix("universal-recorder").filename_suffix("log").build(&paths.logs_dir)` `[CITED: docs.rs/tracing-appender]`. This creates Windows-friendly `.log` files (`universal-recorder.2026-11-25.log`).
- Wrap with `let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);`
- Attach `EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn,naga=warn,eframe=info"))` so `wgpu`/`naga` shader chatter doesn't drown application diagnostics!
- In `main()`, bind `let _log_guard = utils::logging::init(&paths.logs_dir)?;` and keep `NativeOptions.run_and_return = true` (default in `eframe 0.37.0`) so `eframe::run_native` returns normally and `_log_guard` drops to flush queued log records `[CITED: docs.rs/eframe/0.37.0 + docs.rs/tracing-appender]`.
- Also install a `std::panic::set_hook` that logs panic payload/location via `tracing::error!` before process exit.

### Pattern 4: Executable-Relative Bundled FFmpeg Discovery & Concurrent 1-Frame Probing (`encoder::discovery`)
**What:** Verify `bin/ffmpeg.exe` and `bin/ffprobe.exe` exist next to the executable, execute `-version`, and run real 1-frame encode probes (`FND-02`).
**Empirically verified probe commands & findings on this host (`ffmpeg 9.0.2`):**
- Always pass `.creation_flags(0x0800_0000)` (`CREATE_NO_WINDOW`) on `tokio::process::Command` / `std::process::Command` — never `DETACHED_PROCESS` (`0x00000008`), which breaks `Stdio::piped()` handle inheritance `[VERIFIED: .planning/research/PITFALLS.md:181 + docs.rs/tokio]`.
- **Do NOT parse `ffmpeg -encoders` as availability truth:** Empirically confirmed on this Intel machine: `ffmpeg -encoders` lists `h264_nvenc` and `h264_amf`, yet 1-frame probing fails immediately with `Cannot load nvcuda.dll` (`exit=-1`) and `DLL amfrt64.dll failed to open` (`exit=-1313558101`), while `libx264`, `libx265`, `h264_qsv`, `hevc_qsv`, `av1_qsv`, `libvpx-vp9`, `libaom-av1`, `aac`, and `libopus` all returned `exit=0`.
- **1-Frame Video Probe Command:**
  `ffmpeg.exe -hide_banner -loglevel error -f lavfi -i color=c=black:s=256x256:d=0.1 -frames:v 1 -c:v <encoder> -f null -`
  (Notice `256x256` satisfies QSV/NVENC/AMF minimum block alignment & even-dimension constraints; `128x128` or smaller can fail hardware encoder minimum-frame-size checks!).
- **Audio Probe Command (optional extra check for `aac`, `libopus`):**
  `ffmpeg.exe -hide_banner -loglevel error -f lavfi -i anullsrc=r=48000:cl=stereo:d=0.1 -c:a <encoder> -f null -`
- Run probes concurrently (bounded task set + per-probe `tokio::time::timeout` e.g. 5 seconds) on the background Tokio worker thread and push immutable `DiscoveryReport` back to UI via `AppSnapshot` + `ctx.request_repaint()`.

### Pattern 5: Non-Blocking `eframe 0.37` Desktop Shell (`app.rs`, `ui/`)
**What:** Clean rectangular desktop interface with a left vertical navigation sidebar (`D-04`), Dark theme default, `wgpu` renderer (`D-03`), and zero blocking I/O inside `update()`.
**`eframe 0.37.0` exact API notes (critical breaking changes from older tutorials):**
- `NativeOptions` NO LONGER has `default_theme` or `follow_system_theme`! Apply theme on `CreationContext.egui_ctx` (and when toggling in Settings) via `ctx.set_theme(egui::Theme::Dark)` or `ctx.set_theme(egui::ThemePreference::Dark)` `[CITED: docs.rs/eframe/0.37.0 + docs.rs/egui]`.
- `NativeOptions::persistence_path` (`Option<PathBuf>`) is a **file path** passed to `FileStorage::from_ron_filepath` (`Some(paths.config_dir.join("ui_state.ron"))`), NOT a directory path `[CITED: github.com/emilk/egui]`.
- Keep `egui::SidePanel::left("nav_sidebar").resizable(false).exact_width(190.0)` for the 7 views (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) and `egui::CentralPanel::default()` for active view content.
- Only call `ctx.request_repaint()` from background threads when state actually changes (never unconditionally inside `App::update()`, which wastes GPU/battery `[VERIFIED: .planning/research/PITFALLS.md:229,285]`).

### Anti-Patterns to Avoid
- **System `PATH` fallback for `ffmpeg`/`ffprobe`:** Calling `Command::new("ffmpeg")` violates `FND-02` and masks missing-bundle errors on developer machines where `Gyan.FFmpeg` is installed on `PATH` (as on this host!).
- **Blocking `main()` before `eframe::run_native` with synchronous FFmpeg probes:** Sequential probes take ~6–7s and delay window creation; always probe asynchronously after launching background runtime and update UI reactively.
- **Unwrap/panic on corrupted `settings.json` or read-only exe directory:** Always fall back gracefully (`%LOCALAPPDATA%\UniversalRecorder\`, corrupt backup + default config) and surface honest diagnostics in UI + logs.
- **Putting `windows` COM/WinRT/capture APIs inside `ui/`:** Violates the acyclic module DAG (`ARCHITECTURE.md:149-164`) and risks STA/MTA conflicts.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Daily log rotation & non-blocking file queue | Custom background `mpsc` + `BufWriter` + midnight date rotation | `tracing-appender` (`RollingFileAppender` + `non_blocking`) + `tracing-subscriber` | Handles thread-safe log batching, midnight rotation, drop-time buffer flush via `WorkerGuard`, and crate-level `EnvFilter` (`wgpu` noise filtering). |
| JSON config serialization & backwards compatibility | Custom text/INI parser or raw `serde_json::Value` traversal | `serde` (`#[derive(Serialize, Deserialize)]` + `#[serde(default)]`) + `serde_json` | Type-safe schema validation, preserves forward/backward compatibility when fields are added in Phases 2–6. |
| Disk free space & Known Folder lookup | Shelling out to `wmic` / `powershell` or guessing `%USERPROFILE%\AppData\Local` | `windows` `GetDiskFreeSpaceExW` + `SHGetKnownFolderPath(&FOLDERID_LocalAppData, ...)` | Direct Win32 calls with zero subprocess overhead, accurate per-user disk quotas/junction handling, and zero shell injection surface. |
| Native Windows folder picker (when editing output dir) | Custom `egui` filesystem browser tree | `rfd::FileDialog::pick_folder()` (called strictly from UI STA thread) | Native Windows `IFileDialog` handles Quick Access, OneDrive, network shares, and permissions cleanly. |
| Structured domain errors | `String` errors or manual `Display`/`Error` boilerplate | `thiserror` (`StorageError`, `DiscoveryError`) + `anyhow` at `main`/worker edges | Clean pattern matching for UI status cards while preserving cause chains in `tracing::error!`. |

**Key insight:** Phase 1's biggest risks are Windows-specific behavioral subtleties (`MoveFileExW` file locking, `CoInitializeEx` vs `OleInitialize` apartments, `CREATE_NO_WINDOW`, `ffmpeg -encoders` lies, and `target/debug/` vs `<exe_dir>/bin/` paths) — relying on standard Rust crates + thin verified Win32 wrappers keeps complexity small and testability high.

## Common Pitfalls

### Pitfall 1: Missing MSVC Build Tools & Windows SDK on Non-Elevated Host
**What goes wrong:** Running `cargo check` fails immediately after installing `rustup` because `link.exe` (`VCTools`) and Windows SDK `.lib` files (`kernel32.lib`, `user32.lib`, `dxgi.lib`, etc.) do not exist on the machine — and `winget install Microsoft.VisualStudio.2022.BuildTools` fails or stalls on UAC if launched without elevation (`IsAdmin=False`).
**Why it happens:** `rustup-init.exe` only installs `rustc`/`cargo` (per-user); Microsoft C++ Build Tools + Windows 10/11 SDK require system-level installation (`vs_BuildTools.exe`). On this machine, `vswhere.exe` only finds `SSMS 22` and `Windows Kits` only has `8.1`.
**How to avoid:** Put Wave 0 toolchain verification + installation upfront: install `Rustlang.Rustup` (`1.95+`, `x86_64-pc-windows-msvc`) and install `Microsoft.VisualStudio.2022.BuildTools` with `Microsoft.VisualStudio.Workload.VCTools --includeRecommended` (or `.vsconfig` with `VCTools` + `Windows11SDK`), gating on a `checkpoint:human-action` if UAC elevation cannot proceed non-interactively. Do NOT switch to `x86_64-pc-windows-gnu` (violates `D-02`).
**Warning signs:** `error: linker 'link.exe' not found` or `cannot open input file 'kernel32.lib'`.

### Pitfall 2: `current_exe()` Resolves to `target/debug/` or `target/debug/deps/` in Dev & Tests
**What goes wrong:** `AppPaths::resolve()` looks for `<exe_dir>/bin/ffmpeg.exe`. During `cargo run`, `exe_dir` is `target/debug/`. During `cargo test`, `exe_dir` is `target/debug/deps/`. Meanwhile `D-02` stages binaries into `<workspace>/bin/`. Without handling this, `cargo run` and `cargo test` fail with `FFmpegNotFound` even though `<workspace>/bin/ffmpeg.exe` exists!
**Why it happens:** Cargo places compiled artifacts under `target/<profile>/` and test executables under `target/<profile>/deps/`.
**How to avoid:**
1. Have `scripts/setup-ffmpeg.ps1` populate `<repo>/bin/` AND hardlink/copy `<repo>/bin/*.exe` + `licenses/` into `target/debug/bin/` and `target/release/bin/`.
2. Expose `AppPaths::resolve_with_exe_dir(exe_dir: &Path)` for unit tests (`tempfile::TempDir`).
3. Only under `#[cfg(debug_assertions)]`, if `<exe_dir>/bin/ffmpeg.exe` is missing and `<exe_dir>` is inside `target/`, allow a dev-only fallback to `Path::new(env!("CARGO_MANIFEST_DIR")).join("bin")` — NEVER compile that fallback in `--release` and NEVER fall back to `PATH`.
**Warning signs:** `cargo run` fails to find `bin/ffmpeg.exe` immediately after `setup-ffmpeg.ps1` succeeds.

### Pitfall 3: `eframe 0.37.0` API Breaking Changes (`persistence_path` & `Theme`)
**What goes wrong:** Setting `NativeOptions { default_theme: ... }` fails to compile in `eframe 0.37.0`, and passing a directory path (like `paths.config_dir()`) to `NativeOptions::persistence_path` causes `eframe` to fail saving/loading RON UI state because `persistence_path` is passed directly to `FileStorage::from_ron_filepath(file)`.
**Why it happens:** Recent `eframe` releases moved theme preferences onto `egui::Context` (`ctx.set_theme(...)`) and changed `persistence_path` to be an explicit RON filepath rather than a folder.
**How to avoid:** Set `persistence_path: Some(paths.config_dir.join("ui_state.ron"))` (after ensuring `config/` exists) and set `cc.egui_ctx.set_theme(egui::Theme::Dark)` inside the `eframe::run_native` creator closure.
**Warning signs:** Compile error `no field default_theme on type NativeOptions`, or runtime `eframe` log warning failing to open `config/` as a RON file.

### Pitfall 4: `WorkerGuard` Dropped Early or Skipped via `run_and_return: false`
**What goes wrong:** Writing `let (_, _) = tracing_appender::non_blocking(...)` drops `WorkerGuard` immediately, silently dropping buffered log lines, OR setting `NativeOptions.run_and_return = false` calls process exit directly without running destructors in `main()`, losing final shutdown/error logs.
**Why it happens:** `non_blocking` spawns a background thread that shuts down and flushes only when `WorkerGuard::drop` runs.
**How to avoid:** Bind `let _log_guard = utils::logging::init(&paths.logs_dir)?;` at the top of `main()` and leave `NativeOptions::run_and_return` at `true` (its default in `eframe 0.37.0`).
**Warning signs:** `logs/universal-recorder.YYYY-MM-DD.log` created as 0 bytes or missing shutdown diagnostics.

### Pitfall 5: Treating `ffmpeg -encoders` Output as Runtime Availability
**What goes wrong:** Parsing `ffmpeg -encoders` reports `h264_nvenc`, `hevc_nvenc`, `h264_amf`, etc. on machines without NVIDIA or AMD GPUs.
**Why it happens:** FFmpeg prints compile-time built-in wrappers, not runtime driver/GPU probes (verified locally on Intel-only Windows 11 host: `nvcuda.dll` and `amfrt64.dll` fail only when initializing an encode graph).
**How to avoid:** Run a real 1-frame `256x256` null encode per candidate encoder (`-f lavfi -i color=c=black:s=256x256:d=0.1 -frames:v 1 -c:v <enc> -f null -`), capturing `exit_code == 0` and diagnostic stderr reason for unavailable encoders.
**Warning signs:** UI shows `NVENC` as available on an Intel/AMD laptop.

### Pitfall 6: Console Window Flash on Release GUI Subsystem Binary
**What goes wrong:** Running `ffmpeg.exe` / `ffprobe.exe` from `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` spawns visible flashing black console windows ~10 times at startup during encoder probing.
**Why it happens:** Windows allocates a new console host for child console-subsystem processes launched from GUI-subsystem parents unless `CREATE_NO_WINDOW` (`0x08000000`) is set.
**How to avoid:** Centralize ALL subprocess construction in a single `encoder` command helper that unconditionally sets `.creation_flags(0x0800_0000)` (`CREATE_NO_WINDOW`) and never `DETACHED_PROCESS`.
**Warning signs:** Brief black terminal flashes when launching `target/release/universal-recorder.exe`.

## Code Examples

Verified patterns from `docs.rs` (`eframe 0.37.0`, `windows 0.62.2`, `tracing-appender 0.2.5`, `tokio 1.54.1`):

### 1. RAII COM MTA Guard (`src/utils/com.rs`)
```rust
// Source: docs.rs/windows/0.62.2 (CoInitializeEx, CoUninitialize, RoInitialize)
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

pub struct ComMtaGuard {
    should_uninitialize: bool,
}

impl ComMtaGuard {
    /// Initializes COM in Multi-Threaded Apartment (MTA) for a background worker thread.
    /// Fails cleanly if the thread is already STA (`RPC_E_CHANGED_MODE`), e.g. main UI thread.
    pub fn enter_mta() -> Result<Self, windows::core::Error> {
        // SAFETY: CoInitializeEx initializes per-thread COM apartment state.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == RPC_E_CHANGED_MODE {
            return Err(windows::core::Error::from_hresult(hr));
        }
        hr.ok()?;
        // Both S_OK and S_FALSE increment the COM init count and require CoUninitialize on drop.
        Ok(Self { should_uninitialize: true })
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: Balanced 1:1 with successful CoInitializeEx on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

pub struct WinrtMtaGuard {
    should_uninitialize: bool,
}

impl WinrtMtaGuard {
    pub fn enter_mta() -> Result<Self, windows::core::Error> {
        // SAFETY: RoInitialize initializes WinRT MTA on the calling worker thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self { should_uninitialize: true })
    }
}

impl Drop for WinrtMtaGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: Balanced 1:1 with successful RoInitialize on the same thread.
            unsafe { RoUninitialize() };
        }
    }
}
```
*(Note: Verify during `cargo check` whether `RoInitialize` in `windows 0.62.2` returns `windows::core::Result<()>` or raw `HRESULT` — if `HRESULT`, check `hr == RPC_E_CHANGED_MODE` and `hr.ok()?` identically to `CoInitializeEx`.)*

### 2. Portable-First `AppPaths` & Win32 Disk Guard (`src/storage/paths.rs`)
```rust
// Source: docs.rs/windows/0.62.2 (SHGetKnownFolderPath, CoTaskMemFree, GetDiskFreeSpaceExW)
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath};
use windows::core::HSTRING;

pub fn local_app_data_dir() -> Option<PathBuf> {
    // SAFETY: SHGetKnownFolderPath allocates PWSTR freed via CoTaskMemFree.
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, None) {
            let s = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0.cast()));
            if let Some(path_str) = s {
                return Some(PathBuf::from(path_str));
            }
        }
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

pub fn available_disk_bytes(dir: &Path) -> std::io::Result<u64> {
    let wide = HSTRING::from(dir.as_os_str());
    let mut free_to_caller: u64 = 0;
    // SAFETY: wide is null-terminated UTF-16 via HSTRING; free_to_caller is valid out ptr.
    unsafe {
        GetDiskFreeSpaceExW(&wide, Some(&mut free_to_caller), None, None)
            .map_err(|e| std::io::Error::other(format!("GetDiskFreeSpaceExW failed: {e}")))?;
    }
    Ok(free_to_caller)
}
```

### 3. Daily Non-Blocking Rolling Logger (`src/utils/logging.rs`)
```rust
// Source: docs.rs/tracing-appender/0.2.5 + docs.rs/tracing-subscriber/0.3.23
use std::path::Path;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

pub fn init_logging(logs_dir: &Path) -> anyhow::Result<WorkerGuard> {
    std::fs::create_dir_all(logs_dir)?;
    let file_appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("universal-recorder")
        .filename_suffix("log")
        .build(logs_dir)?;
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn,naga=warn")
    });

    tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt::layer().with_ansi(false).with_writer(non_blocking))
        .try_init()?;

    Ok(guard)
}
```

### 4. `eframe 0.37.0` Shell & Sidebar Navigation (`src/main.rs` / `src/ui/mod.rs`)
```rust
// Source: docs.rs/eframe/0.37.0 (NativeOptions, CreationContext) + docs.rs/egui (Theme, SidePanel)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

fn launch_ui(paths: &AppPaths, /* channel + snapshot + initial theme */) -> eframe::Result {
    let persistence_file = paths.config_dir.join("ui_state.ron");
    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("Universal Recorder")
            .with_app_id("UniversalRecorder")
            .with_inner_size([1180.0, 740.0])
            .with_min_inner_size([900.0, 600.0]),
        persist_window: true,
        persistence_path: Some(persistence_file),
        run_and_return: true,
        ..Default::default()
    };

    eframe::run_native(
        "Universal Recorder",
        native_options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark); // D-04 default
            // Pass cc.egui_ctx.clone() to background coordinator for ctx.request_repaint()
            Ok(Box::new(UniversalRecorderApp::new(cc)))
        }),
    )
}
```

### 5. Timeout-Guarded FFmpeg 1-Frame Probe (`src/encoder/discovery.rs`)
```rust
// Source: docs.rs/tokio/1.54.1 (Command::creation_flags) + local ffmpeg 9.0.2 verified CLI
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub async fn probe_video_encoder(ffmpeg_exe: &Path, encoder: &str, timeout: Duration) -> (bool, Option<String>) {
    let mut cmd = Command::new(ffmpeg_exe);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:d=0.1",
        "-frames:v",
        "1",
        "-c:v",
        encoder,
        "-f",
        "null",
        "-",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true)
    .creation_flags(CREATE_NO_WINDOW);

    match tokio::time::timeout(timeout, cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => (true, None),
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            (false, Some(if err.is_empty() { format!("exit {:?}", out.status.code()) } else { err }))
        }
        Ok(Err(e)) => (false, Some(format!("spawn error: {e}"))),
        Err(_) => (false, Some("probe timed out".to_string())),
    }
}
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| `NativeOptions::default_theme` / `follow_system_theme` | `egui::Context::set_theme(egui::Theme::Dark)` / `ThemePreference` | `egui`/`eframe` `0.30+`–`0.37.0` | Old `NativeOptions` fields no longer exist in `0.37.0` (`[CITED: newreleases.io / docs.rs/eframe/0.37.0]`). |
| Parsing `ffmpeg -encoders` for HW support | 1-frame `256x256` `-f null -` runtime encode probes | Verified on `ffmpeg 9.0.2` | Eliminates false-positive NVENC/AMF entries when GPU/drivers are absent. |
| `winapi` (`0.3.9`) + `winres` | `windows` (`0.62.2`) + `winresource` (`0.1.34`) | Current Rust Windows ecosystem | Unified Win32/COM/WinRT crate matching `wasapi 0.27.0` in Phase 5. |

**Deprecated/outdated:**
- `NativeOptions::default_theme` / `follow_system_theme` (removed in `eframe 0.37`).
- `winapi 0.3.9` (unmaintained, lacks WinRT WGC projections needed in Phase 3).
- `DETACHED_PROCESS` (`0x00000008`) for hiding child console windows (breaks `Stdio::piped()`; always use `CREATE_NO_WINDOW = 0x08000000`).

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| A1 | `eframe` `default-features = false` with `["wgpu", "persistence", "default_fonts", "accesskit"]` compiles on Windows without needing `"clipboard"` or `"links"` explicitly enabled if only Phase 1 labels/buttons are used. | Standard Stack | Low — `cargo check` immediately detects if `"clipboard"`/`"links"` is required and adding a feature flag takes 1 line. |
| A2 | Adding 3 short retries (10/30/60 ms) around `std::fs::rename` mitigates transient Windows Defender read locks on `config/settings.json` saves. | Pattern 2 | Low — worst case returns typed `StorageError` cleanly without losing temp or existing config. |
| A3 | A 5-second per-encoder timeout for 1-frame `256x256` null probes avoids startup stalls on broken GPU drivers while allowing genuine cold QSV/NVENC/AMF initialization (verified ~0.5s per probe on this host). | Pattern 4 / Code Example 5 | Low — adjustable constant; `kill_on_drop(true)` prevents orphan `ffmpeg.exe` processes on timeout. |
| A4 | Running `winget install -e --id Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"` from a non-elevated executor triggers a UAC prompt or fails with `0x80070005` unless the user installs it from an elevated shell or approves UAC. | Environment Availability / Pitfall 1 | High if unhandled in plan — planner MUST gate VS Build Tools installation on a `checkpoint:human-action` (or detect if already installed) so execution doesn't fail silently. |

## Open Questions

1. **Administrator / UAC Elevation for VS 2022 Build Tools & Windows SDK**
   - What we know: On 2026-11-25, `rustc`/`cargo`/`rustup` are absent, `cl.exe`/`link.exe`/`rc.exe` are absent, `Windows Kits\10` is absent, and current PowerShell reports `IsAdmin=False`. Both `Rustlang.Rustup` (`1.29.3`) and `Microsoft.VisualStudio.2022.BuildTools` (`17.14.45`) are available in `winget`, and `C:` has `61.38 GB` free.
   - What's unclear: Whether automated `winget install Microsoft.VisualStudio.2022.BuildTools` will prompt interactively via UAC or fail under non-elevated execution.
   - Recommendation: Plan Wave 0 as two explicit steps: (1) automated non-admin setup (`Rustlang.Rustup` installation + `scripts/setup-ffmpeg.ps1` staging `Gyan.dev` `9.0.2-essentials` into `bin/` + `.gitignore`), and (2) `VCTools` + Windows SDK installation gated by a clean `checkpoint:human-action` if `vswhere` / `link.exe` is still absent after non-elevated check.

2. **`RoInitialize` exact return type in `windows 0.62.2` (`Result<()>` vs `HRESULT`)**
   - What we know: `CoInitializeEx` returns `HRESULT` in `windows 0.62.2` `[CITED: docs.rs/windows/0.62.2]`; `RoInitialize` typically projects as `Result<()>` in `windows` (or `HRESULT` in `windows-sys`).
   - What's unclear: Exact generated return type for `windows::Win32::System::WinRT::RoInitialize` in `0.62.2` until `cargo check` compiles locally.
   - Recommendation: Keep `utils::com` isolated in one ~60-line file and verify immediately with `cargo check` once the Rust + MSVC toolchain is installed.

## Environment Availability

Audited directly on host (`2026-11-25`) via PowerShell probes:

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| Windows 11 Pro x64 | `FND-01` target OS | ✓ | `10.0.26300` (64-bit) | — |
| GPU (`Intel(R) Graphics`) | `wgpu` DX12 + QSV probe verification | ✓ | Driver `32.0.101.8860` | `glow` feature fallback if needed |
| `winget` / `7z` / `tar` / `git` | Wave 0 tool/archive bootstrap | ✓ | `winget` + `7z` + `tar` + `git` | PowerShell `Expand-Archive` / `Invoke-WebRequest` |
| System `ffmpeg` / `ffprobe` (for reference baseline only) | Host probe verification only (MUST NOT be used by app!) | ✓ | `9.0.2-full_build-www.gyan.dev` | App must use `<exe_dir>/bin/` only |
| `Rust` (`rustup` / `rustc` / `cargo`) | `D-02` compilation (`1.95+`, Edition `2024`) | ✗ | — | Install via `winget install Rustlang.Rustup` (per-user, no admin needed) |
| MSVC Build Tools (`cl.exe`, `link.exe`, `rc.exe`) | `x86_64-pc-windows-msvc` linking | ✗ | Only `SSMS 22` found by `vswhere` | Install `Microsoft.VisualStudio.2022.BuildTools` (`VCTools` + `--includeRecommended`; requires UAC/admin) |
| Windows 10/11 SDK (`Windows Kits\10`) | `windows` crate linking (`kernel32.lib`, etc.) | ✗ | Only `Windows Kits\8.1` present | Included via `--includeRecommended` on `VCTools` workload |
| Bundled `bin/ffmpeg.exe` & `bin/ffprobe.exe` | `FND-02` / `D-01` / `D-02` | ✗ | — | Stage `Gyan.dev` `9.0.2-essentials` zip via `scripts/setup-ffmpeg.ps1` |

**Missing dependencies with no fallback:**
- **Rust `1.95+` (`x86_64-pc-windows-msvc`)** — required by `D-02` and `eframe 0.37.0` (`MSRV 1.95`). Installable in Wave 0 via `winget` / `rustup-init.exe`.
- **MSVC C++ Build Tools + Windows 10/11 SDK** — required to link any `x86_64-pc-windows-msvc` binary on Windows (`WinLibs mingw64` on PATH is GNU, incompatible with `D-02`). Requires UAC/Administrator elevation (`IsAdmin=False` in current session).
- **Staged workspace `bin/ffmpeg.exe` & `bin/ffprobe.exe`** — downloaded and SHA256-verified into gitignored `bin/` in Wave 0/Plan 1.

**Missing dependencies with fallback:**
- None (all other host tools like `7z`, `winget`, `git` are present).

## Validation Architecture

`workflow.nyquist_validation` is `true` in `.planning/config.json` `[VERIFIED: .planning/config.json:25]`.

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `cargo test` (`rustc 1.95+` test harness) + `cargo clippy` |
| Config file | `Cargo.toml` (`[dev-dependencies] tempfile = "3.27.0"`) — Wave 0 |
| Quick run command | `cargo test --lib` |
| Full suite command | `cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| **FND-01** | `ComMtaGuard::enter_mta()` succeeds on fresh worker thread & returns `RPC_E_CHANGED_MODE` error on an STA thread; `AppSnapshot`/`UiCommand` compile `Send + Sync` | unit | `cargo test utils::com::tests` | ❌ Wave 0 |
| **FND-01** | Standalone `eframe` shell boots with `wgpu`, 7-view sidebar, Dark theme, zero blocking, and clean shutdown | smoke (GUI manual/launch) | `cargo run` (verify window opens, switch all 7 nav tabs, close cleanly, verify log flushed) | ❌ Wave 0 |
| **FND-02** | `AppPaths::resolve_from_exe_dir()` resolves `<exe_dir>/bin/ffmpeg.exe` & `ffprobe.exe` strictly without `PATH` lookup; fails honestly if absent | unit | `cargo test storage::paths::tests::strict_bin_resolution` | ❌ Wave 0 |
| **FND-02** | `encoder::discovery` verifies real bundled `bin/ffmpeg.exe` + `bin/ffprobe.exe` versions and executes 1-frame runtime probes (`libx264`, `libx265`, QSV/NVENC/AMF truth) | integration | `cargo test --test ffmpeg_discovery_tests` | ❌ Wave 0 |
| **FND-03** | `AppSettings` round-trips all 5 sections atomically to `config/settings.json` (no leftover `.tmp`), tolerates partial JSON via `#[serde(default)]`, and backs up corrupt JSON | unit | `cargo test storage::config::tests` | ❌ Wave 0 |
| **FND-04** | `utils::logging` writes daily `.log` file and flushes on `WorkerGuard` drop; `storage::paths` validates writability and `GetDiskFreeSpaceExW` disk guard | unit + integration | `cargo test utils::logging::tests && cargo test storage::paths::tests` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo check --all-targets && cargo test --lib`
- **Per wave merge:** `cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings`
- **Phase gate:** Full suite green + `cargo build --release` executed with `bin/` staged alongside `target/release/universal-recorder.exe` and `PATH` stripped of system FFmpeg to prove zero system-PATH dependency before `/gsd-verify-work`.

### Wave 0 Gaps
- [ ] Install Rust `1.95+` (`x86_64-pc-windows-msvc`) + Visual Studio 2022 `VCTools` & Windows 10/11 SDK
- [ ] Stage `bin/ffmpeg.exe`, `bin/ffprobe.exe`, and `bin/licenses/` (`Gyan.dev` `9.0.2-essentials`) via `scripts/setup-ffmpeg.ps1` + `.gitignore`
- [ ] Create `Cargo.toml` with `[dev-dependencies] tempfile = "3.27.0"`
- [ ] Create unit test modules inside `src/utils/com.rs`, `src/utils/logging.rs`, `src/storage/paths.rs`, `src/storage/config.rs` and `tests/ffmpeg_discovery_tests.rs`

## Security Domain

`security_enforcement` is `true` (`security_asvs_level: 1`) in `.planning/config.json` `[VERIFIED: .planning/config.json:50-51]`.

### Applicable ASVS Categories
| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Single-user offline local desktop utility (zero accounts/auth) |
| V3 Session Management | no | No web sessions or tokens |
| V4 Access Control | yes (OS integrity) | Run at `asInvoker`; respect Windows filesystem ACLs (`%LOCALAPPDATA%` fallback when `Program Files` is read-only) |
| V5 Input Validation | yes | Validate/sanitize user-provided paths and `ffmpeg`/`ffprobe` CLI arguments as discrete `Command::args` slices; never invoke `cmd /C` |
| V6 Cryptography | yes (supply-chain integrity) | SHA256-verify downloaded `Gyan.dev` FFmpeg zip during dev staging (`60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba`) |

### Known Threat Patterns for Native Desktop Rust + Subprocess Stack
| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| **Binary Search-Path / DLL Hijacking** | Elevation of Privilege / Tampering | Never invoke `"ffmpeg"` or `"ffprobe"` via system `PATH` or relative CWD; resolve canonicalized `<exe_dir>/bin/ffmpeg.exe` & `ffprobe.exe` only. |
| **Shell / Argument Injection** | Tampering | Always use `Command::new(exe).args([...])` with explicit argument arrays; reject NUL bytes / control characters in settings path strings. |
| **Config Corruption / Partial Write** | Availability / Tampering | Write `settings.json` to `.tmp.<pid>`, `sync_all()`, atomic `rename`, and quarantine invalid JSON to `.corrupt.<ts>.json` before loading defaults. |
| **Accidental Telemetry / Network Calls** | Information Disclosure | Zero HTTP client crates or telemetry endpoints in `Cargo.toml`; offline verification by running without network. |

## Sources

### Primary (HIGH confidence)
- Repository planning & specifications: `.planning/phases/01-foundation-storage-logging-ffmpeg-discovery/01-CONTEXT.md`, `.planning/REQUIREMENTS.md`, `.planning/ROADMAP.md`, `.planning/STATE.md`, `.planning/config.json`, `GEMINI.md`, `prd.txt`.
- Crates.io API & `gsd-tools` Package Legitimacy Gate (`2026-11-25`): verified `OK` verdict, publish age, download counts, and exact `max_version` for all 17 Phase 1 crates (`eframe`/`egui`/`egui_extras` `0.37.0`, `windows` `0.62.2`, `tokio` `1.54.1`, `tokio-util` `0.7.20`, `crossbeam-channel` `0.5.17`, `serde` `1.0.229`, `serde_json` `1.0.154`, `tracing` `0.1.44`, `tracing-subscriber` `0.3.23`, `tracing-appender` `0.2.5`, `anyhow` `1.0.105`, `thiserror` `2.0.21`, `chrono` `0.4.45`, `rfd` `0.18.0`, `tempfile` `3.27.0`).
- Local host environment & FFmpeg empirical checks (`2026-11-25`): Windows 11 Pro `10.0.26300`, `Intel(R) Graphics`, `winget show Gyan.FFmpeg.Essentials` (`9.0.2`, SHA256 `60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba`), `winget show Rustlang.Rustup` (`1.29.3`), `winget show Microsoft.VisualStudio.2022.BuildTools` (`17.14.45`), `vswhere.exe`, and live 1-frame `256x256` null encode probes across `libx264`, `libx265`, `nvenc`, `qsv`, `amf`, `libvpx-vp9`, `libaom-av1`, `aac`, `libopus`.

### Secondary (MEDIUM confidence)
- Official docs via `search_web` (`docs.rs` & `github.com`):
  - `docs.rs/eframe/0.37.0` & `github.com/emilk/egui` (`NativeOptions`, `CreationContext`, `persistence_path` RON filepath, `run_and_return`, `egui::Theme::Dark` / `set_theme`, MSRV `1.95.0`).
  - `docs.rs/windows/0.62.2` (`GetDiskFreeSpaceExW`, `SHGetKnownFolderPath`, `CoTaskMemFree`, `CoInitializeEx`, `RoInitialize`, `FOLDERID_LocalAppData`).
  - `docs.rs/tracing-appender/0.2.5` (`RollingFileAppender::builder`, `Rotation::DAILY`, `non_blocking`, `WorkerGuard`).
  - `docs.rs/tokio/1.54.1` (`Command::creation_flags`).
  - `doc.rust-lang.org/std/fs/fn.rename.html` (`MoveFileExW` `MOVEFILE_REPLACE_EXISTING`).
  - `learn.microsoft.com` (`winget` VS 2022 Build Tools `--override` `Microsoft.VisualStudio.Workload.VCTools --includeRecommended`).
  - `gyan.dev/ffmpeg/builds/` (`essentials` library inclusion + GPLv3 licensing).

### Tertiary (LOW confidence)
- Items listed in `## Assumptions Log` (`eframe` feature subset compile check on Windows, Defender rename retry timings, 5s probe timeout, non-elevated UAC handling during VS Build Tools install).

## Metadata

**Confidence breakdown:**
- Standard stack: **HIGH** — every crate version, legitimacy check, and MSRV verified directly against crates.io + `docs.rs`.
- Architecture: **HIGH** — acyclic module boundaries, COM STA/MTA separation, `eframe 0.37` API changes, and portable-first `AppPaths` verified.
- Environment & Tooling: **HIGH** — exact host missing toolchain (`rustup` + VS Build Tools + Windows SDK + non-admin shell) observed directly.
- Pitfalls: **HIGH** — `ffmpeg -encoders` false positives reproduced locally; `persistence_path` file-vs-dir and `target/debug/` `current_exe()` paths addressed explicitly.

**Research date:** 2026-11-25
**Valid until:** 2026-12-25 (30 days for stable Rust/Win32 ecosystem; re-verify `Gyan.dev` latest 9.0.x zip hash if upgrading FFmpeg point release)
