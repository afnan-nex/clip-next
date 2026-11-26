# Requirements: Universal Recorder (Clip Next)

**Defined:** 2026-11-25
**Core Value:** Reliably capture individual Windows application windows (with honest, verified status reporting—especially when attempting minimized-window capture) alongside synchronized audio, and compress recordings to a user-defined target file size without external dependencies.

## v1 Requirements

Requirements for initial production-ready Windows x64 release. Each maps to roadmap phases.

### Foundation & Media Discovery

- [x] **FND-01**: Application runs as a standalone Rust (`egui`/`eframe`) Windows x64 desktop binary with strict STA UI / MTA media thread isolation and zero OBS or internet dependency
- [x] **FND-02**: Application discovers bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` relative to the executable, verifies versions and supported encoders (`libx264`, `libx265`, NVENC, Quick Sync, AMF) via 1-frame startup runtime probes, and never depends on system-installed FFmpeg
- [x] **FND-03**: Application persists user preferences atomically in `config/settings.json` via Serde (general, recording, audio, compression, advanced settings) and resolves devices dynamically
- [x] **FND-04**: Application writes structured diagnostic logs to `logs/` and validates output folder writability and available disk space before recording or compression
- [x] **FND-05**: Application bundles required FFmpeg license notices (`bin/licenses/`, `docs/ffmpeg-licensing.md`) and ships both portable `.zip` and standalone Windows installer builds

### Window & Display Sources

- [x] **SRC-01**: User can view an enumerated list of running application windows showing title, process name, PID, window icon, dimensions, minimized/visible status, and capture compatibility status
- [x] **SRC-02**: Window enumeration filters Windows shell/virtual-desktop ghosts (`DWMWA_CLOAKED`), resolves UWP `ApplicationFrameWindow` child PIDs/icons, reports accurate `DWMWA_EXTENDED_FRAME_BOUNDS` dimensions, and flags UIPI-elevated or protected windows
- [x] **SRC-03**: User can refresh the window list manually or automatically and select any supported window, entire desktop display, or individual monitor as the capture source

### Capture & Minimized-Window Validation

- [x] **CAP-01**: Application captures individual windows using Windows Graphics Capture (`CreateFreeThreaded`, `B8G8R8A8UIntNormalized`) with OS-guarded cursor/border options and clean resize/close handling
- [x] **CAP-02**: Application captures entire displays and individual monitors via adapter-matched DXGI Desktop Duplication with `DXGI_ERROR_ACCESS_LOST` recovery and WGC fallback
- [x] **CAP-03**: Application attempts minimized-window capture for supported windows via WGC and timeout-sandboxed `PrintWindow(PW_RENDERFULLCONTENT)` compatibility probes without blocking the capture manager or using `BitBlt` as a fake minimized solution
- [x] **CAP-04**: Application monitors incoming frame QPC timestamps and sampled pixel hashes/luma to detect frozen and black frames and accurately report the 6 capture statuses (`Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, `Interrupted`)
- [x] **CAP-05**: Application displays a live source/recording preview using a non-blocking single-slot reused GPU texture with an option to disable preview for low-resource systems
- [x] **CAP-06**: User can configure capture FPS (15, 24, 30, 60, or custom), original or custom resolution with aspect-ratio-preserving scaling, and cursor visibility

### Audio Capture & Synchronization

- [x] **AUD-01**: User can enumerate, select (including default), enable/disable, and mute Windows playback devices for WASAPI loopback system audio capture
- [x] **AUD-02**: User can enumerate, select (including default), enable/disable, mute, and adjust input gain for WASAPI microphone devices
- [x] **AUD-03**: Application displays real-time peak/RMS volume meters for system audio and microphone independently
- [x] **AUD-04**: Application detects audio device disconnection (`AUDCLNT_E_DEVICE_INVALIDATED`) and recovers or reports status cleanly without crashing an active recording
- [x] **AUD-05**: Application keeps system audio and microphone streams independent, synthesizes QPC-paced silence during loopback idle periods (`AUDCLNT_S_BUFFER_EMPTY` / `AUDCLNT_BUFFERFLAGS_SILENT`), resamples mismatched formats, and synchronizes audio with video via a shared monotonic QPC clock
- [x] **AUD-06**: User can select any of the 5 audio output modes: combined track, separate system + microphone tracks, system audio only, microphone only, or no audio

### Recording Engine & Encoding

- [x] **REC-01**: Application manages recording through a 9-state lifecycle machine (`Idle`, `Initializing`, `Recording`, `Paused`, `Stopping`, `Finalizing`, `Completed`, `Failed`, `Recovering`) using bounded drop-oldest queues and a constant-frame-rate QPC pacer
- [x] **REC-02**: Application feeds raw video and independent PCM audio streams to bundled `ffmpeg.exe` over dedicated overlapped Windows named-pipe writer threads with continuous `stdout`/`stderr` draining and clean pipe-EOF finalization
- [x] **REC-03**: User can record in MP4 (H.264/H.265 + AAC) and MKV (H.264/H.265/AV1 + AAC/Opus) across 6 quality presets (`Very low`, `Low`, `Balanced`, `High`, `Very high`, `Custom`) with hardware encoder selection (`NVENC`, `Quick Sync`, `AMF`) and automatic offer/fallback to software (`libx264`/`libx265`) on hardware failure
- [x] **REC-04**: Application preserves temporary/MKV recordings on FFmpeg crash or unexpected failure, attempts safe MKV recovery, logs failures, and never silently overwrites existing recordings
- [x] **REC-05**: Application optimizes high-resolution/60 FPS capture throughput via GPU-assisted BGRA→NV12 / downscaling where supported and sustains 30+ minute recordings without unbounded memory growth or A/V drift

### Target-Size Compression & History

- [x] **CMP-01**: Application inspects source videos via bundled `ffprobe.exe` (duration, resolution, FPS, codecs, audio streams, handling edge cases such as `duration: N/A`, VFR, missing audio, or audio-only inputs)
- [x] **CMP-02**: Compression engine calculates target video bitrate `V = 8(S - O)/T - A` with configurable container overhead/safety margin, warns on infeasible bitrates or low disk space, and shows live estimated output size and quality impact
- [x] **CMP-03**: User can compress recordings asynchronously with progress and cancellation across 4 modes (`Target size` MB/GB, `Target quality`, `Reduce by percentage`, `Custom bitrate`) targeting MP4, MKV, or WebM (`VP9`/`AV1` + `Opus`), using true 2-pass (`-pass 1`/`-pass 2` with per-job temp passlogs) for software encoders and native multipass/lookahead flags for hardware encoders
- [x] **CMP-04**: Compression verifies final output size, reports compression percentage/results, and never silently deletes or overwrites the original recording
- [x] **HIS-01**: Application persists recording metadata independently (`history.json`, SQLite-ready store) including filename, date, duration, resolution, FPS, file size, audio config, format, and compression status
- [x] **HIS-02**: User can browse Recording History and perform Open file, Open containing folder, Play recording, Compress, Rename, and Delete (with confirmation) actions

### Native Desktop Interface

- [x] **UI-01**: Application provides all 7 clean rectangular navigation views (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) with resizable window and zero blocking logic inside UI render functions
- [x] **UI-02**: Dashboard and Recording screen show selected source, live preview, compatibility status, audio devices/meters, format/destination, Start/Pause/Stop controls, timer, current/dropped FPS, captured resolution, live file size, and available disk space
- [x] **UI-03**: Application supports Dark and Light themes, keyboard shortcuts, and native file/folder pickers without remote assets or CDNs

## v2 Requirements

Deferred to post-v1 updates to keep the first production-ready release focused and reliable.

### Capture & Pipeline Enhancements

- **CAP-V2-01**: Variable Frame Rate (VFR) capture output mode once CFR pipeline stability is proven
- **CAP-V2-02**: Arbitrary capture region cropping UI for display and window sources
- **REC-V2-01**: Zero-copy D3D11 shared texture encoding directly into hardware encoders without CPU readback
- **REC-V2-02**: Automatic post-recording MKV-to-MP4 lossless remux option and live WebM real-time capture presets

### Storage & Shell Enhancements

- **HIS-V2-01**: Automatic migration from JSON history to bundled SQLite (`rusqlite`) for large recording libraries
- **UI-V2-01**: System tray minimization and global OS hotkeys for background/unfocused recording control

## Out of Scope

Explicitly excluded per `prd.txt` §17 and §9 to prevent scope creep and maintain standalone integrity.

| Feature | Reason |
|---------|--------|
| OBS plugins | Product must run 100% standalone without OBS Studio |
| Cloud recording, online accounts, or auto-upload | Offline, zero-telemetry local desktop utility |
| Video editing timeline | Recording and compression only; editing belongs in dedicated NLEs |
| AI video enhancement / upscaling | Heavy compute dependencies out of scope for modest Windows hardware |
| Remote desktop recording, mobile app, or browser extension | Native Windows x64 desktop application only |
| Multi-window composition / scene mixing | Single window or display source per recording session |
| Protected-content (DRM) or UAC secure desktop bypass | Must respect Windows security boundaries and report limitations honestly |
| `BitBlt` as a minimized-window capture workaround | Captures occluded desktop pixels rather than minimized window surfaces |

## Traceability

Which phases cover which requirements. Updated during roadmap creation.

| Requirement | Phase | Status |
|-------------|-------|--------|
| FND-01 | Phase 1 | Complete |
| FND-02 | Phase 1 | Complete |
| FND-03 | Phase 1 | Complete |
| FND-04 | Phase 1 | Complete |
| FND-05 | Phase 8 | Complete |
| SRC-01 | Phase 2 | Complete |
| SRC-02 | Phase 2 | Complete |
| SRC-03 | Phase 2 | Complete |
| CAP-01 | Phase 3 | Complete |
| CAP-02 | Phase 3 | Complete |
| CAP-03 | Phase 3 | Complete |
| CAP-04 | Phase 3 | Complete |
| CAP-05 | Phase 3 | Complete |
| CAP-06 | Phase 4 | Complete |
| AUD-01 | Phase 5 | Complete |
| AUD-02 | Phase 5 | Complete |
| AUD-03 | Phase 5 | Complete |
| AUD-04 | Phase 5 | Complete |
| AUD-05 | Phase 5 | Complete |
| AUD-06 | Phase 5 | Complete |
| REC-01 | Phase 4 | Complete |
| REC-02 | Phase 4 | Complete |
| REC-03 | Phase 4 | Complete |
| REC-04 | Phase 4 | Complete |
| REC-05 | Phase 8 | Complete |
| CMP-01 | Phase 6 | Complete |
| CMP-02 | Phase 6 | Complete |
| CMP-03 | Phase 6 | Complete |
| CMP-04 | Phase 6 | Complete |
| HIS-01 | Phase 6 | Complete |
| HIS-02 | Phase 7 | Complete |
| UI-01 | Phase 7 | Complete |
| UI-02 | Phase 7 | Complete |
| UI-03 | Phase 7 | Complete |

**Coverage:**
- v1 requirements: 34 total
- Mapped to phases: 34
- Unmapped: 0 ✓

---
*Requirements defined: 2026-11-25*
*Last updated: 2026-11-25 after roadmap creation*
