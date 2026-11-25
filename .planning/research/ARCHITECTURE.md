# Architecture Research

**Domain:** Native Windows x64 desktop screen/window recorder, multi-stream audio capture, and FFmpeg-backed target-size compressor (Rust + `egui`/`eframe`)
**Researched:** 2026-11-25
**Confidence:** HIGH (overall architecture & FFmpeg/pipe mechanics verified against Windows SDK/Microsoft Learn patterns and local `ffmpeg 9.0.2`; MEDIUM on per-app minimized-window WGC/PrintWindow rendering retention until PoC testing)

---

## Standard Architecture

### System Overview

Universal Recorder separates its **immediate-mode presentation layer** (`egui`/`eframe` on the STA UI thread) from **dedicated OS media threads** (MTA COM/WinRT capture, MMCSS WASAPI audio, frame pacing, pipe writers) and **isolated media subprocesses** (`ffmpeg.exe`, `ffprobe.exe`) using bounded channels and non-blocking snapshots.

```
┌───────────────────────────────────────────────────────────────────────────┐
│                    Presentation Layer (Main Thread / STA)                 │
│  eframe::App (app.rs) ──► ui/ (Dashboard, Sources, Audio, Recording,      │
│                                Compression, History, Settings)            │
│    ▲  try_recv() Snapshots / Latest-Slot Preview / ctx.request_repaint()  │
│    │  try_send() UiCommand (Start/Stop/Pause/Source/Audio/Compress)       │
├────┴──────────────────────────────────────────────────────────────────────┤
│                 Coordinator & Job Layer (Background Threads)              │
│  ┌──────────────────────────┐        ┌──────────────────────────────────┐ │
│  │ recorder/ (State Machine │        │ compression/ (Job Runner)        │ │
│  │  Idle..Recovering)       │        │  FFprobe -> Budget -> Pass 1/2   │ │
│  └──┬──────────┬─────────┬──┘        └────────────────┬─────────────────┘ │
│     │          │         │                            │                   │
├─────┼──────────┼─────────┼────────────────────────────┼───────────────────┤
│     ▼          ▼         ▼                            ▼                   │
│  capture/   audio/    encoder/ (PipeServer + Managed Subprocesses)        │
│  ┌──────┐  ┌──────┐  ┌─────────────────────────────────────────────────┐  │
│  │ WGC  │  │WASAPI│  │ Named Pipe Writers (1 dedicated OS thread/pipe) │  │
│  │ DXGI │  │Loopbk│  │  \\.\pipe\uv_vid_<id>  (rawvideo BGRA/NV12)     │  │
│  │ PrtW │  │ Mic  │  │  \\.\pipe\uv_sys_<id>  (pcm_f32le / s16le)      │  │
│  └──┬───┘  └──┬───┘  │  \\.\pipe\uv_mic_<id>  (pcm_f32le / s16le)      │  │
│     │         │      └───────────────────────┬─────────────────────────┘  │
│     │         │                              ▼                            │
│     └─────────┴─────► Bounded Queues ──► ffmpeg.exe / ffprobe.exe         │
├───────────────────────────────────────────────────────────────────────────┤
│                        Persistence & Telemetry Layer                      │
│  storage/ (settings.json, history.json/SQLite, disk checks, safe paths)   │
│  utils/   (AppError, tracing file logs, QPC clock, shutdown tokens)       │
└───────────────────────────────────────────────────────────────────────────┘
```

### Component Responsibilities

| Component | Responsibility | Typical Implementation |
|-----------|----------------|------------------------|
| **`main.rs` / `app.rs`** | Process bootstrap, single-instance/panic hooks, runtime wiring, `eframe::App` shell | Spawns coordinator/compression threads, passes `egui::Context` for `request_repaint()`, owns UI command sender & snapshot receivers |
| **`ui/`** | Pure immediate-mode views (Dashboard, Sources, Audio, Recording, Compression, History, Settings) | Reads immutable `AppSnapshot` + `PreviewSlot`; emits `UiCommand`; **never** imports `windows` capture/WASAPI APIs or spawns processes |
| **`capture/`** | Window/display enumeration, WGC/DXGI/PrintWindow capture backends, minimized probing, freshness monitoring | Dedicated MTA worker thread(s), `CaptureBackend` trait, `DWMWA_CLOAKED` + `IsIconic` filtering, QPC timestamps + frame hash/diff detector |
| **`audio/`** | WASAPI endpoint enumeration, system loopback + mic capture, silence generation, live meters, device hot-unplug | Dedicated MTA + MMCSS (`Pro Audio`) threads, `IAudioCaptureClient::GetBuffer` with `AUDCLNT_BUFFERFLAGS_SILENT` handling, atomic RMS/peak meters |
| **`recorder/`** | Recording lifecycle state machine, shared QPC synchronization, CFR frame pacing, queue policing, crash recovery | Owns active capture/audio sessions, `TimestampManager`, bounded `crossbeam` queues, triggers graceful EOF shutdown and MKV salvage |
| **`encoder/`** | Bundled `ffmpeg.exe`/`ffprobe.exe` discovery, capability probing, argument validation, named pipe servers, progress parsing | Spawns `std::process::Command` (`CREATE_NO_WINDOW`), 1 writer thread per `CreateNamedPipeW`, reads `-progress pipe:1` & stderr |
| **`compression/`** | Target-size bitrate budgeting, feasibility checks, 1-pass/2-pass/HW-multipass job orchestration, output size validation | Inspects source via `ffprobe`, computes $V = \frac{8(S-O)}{T} - A$ with safety margin, dispatches encoder passes, verifies actual bytes |
| **`storage/`** | App config (`settings.json`), recording history metadata, safe non-overwriting file naming, temp/log path resolution, free-space guard | `serde_json` atomic write (write `.tmp` + rename), optional SQLite migration path for large histories, Win32 `GetDiskFreeSpaceExW` |
| **`utils/`** | Shared error types, structured file logging, monotonic QPC clock utilities, cancellation tokens, safe `WindowId` newtypes | `thiserror`/`anyhow`, `tracing-subscriber` rolling file appender, `QueryPerformanceCounter` 100ns HNS conversions |

---

## Recommended Project Structure

Aligns with `prd.txt` Section 11 while enforcing a **strict acyclic dependency DAG** across modules:

```
universal-recorder/
├── Cargo.toml
├── Cargo.lock
├── build.rs                      # Windows manifest (DPI awareness, app icon, resource embedding)
├── bin/
│   ├── ffmpeg.exe                # Bundled standalone FFmpeg binary
│   ├── ffprobe.exe               # Bundled standalone FFprobe binary
│   └── licenses/                 # FFmpeg LGPL/GPL & third-party notices
├── assets/
│   ├── icons/
│   └── fonts/
├── src/
│   ├── main.rs                   # Entry point, logging init, eframe launch
│   ├── app.rs                    # Root eframe::App shell, command dispatch, repaint bridge
│   ├── utils/
│   │   ├── mod.rs
│   │   ├── clock.rs              # Shared QPC monotonic clock (100ns HNS & ticks)
│   │   ├── errors.rs             # Typed domain errors (CaptureError, EncoderError, etc.)
│   │   ├── logging.rs            # tracing + non-blocking rolling file appender
│   │   └── types.rs              # Send/Sync WindowId(isize), CaptureStatus, CancelToken
│   ├── storage/
│   │   ├── mod.rs
│   │   ├── config.rs             # Serde settings.json load/save (atomic temp-rename)
│   │   ├── history.rs            # Recording metadata store (JSON initial, SQLite-ready trait)
│   │   └── paths.rs              # Executable-relative bin/ resolution, safe unique filenames, disk space
│   ├── encoder/
│   │   ├── mod.rs
│   │   ├── discovery.rs          # Startup ffmpeg/ffprobe verification, version & HW encoder check
│   │   ├── ffmpeg.rs             # Safe ArgBuilder, CREATE_NO_WINDOW spawn, graceful EOF/kill
│   │   ├── ffprobe.rs            # JSON stream/format probing (-print_format json)
│   │   ├── codecs.rs             # MP4/MKV/WebM muxer & libx264/nvenc/qsv/amf capabilities
│   │   ├── pipe.rs               # Windows CreateNamedPipeW server + per-pipe writer threads
│   │   └── progress.rs           # -progress pipe:1 key=value parser (out_time_us, progress=end)
│   ├── capture/
│   │   ├── mod.rs
│   │   ├── backend.rs            # CaptureBackend trait + RawVideoFrame / PreviewFrame types
│   │   ├── enumeration.rs        # EnumWindows, DWMWA_CLOAKED, IsIconic, icon/process metadata
│   │   ├── window_capture.rs     # WGC (Direct3D11CaptureFramePool::CreateFreeThreaded)
│   │   ├── display_capture.rs    # DXGI Desktop Duplication (IDXGIOutputDuplication) + WGC fallback
│   │   ├── minimized_capture.rs  # Experimental PrintWindow(PW_RENDERFULLCONTENT) timeout probe
│   │   ├── compatibility.rs      # Compatibility matrix & status mapping (Available..Interrupted)
│   │   └── frame_monitor.rs      # QPC timestamp staleness, sampled pixel hash, black/frozen detector
│   ├── audio/
│   │   ├── mod.rs
│   │   ├── devices.rs            # WASAPI IMMDeviceEnumerator + IMMNotificationClient hotplug watch
│   │   ├── system_audio.rs       # WASAPI loopback capture + AUDCLNT_BUFFERFLAGS_SILENT filler
│   │   ├── microphone.rs         # WASAPI mic capture + mute + software gain
│   │   ├── meters.rs             # Lock-free atomic peak/RMS dBFS meters
│   │   └── synchronization.rs    # QPC-to-sample alignment, drift compensation, linear/sinc resampling
│   ├── recorder/
│   │   ├── mod.rs
│   │   ├── state.rs              # RecordingState enum (Idle..Recovering) & validated transitions
│   │   ├── session.rs            # Coordinator actor loop consuming UiCommand & worker events
│   │   ├── pipeline.rs           # Bounded video/audio queues, CFR frame pacer, preview sampler
│   │   ├── timestamps.rs         # Shared session start QPC epoch & stream offset calculation
│   │   └── recovery.rs           # Temp artifact tracking, MKV copy-remux salvage on crash
│   ├── compression/
│   │   ├── mod.rs
│   │   ├── calculator.rs         # Target-size bitrate math, overhead & margin, feasibility warnings
│   │   ├── presets.rs            # TargetSize / TargetQuality / ReducePercent / CustomBitrate
│   │   ├── validation.rs         # Pre-flight checks (audio-only, VFR, missing audio, disk space)
│   │   └── job.rs                # Async compression runner (1-pass / 2-pass / HW multipass + verify)
│   └── ui/
│       ├── mod.rs                # Navigation shell, theme tokens, keyboard shortcuts, UI DTOs
│       ├── dashboard.rs
│       ├── sources.rs
│       ├── audio.rs
│       ├── recording.rs
│       ├── compression.rs
│       ├── history.rs
│       └── settings.rs
└── tests/
    ├── capture_tests.rs
    ├── audio_tests.rs
    └── compression_tests.rs
```

### Structure Rationale & Acyclic Dependency DAG

Strict unidirectional layering prevents circular dependencies and enables isolated unit/integration tests:

```
        app.rs
       /      \
      v        v
     ui/     recorder/         compression/
      |      /   |    \         /       |
      |     v    v     v       v        |
      |  capture/ audio/  encoder/      |
      |     \       |      /   |        |
      v      v      v     v    v        v
    [shared DTOs/types]   storage/     utils/
```

- **`ui/`** sees only lightweight POD DTOs (`UiCommand`, `AppSnapshot`, `WindowEntry`, `PreviewSlot`, `AudioMetersSnapshot`, `CompressionProgress`) and `storage::config` types. Because `HWND` (`*mut c_void`) in the `windows` crate is `!Send`/`!Sync`, `utils::types::WindowId(pub isize)` serves as the cross-thread handle everywhere outside `capture/`.
- **`capture/`** and **`audio/`** never reference `encoder/` or `ui/`; they produce timestamped frames/PCM buffers into traits or bounded channels owned by `recorder/`.
- **`encoder/`** knows nothing about WGC or WASAPI; it accepts raw byte streams over `PipeServer` and manages `ffmpeg.exe`/`ffprobe.exe` subprocesses for both `recorder/` and `compression/`.

---

## Architectural Patterns

### Pattern 1: Unidirectional Actor-Channel UI Bridge (`eframe` Non-Blocking Loop)

**What:** `eframe::App::update()` runs on the main Win32 STA thread and must stay well under ~16 ms per frame. All hardware enumeration, capture, audio, recording, and compression run on background threads communicating over bounded channels and an overwrite-latest preview slot.

**When to use:** Always — `egui` is immediate-mode and sleeps until input or `ctx.request_repaint()`.

**Trade-offs:** Slight one-frame decoupling between backend state change and UI paint; eliminates UI freezes, COM apartment conflicts (`RPC_E_CHANGED_MODE`), and GPU texture leak risks.

```rust
// Shared preview slot: capacity 1 overwrite semantics (never blocks capture!)
pub struct PreviewSlot {
    latest: parking_lot::Mutex<Option<PreviewFrame>>,
    dirty: std::sync::atomic::AtomicBool,
    enabled: std::sync::atomic::AtomicBool,
}

impl PreviewSlot {
    pub fn publish(&self, frame: PreviewFrame, egui_ctx: &egui::Context) {
        if !self.enabled.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        *self.latest.lock() = Some(frame); // Overwrites stale preview frame
        self.dirty.store(true, std::sync::atomic::Ordering::Release);
        egui_ctx.request_repaint(); // Wakes sleeping egui event loop
    }

    pub fn take_if_dirty(&self) -> Option<PreviewFrame> {
        if self.dirty.swap(false, std::sync::atomic::Ordering::Acquire) {
            self.latest.lock().take()
        } else {
            None
        }
    }
}

// Inside eframe::App::update:
// Use texture.set(color_image, TextureOptions::LINEAR) when dimensions match;
// only call ctx.load_texture(...) on first init or dimension change.
```

---

### Pattern 2: Dedicated MTA Capture Worker + Honest Minimized-Window Compatibility Pipeline

**What:** Run WGC (`Direct3D11CaptureFramePool::CreateFreeThreaded`) and DXGI Desktop Duplication on dedicated OS threads initialized as COM **MTA** (`RoInitialize(RO_INIT_MULTITHREADED)`), separate from `eframe`'s STA thread and never inside a `tokio` work-stealing thread pool. Pair capture with an explicit **Frame Freshness Monitor** and an isolated **Minimized-Window Fallback Probe**.

**When to use:** All window and display capture sessions.

**Trade-offs:** Dedicated OS threads hold an explicit `ID3D11Device` (with `ID3D10Multithread::SetMultithreadProtected(true)`) and D3D11 staging textures, guaranteeing deterministic COM teardown order (drop WinRT/D3D interfaces *before* `CoUninitialize`/`RoUninitialize` via an RAII guard).

**Critical Windows Realities Researched:**
1. **`CreateFreeThreaded` vs `Create`:** Standard `Direct3D11CaptureFramePool::Create` binds callbacks to a WinRT `DispatcherQueue` message pump and deadlocks without one; `CreateFreeThreaded` delivers frames on a system worker thread.
2. **Window Enumeration Pitfall (`DWMWA_CLOAKED`):** UWP background apps and windows on other virtual desktops return `IsWindowVisible() == TRUE` even when invisible. Enumeration must check `DwmGetWindowAttribute(DWMWA_CLOAKED)` — distinguishing `DWM_CLOAKED_APP` (invisible background app -> filter out) from `DWM_CLOAKED_SHELL` when `IsIconic(hwnd)` is true (minimized UWP window -> keep visible in source list and mark `Minimized`). Use `GetWindowPlacement` (`rcNormalPosition`) to read logical dimensions when minimized.
3. **Minimized Window Capture Reality:** Windows OS and Chromium/Electron/GPU-accelerated apps frequently pause or throttle rendering when minimized (`IsIconic`), causing WGC `FrameArrived` to stop firing or yield identical pixels. `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT)` can force some Win32/GDI apps to paint off-screen, but fails/returns black for many GPU apps and can block if the target window's message loop is hung.
4. **Therefore:** Run `PrintWindow` probes on a **separate timeout-guarded worker** (e.g., 250 ms budget — if `PrintWindow` hangs, abandon/mark `Limited` or `Unsupported` rather than wedging the capture loop), and never use `BitBlt` for minimized capture.
5. **Freshness Monitor (`frame_monitor.rs`):** Continuously track:
   - `last_frame_arrival_qpc` (WGC `SystemRelativeTime` / QPC arrival)
   - Fast sampled pixel checksum (e.g., 64x64 strided sample XXHash/FNV-1a + average luma check)
   - State mapping:
     - New frame arrives & hash changes → `Active`
     - `IsIconic(hwnd)` & WGC stops or hash unchanged for $> T_{\text{frozen}}$ (e.g. 1.5s) while fallback yields black/identical → `Frozen` (surface "Restore window to resume capture" warning)
     - Partial/throttled FPS or fallback-only low cadence → `Limited`
     - `GraphicsCaptureItem::Closed` or `IsWindow(hwnd) == false` → `Interrupted`
     - DRM/elevated UIPI failure (`E_ACCESSDENIED`) or init error → `Unsupported`
     - DXGI `AcquireNextFrame` returns `DXGI_ERROR_ACCESS_LOST` (UAC prompt, mode switch, exclusive fullscreen) → emit `Limited`/`Interrupted`, release `IDXGIOutputDuplication`, retry `DuplicateOutput` with backoff.

---

### Pattern 3: Shared QPC Monotonic Clock, CFR Pacer, and Deterministic Audio Alignment

**What:** Synchronize WGC video frames, DXGI display frames, WASAPI loopback audio, and WASAPI microphone audio against a single **Windows QueryPerformanceCounter (QPC)** epoch converted to 100-nanosecond units (HNS).

**Why this works cleanly on Windows:**
- WGC `Direct3D11CaptureFrame::SystemRelativeTime()` returns a WinRT `TimeSpan` in **100ns QPC units**.
- WASAPI `IAudioCaptureClient::GetBuffer(..., &pu64QPCPosition)` returns the hardware sampling instant already converted to **100ns QPC units** (valid whenever `AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR` is unset).
- Calling `QueryPerformanceCounter()` converted via `raw_qpc * 10_000_000 / qpc_freq` yields the exact same timeline!

**Pipeline Rules:**
1. **Bounded Frame Queue (Drop-Oldest / Overwrite):** Video frames carry `(frame_qpc_hns, width, height, pixel_data)` inside a bounded `crossbeam_channel` / `ArrayQueue` (capacity configurable, default `5`). If the encoder/pipe falls behind, drop/evict the oldest frame and increment `dropped_frames` metric — memory stays strictly bounded ($O(\text{queue\_limit})$).
2. **CFR Pacer for FFmpeg v1 (`prd.txt` §14.3):** Because WGC only emits frames when the window visually updates (which drops to 0 FPS on static UI or spikes at 120+ FPS during scrolling), the `recorder::pipeline` pacer ticks at the configured output FPS (e.g., 30 FPS = 33.333 ms intervals on the QPC timeline):
   - Holds the latest frame in `last_frame`
   - Writes exactly 1 frame per tick into the video pipe (duplicating `last_frame` if no new WGC frame arrived; skipping intermediate frames if WGC produced >1 frame in that interval).
   - *Result:* FFmpeg sees a rock-solid constant-frame-rate `-f rawvideo -r <fps>` stream whose wall-clock progress matches the audio pipes 1:1 without VFR timestamp drift!
3. **WASAPI `AUDCLNT_BUFFERFLAGS_SILENT` & Drift Prevention:** When no system sound plays, WASAPI loopback sets `AUDCLNT_BUFFERFLAGS_SILENT` with uninitialized `ppData`. **Never drop silent packets.** Always emit `num_frames` of exact zeros (`0.0f32`) for the packet duration so stream sample count advances continuously with QPC. Check initial `qpc_position - session_start_qpc` on the first audio packet to pad leading silence if audio starts slightly after video (or trim leading samples if earlier), and insert/drop micro-chunks or resample (`rubato`) only if hardware clock skew exceeds a threshold (e.g., >10 ms drift).

---

### Pattern 4: Deadlock-Free Multi-Pipe FFmpeg Feeder & Crash-Safe Finalization

**What:** Feed raw video (`bgra` initially, `nv12` in optimization phase) and up to 2 raw PCM audio streams (`f32le` or `s16le`) into a single `ffmpeg.exe` subprocess using Windows Named Pipes (`\\.\pipe\uv_<pid>_<session>_<stream>`), with **one dedicated OS writer thread per named pipe**.

**Why multi-thread per pipe is mandatory (not optional):**
FFmpeg opens `-i` inputs sequentially and its internal demuxer/interleaver may stall reading pipe A while waiting for pipe B's buffer. Writing to 2–3 pipes from one thread causes classic circular-wait deadlocks.

**Deadlock-Prevention Protocol:**
1. Create uniquely named inbound-for-FFmpeg (`PIPE_ACCESS_OUTBOUND` from server view, `PIPE_TYPE_BYTE | PIPE_WAIT`) pipes via `CreateNamedPipeW` with generous kernel buffers (e.g., 4–8 MB for video pipe, 512 KB for audio pipes).
2. Spawn 1 dedicated writer thread per pipe (`video_writer`, `sys_audio_writer`, `mic_audio_writer`). Each thread immediately calls `ConnectNamedPipe()` *before* or concurrently with spawning `ffmpeg.exe`.
3. Spawn `ffmpeg.exe` (`CREATE_NO_WINDOW`) with explicit format flags *before* every `-i` so FFmpeg does not stall probing raw pipes:
   - Video: `-thread_queue_size 64 -f rawvideo -pix_fmt bgra -video_size WxH -framerate FPS -i \\.\pipe\uv_vid_...`
   - System Audio (if active): `-thread_queue_size 512 -f f32le -ar 48000 -ac 2 -i \\.\pipe\uv_sys_...`
   - Mic Audio (if active): `-thread_queue_size 512 -f f32le -ar 48000 -ac 1 -i \\.\pipe\uv_mic_...`
   - Audio routing (`prd.txt` §4.4):
     - *Combined:* `-filter_complex "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=0[aout]" -map 0:v -map "[aout]"`
     - *Separate tracks:* `-map 0:v -map 1:a -map 2:a` (MP4/MKV multi-audio-stream)
     - *System only / Mic only / None:* map accordingly (`-an` for None).
   - Progress & diagnostics: `-progress pipe:1 -nostats` (stdout reader thread) + piped `stderr` reader thread (bounded ring log for crash diagnostics!).
4. **Graceful Stop via Pipe EOF (NOT `stdin 'q'`):**
   - Stop pacer & audio pumps cleanly so all streams finish near the same stop QPC timestamp.
   - Flush and **close all pipe write handles** (`Drop` / `DisconnectNamedPipe` + `CloseHandle`), delivering clean EOF to every FFmpeg input.
   - Wait (with bounded timeout, e.g. 15s) for `ffmpeg.exe` to drain internal encoder lookahead frames and write the container trailer (`moov` atom / MKV Cues). Only send `'q'` or terminate on timeout!
5. **Container Crash Resilience:**
   - **MKV:** Writes incremental Clusters natively; if FFmpeg crashes or power drops, `recorder::recovery` runs `ffmpeg -err_detect ignore_err -i broken.mkv -c copy recovered.mkv`.
   - **MP4:** Standard MP4 writes `moov` only at EOF. To prevent total loss on crash (`prd.txt` §12), either:
     - *(Recommended)* Record to fragmented MP4 (`-movflags +frag_keyframe+empty_moov+default_base_moof`) during capture — or record to `.mkv` in `temp/` and fast-remux (`-c copy -movflags +faststart`) to `.mp4` on `Finalizing` when the user picks MP4 (for codecs compatible with both, H.264/H.265 + AAC). Wait: remuxing `.mkv` -> `.mp4` after recording takes <1 second for gigabyte files via `-c copy` and guarantees crash recoverability even when the user chose MP4! *(Flagged trade-off: requires ~output-size temporary disk space during remux, so verify disk space first or use `frag_keyframe+empty_moov+faststart` directly when disk space is tight).*

---

### Pattern 5: Encoder-Aware Target-Size Compression Engine

**What:** `compression/` inspects the input file via `ffprobe`, computes exact bitrate budgets, picks an encoder strategy tailored to whether hardware or software encoding is used, and validates the final byte count.

**Critical Encoder Reality (Verified locally on `ffmpeg 9.0.2`):**
Not all encoders support FFmpeg's 2-pass stats files (`-pass 1` / `-pass 2`):
- **Software encoders (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`):** Support true 2-pass `-pass 1 -f null NUL` + `-pass 2` with `-passlogfile <temp_dir/passlog>` — highest target-size accuracy.
- **`h264_nvenc` / `hevc_nvenc`:** Do **not** use `-pass 1`/`-pass 2` files; use single-invocation `-rc vbr -b:v <V> -maxrate <1.2*V> -bufsize <2*V> -multipass fullres` (or `qres`).
- **`h264_qsv` / `hevc_qsv`:** Do **not** support `-passlogfile`; use `-look_ahead 1 -look_ahead_depth 40 -b:v <V>` (or CBR/VBR bitrate constraints).
- **`h264_amf` / `hevc_amf`:** Do **not** support `-passlogfile`; use `-rc vbr_peak` or `-rc cbr -b:v <V> -preanalysis true`.

**Design Decision:** In `Target size` or `Reduce by percentage` mode where strict size compliance matters, default to **2-pass software encoding** (`libx264`/`libx265`) OR clearly expose "Fast Hardware Estimate (NVENC multipass / QSV / AMF)" with an automatic safety margin (default 2–3% container overhead + configurable safety buffer, falling back to `libx264` 2-pass if hardware output overshoots or hardware init fails).

---

## Data Flow

### 1. Control & UI State Flow

```
User Click / Shortcut (UI Thread - STA)
   │
   ▼
ui/* ──(try_send UiCommand)──► recorder::session (Coordinator Thread)
                                   │
   ┌───────────────────────────────┴───────────────────────────────┐
   ▼                                                               ▼
State Machine Transition                                  Background Workers
(Idle -> Initializing -> Recording                        (Capture / Audio /
 -> Paused -> Stopping -> Finalizing                       Encoder / Recovery)
 -> Completed / Failed / Recovering)                               │
   │                                                               │
   └──(Update shared AppSnapshot + PreviewSlot + ctx.request_repaint)◄──┘
   │
   ▼
eframe::App::update() reads latest AppSnapshot & PreviewSlot (non-blocking)
```

### 2. Real-Time Media Pipeline (Frames, Timestamps, PCM, Queues, Pipes)

```
 [WGC CreateFreeThreaded / DXGI]          [WASAPI Loopback]         [WASAPI Mic]
  Texture2D + SystemRelativeTime (HNS)     Packet + QPC (HNS)        Packet + QPC (HNS)
               │                            │  (SILENT -> zeros)      │ (Gain/Mute)
               ▼                            ▼                         ▼
   Staging Readback (BGRA->CPU)       Bounded Audio Ring        Bounded Audio Ring
   + FrameMonitor (Hash/Frozen)        (SamplePos + QPC)         (SamplePos + QPC)
               │                            │                         │
      ┌────────┴────────┐                   │                         │
      ▼ (if enabled)    ▼                   │                         │
 PreviewSlot(cap=1)  Bounded Video Queue    │                         │
 (Downscaled <=540p,  (cap=5, drop-oldest)  │                         │
  overwrite latest)     │                   │                         │
      │                 ▼                   │                         │
      ▼           CFR Frame Pacer           │                         │
  egui Texture    (QPC Tick @ FPS)          │                         │
                        │                   │                         │
                        ▼                   ▼                         ▼
                [PipeWriter: Video]  [PipeWriter: Sys]        [PipeWriter: Mic]
                (Dedicated OS Thrd)  (Dedicated OS Thrd)      (Dedicated OS Thrd)
                        │                   │                         │
                        └─────────┬─────────┴─────────┬───────────────┘
                                  ▼                   ▼
                         \\.\pipe\uv_vid_*   \\.\pipe\uv_sys_* / _mic_*
                                  │                   │
                                  └─────────► ffmpeg.exe ◄─────────────┘
                                              │        │
                                  -progress pipe:1   stderr
                                              │        │
                                              ▼        ▼
                                    ProgressParser -> AppSnapshot + Logs
```

### 3. Target-Size Compression Data Flow

```
Recording File (MP4/MKV)
   │
   ▼
encoder::ffprobe ──► MediaInfo { duration_s, streams[], bitrate, size_bytes }
   │
   ▼
compression::calculator
   ├─ Reserve overhead O (e.g. 2% container + safety margin)
   ├─ V = (8 * (S - O) / T) - A
   └─ Check min_feasible_bitrate / audio-only / missing-audio / disk-space
   │
   ▼ (User confirms -> CompressionJob spawned)
compression::job ──► encoder::ffmpeg
   ├─ Software 2-Pass: Pass 1 (-pass 1 -an -f null NUL) -> Pass 2 (-pass 2 + audio + -movflags +faststart)
   └─ Hardware Path:   Single-pass multipass/lookahead/VBR (-multipass fullres / etc.)
   │
   ├─ (-progress pipe:1 -> ProgressSnapshot -> ctx.request_repaint())
   ▼
Post-Encode Validation (stat output bytes vs S, ffprobe verify streams)
   │
   ▼
storage::history (Insert/Link compressed derivative; NEVER delete/overwrite original)
```

### Key Data Flows & Synchronization Specifics

1. **Pausing (`Paused` state):** When paused, capture and audio threads may stay alive for preview/meters, while `pipeline` **halts writing to pipes** and accumulates `paused_duration_hns` so resuming shifts the effective `session_start_qpc` forward cleanly without timeline jumps or audio/video desync!
2. **Video Pixel Format Path:** Start with `B8G8R8A8` (`-pix_fmt bgra`) staging readback to get end-to-end recording working reliably in early phases; optimize later inside `capture/` + `pipeline` via `ID3D11VideoProcessor` GPU BGRA→NV12 conversion (cutting pipe throughput from ~249 MB/s to ~93 MB/s at 1080p30).
3. **Preview Scaling:** Downscale preview frames inside the capture/sampler thread (CPU nearest/bilinear or GPU `VideoProcessorBlt` to max ~960×540) *before* copying into `PreviewSlot`, and throttle preview updates to ≤30 Hz even if recording at 60 Hz.

---

## Scaling Considerations (Desktop Session & Resource Scaling)

This is a local single-user Windows desktop application; "scaling" means **resolution/FPS load, long session duration (30+ min), and hardware capability tiers** rather than multi-tenant servers:

| Workload Tier | Architecture Adjustments |
|---------------|--------------------------|
| **720p–1080p @ 30 FPS (Modest PC)** | Software `libx264` (`veryfast`) or HW encoder, preview downscaled to 480p, `frame_queue_limit = 5`, raw BGRA pipe (~249 MB/s) works comfortably |
| **1080p–1440p @ 60 FPS** | Enable HW encoding (`NVENC`/`QSV`/`AMF`) when probed, move BGRA→NV12 conversion to GPU `ID3D11VideoProcessor` (cuts memory/pipe bandwidth 2.67×), allow disabling live preview during recording |
| **4K @ 60 FPS / Long Sessions (30–120+ min)** | GPU NV12 readback + HW encoder mandatory to avoid CPU saturation; pre-allocated reusable frame buffer pool (zero per-frame `Vec::new()` churn); periodic disk-space watcher (`GetDiskFreeSpaceExW`) pauses/stops safely before disk fills; SQLite history if >1,000 recordings |

### Performance Priorities (What Breaks First)

1. **First bottleneck — Staging Readback & Per-Frame Heap Allocation:** Allocating a fresh `Vec<u8>` (~8 MB for 1080p BGRA, ~33 MB for 4K BGRA) 30–60 times/second thrashes the allocator and stalls capture. **Fix:** Pre-allocate a fixed pool of `frame_queue_limit + 2` reusable `FrameBuffer` structs recycled via a return channel (`buffer_return_tx`) from the video pipe writer back to the capture thread.
2. **Second bottleneck — Pipe / Disk Backpressure Stalling Capture:** If disk I/O or `libx264` momentarily stalls, blocking the capture thread freezes preview and accumulates WGC frames. **Fix:** Bounded queue with drop-oldest eviction keeps capture non-blocking and bounds peak RAM to ~50–100 MB.
3. **Third bottleneck — Unhandled Minimized/Sleep States Causing Audio-Only Drift:** If video freezes while audio continues, a naive wall-clock approach creates desync on resume. **Fix:** CFR pacer repeats `last_frame` on QPC ticks while flagging `CaptureStatus::Frozen` honestly in the UI.

---

## Anti-Patterns

### Anti-Pattern 1: Calling WGC, DXGI, or WASAPI on the `eframe` UI Thread
**What people do:** Initialize `GraphicsCaptureItem`, call `TryGetNextFrame()`, or enumerate WASAPI devices inside `eframe::App::update()`.
**Why it's wrong:** `winit`/`eframe` initializes the UI thread as COM **STA** (for OLE drag-and-drop and `rfd` dialogs). WinRT/WASAPI MTA calls fail with `RPC_E_CHANGED_MODE`, and synchronous frame waits freeze UI rendering.
**Do this instead:** Isolate all Windows COM/WinRT APIs on dedicated OS worker threads initialized with `COINIT_MULTITHREADED` / `RO_INIT_MULTITHREADED` and drop all COM objects before uninitializing.

### Anti-Pattern 2: Writing to Multiple FFmpeg Named Pipes from One Thread
**What people do:** Loop sequentially `video_pipe.write(...)`, then `audio_pipe.write(...)` on one recorder thread.
**Why it's wrong:** FFmpeg opens inputs sequentially and blocks reads per stream interleaving needs. If `video_pipe` kernel buffer fills while FFmpeg blocks reading `audio_pipe`, the entire pipeline deadlocks permanently.
**Do this instead:** Spawn one dedicated OS writer thread per pipe, set explicit `-probesize`/`-analyzeduration`/`-thread_queue_size` before each `-i`, and connect pipes before/as FFmpeg starts.

### Anti-Pattern 3: Stopping FFmpeg by Sending `'q'` to `stdin`
**What people do:** Write `b"q\n"` to FFmpeg's stdin to stop recording.
**Why it's wrong:** Interactive `'q'` aborts FFmpeg immediately and can discard frames still queued in pipe buffers or encoder lookahead, risking missing/incomplete trailing frames.
**Do this instead:** Stop the CFR pacer and audio threads at the shared stop timestamp, flush and **close all named pipe write handles** to deliver clean EOF on every stream, and `wait()` for FFmpeg to flush and write trailers (`moov` / Cues). Reserve `'q'` and `kill()` strictly as last-resort timeout fallbacks.

### Anti-Pattern 4: Discarding `AUDCLNT_BUFFERFLAGS_SILENT` Loopback Packets
**What people do:** Ignore WASAPI packets with `AUDCLNT_BUFFERFLAGS_SILENT` instead of writing audio data.
**Why it's wrong:** Dropping silent packets skips physical elapsed time, causing microphone and video streams to drift out of sync with system audio as soon as system playback goes quiet.
**Do this instead:** Never read `*ppData` when `SILENT` is set; emit `num_frames` of zeroed samples (`0.0f32`) so the sample clock stays locked to QPC.

### Anti-Pattern 5: Using `BitBlt` for Minimized Capture or Faking Recording Health
**What people do:** Use GDI `BitBlt` and treat a running recording timer as proof the window is being captured.
**Why it's wrong:** `BitBlt` reads composed desktop surface pixels (returning stale/occluded/black pixels when minimized), and silent stalls mislead users into losing entire recordings.
**Do this instead:** Use WGC primary + isolated `PrintWindow(PW_RENDERFULLCONTENT)` timeout fallback, run continuous timestamp + pixel-hash freshness checks, and accurately report `Frozen` / `Limited` / `Interrupted`.

### Anti-Pattern 6: Passing `-pass 1`/`-pass 2` to Hardware Encoders (`NVENC`/`QSV`/`AMF`)
**What people do:** Reuse the `libx264` two-pass command template for `h264_nvenc`, `h264_qsv`, and `h264_amf`.
**Why it's wrong:** Verified on FFmpeg 9.0.2: `h264_nvenc`, `h264_qsv`, and `h264_amf` do not support `-passlogfile` two-pass stats workflows and will fail or silently ignore pass files.
**Do this instead:** Dispatch per-encoder rate-control templates (`libx264`/`libx265`/`libvpx-vp9` → true 2-pass `-pass 1/-pass 2`; `h264_nvenc` → `-multipass fullres -rc vbr`; `h264_qsv` → `-look_ahead 1`; `h264_amf` → `-rc vbr_peak -preanalysis true`).

---

## Integration Points

### External Services & OS Subsystems

| Subsystem | Integration Pattern | Notes / Gotchas |
|-----------|---------------------|-----------------|
| **Windows Graphics Capture** | `windows` crate (`Graphics_Capture`, `CreateFreeThreaded`) | Requires Win10 1903+; bridge `ID3D11Device` via `CreateDirect3D11DeviceFromDXGIDevice`; disable yellow border where supported (`IGraphicsCaptureSession3::SetBorderRequired(false)` on Win11) |
| **DXGI Desktop Duplication** | `IDXGIOutput1::DuplicateOutput` + `AcquireNextFrame` | Faster/lower-overhead display capture; must release & recreate interface on `DXGI_ERROR_ACCESS_LOST` (UAC, resolution change, fullscreen games); fall back to WGC `CreateForMonitor` if blocked |
| **Win32 Windowing / GDI** | `EnumWindows`, `DwmGetWindowAttribute(DWMWA_CLOAKED)`, `PrintWindow` | Always run `PrintWindow` off the main capture thread with timeout; protect against UIPI/elevated target windows cleanly (`E_ACCESSDENIED` → `Unsupported`) |
| **WASAPI Core Audio** | `IMMDeviceEnumerator`, `IAudioClient`, `IAudioCaptureClient`, `IMMNotificationClient` | Must use MTA + MMCSS `Pro Audio`; detect `AUDCLNT_E_DEVICE_INVALIDATED` for unplug/switch; handle shared-mode float32 sample rates (44.1k vs 48k) via resampler |
| **Bundled `ffmpeg.exe` / `ffprobe.exe`** | `std::process::Command` (`CREATE_NO_WINDOW`) + Windows Named Pipes | Resolve strictly from `<exe_dir>/bin/`; validate all paths/args directly via `.args(&[...])` (never `cmd /c`); parse `-progress pipe:1` and stderr |
| **Local Filesystem** | `serde_json` (`settings.json`, `history.json`), `GetDiskFreeSpaceExW` | Write temp then atomic rename for configs; never overwrite recordings (auto-increment suffix); track active temp files for startup crash recovery |

### Internal Module Boundaries

| Boundary | Communication Mechanism | Notes |
|----------|-------------------------|-------|
| `ui` ↔ `recorder` | `crossbeam_channel::Sender<UiCommand>` + `Arc<AppSnapshot>` / `PreviewSlot` | `ui` never blocks; `recorder` triggers `egui_ctx.request_repaint()` on state/preview/meter updates |
| `ui` ↔ `compression` | `Sender<CompressionCommand>` + `Receiver<CompressionProgress>` | Runs asynchronously on dedicated job thread; supports safe `CancelToken` cancellation |
| `capture` → `recorder` | Bounded `crossbeam_channel` (`cap = frame_queue_limit`) + buffer return pool | Sends `VideoFramePacket { qpc_hns, buffer, status_flags }`; drops oldest if full |
| `audio` → `recorder` | Per-source bounded `crossbeam_channel` + lock-free `AtomicMeterState` | Independent channels for `SystemAudio` and `Microphone` with `(qpc_hns, sample_pos, pcm_f32)` |
| `recorder` → `encoder` | `PipeServer` (3 independent writer threads) + `EncoderProcess` handle | `recorder` pushes paced BGRA/NV12 frames and aligned PCM chunks; closes pipes for clean EOF |
| `compression` → `encoder` | Direct function calls to `ffprobe::inspect` & `ffmpeg::run_job` | Shares bundled binary discovery, safe arg construction, and progress parser |
| `storage` ↔ `app`/`recorder`/`compression` | Synchronous/cached file operations + `PathResolver` | Centralizes `bin/`, `recordings/`, `temp/`, `logs/`, `config/` path rules |

---

## Recommended Build Order

Respecting `prd.txt` Section 16 & Section 20 (**de-risk minimized-window capture and freshness detection before investing heavily in UI polish or compression**), structure implementation in the following dependency-ordered sequence:

1. **Phase 1 — Foundation, Storage, Logging & Bundled FFmpeg Probe (`utils`, `storage`, `encoder::discovery`, minimal `ui` shell)**
   - Initialize Cargo workspace, `utils/` (QPC clock, `AppError`, `tracing` file logs), `storage/` (`settings.json`, safe paths, disk space check), `encoder/discovery.rs` (detect `bin/ffmpeg.exe` + `bin/ffprobe.exe`, probe version & `nvenc`/`qsv`/`amf`), and a bare `eframe` navigation shell.
   - *Gate:* App boots offline without system FFmpeg, persists settings, logs to disk, and prints detected encoders.

2. **Phase 2 — Window Enumeration & Compatibility Metadata (`capture::enumeration`, `ui::sources` minimal picker)**
   - Implement `EnumWindows` with `DWMWA_CLOAKED`, `IsIconic`, `GetWindowPlacement`, `QueryFullProcessImageNameW`, icon extraction, and `WindowId(isize)` DTOs.
   - *Gate:* Reliable live source list distinguishing visible, minimized, and background/cloaked windows with auto/manual refresh.

3. **Phase 3 — Capture Proof of Concept & Minimized-Window Freshness Validation (`capture::window_capture`, `minimized_capture`, `frame_monitor`, `PreviewSlot`)** *(Highest Risk Gate — `prd.txt` §20)*
   - Implement WGC (`CreateFreeThreaded`) on dedicated MTA thread + `PreviewSlot` live preview + `frame_monitor` (QPC interval + pixel hash + black-frame detector) + timeout-isolated `PrintWindow(PW_RENDERFULLCONTENT)` fallback experiment.
   - Test across normal & minimized Chrome, Notepad, Electron/GPU apps, and occluded windows; record actual `Active` / `Limited` / `Frozen` / `Unsupported` behavior.
   - *Gate:* Live preview renders smoothly without UI blocking, and minimizing an app accurately triggers either continued `Active` frames or honest `Frozen`/`Limited` status warnings within <2s.

4. **Phase 4 — Display Capture + Video Recording Pipe Pipeline (`capture::display_capture`, `recorder`, `encoder::pipe`, `encoder::ffmpeg`)**
   - Add DXGI Desktop Duplication (with `DXGI_ERROR_ACCESS_LOST` recovery + WGC monitor fallback), `recorder::state` machine, pre-allocated reusable frame pool, bounded drop-oldest queue, QPC CFR frame pacer, `CreateNamedPipeW` video pipe writer, and `ffmpeg.exe` encoding to MKV and MP4 (with clean EOF trailer finalization and MKV/frag-MP4 crash recovery).
   - *Gate:* Records arbitrary windows and displays to valid MP4/MKV files verified by `ffprobe`, with flat memory over extended runs.

5. **Phase 5 — Independent WASAPI Audio & A/V Synchronization (`audio`, `recorder::timestamps`, multi-pipe `encoder`)**
   - Implement WASAPI device enumeration, loopback capture, microphone capture (with mute/gain, `AUDCLNT_BUFFERFLAGS_SILENT` zero-fill, `AUDCLNT_E_DEVICE_INVALIDATED` reconnect), lock-free meters, sample-rate normalization, QPC alignment, separate audio named pipes, and all 5 audio output modes (`combined`, `separate tracks`, `system`, `mic`, `none`).
   - *Gate:* 30-minute continuous A/V recording stays in lip-sync with zero memory growth and clean handling of silent periods and mic disconnect/re-select.

6. **Phase 6 — Target-Size Compression Engine (`compression`, `encoder::ffprobe`, `storage::history`)**
   - Build `ffprobe` metadata parser, bitrate/overhead calculator with safety margin, edge-case validator, async job runner (2-pass for `libx264`/`libx265`/`libvpx-vp9`, multipass/VBR for HW encoders with fallback), post-encode size verification, and independent recording history persistence.
   - *Gate:* Compresses sample recordings across all 4 modes without overwriting originals, hitting target size within safety tolerance or warning clearly when infeasible.

7. **Phase 7 — Complete Native UI & User Workflows (`ui/*`)**
   - Build full Dashboard, Sources, Audio Settings, Recording Settings, Compression screen, History (open/folder/play/compress/rename/delete), Preferences, dark/light themes, and keyboard shortcuts wired cleanly to `UiCommand`/`AppSnapshot`.

8. **Phase 8 — GPU Pipeline Optimization, Extended Soak Testing & Packaging (`ID3D11VideoProcessor` NV12, installer/portable)**
   - Move BGRA→NV12 conversion and preview scaling onto GPU D3D11 where supported, harden `Paused`/`Recovering` edge cases, run 30+ minute soak tests, and package portable ZIP + installer with `bin/licenses/`.

---

## Sources

- **Local Tooling Verification (`ffmpeg 9.0.2-full_build-www.gyan.dev`):** Verified `-passlogfile`/`-fastfirstpass` on `libx264`/`libx265`/`libvpx-vp9`/`libaom-av1`, `-multipass` (`disabled`/`qres`/`fullres`) and `-rc` on `h264_nvenc`, `-look_ahead` on `h264_qsv`, `-rc`/`-preanalysis` on `h264_amf`, `-movflags` (`frag_keyframe`/`empty_moov`/`faststart`) on `mp4` muxer, and `-live`/`-reserve_index_space` on `matroska` muxer. **[HIGH]**
- **Microsoft Learn — Windows Graphics Capture & `Direct3D11CaptureFrame.SystemRelativeTime`:** Free-threaded frame pools (`CreateFreeThreaded`), D3D11/WinRT interop (`CreateDirect3D11DeviceFromDXGIDevice`), QPC 100ns `SystemRelativeTime`, and compositor pause behavior on minimized windows. **[HIGH]**
- **Microsoft Learn — DXGI Desktop Duplication (`IDXGIOutputDuplication::AcquireNextFrame`):** `DXGI_ERROR_ACCESS_LOST` lifecycle handling across UAC switches, mode changes, and fullscreen transitions. **[HIGH]**
- **Microsoft Learn — Win32 Window Enumeration & Printing (`DWMWA_CLOAKED`, `PrintWindow`, `PW_RENDERFULLCONTENT`, `IsIconic`):** Filtering cloaked UWP/virtual-desktop windows and limitations of `PrintWindow` on GPU/minimized targets. **[MEDIUM–HIGH]**
- **Microsoft Learn — WASAPI Core Audio (`IAudioCaptureClient::GetBuffer`):** `AUDCLNT_BUFFERFLAGS_SILENT`, `AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR`, and 100ns QPC position timestamps (`pu64QPCPosition`). **[HIGH]**
- **`eframe` / `egui` & `crossbeam` Documentation (`docs.rs`):** Background thread decoupling via `ctx.request_repaint()`, `TextureHandle::set` vs `load_texture`, and bounded `crossbeam-channel` / `crossbeam-queue::ArrayQueue` overflow patterns. **[HIGH]**
- **FFmpeg Named Pipe & `-progress` Documentation / Community Post-Mortems:** Multi-input sequential opening deadlock avoidance via per-pipe threads + `-thread_queue_size`, graceful EOF shutdown vs interactive `'q'`, and `-progress pipe:1` (`out_time_us`, `progress=end`). **[MEDIUM]**

---
*Architecture research for: Universal Recorder (Clip Next)*
*Researched: 2026-11-25*
