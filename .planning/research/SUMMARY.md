# Project Research Summary

**Project:** Universal Recorder (Clip Next)
**Domain:** Native Windows x64 Desktop Window/Display Recorder, Dual-Stream WASAPI Audio Capturer & FFmpeg Target-Size Video Compressor
**Researched:** 2026-11-25
**Confidence:** MEDIUM-HIGH

## Executive Summary

Universal Recorder (Clip Next) is a standalone, offline, zero-telemetry Windows 10/11 (x64) desktop recording and video compression utility. Experts build tools in this class by separating a lightweight native GUI from dedicated OS media worker threads (`Windows.Graphics.Capture`, DXGI Desktop Duplication, and WASAPI) and isolating media encoding/probing inside managed `ffmpeg.exe` / `ffprobe.exe` subprocesses fed over Windows named pipes. Attempting to wrap OBS Studio, embed Electron/WebView2, or link FFmpeg via Rust C-FFI (`ffmpeg-next`/`rsmpeg`) introduces fragile build toolchains, process-wide crashes, and severe license-isolation headaches.

The recommended approach pairs **Rust `1.95+` (Edition `2024`, MSVC)** and **`eframe`/`egui 0.37.0`** (`wgpu` DX12 backend) with Microsoft's official **`windows 0.62.2`** crate, **`wasapi 0.27.0`** (which shares `windows ^0.62.2`), **`rubato 5.1.0`** + **`ringbuf 0.6.0`** for lock-free audio buffering/resampling, and bundled static **`ffmpeg.exe` / `ffprobe.exe` (`9.0.x`)**. Architecture centers on strict apartment isolation (main thread kept as COM STA for `eframe`/`rfd`; capture and audio workers on dedicated COM MTA threads), bounded drop-oldest queues with a shared Windows `QueryPerformanceCounter` (QPC) clock driving a constant-frame-rate (CFR) pacer, and per-pipe dedicated OS writer threads.

The highest project risks center on Windows OS capture realities and multi-stream pipeline mechanics: (1) Windows suspends DWM surfaces and Chromium/Electron throttle rendering when minimized, making naive `BitBlt` or unguarded `PrintWindow` calls return black/occluded frames or hang indefinitely; (2) COM STA/MTA conflicts (`RPC_E_CHANGED_MODE`), named-pipe circular deadlocks, WASAPI loopback silent-gap timeline collapse, and hardware encoder `-pass 1` incompatibilities silently break recordings and target-size compression; and (3) bundling GPL `ffmpeg.exe` (`libx264`/`libx265`) creates copyleft obligations that must be resolved upfront. To mitigate these, the roadmap must execute a **Capture & Minimized-Window Freshness Proof-of-Concept before investing in full UI or compression**, verify encoders with 1-frame runtime null probes at startup, record crash-resilient MKV/fragmented-MP4 streams, and enforce continuous QPC silence synthesis and pixel-freshness monitoring.

---

## Key Findings

### Recommended Stack

See [STACK.md](./STACK.md) for full `Cargo.toml` dependencies, verified `windows` feature flags, and alternatives analysis.

**Core technologies:**
- **Rust `1.95+` (Edition `2024`, `x86_64-pc-windows-msvc`) + `eframe`/`egui`/`egui_extras` `0.37.0`:** Lightweight native immediate-mode desktop GUI (`wgpu` DX12 default, optional `glow` fallback), HiDPI support, built-in themes, and zero WebView/CDN overhead.
- **`windows` `0.62.2`:** Unified official Microsoft Win32, COM, and WinRT projections for WGC (`Graphics_Capture`), DXGI Desktop Duplication, DWM cloaking/bounds (`DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`), `PrintWindow` compatibility fallback, named pipes, and disk/shell APIs.
- **`wasapi` `0.27.0` + `ringbuf` `0.6.0` + `rubato` `5.1.0` (`audioadapter-buffers` `5.1.1`):** Idiomatic WASAPI loopback and microphone capture sharing the exact `windows ^0.62.2` dependency, paired with wait-free SPSC ring buffers and real-time sample-rate/drift conversion.
- **Bundled `ffmpeg.exe` & `ffprobe.exe` (`9.0.x` static):** Subprocess media engine (`Gyan.dev` `release-essentials` or `BtbN` `win64-gpl` at ~100–150 MB combined vs 434 MB `full_build`; or `BtbN` `win64-lgpl` if avoiding GPLv2/v3 obligations). Provides crash isolation, simple runtime encoder probing, and clean binary licensing separation.
- **Concurrency & Persistence (`tokio` `1.54.1`, `crossbeam-channel` `0.5.17`, `serde`/`serde_json`, `tracing`, `rfd` `0.17.0`, `winresource` `0.1.31`, Inno Setup `6.x`):** Bounded channels for capture/audio-to-recorder isolation, structured rolling file logs, native Win32 dialogs, manifest/icon embedding, and LZMA2 installer + portable ZIP distribution.

### Expected Features

See [FEATURES.md](./FEATURES.md) for full FR mapping, dependency graph, and competitor comparison against OBS Studio, ShareX, Windows Snipping Tool / Game Bar, Bandicam, and HandBrake/Shutter Encoder.

**Must have (table stakes):**
- **Window & Display Capture:** Visible HWND enumeration (title, process, PID, icon, dimensions, minimized state, cloaked filtering), WGC individual window capture, and DXGI Desktop Duplication monitor/desktop capture.
- **Independent Dual-Stream Audio:** WASAPI system loopback + microphone capture with device selection, mute, gain, live meters, disconnect/reconnect recovery, QPC A/V synchronization, and 5 output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`).
- **Standalone Recording Engine:** Bundled FFmpeg/FFprobe discovery and verification, hardware encoder probing (`NVENC`/`QSV`/`AMF`) with `libx264`/`libx265` fallback, toggleable live preview, FPS/resolution/cursor settings, MP4 and MKV output with 6 quality presets, 9-state lifecycle machine (`Idle`..`Recovering`), disk/non-overwrite guards, and MKV crash recovery.
- **Desktop Shell & History:** 7-screen native UI (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`), Dark/Light themes, shortcuts, Serde JSON persistence, local logs, file actions (Open, Open Folder, Play, Compress, Rename, Delete), and portable + installer packaging with FFmpeg licenses.

**Should have (competitive differentiators):**
- **Honest Minimized-Window Probing & 6-State Compatibility Reporting:** Timeout-guarded `PrintWindow(PW_RENDERFULLCONTENT)` probing plus continuous QPC timestamp + pixel-hash freshness monitoring reporting `Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, and `Interrupted` (never silently recording frozen frames or leaking occluded pixels via `BitBlt`).
- **Integrated Target-Size Compression Engine:** FFprobe inspection, container-overhead-adjusted bitrate calculation (`V = 8(S-O)/T - A` with 2–5% safety margin), encoder-aware two-pass/VBR execution across 4 modes (`Target size`, `Target quality`, `Reduce by percentage`, `Custom bitrate`), infeasibility warnings, and post-encode size verification.
- **Protected Content & OS Boundary Diagnostics:** Clean reporting of UIPI elevated windows, `WDA_MONITOR`/DRM blackouts, and UAC secure desktop interruptions without circumvention.

**Defer (v1.x / v2+):**
- **v1.x:** Variable Frame Rate (VFR) capture, zero-copy GPU `ID3D11Texture2D`-to-encoder pipelines, arbitrary screen region cropping, automatic post-record MKV→MP4 remux toggle, SQLite migration (`rusqlite`) for large histories, and real-time WebM/AV1 capture (note: WebM VP9/Opus for offline Compression can ship earlier if desired, while `prd.txt` §15 Definition of Done scopes v1 live recording to MP4/MKV).
- **v2+:** Multi-window composition/PiP, lossless start/end clip trimming, cloud uploaders, built-in NLE timeline, and AI video upscaling/blur (all explicitly out of scope for v1).

### Architecture Approach

See [ARCHITECTURE.md](./ARCHITECTURE.md) for the module directory tree, data-flow diagrams, and thread-boundary contracts.

Universal Recorder uses a **strictly acyclic layered architecture** decoupling the immediate-mode STA presentation shell (`ui/`) from dedicated MTA OS media threads (`capture/`, `audio/`), a background coordinator/pipeline (`recorder/`, `compression/`), and isolated FFmpeg subprocesses (`encoder/`). The UI never imports `windows` capture/WASAPI APIs or spawns subprocesses; it sends `UiCommand` messages and polls immutable `AppSnapshot` DTOs plus a capacity-1 overwrite `PreviewSlot` (reusing a single `egui::TextureHandle` via `TextureHandle::set`).

**Major components:**
1. **`app.rs` & `ui/`:** Non-blocking `eframe::App` shell and 7 views operating strictly on POD DTOs (`WindowId(isize)`, `AppSnapshot`, `PreviewSlot`).
2. **`capture/`:** Dedicated MTA worker(s) implementing `CaptureBackend` for WGC (`CreateFreeThreaded`), DXGI Desktop Duplication, `EnumWindows`/`DWMWA_CLOAKED` enumeration, timeout-sandboxed `PrintWindow` probing, and `frame_monitor` freshness/black-frame classification.
3. **`audio/`:** Dedicated MTA + MMCSS (`Pro Audio`) threads managing WASAPI loopback and microphone capture, `AUDCLNT_BUFFERFLAGS_SILENT` / empty-packet QPC silence synthesis, `rubato` resampling, lock-free meters, and `AUDCLNT_E_DEVICE_INVALIDATED` recovery.
4. **`recorder/`:** Coordinator owning the 9-state lifecycle machine, shared QPC epoch (`100ns` HNS), reusable pre-allocated frame buffer pool, bounded drop-oldest queues, constant-tick CFR pacer, and orphaned `.mkv` crash salvage (`Recovering`).
5. **`encoder/`:** Executable-relative `ffmpeg.exe`/`ffprobe.exe` discovery, runtime 1-frame encoder capability probe, safe `ArgBuilder` (`CREATE_NO_WINDOW`), Windows named-pipe server (`CreateNamedPipeW` with 1 dedicated thread per pipe), and non-blocking `stdout` (`-progress pipe:1`) / `stderr` drainers.
6. **`compression/`:** FFprobe metadata inspector, bitrate + safety-margin feasibility calculator, encoder-specific 2-pass/hardware job runner, and post-encode file-size validator.
7. **`storage/` & `utils/`:** Atomic temp-rename `settings.json` persistence, independent recording history store, non-overwriting path allocator, `GetDiskFreeSpaceExW` guard, QPC clock utilities, typed `thiserror` domains, and `tracing` rolling logs.

### Critical Pitfalls

See [PITFALLS.md](./PITFALLS.md) for the complete 9-pitfall catalog, "Looks Done But Isn't" checklist, and recovery matrix.

1. **COM STA/MTA Conflict & WGC Lifecycle Traps:** Calling WinRT/WASAPI MTA initialization on `eframe`'s STA thread triggers `RPC_E_CHANGED_MODE`, while using `Direct3D11CaptureFramePool::Create` without a `DispatcherQueue` never fires `FrameArrived`. **Avoidance:** Keep UI thread purely STA; run WGC (`CreateFreeThreaded`) and WASAPI on dedicated MTA worker threads; guard `IsBorderRequired`/`IsCursorCaptureEnabled` with `ApiInformation::IsPropertyPresent`; request `B8G8R8A8UIntNormalized` for automatic DWM HDR→SDR tone-mapping; clamp/pad odd/zero `ContentSize` to even fixed dimensions; and close WGC inside zero-lock teardown order (`session.Close()` → `frame_pool.Close()`).
2. **Minimized-Window Illusions & `PrintWindow` Cross-Process Deadlocks:** DWM tears down minimized surfaces and Chromium/Electron halt rendering, while synchronous `PrintWindow(PW_RENDERFULLCONTENT)` hangs indefinitely if the target app's message loop or GPU process is blocked. **Avoidance:** Ban `BitBlt` for minimized capture; pre-check `IsHungAppWindow` + `SendMessageTimeoutW`; run `PrintWindow` only on an isolated disposable worker thread with a hard watchdog timeout (250–1000 ms); and continuously inspect QPC deltas + sampled pixel hashes to transition immediately to `Frozen` with a restore prompt.
3. **Multi-Named-Pipe Deadlocks, Rawvideo Fast-Motion & MP4 `moov` Loss:** Writing multiple named pipes from one thread, leaving `stdout`/`stderr` undrained, feeding variable WGC cadence directly to `-f rawvideo -r FPS`, omitting BT.709 color tags, or killing FFmpeg mid-MP4 breaks recordings (`moov atom not found`). **Avoidance:** Spawn 1 dedicated `FILE_FLAG_OVERLAPPED` pipe writer thread per stream (`CancelIoEx` on abort) in FFmpeg's left-to-right `-i` order plus continuous `stdout`/`stderr` readers; feed frames via a QPC CFR pacer emitting `t=0` immediately with explicit BT.709 matrix/TV-range flags; close pipes for clean EOF shutdown; and record temp/resilient streams in MKV (or fragmented MP4) for crash recovery.
4. **WASAPI Loopback Silence Collapse & Multi-Clock Drift:** WASAPI loopback produces *zero packets* during desktop silence (`AUDCLNT_S_BUFFER_EMPTY`), collapsing audio timelines and stalling `amix`, while `SILENT`-flagged buffers contain garbage memory and independent mic/DAC crystals drift >100 ms over 30+ minutes. **Avoidance:** Zero-fill `SILENT` buffers, synthesize QPC-timed silence frames whenever loopback queues run empty, and track `IAudioClock::GetPosition` vs master QPC with `rubato` resampling / drift compensation.
5. **Hardware Encoder `-pass 1` Trap, False Probes & GPL Trap:** Empirically verified on local `ffmpeg 9.0.2`: `ffmpeg -encoders` falsely lists unavailable `nvenc`/`amf` codecs, and hardware encoders (`h264_qsv`, `nvenc`, `amf`) silently ignore `-pass 1`/`-pass 2` (writing 0-byte passlogs) while GPL `libx264`/`libx265` imposes copyleft licensing requirements. **Avoidance:** Run a startup 1-frame `256x256` null encode probe per encoder; dispatch `-pass 1`/`-pass 2` (with isolated per-job `-passlogfile` and sidecar cleanup) strictly to software encoders and `-multipass`/`-look_ahead`/`-preanalysis` to hardware encoders; apply 2–5% safety margins + post-encode size checks; and settle the GPL vs `win64-lgpl` FFmpeg strategy in Phase 1.

---

## Implications for Roadmap

Based on dependencies across `STACK.md`, `FEATURES.md`, `ARCHITECTURE.md`, and `PITFALLS.md` (especially `prd.txt` §20's directive to prove minimized-window capture and freshness detection early), an **8-phase incremental roadmap** is recommended:

### Phase 1: Foundation, Storage, Logging & FFmpeg Discovery
**Rationale:** Establishes the workspace, STA/MTA concurrency rules, configuration/logging backbone, executable-relative FFmpeg resolution, and runtime encoder capability truth before any capture or UI complexity exists.
**Delivers:** Compiling Rust (`1.95+`) workspace (`utils`, `storage`, `encoder::discovery`, bare `eframe` navigation shell), `settings.json` atomic persistence, rolling `tracing` logs, `GetDiskFreeSpaceExW` disk guard, `CREATE_NO_WINDOW` subprocess runner, and startup 1-frame null probe verifying real `nvenc`/`qsv`/`amf`/`libx264` availability.
**Addresses:** Bundled FFmpeg/FFprobe discovery, hardware capability check, settings persistence, basic app shell (`FR-15`, `FR-18`, `FR-21`, `FR-22`, `FR-23`).
**Avoids:** Main-thread COM STA/MTA panic (`RPC_E_CHANGED_MODE`), `ffmpeg -encoders` false-positives (`nvcuda.dll`/`amfrt64.dll`), PATH binary hijacking, console flashes, and unresolved GPL/LGPL bundling risk.

### Phase 2: Window & Display Enumeration
**Rationale:** Accurate source discovery and metadata DTOs (`WindowId(isize)`) must filter Windows shell ghosts and UIPI boundaries before capture backends bind to targets.
**Delivers:** Off-UI Win32/DWM enumeration (`capture::enumeration`), `DWMWA_CLOAKED` filtering (preserving minimized UWP windows while hiding background/virtual-desktop ghosts), `ApplicationFrameWindow` child `CoreWindow` PID/icon extraction, `DWMWA_EXTENDED_FRAME_BOUNDS` + `GetWindowPlacement` bounds, monitor enumeration, UIPI elevation compatibility badges, and Capture Sources picker UI (`ui::sources`).
**Addresses:** Application window enumeration, metadata, icons, minimized badges, monitor listing, manual/auto refresh (`FR-01`, `FR-02`, `FR-03`).
**Avoids:** Ghost UWP entries, 7px DWM drop-shadow dimension offsets, unhandled `E_ACCESSDENIED` on elevated windows, and UI-thread stalls during icon extraction.

### Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation
**Rationale:** Highest-risk technical gate (`prd.txt` §20). Proves window capture, display capture, minimized probing, and honest freshness detection empirically across real Windows apps (Chrome, Edge/Electron, Notepad, GPU windows) before building recording pipes or compression.
**Delivers:** `CaptureBackend` trait on dedicated MTA threads, WGC `CreateFreeThreaded` window capture (`B8G8R8A8UIntNormalized`, OS-build property guards, resize debounce, zero/odd size clamping), adapter-matched DXGI Desktop Duplication + `ACCESS_LOST` recovery + WGC monitor fallback, timeout-sandboxed `PrintWindow(PW_RENDERFULLCONTENT)` fallback (`IsHungAppWindow` + `SendMessageTimeoutW`), `frame_monitor` (QPC delta + sampled pixel hash + black-frame detector) driving all 6 statuses (`Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, `Interrupted`), and single-slot downscaled `PreviewSlot` in `egui`.
**Addresses:** WGC window capture, DXGI display capture, minimized probing, honest 6-state freshness reporting, live preview (`FR-02`–`FR-06`).
**Avoids:** `BitBlt` minimized illusions, `PrintWindow` cross-process deadlocks, WGC `FrameArrived` teardown hangs, HDR washout, hybrid-laptop `DXGI_ERROR_UNSUPPORTED`, and `egui` GPU texture thrashing.

### Phase 4: Video Recording Pipeline & Crash-Safe Muxing
**Rationale:** Wires the verified capture stream into bounded memory queues, a deterministic QPC CFR pacer, and deadlock-free named-pipe FFmpeg encoding with crash recovery.
**Delivers:** 9-state `RecordingState` coordinator (`Idle`..`Recovering`), pre-allocated reusable frame buffer pool, bounded drop-oldest queue (`frame_queue_limit`), QPC CFR pacer (immediate `t=0` frame, repeat-last on freeze, even-dimension canvas padding), `FILE_FLAG_OVERLAPPED` video pipe writer (`CancelIoEx`), continuous `stdout` (`-progress pipe:1`) / `stderr` readers, explicit BT.709 color tags, MP4 & MKV encoding with 6 quality presets, non-overwrite path guard, clean pipe-EOF finalization, and MKV/frag-MP4 crash recovery.
**Addresses:** Video capture config (`FR-07`, `FR-08`), FFmpeg video encoding/muxing (`FR-15`, `FR-16`), recording lifecycle, pause/resume QPC offset, safety & crash recovery (`FR-19` core).
**Avoids:** Unbounded RAM growth, rawvideo fast-motion speedups, BT.601 color washout, odd-dimension `yuv420p` crashes, stdin `'q'` frame drops, and corrupt MP4 `moov` atoms on crash.

### Phase 5: Independent WASAPI Audio & A/V Synchronization
**Rationale:** Adds independent audio capture atop the stabilized video pipe so multi-pipe interleaving deadlocks, silence-gap timeline collapse, and multi-clock drift can be isolated and verified cleanly.
**Delivers:** WASAPI endpoint enumeration (`IMMDeviceEnumerator` + `IMMNotificationClient`), MMCSS `Pro Audio` loopback and microphone capture threads, lock-free `ringbuf` SPSC buffers, `GetMixFormat` channel normalization + `rubato` SRC, QPC silence synthesis during loopback idle periods (`AUDCLNT_S_BUFFER_EMPTY`) and `AUDCLNT_BUFFERFLAGS_SILENT` zeroing, `AUDCLNT_E_DEVICE_INVALIDATED` non-fatal hot-unplug reconnect, lock-free peak/RMS meters, per-stream dedicated audio pipe writers, and all 5 audio output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`).
**Addresses:** System loopback, microphone capture, mute/gain/meters, QPC A/V synchronization, 5 audio modes, device disconnect recovery (`FR-09`–`FR-14`).
**Avoids:** Multi-pipe `amix` deadlocks, loopback silence desync, `SILENT` garbage static, 30-minute crystal drift, and session crashes on headset unplug.

### Phase 6: Target-Size Compression Engine & Recording History Metadata
**Rationale:** Leverages `encoder/` subprocesses and FFprobe to deliver offline compression and persistent recording metadata independently of live capture.
**Delivers:** `encoder::ffprobe` metadata parser (including `duration: "N/A"` fallback), container-overhead bitrate calculator (`V = 8(S-O)/T - A` with 2–5% safety margin and BPP infeasibility warnings), pre-flight validation (even scaling, no-audio/audio-only handling, free disk check), encoder-aware dispatcher (true `-pass 1`/`-pass 2` with per-job temp `-passlogfile` + sidecar cleanup for software codecs vs `-multipass`/`-look_ahead`/`-preanalysis` for NVENC/QSV/AMF), all 4 compression modes (`Target size`, `Target quality`, `Reduce by percentage`, `Custom bitrate`), post-encode byte verification, and persistent Recording History metadata store (`history.json`, SQLite-ready trait).
**Addresses:** Target-size compression engine (`FR-17`), Recording History persistence & Compress integration (`FR-19`).
**Avoids:** Hardware `-pass 1` silent 0-byte passlog bugs, container size overshoot, `.log`/`.mbtree`/`.cutree` temp collisions, and overwriting/deleting original recordings.

### Phase 7: Complete Native UI, Shortcuts & User Workflows
**Rationale:** Builds all 7 polished screens, themes, shortcuts, and file management workflows cleanly over stable backend `UiCommand`/`AppSnapshot` contracts.
**Delivers:** Full `ui/` implementation (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History` with Open/Open Folder/Play/Compress/Rename/Delete, and `Settings`), Dark/Light themes, configurable keyboard shortcuts, `rfd` file/folder pickers, `opener` file launch + Explorer selection, `accesskit` accessibility, and human-readable FFmpeg error diagnostics + one-click software fallback prompts.
**Addresses:** Native UI shell, themes, shortcuts, file actions, actionable user UX (`FR-19`, `FR-20`, `FR-21`, `FR-22`).
**Avoids:** Idle GPU drain from unconditional `request_repaint()`, cryptic FFmpeg exit codes, UI-thread file/process blocking, and broken actions on moved/deleted clips.

### Phase 8: GPU Pipeline Optimization, Soak Verification & Standalone Packaging
**Rationale:** Hardens performance for high-FPS/4K sessions, validates 30+ minute reliability on clean Windows VMs, and packages legal standalone deliverables.
**Delivers:** D3D11 `ID3D11VideoProcessor` GPU BGRA→NV12 + preview downscaling (cutting pipe bandwidth ~2.67×), runtime NVENC session-exhaustion auto-fallback, 30+ minute endurance soak tests (flat RSS memory, `<50 ms` A/V sync, hot-unplug, crash recovery), `winresource` icon/version/`PerMonitorV2` manifest embedding, portable `.zip`, and Inno Setup `.exe` installer bundling `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/`, and `docs/ffmpeg-licensing.md`.
**Addresses:** High-FPS performance scaling, hardware fallback polish (`FR-20`), Windows x64 portable/installer packaging & FFmpeg license notices (`FR-23`).
**Avoids:** `swscale` CPU saturation at 1440p60/4K, unsigned binary / SmartScreen surprises, missing GPL/LGPL license disclosures, and undeclared clean-machine runtime dependencies.

### Phase Ordering Rationale

- **Foundation → Enumeration → Capture PoC first (Phases 1–3):** Enforces `prd.txt` §20 by validating the highest-risk unknowns (COM apartments, minimized-window frame retention, `PrintWindow` timeouts, and freshness detection) before building pipes, audio sync, or UI polish on top of unverified capture assumptions.
- **Video Pipe before Dual-Stream Audio (Phases 4–5):** Isolates named-pipe EOF, CFR frame pacing, and MKV crash recovery before adding multi-pipe `amix` interleaving, WASAPI silence synthesis, and dual-oscillator drift compensation.
- **Compression & History after `encoder/` stabilizes (Phase 6):** Reuses verified `ffmpeg.exe`/`ffprobe.exe` discovery, progress parsing, and safe argument builders while feeding into Recording History.
- **Full UI & Packaging last (Phases 7–8):** Keeps `ui/` decoupled from backend volatility and reserves GPU NV12 optimization and Inno Setup / license packaging until end-to-end semantics are verified.

### Research Flags

Phases likely needing deeper research/spikes during planning:
- **Phase 3 (Capture PoC & Minimized Validation):** Needs empirical testing across target Windows 10/11 builds and real apps (Chrome, Edge/Electron, Win32, DX12) to calibrate `PrintWindow` watchdog timeouts, frozen-frame thresholds, and DXGI hybrid-GPU fallback heuristics.
- **Phase 4 (Video Recording Pipeline):** Needs detailed design validation for `FILE_FLAG_OVERLAPPED` + `CancelIoEx` teardown edge cases, `Pause`/`Resume` QPC shifting, and temporary `.mkv` → `.mp4` copy-remux vs `frag_keyframe+empty_moov` trade-offs.
- **Phase 5 (WASAPI Audio & A/V Sync):** Needs focused engineering validation on `IAudioClock::GetPosition` drift thresholding with `rubato` and multi-pipe `amix` startup/EOF alignment across silent loopback intervals.
- **Phase 8 (GPU Optimization & Packaging):** Needs targeted validation for `ID3D11VideoProcessor` BGRA→NV12 staging readback, Authenticode/SmartScreen packaging behavior, and final GPL/LGPL license compliance audit.

Phases with standard/well-documented patterns (skip deep research-phase):
- **Phase 1 (Foundation & Discovery):** Crates, Win32 features, `CREATE_NO_WINDOW`, and 1-frame FFmpeg probing are already verified.
- **Phase 2 (Window Enumeration):** Standard Win32/DWM APIs (`EnumWindows`, `DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`) with well-established patterns.
- **Phase 6 (Target-Size Compression Engine):** Bitrate equations, FFprobe inspection, and per-encoder rate-control CLI flags are empirically verified on local `ffmpeg 9.0.2`; only edge-case test planning (VFR/silent/WebM inputs) is needed.
- **Phase 7 (Complete Native UI):** Standard `egui`/`eframe` immediate-mode views wired to existing `UiCommand`/`AppSnapshot` DTOs.

---

## Confidence Assessment

| Area | Confidence | Notes |
|------|------------|-------|
| **Stack** | HIGH | All crate versions (`eframe` `0.37.0`, `windows` `0.62.2`, `wasapi` `0.27.0`, `rubato` `5.1.0`, `ringbuf` `0.6.0`, `tokio` `1.54.1`), feature flags, and local `ffmpeg 9.0.2` binary metrics verified directly. |
| **Features** | MEDIUM-HIGH | Core requirements verified directly against `prd.txt` and `PROJECT.md`; competitor behaviors and Windows API constraints verified against Microsoft Learn, OBS, and FFmpeg docs. Minor scope alignment needed on WebM/AV1 (v1 vs v1.x). |
| **Architecture** | HIGH (overall) / MEDIUM (minimized capture) | Acyclic layering, STA/MTA separation, QPC synchronization, per-pipe threads, and FFmpeg rate-control dispatch are high confidence; per-app minimized rendering retention remains MEDIUM until Phase 3 PoC validation. |
| **Pitfalls** | MEDIUM-HIGH | Win32/WinRT/WASAPI/named-pipe failure modes verified via Microsoft Learn and Rust ecosystem references; FFmpeg encoder `-pass 1` silent failure, `-encoders` false-positives, and odd-dimension failures empirically reproduced on local `ffmpeg 9.0.2`. (`Context7` MCP was unavailable during research.) |

**Overall confidence:** MEDIUM-HIGH

### Gaps to Address

- **Missing Local Rust Toolchain (`rustc`/`cargo`):** `PROJECT.md` notes Rust is not currently on `PATH`. Phase 1 must install/configure `rustc 1.95+` (`x86_64-pc-windows-msvc` + Windows SDK/MSVC build tools) before any compilation gate runs.
- **FFmpeg GPL vs LGPL Distribution Decision:** Must decide in Phase 1 whether Universal Recorder ships GPL-compatible binaries (`Gyan.dev` `release-essentials` / `BtbN` `win64-gpl` with `libx264`/`libx265` and full source offer + GPL notices) or switches to `BtbN` `win64-lgpl` (hardware encoders + VP9/AV1/OpenH264) to keep application source proprietary.
- **Minimized-Window App Compatibility Matrix:** Exact percentage of target Windows apps (Chrome, Edge, Electron, Win32, UWP) that keep painting via WGC vs `PrintWindow` vs freezing when minimized can only be settled empirically by the Phase 3 PoC.
- **WebM (VP9/AV1 + Opus) Scope Alignment:** `PROJECT.md` lists WebM encoding under Active requirements, whereas `FEATURES.md` notes `prd.txt` §15 Definition of Done mandates MP4 and MKV for v1 and flags real-time `libaom-av1`/VP9 capture as slow on modest CPUs. Requirements definition should clarify whether WebM lives in Compression (v1) + Recording (v1.x), or both in v1 with hardware/preset caveats.
- **Hardware & OS Verification Environment:** Multi-GPU hybrid laptops (Optimus/Switchable Graphics), real USB headset hot-unplug, Windows 10 `1903–22H2` (pre-`IsBorderRequired`) vs Windows 11, and clean no-FFmpeg Windows VM smoke tests must be scheduled into Phase 3, 5, and 8 test gates.

---

## Sources

### Primary (HIGH confidence)
- Project Specifications: `prd.txt` (Sections 1–20) and `.planning/PROJECT.md` — functional requirements (`FR-01`..`FR-23`), target-size math, 9-state lifecycle, and Phase 3 PoC prioritization.
- Empirical Local Verification (`ffmpeg 9.0.2-full_build-www.gyan.dev`): Verified `-encoders` false-positives (`nvcuda.dll`/`amfrt64.dll`), `h264_qsv` 0-byte `-passlogfile` trap, `-multipass`/`-look_ahead`/`-preanalysis` flags, `libx264` odd-dimension failures, `-movflags` (`frag_keyframe`/`empty_moov`/`faststart`), and binary footprints (~434 MB `full_build` vs `essentials`/`win64-gpl`).
- Microsoft Learn Official Win32/WinRT Documentation: `Windows.Graphics.Capture` (`CreateFreeThreaded`, `SystemRelativeTime`, `IsBorderRequired`, `IsCursorCaptureEnabled`), DXGI Desktop Duplication (`DuplicateOutput`, `DXGI_ERROR_UNSUPPORTED`, `DXGI_ERROR_ACCESS_LOST`), DWM (`DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`), WASAPI (`IAudioCaptureClient`, `AUDCLNT_BUFFERFLAGS_SILENT`, `AUDCLNT_E_DEVICE_INVALIDATED`, QPC positions), and Win32 Named Pipes (`CreateNamedPipeW`, `FILE_FLAG_OVERLAPPED`, `CancelIoEx`, `CREATE_NO_WINDOW`).
- Crates.io & Docs.rs Registry Verification: `eframe`/`egui`/`egui_extras` `0.37.0`, `windows` `0.62.2`, `wasapi` `0.27.0`, `rubato` `5.1.0`, `audioadapter-buffers` `5.1.1`, `ringbuf` `0.6.0`, `tokio` `1.54.1`, `tokio-util` `0.7.20`, `crossbeam-channel` `0.5.17`, `serde` `1.0.229`, `serde_json` `1.0.154`, `tracing` `0.1.44`, `rfd` `0.17.0`, `rusqlite` `0.43.0`, `opener` `0.9.0`, `winresource` `0.1.31`.

### Secondary (MEDIUM confidence)
- FFmpeg & OBS Project Documentation / Post-Mortems: Named-pipe sequential `-i` deadlock patterns, EOF vs `'q'` shutdown semantics, BT.709 `rawvideo` color matrix/range tags, MKV incremental cluster recovery vs MP4 `moov` loss, and two-pass container overhead budgeting.
- Rust `winit`/`eframe`/`windows-rs` Community Analyses: `OleInitialize` STA vs `RO_INIT_MULTITHREADED` (`RPC_E_CHANGED_MODE`), `TextureHandle::set` reuse, and bounded `request_repaint` patterns.
- Competitor Documentation (ShareX, Windows 11 Snipping Tool, Xbox Game Bar, Bandicam, Shutter Encoder, HandBrake): Multi-track audio, region/window capture, and target-size workflow gaps.

### Tertiary (LOW confidence — requires empirical validation)
- Per-application minimized-window rendering retention across Chrome, Edge/Electron, UWP, and GPU-accelerated Windows apps (to be measured directly in Phase 3 PoC).
- Unverified Context7 library docs (Context7 MCP was unavailable during research; mitigated via Docs.rs, Microsoft Learn, and local `ffmpeg 9.0.2` CLI tests).

---
*Research completed: 2026-11-25*
*Ready for roadmap: yes*
