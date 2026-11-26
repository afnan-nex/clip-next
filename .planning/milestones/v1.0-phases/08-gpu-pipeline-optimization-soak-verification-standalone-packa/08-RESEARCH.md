# Phase 8: GPU Pipeline Optimization, Soak Verification & Standalone Packaging - Research

**Researched:** 2026-11-26
**Domain:** D3D11 Video Processor (`ID3D11VideoDevice` / `ID3D11VideoContext`) BGRA→NV12 GPU conversion, Windows x64 soak & memory verification (`GetProcessMemoryInfo`), `winresource` metadata embedding, FFmpeg GPLv3/LGPL compliance, and portable/Inno Setup 6 packaging.
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Implement a D3D11 Video Processor (`ID3D11VideoDevice` / `ID3D11VideoContext::VideoProcessorBlt`) converter that transforms captured BGRA `ID3D11Texture2D` frames into tightly packed NV12 (`Y` + interleaved `UV`) planes at target recording dimensions on the capture GPU (reducing raw named-pipe bandwidth by 62.5%: 12 bpp vs 32 bpp) and feeds FFmpeg with `-f rawvideo -pix_fmt nv12`.
- **D-02:** Automatically fall back cleanly to the existing BGRA rawvideo path if D3D11 Video Processor initialization or `VideoProcessorBlt` is unsupported on the adapter/driver or fails at runtime, without crashing or aborting capture/recording.
- **D-03:** Build a configurable Rust soak & benchmark integration harness (`tests/soak_endurance.rs`) containing both a fast automated endurance test (running in normal `cargo test`) and an `#[ignore]` 30+ minute full-duration soak test, verifying flat bounded RSS/working-set memory, `<50 ms` QPC A/V drift, bounded drop-oldest queue stability, audio invalidation silence synthesis, and crash-recovery checks offline with bundled `bin/ffmpeg.exe`.
- **D-04:** Add `build.rs` using `winresource` (`0.1.31`) + an embedded Windows `.ico` and application manifest (`PerMonitorV2` DPI awareness, `asInvoker` UAC, Windows 10/11 compatibility GUIDs, `FileVersion`/`ProductVersion`), and gate `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in `src/main.rs` so release builds launch with zero console window flash.
- **D-05:** Create `docs/ffmpeg-licensing.md` (documenting bundled `Gyan.dev` `9.0.2-essentials` GPLv3 / LGPL notices and source-offer compliance alongside `bin/licenses/`), `packaging/build-portable.ps1` (building a self-contained `UniversalRecorder-win64-portable.zip` containing `UniversalRecorder.exe`, `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/`, `docs/ffmpeg-licensing.md`, and `assets/`), and `packaging/UniversalRecorder.iss` (Inno Setup 6 LZMA2 installer script).

### the agent's Discretion
- Exact D3D11 video processor staging texture reuse & `NV12` `RowPitch` packing layout (`src/capture/gpu_convert.rs`).
- Exact `build-portable.ps1` verification checks (e.g. verifying `ffmpeg.exe`, `ffprobe.exe`, `bin/licenses/`, `docs/ffmpeg-licensing.md`, and optional `ISCC.exe` detection).

### Deferred Ideas (OUT OF SCOPE)
- Post-v1: zero-copy `ID3D11Texture2D` -> `AV_HWDEVICE_TYPE_D3D11VA` C-FFI encoder rewrite, macOS/Linux ports, system-wide global hotkeys/tray.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| **REC-05** | Application optimizes high-resolution/60 FPS capture throughput via GPU-assisted BGRA→NV12 / downscaling where supported and sustains 30+ minute recordings without unbounded memory growth or A/V drift | D3D11 `ID3D11VideoDevice` / `ID3D11VideoContext::VideoProcessorBlt` (`DXGI_FORMAT_NV12` output, BT.709 color space, `D3D11_USAGE_STAGING` Y+UV readback) + automatic BGRA/CPU fallback (`D-01`, `D-02`) + `tests/soak_endurance.rs` (`GetProcessMemoryInfo` RSS/PrivateUsage delta + `<50 ms` `ffprobe` A/V drift verification, `D-03`). |
| **FND-05** | Application bundles required FFmpeg license notices (`bin/licenses/`, `docs/ffmpeg-licensing.md`) and ships both portable `.zip` and standalone Windows installer builds | `winresource = "0.1.31"` in `build.rs` with `assets/icon.ico` + `assets/app.manifest` (`PerMonitorV2`, `asInvoker`, Win10/11 GUIDs), `src/main.rs` `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` (`[VERIFIED: src/main.rs:1]`), `docs/ffmpeg-licensing.md` alongside `bin/licenses/ffmpeg-LICENSE.txt` & `ffmpeg-README.txt`, `packaging/build-portable.ps1`, and `packaging/UniversalRecorder.iss`. |
</phase_requirements>

## Project Constraints (from GEMINI.md)

- **Language & UI:** Rust (`edition = "2024"`, `rust-version = "1.95"`, `[VERIFIED: Cargo.toml:4-5]`) with `egui`/`eframe` `0.37.0` — native, lightweight, zero CDN/remote asset dependencies.
- **Windows APIs:** `windows = "0.62.2"` (`[VERIFIED: Cargo.toml:24]`) for WGC, DXGI Desktop Duplication, D3D11 Video Processor, and Win32 ProcessStatus (`GetProcessMemoryInfo`).
- **Media pipeline:** Bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` (`9.0.2-essentials_build-www.gyan.dev`) invoked as managed subprocesses with `CREATE_NO_WINDOW` (`0x0800_0000`) and discrete `Command::args` (zero shell injection, zero system FFmpeg/OBS dependency).
- **Reliability & Safety:** Bounded frame/audio queues (drop oldest rather than unbounded memory growth), non-blocking UI thread, never silently overwrite existing recordings.
- **GPL License Compliance:** `bin/ffmpeg.exe` and `bin/ffprobe.exe` are `GPL v3` (`[VERIFIED: bin/licenses/ffmpeg-README.txt:3-7]`); keep them as separate subprocesses and ship `bin/licenses/ffmpeg-LICENSE.txt`, `bin/licenses/ffmpeg-README.txt`, and `docs/ffmpeg-licensing.md` with source-offer compliance.
- **Workflow:** `cargo check`, `cargo test`, and `cargo clippy -- -D warnings` must pass.

## Summary

Phase 8 closes the remaining two v1 requirements (`REC-05` and `FND-05`) by optimizing the capture-to-pipe hot path on the GPU, proving sustained multi-stream endurance in an automated Rust soak harness, and packaging the application for standalone Windows x64 distribution.

On the GPU pipeline (`REC-05`), `WgcWindowCapture` and `DxgiDisplayCapture` currently copy every captured `ID3D11Texture2D` into a full-resolution `DXGI_FORMAT_B8G8R8A8_UNORM` staging texture (`w * h * 4` bytes) and stream BGRA over `\\.\pipe\ur_video_<pid>_<seq>` to `ffmpeg.exe`, where FFmpeg's CPU `swscale` converts BGRA→`yuv420p` and scales to `out_w x out_h`. By adding a `D3D11VideoConverter` (`src/capture/gpu_convert.rs`) backed by `ID3D11VideoDevice` and `ID3D11VideoContext::VideoProcessorBlt`, the capture thread converts and scales the GPU `ID3D11Texture2D` directly into a reusable `DXGI_FORMAT_NV12` render-target texture at `(out_w, out_h)` in BT.709 color space, copies it to a `DXGI_FORMAT_NV12` staging texture, and reads back only `out_w * out_h * 3 / 2` bytes (12 bpp vs 32 bpp — a 62.5% reduction in PCIe readback and named-pipe bandwidth). If `ID3D11VideoDevice` or `DXGI_FORMAT_NV12` output is unsupported at startup, `RecordingSessionHandle` cleanly selects `PipePixelFormat::Bgra` (`-pix_fmt bgra`); if `VideoProcessorBlt` fails mid-recording on a frame, a CPU `bgra_to_nv12_bt709` fallback keeps the active `-pix_fmt nv12` pipe intact without aborting the session.

For endurance (`REC-05`) and packaging (`FND-05`), `windows 0.62.2` provides `GetProcessMemoryInfo` and `PROCESS_MEMORY_COUNTERS_EX` under `Win32_System_ProcessStatus` to measure `WorkingSetSize` and `PrivateUsage` across soak iterations in `tests/soak_endurance.rs`. Meanwhile, `src/main.rs` already gates `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` (`[VERIFIED: src/main.rs:1]`), and `bin/licenses/` already contains `ffmpeg-LICENSE.txt` and `ffmpeg-README.txt`. Adding `winresource = "0.1.31"` (`[VERIFIED: crates.io]`) in `build.rs` with `assets/icon.ico`, `assets/app.manifest` (`PerMonitorV2`, `asInvoker`), `docs/ffmpeg-licensing.md`, `packaging/build-portable.ps1`, and `packaging/UniversalRecorder.iss` completes the standalone distribution.

**Primary recommendation:** Implement `src/capture/gpu_convert.rs` using `ID3D11VideoDevice` / `ID3D11VideoContext::VideoProcessorBlt` with `ID3D11VideoContext1` BT.709 color space configuration and CPU/BGRA fallbacks, wire `PipePixelFormat` (`Nv12` / `Bgra`) through `RawCaptureFrame` -> `QpcCfrPacer` -> `NamedPipeVideoWriter`, add `tests/soak_endurance.rs` with `Win32_System_ProcessStatus` memory assertions, and add `build.rs` + `packaging/` + `docs/ffmpeg-licensing.md`.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| GPU BGRA→NV12 conversion & scaling (`VideoProcessorBlt`) | Capture Worker (MTA D3D11 thread) | `capture/gpu_convert.rs` | `ID3D11Texture2D` lives on the capture worker's `ID3D11Device`; converting on-GPU before `CopyResource`/`Map` eliminates 62.5% PCIe readback. |
| NV12 / BGRA frame pacing & resize normalization | Recording Pacer (`ur-pacer` thread) | `recorder/pacer.rs` | `QpcCfrPacer` already owns `normalize_bgra_frame`; adding `normalize_nv12_frame` keeps pipe geometry invariant on window resize. |
| Rawvideo pipe format & FFmpeg args (`-pix_fmt nv12\|bgra`) | Media Subprocess (`NamedPipeVideoWriter`) | `recorder/presets.rs` | `NamedPipeVideoWriter` owns the named pipe buffer sizing and FFmpeg `-pix_fmt` input flags. |
| Soak & memory verification (`GetProcessMemoryInfo` + `ffprobe`) | Integration Test Harness (`tests/soak_endurance.rs`) | `bin/ffmpeg.exe` / `bin/ffprobe.exe` | Exercises real named pipes, audio `QpcAudioPacer`, `BoundedPipeQueue`, and crash recovery offline. |
| Executable metadata, DPI manifest & packaging | Build & Packaging (`build.rs`, `packaging/`) | `docs/ffmpeg-licensing.md`, `bin/licenses/` | Compile-time resource embedding via `winresource` and deterministic staging into `.zip` / `.iss`. |

## Standard Stack

### Core (Existing + Phase 8 Additions)

| Library / Tool | Version | Purpose | Why Standard |
|----------------|---------|---------|--------------|
| `windows` | `0.62.2` | D3D11 Video Processor (`ID3D11VideoDevice`, `ID3D11VideoContext`, `ID3D11VideoContext1`) & `GetProcessMemoryInfo` | Already in `Cargo.toml:24`; add `"Win32_System_ProcessStatus"` feature for `PROCESS_MEMORY_COUNTERS_EX`. |
| `winresource` | `0.1.31` | `[build-dependencies]` Windows `.ico`, version info, and `app.manifest` embedding | Verified `OK` via `gsd-tools`; actively maintained drop-in replacement for `winres`, compiles via MSVC `rc.exe`. |
| Bundled `ffmpeg.exe` & `ffprobe.exe` | `9.0.2-essentials_build-www.gyan.dev` | Subprocess `-f rawvideo -pix_fmt nv12\|bgra` encoding & `ffprobe` A/V drift verification | Already staged at `bin/ffmpeg.exe` & `bin/ffprobe.exe` (`[VERIFIED: CLI output]`). |
| Inno Setup | `6.x` | Consumer `.exe` installer with `lzma2/ultra64` solid compression | Primary installer choice per `GEMINI.md`; optional on CI if `ISCC.exe` is not installed. |

**Installation / `Cargo.toml` additions:**
- Add `"Win32_System_ProcessStatus"` to `windows.features` in `Cargo.toml`.
- Add `[build-dependencies]` section with `winresource = "0.1.31"`.

## Package Legitimacy Audit

| Package | Registry | Age | Downloads | Source Repo | Verdict | Disposition |
|---------|----------|-----|-----------|-------------|---------|-------------|
| `winresource` (`0.1.31`) | crates.io | 4 yrs (published `2022-11-20`) | 468,052/wk | `https://github.com/BenjaminRi/winresource` | `OK` | Approved (`[VERIFIED: gsd-tools package-legitimacy check]`) |

**Packages removed due to `[SLOP]` verdict:** None.
**Packages flagged as suspicious `[SUS]`:** None.

## Architecture Patterns

### System Architecture Diagram (Phase 8 GPU NV12 Pipeline + Fallback)

```
WGC / DXGI Capture Thread (MTA)
  │
  ├─[ID3D11Texture2D (BGRA, src_w x src_h)]
  │       │
  │       ├──► Probe/Init OK? ──(YES)──► ID3D11VideoContext::VideoProcessorBlt
  │       │                                │ (GPU scale -> out_w x out_h, BT.709 BGRA->NV12)
  │       │                                ▼
  │       │                              NV12 RT Texture (D3D11_BIND_RENDER_TARGET)
  │       │                                │ CopyResource + Map
  │       │                                ▼
  │       │                              Packed NV12 Vec<u8> (out_w * out_h * 3 / 2)
  │       │
  │       └──► (NO / Runtime Failure) ──► BGRA Staging Copy (src_w * src_h * 4)
  │                                        ├─► Startup BGRA mode: RawCaptureFrame(Bgra)
  │                                        └─► Active NV12 pipe fallback: CPU bgra_to_nv12_bt709()
  ▼
CaptureManagerHandle
  ├─► FrameFreshnessMonitor (Y-plane luma for NV12, BGRA luma for BGRA)
  ├─► PreviewSlot (optional downscale_nv12_to_rgba / downscale_bgra_to_rgba)
  └─► RecordingFrameSlot (capacity-1 latest frame)
        ▼
  QpcCfrPacer (`ur-pacer`) -> normalize_nv12_frame / normalize_bgra_frame
        ▼
  BoundedPipeQueue (drop-oldest) -> NamedPipeVideoWriter (`-pix_fmt nv12|bgra`) -> ffmpeg.exe
```

### Pattern 1: D3D11 Video Processor (`ID3D11VideoDevice` / `ID3D11VideoContext`) BGRA→NV12
**What:** Reuse a single `D3D11VideoConverter` per capture device, lazily (re)creating the `ID3D11VideoProcessorEnumerator`, `ID3D11VideoProcessor`, NV12 `ID3D11Texture2D` render-target (`D3D11_BIND_RENDER_TARGET`), `ID3D11VideoProcessorOutputView`, and NV12 staging `ID3D11Texture2D` (`D3D11_USAGE_STAGING`) only when `(src_w, src_h, dst_w, dst_h)` changes.
**Key `windows 0.62.2` details (`[VERIFIED: windows-0.62.2]`):**
- `d3d_device.cast::<ID3D11VideoDevice>()` and `d3d_context.cast::<ID3D11VideoContext>()`
- `video_device.CreateVideoProcessorEnumerator(&content_desc)` with `D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE` and `D3D11_VIDEO_USAGE_PLAYBACK_NORMAL`.
- Verify `DXGI_FORMAT_NV12` output support via `enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_NV12)?` and `(flags & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32) != 0`.
- `video_device.CreateVideoProcessor(&enumerator, 0)`
- Configure BT.709 color space: prefer `video_context.cast::<ID3D11VideoContext1>()` (`VideoProcessorSetStreamColorSpace1(..., DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)` and `VideoProcessorSetOutputColorSpace1(..., DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709)`), falling back to `VideoProcessorSetStreamColorSpace` / `VideoProcessorSetOutputColorSpace` with `D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: ... }`.
- Set source/dest rects via `VideoProcessorSetStreamSourceRect` / `VideoProcessorSetStreamDestRect` / `VideoProcessorSetOutputTargetRect` when scaling `(src_w, src_h) -> (dst_w, dst_h)`.
- Create `ID3D11VideoProcessorInputView` for the incoming `src_tex` (or cache by texture pointer/create per frame — `CreateVideoProcessorInputView` is lightweight), populate `D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(Some(input_view)), ..Default::default() }`, call `VideoProcessorBlt(&processor, &output_view, 0, &[stream])`, then drop the `ManuallyDrop` inner `Option<ID3D11VideoProcessorInputView>` via `ManuallyDrop::drop(&mut stream.pInputSurface)` to avoid leaking the COM ref!
- `d3d_context.CopyResource(&nv12_staging, &nv12_rt)` -> `Map(..., D3D11_MAP_READ, ...)` -> `copy_d3d11_staging_nv12(mapped.pData.cast::<u8>(), mapped.RowPitch, dst_w, dst_h)` -> `Unmap`.

### Pattern 2: `PipePixelFormat` Switching Across Capture, Pacer, and Pipe Writer
**What:** Introduce `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)] pub enum PipePixelFormat { #[default] Bgra, Nv12 }` in `src/capture/backend.rs` (or `src/utils/types.rs`).
- `RawCaptureFrame` carries `pub pixel_format: PipePixelFormat` and `pub data: Vec<u8>` (or keep `bgra` / rename to `data` with helper).
- `RecordingSessionHandle::start_with_cancel` probes `probe_nv12_video_processor_support()` once at session startup:
  - If supported: passes `PipePixelFormat::Nv12` to `NamedPipeVideoWriter` (`-pix_fmt nv12`, `out_buffer` sized for `w * h * 3 / 2`) and configures `CaptureManagerHandle` with `GpuConvertTarget { width: pipe_w, height: pipe_h, format: PipePixelFormat::Nv12 }`.
  - Note on `pipe_w` / `pipe_h`: When GPU scaling is active, `pipe_w = out_w` and `pipe_h = out_h`! That way `VideoProcessorBlt` performs the resize on GPU AND `presets.rs` skips `-vf scale=...` when `out_w == pipe_w && out_h == pipe_h`.
  - If `probe_nv12_video_processor_support()` returns `false`: `RecordingSessionHandle` uses `PipePixelFormat::Bgra` (`-pix_fmt bgra`) with zero regression to the existing path (`D-02`).

### Pattern 3: Soak & Memory Verification (`tests/soak_endurance.rs`)
**What:** Two-tier integration test using `GetProcessMemoryInfo` (`Win32_System_ProcessStatus`):
1. **Fast CI soak (`soak_fast_multi_stream_bounded_memory_and_av_sync`):** Runs in normal `cargo test` (~5–8 seconds, e.g. 300 frames at 60 FPS = 5s) with `PipePixelFormat::Nv12` (or `Bgra` fallback) + dual-stream audio (`AudioOutputMode::Combined`) + simulated audio buffer underrun/silence synthesis (`QpcAudioPacer`), measuring `WorkingSetSize` and `PrivateUsage` at warmup (t=1s) vs end (t=5s) and verifying:
   - `PrivateUsage` growth after warmup is bounded (`<= 32 MiB`)
   - `dropped_frames` stays bounded / `BoundedPipeQueue` never grows past capacity
   - `ffprobe` verifies valid MP4/MKV output and `|video_duration - audio_duration| < 0.050` (`<50 ms` A/V drift)
   - `recover_partial_recording` recovers a simulated crashed `.part.mkv` file.
2. **Full 30+ minute soak (`#[ignore] soak_30_min_endurance`):** Configurable via `UR_SOAK_DURATION_SECS` (default `1800`), sampling `PROCESS_MEMORY_COUNTERS_EX` every 10s, asserting flat slope after warmup and `<50 ms` A/V drift via `ffprobe`.

### Anti-Patterns to Avoid
- **Leaking `D3D11_VIDEO_PROCESSOR_STREAM::pInputSurface`:** Because `pInputSurface` is `core::mem::ManuallyDrop<Option<ID3D11VideoProcessorInputView>>` (`[VERIFIED: windows-0.62.2 Direct3D11/mod.rs:5149]`), failing to call `ManuallyDrop::drop(&mut stream.pInputSurface)` after `VideoProcessorBlt` leaks a COM reference every frame, causing unbounded VRAM/RAM growth in 30-minute soaks!
- **Assuming `ID3D11VideoProcessorInputView` / `OutputView` work without `D3D11_BIND_RENDER_TARGET`:** Output NV12 texture MUST be `D3D11_USAGE_DEFAULT` with `D3D11_BIND_RENDER_TARGET` (`[VERIFIED: windows-0.62.2 Direct3D11/mod.rs:435]`).
- **Passing odd dimensions to `DXGI_FORMAT_NV12`:** `CreateTexture2D` with `DXGI_FORMAT_NV12` fails (`E_INVALIDARG`) if `Width` or `Height` is odd. Always pass `ensure_even_dimension(w)` / `ensure_even_dimension(h)`.
- **Using `BitBlt` or software fallback that aborts the active pipe:** If `VideoProcessorBlt` fails mid-recording when FFmpeg was started with `-pix_fmt nv12`, never switch pipe format mid-stream (FFmpeg cannot change rawvideo pixel format mid-pipe); instead convert that frame on CPU via `bgra_to_nv12_bt709`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Windows `.ico` / version / manifest resource compilation | Custom `.rc` parser or manual `rc.exe` invocation | `winresource = "0.1.31"` in `build.rs` | Handles MSVC `rc.exe` discovery, manifest embedding, and version/icon resource tables cleanly. |
| Process RSS / Private Bytes measurement | Parsing `tasklist.exe` stdout | `GetProcessMemoryInfo` + `PROCESS_MEMORY_COUNTERS_EX` (`Win32_System_ProcessStatus`) | Direct Win32 PSAPI struct with zero subprocess overhead. |
| GPU BGRA→NV12 color conversion & scaling | Custom HLSL compute shader pipeline | `ID3D11VideoDevice` / `ID3D11VideoContext::VideoProcessorBlt` | Driver-native fixed-function/shader video processor with hardware BT.709 matrix and NV12 output support. |
| Portable ZIP archiving | Custom zip crate in build script | PowerShell `Compress-Archive` in `packaging/build-portable.ps1` | Built into Windows PowerShell with zero extra dependencies. |

## Common Pitfalls

### Pitfall 1: `NV12` Staging `RowPitch` & UV Plane Offset
**What goes wrong:** Assuming `NV12` staging memory is tightly packed `w * h * 3 / 2` bytes or that `UV` starts at `w * h`.
**Why it happens:** D3D11 staging textures align `RowPitch` to GPU alignment (often 64, 128, or 256 bytes). The `Y` plane has `h` rows of `row_pitch` bytes, and the `UV` plane starts at byte offset `h * row_pitch` with `h / 2` rows of `row_pitch` bytes.
**How to avoid:** Write `copy_d3d11_staging_nv12(data, row_pitch, width, height)` with checked arithmetic, copying `width` bytes per row for `0..height` (Y) and `0..(height / 2)` (UV starting at `height * row_pitch`), unit-tested with padded `row_pitch > width`.

### Pitfall 2: `D3D11_VIDEO_PROCESSOR_STREAM` COM Reference Leak
**What goes wrong:** Memory/VRAM climbs steadily during 1080p60 recording.
**Why it happens:** `pInputSurface` in `D3D11_VIDEO_PROCESSOR_STREAM` is `ManuallyDrop<Option<ID3D11VideoProcessorInputView>>`; Rust does not drop `ManuallyDrop` automatically.
**How to avoid:** Explicitly call `unsafe { ManuallyDrop::drop(&mut stream.pInputSurface); }` immediately after `VideoProcessorBlt` (even on error!).

### Pitfall 3: `CaptureManagerHandle` Freshness & Preview when `NV12` is Active
**What goes wrong:** `FrameFreshnessMonitor::on_frame` or `downscale_bgra_to_rgba` expects BGRA (`w * h * 4`), panicking or misreporting black frames if fed NV12 (`w * h * 3 / 2`).
**Why it happens:** `RawCaptureFrame` previously assumed `bgra: Vec<u8>`.
**How to avoid:** Add `analyze_nv12_frame(nv12, w, h)` in `frame_monitor.rs` (sampling the Y plane directly!) and `downscale_nv12_to_rgba(nv12, w, h, max_w, max_h)` in `preview.rs`, dispatching cleanly on `frame.pixel_format`.

### Pitfall 4: `ffmpeg-licensing.md` & GPLv3 Compliance
**What goes wrong:** Distributing `Gyan.dev` `ffmpeg.exe` (`GPL v3`) without license text and source offer.
**Why it happens:** `bin/ffmpeg.exe` is statically linked with `libx264`/`libx265` (`[VERIFIED: bin/licenses/ffmpeg-README.txt:5-7]`).
**How to avoid:** Bundle `bin/licenses/ffmpeg-LICENSE.txt`, `bin/licenses/ffmpeg-README.txt`, and `docs/ffmpeg-licensing.md` (citing commit `946fcce07b` from `ffmpeg-README.txt:7`) in both portable `.zip` and Inno Setup installer.

## Code Examples

### 1. Verified `windows 0.62.2` D3D11 Video Processor Types & Signatures
```rust
// Source: C:\Users\Admin\.cargo\registry\src\...\windows-0.62.2\src\Windows\Win32\Graphics\Direct3D11\mod.rs
// Verified verbatim:
// - ID3D11VideoDevice::CreateVideoProcessorEnumerator(&self, pdesc: *const D3D11_VIDEO_PROCESSOR_CONTENT_DESC) -> Result<ID3D11VideoProcessorEnumerator> (line 14428)
// - ID3D11VideoDevice::CreateVideoProcessor(&self, penum, rateconversionindex: u32) -> Result<ID3D11VideoProcessor> (line 14392)
// - ID3D11VideoDevice::CreateVideoProcessorInputView(&self, presource, penum, pdesc, ppvpiview) -> Result<()> (line 14413)
// - ID3D11VideoDevice::CreateVideoProcessorOutputView(&self, presource, penum, pdesc, ppvpoview) -> Result<()> (line 14420)
// - ID3D11VideoContext::VideoProcessorBlt(&self, pvideoprocessor, pview, outputframe: u32, pstreams: &[D3D11_VIDEO_PROCESSOR_STREAM]) -> Result<()> (line 13149)
// - ID3D11VideoContext1::VideoProcessorSetOutputColorSpace1(&self, pvideoprocessor, colorspace: DXGI_COLOR_SPACE_TYPE) (line 13832)
// - ID3D11VideoContext1::VideoProcessorSetStreamColorSpace1(&self, pvideoprocessor, streamindex: u32, colorspace: DXGI_COLOR_SPACE_TYPE) (line 13866)
// - DXGI_FORMAT_NV12 (Dxgi/Common/mod.rs:90), DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 (line 14), DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709 (line 32)
```

### 2. Verified `windows 0.62.2` Process Memory Query (`tests/soak_endurance.rs`)
```rust
// Source: windows-0.62.2/src/Windows/Win32/System/ProcessStatus/mod.rs:107, 335-347
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::GetCurrentProcess;

fn current_process_memory_bytes() -> (usize, usize) {
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
            pmc.cb,
        )
        .expect("GetProcessMemoryInfo");
    }
    (pmc.WorkingSetSize, pmc.PrivateUsage)
}
```

### 3. `build.rs` with `winresource = "0.1.31"`
```rust
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set_manifest_file("assets/app.manifest");
        res.set("FileDescription", "Universal Recorder");
        res.set("ProductName", "Universal Recorder");
        res.compile().expect("Failed to compile Windows resources");
    }
}
```

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| `rustc` / `cargo` | Build & tests | ✓ | `1.100.0` (`[VERIFIED: CLI]`) | — |
| `bin/ffmpeg.exe` | Recording & soak tests | ✓ | `9.0.2-essentials_build-www.gyan.dev` | — |
| `bin/ffprobe.exe` | A/V drift & media probing | ✓ | `9.0.2-essentials_build-www.gyan.dev` | — |
| `ISCC.exe` (Inno Setup 6) | `.exe` installer build | ✗ | — | `packaging/build-portable.ps1` builds `.zip` and treats `ISCC.exe` as optional |

**Missing dependencies with no fallback:** None.
**Missing dependencies with fallback:** `ISCC.exe` is not installed on this workstation; `packaging/UniversalRecorder.iss` is authored and syntax-checked for structural correctness while `packaging/build-portable.ps1` runs end-to-end and optionally invokes `ISCC.exe` if found.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | `cargo test` (`rustc 1.100.0`) |
| Config file | `Cargo.toml` |
| Quick run command | `cargo test --lib` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| `REC-05` | `copy_d3d11_staging_nv12` padded `RowPitch` + `bgra_to_nv12_bt709` + `normalize_nv12_frame` | unit | `cargo test --lib gpu_convert` | ❌ Wave 1 |
| `REC-05` | D3D11 `ID3D11VideoDevice` GPU BGRA→NV12 smoke test (or graceful unsupported skip) | unit | `cargo test --lib d3d11_video_processor` | ❌ Wave 1 |
| `REC-05` | Fast 5s 60fps NV12/BGRA + Combined audio soak, RSS delta, `<50 ms` A/V drift (`ffprobe`), crash recovery | integration | `cargo test --test soak_endurance` | ❌ Wave 2 |
| `REC-05` | Full 30+ minute soak test | integration (`#[ignore]`) | `cargo test --test soak_endurance -- --ignored` | ❌ Wave 2 |
| `FND-05` | `build.rs` resource compilation + `packaging/build-portable.ps1` dry/staging check | build + script | `cargo check && powershell -ExecutionPolicy Bypass -File packaging/build-portable.ps1 -SkipBuild` | ❌ Wave 3 |

### Wave 0 Gaps
- `src/capture/gpu_convert.rs` (unit tests for NV12 staging copy, CPU fallback, and D3D11 Video Processor probe/convert)
- `tests/soak_endurance.rs` (fast CI soak + `#[ignore]` 30-min soak)
- `assets/icon.ico`, `assets/app.manifest`, `build.rs`, `docs/ffmpeg-licensing.md`, `packaging/build-portable.ps1`, `packaging/UniversalRecorder.iss`

## Security Domain

### Applicable ASVS Categories (ASVS Level 1)
| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Offline local desktop utility; no accounts |
| V3 Session Management | no | No network sessions |
| V4 Access Control | yes | Manifest `asInvoker` UAC level; never bypass UIPI |
| V5 Input Validation | yes | Validate `RowPitch`, `width`/`height` even alignment, checked arithmetic in `copy_d3d11_staging_nv12`; discrete `Command::args` for FFmpeg (no shell interpolation) |
| V6 Cryptography | no | No custom crypto |

### Known Threat Patterns for Stack
| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Out-of-bounds read on padded D3D11 `MappedSubresource` | Tampering / DoS | Checked arithmetic on `(h - 1) * row_pitch + w` and `h * row_pitch + (h/2 - 1) * row_pitch + w` before `slice::from_raw_parts` |
| Unbounded memory / COM leak in 30-min soak | DoS | Explicit `ManuallyDrop::drop` on `pInputSurface`, bounded drop-oldest queues, verified by `GetProcessMemoryInfo` |
| Missing GPLv3 license attribution | Legal / Compliance | Bundle `bin/licenses/*` + `docs/ffmpeg-licensing.md` in all packages |

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| A1 | `D3D11_VIDEO_PROCESSOR_COLOR_SPACE` bitfield fallback value `0x14` (BT.709 limited) / `0x20` (RGB full) if `ID3D11VideoContext1` is absent | Architecture Patterns | Minor color range/matrix shift only on pre-Win10 systems; `ID3D11VideoContext1` (`VideoProcessorSetStreamColorSpace1`) is standard on Win10/11. |

## Sources

### Primary (HIGH confidence)
- Local `windows-0.62.2` crate source: `Win32/Graphics/Direct3D11/mod.rs`, `Win32/Graphics/Dxgi/Common/mod.rs`, `Win32/System/ProcessStatus/mod.rs`
- `gsd-tools` `package-legitimacy check --ecosystem crates winresource` (`verdict: OK`)
- Local repository files: `Cargo.toml`, `src/main.rs`, `src/capture/backend.rs`, `src/capture/window_capture.rs`, `src/capture/display_capture.rs`, `src/capture/mod.rs`, `src/recorder/pacer.rs`, `src/recorder/pipe_writer.rs`, `src/recorder/presets.rs`, `src/recorder/mod.rs`, `bin/licenses/ffmpeg-README.txt`, `bin/licenses/ffmpeg-LICENSE.txt`

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — `windows 0.62.2` APIs and `winresource 0.1.31` verified directly.
- Architecture: HIGH — Existing capture/pacer/pipe_writer seams inspected end-to-end.
- Pitfalls: HIGH — `ManuallyDrop` COM ref leak, NV12 `RowPitch` UV offset, and `PreviewSlot` dispatch verified in source.

**Research date:** 2026-11-26
**Valid until:** 2026-12-26
