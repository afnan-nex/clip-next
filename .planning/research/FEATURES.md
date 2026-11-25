# Feature Research

**Domain:** Native Windows x64 Desktop Window/Display Recorder & Target-Size Video Compressor (Universal Recorder / Clip Next)
**Researched:** 2026-11-25
**Confidence:** MEDIUM-HIGH (Product specifications verified directly from `prd.txt` and `PROJECT.md`; Windows API behaviors, competitor feature gaps, and FFmpeg compression tradeoffs cross-checked across Microsoft Learn, OBS Project, FFmpeg documentation, and competitor references → `MEDIUM` per verified web-search tier)

---

## Feature Landscape

### Table Stakes (Users Expect These)

Features users assume any serious standalone Windows desktop recorder + compressor must ship with. Missing any of these makes v1 feel incomplete or broken compared to OBS Studio, ShareX, Bandicam, or built-in Windows tools.

| Feature | Why Expected | Complexity | Notes |
|---------|--------------|------------|-------|
| **Application Window Enumeration & Metadata** (`FR-01`, `FR-02`) | Users need to pick a specific app window accurately without guessing raw HWNDs | MEDIUM | Enumerate visible top-level HWNDs showing title, process name, PID, icon (`HICON`), dimensions, minimized state (`IsIconic`), and compatibility badge. Must filter invisible/tool/cloaked UWP shell windows (`DWMWA_CLOAKED`) and support manual + automatic refresh (`prd.txt` §3.1). |
| **Individual Window Capture (WGC Primary)** (`FR-02`) | Core promise of a window recorder; must keep recording even if another non-fullscreen window covers the target | MEDIUM-HIGH | Primary backend uses `Windows.Graphics.Capture` (`GraphicsCaptureItem::CreateForWindow`, Windows 10 1903+), optionally toggling `IsBorderRequired` and `IsCursorCaptureEnabled` (`prd.txt` §3.2, §3.5). Optional `BitBlt` fallback ONLY for non-minimized visible windows (`prd.txt` §14.2). |
| **Entire Display & Monitor Capture (DXGI)** (`FR-03`) | Users expect full-desktop and multi-monitor recording alongside single-window mode | MEDIUM | Capture individual monitors or entire desktop via DXGI Desktop Duplication (`IDXGIOutputDuplication`), handling `DXGI_ERROR_ACCESS_LOST` / resolution changes and monitor selection (`prd.txt` §3.1, §3.2, §3.6). |
| **Live Source & Recording Preview + Toggle** (`FR-06`) | Users need visual verification that the right window/crop is framed before and during capture | MEDIUM | Render live preview texture in `egui`, plus recording telemetry (timer, actual FPS, captured resolution, dropped frames, file size). Must allow disabling preview to save GPU/CPU on modest PCs (`prd.txt` §3.5, §7.1–7.2, §9). |
| **Video Capture Configuration (FPS, Resolution, Scaling, Cursor)** (`FR-07`, `FR-08`) | Standard baseline control expected in every recorder above Snipping Tool | MEDIUM | FPS presets (`15`, `24`, `30`, `60`, plus custom), original or custom resolution scaling with aspect ratio preservation, and cursor visibility toggle (`prd.txt` §3.5). Constant-frame-rate (CFR) output for v1 (`prd.txt` §14.3). |
| **System Audio Capture (WASAPI Loopback)** (`FR-09`, `FR-10`) | Recording browser tabs, apps, or tutorials without desktop sound makes output unusable | MEDIUM | Capture Windows playback audio via WASAPI loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`), supporting default/specific playback device enumeration, independent enable/disable, mute, and live level meter (`prd.txt` §4.1A, §4.2). |
| **Microphone Audio Capture (WASAPI Capture)** (`FR-11`, `FR-12`) | Narration/voiceover is mandatory for tutorials, bug demos, and creator recordings | MEDIUM | Capture mic input via WASAPI capture with device enumeration, default or explicit microphone selection, mute, input gain adjustment, and live volume meter (`prd.txt` §4.1B, §4.2, §15). |
| **Audio/Video Timestamp Synchronization** (`FR-14`) | Lip-sync or narration drift over 10–30 minute recordings destroys usability | HIGH | Shared monotonic clock (`QueryPerformanceCounter` / `std::time::Instant`) + audio sample-position tracking (`IAudioCaptureClient::GetBuffer` QPC timestamps), resampling when device sample rates differ, underrun silence padding, and bounded queues (`prd.txt` §4.3, §9, §14.4). |
| **Bundled Standalone FFmpeg & FFprobe Engine** (`FR-15`, `FR-23`) | Zero-setup reliability; users refuse to manually install PATH binaries or OBS | MEDIUM | Ship `ffmpeg.exe` & `ffprobe.exe` in `bin/`. Verify availability, version, and encoders on startup; stream raw video + PCM audio via Windows named pipes; capture stdout/stderr, parse progress, and isolate crashes (`prd.txt` §5.1, §10, §14.3). |
| **Standard Container Formats & Quality Presets** (`FR-16`) | Output must play cleanly everywhere (MP4) and survive crashes safely (MKV) | MEDIUM | Support MP4 (`H.264/H.265 + AAC`) as default and MKV (`H.264/H.265/AV1 + AAC/Opus`) for resilient capture; 6 presets (`Very low`, `Low`, `Balanced`, `High`, `Very high`, `Custom`) configuring encoding parameters (`prd.txt` §5.2, §5.4, §15 DoD). |
| **Hardware Encoder Detection with Software Fallback** (`FR-18`, `FR-20`) | Modest PCs choke on real-time 1080p software encoding if GPU acceleration isn't used | MEDIUM | Probe NVENC, Intel Quick Sync, and AMD AMF dynamically at runtime (`auto` or manual override). Never assume availability; if hardware init/encode fails, surface clear error and offer software (`libx264`/`libx265`) fallback (`prd.txt` §5.3, §15, §19). |
| **Controlled Recording Lifecycle & Safety Guards** | Prevents lost recordings, corrupt state, or accidental overwrites | MEDIUM-HIGH | Explicit Start, Pause/Resume, and Stop backed by a strict 9-state machine (`Idle`, `Initializing`, `Recording`, `Paused`, `Stopping`, `Finalizing`, `Completed`, `Failed`, `Recovering`). Validate output path & disk space up front; never silently overwrite existing files (`prd.txt` §7.1, §12, §19). |
| **Native Desktop UI Shell, Shortcuts & Settings Persistence** (`FR-21`, `FR-22`) | Expected polish for a daily-driver desktop utility | MEDIUM | Clean `egui`/`eframe` window with 7 navigation views (Dashboard, Capture Sources, Audio Settings, Recording Settings, Compression, Recording History, Settings), Dark/Light themes, keyboard shortcuts, configurable output folder, Serde JSON persistence, and local `tracing` logs (`prd.txt` §7, §13). |
| **Recording History & File Management** (`FR-19`) | Users need quick access to recent clips without hunting in Explorer | LOW-MEDIUM | Persist recording metadata (ID, filename, timestamp, duration, resolution, FPS, codecs, audio flags, size, compression flag) independently of video files. Provide actions: open file, open folder, play, compress, rename, delete with confirmation (`prd.txt` §7.3, §13). |
| **Standalone Distribution & FFmpeg Licensing Notices** | Required to install/run cleanly on clean Windows machines legally | LOW-MEDIUM | Both portable ZIP distribution and Windows x64 installer, bundling `bin/licenses/` and `docs/ffmpeg-licensing.md` (mandatory when distributing GPL builds with `libx264`/`libx265`) (`prd.txt` §1.3, §11, §16). |

---

### Differentiators (Competitive Advantage)

Features that separate Universal Recorder from OBS Studio (overkill/complex), ShareX (no multi-track audio, no target-size compressor), Windows Snipping Tool / Xbox Game Bar (primitive window/desktop capture, no compressor), and Bandicam (paid/watermarked, no target-size two-pass engine).

| Feature | Value Proposition | Complexity | Notes |
|---------|-------------------|------------|-------|
| **Experimental Minimized-Window Capture Probing** (`FR-04`) | Directly serves users wanting to record background windows (browsers, apps) without keeping them visible on desktop; other lightweight tools silently fail or refuse | HIGH | Multi-strategy capture manager: WGC primary + `PrintWindow(PW_RENDERFULLCONTENT)` with strict non-blocking timeouts + app-specific compatibility hooks (`prd.txt` §3.3, §14.2). Explicitly avoids `BitBlt` for minimized windows because `BitBlt` only scrapes desktop surface pixels (`prd.txt` §14.2). |
| **Honest Frame-Freshness, Frozen/Black Detection & 6-State Compatibility Reporting** (`FR-05`) | Solves the #1 user betrayal in screen recorders: thinking a minimized app recorded for 30 minutes only to discover a single frozen frame | HIGH | Continuously monitors incoming frame QPC timestamps and pixel content/luma variance to detect frozen or black frames. Reports exact truth via 6 statuses (`Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, `Interrupted`) and prompts user to restore the window if fresh frames stall (`prd.txt` §3.3, §3.4, §20). |
| **Integrated Two-Pass Target-File-Size Compression Engine** (`FR-17`) | Eliminates needing HandBrake or Shutter Encoder after recording to hit Discord/Slack/email/portal limits | HIGH | Dedicated module: FFprobe inspection (duration, streams, codecs) → video bitrate budgeting (`V = 8(S-O)/T - A` with configurable safety margin for 1–3% container overhead) → two-pass ABR encoding where supported → post-encode actual size check + infeasible-target warnings (`prd.txt` §6). Supports 4 modes: `Target size`, `Target quality`, `Reduce by percentage`, `Custom bitrate`. |
| **Independent Dual-Stream WASAPI Audio with 5 Output Modes** | Gives OBS-style editing flexibility (separate mic vs system audio tracks) inside a simple 2-channel UX without complex virtual audio cables or 6-bus routing matrices | MEDIUM-HIGH | Keeps WASAPI loopback and microphone streams completely decoupled until encoding/muxing (`prd.txt` §4.4, §14.4). Modes: `Combined`, `Separate tracks`, `System only`, `Mic only`, `None`. Requires zero setup unlike ShareX/Snipping Tool (which mix to 1 track). |
| **Audio Device Disconnection Detection & Reconnection** | Prevents mid-recording audio crashes or silent dead air when USB/Bluetooth headsets sleep, unplug, or change Windows default output | MEDIUM-HIGH | Explicitly catches `AUDCLNT_E_DEVICE_INVALIDATED` (`0x88890004`), tears down stale COM interfaces (`IAudioCaptureClient`/`IAudioClient`), re-acquires endpoints/re-initializes or falls back cleanly, and reports audio status honestly (`prd.txt` §4.1–4.3, §15). |
| **Crash-Safe Recording Recovery & Resilient MKV Finalization** | Protects long recordings against FFmpeg crashes, power loss, GPU resets, or disk exhaustion | MEDIUM-HIGH | Preserves temp recordings on unexpected errors, attempts MKV finalization (`Recovering` state), reports recoverability honestly, and handles `DXGI_ERROR_DEVICE_REMOVED` / closed source windows (`Interrupted`) without losing work (`prd.txt` §3.6, §5.2, §12). |
| **Protected Content & OS Boundary Detection Without Circumvention** | Honest, predictable diagnostics instead of mysterious black screens on DRM, elevated/admin windows (UIPI), or UAC prompts | MEDIUM | Detects elevated target processes, UAC secure desktop interruptions, protected video overlays, DPI/resize changes, and closed windows—reporting `Limited` / `Unsupported` / `Interrupted` cleanly (`prd.txt` §3.6). |
| **Zero-OBS, Zero-Telemetry, Offline Native Rust Footprint** (`FR-23`) | Appeals strongly to developers, corporate environments, and privacy-sensitive users blocked from cloud recorders (Loom/ScreenRec) or bloated Electron apps | MEDIUM | Pure native Windows x64 Rust + `egui` binary + bundled FFmpeg. Bounded frame queues drop stale frames rather than growing memory over 30+ minute sessions (`prd.txt` §9, §15). |

---

### Anti-Features (Commonly Requested, Often Problematic)

Features explicitly out-of-scope per `prd.txt` §17 and `PROJECT.md`, plus implementation traps explicitly warned against in `prd.txt` §3.6, §10, §14.2–14.3.

| Anti-Feature | Why Requested | Why Problematic | Alternative |
|--------------|---------------|-----------------|-------------|
| **OBS Studio Plugins / Runtime Dependency** (`prd.txt` §17) | Temptation to reuse OBS capture hooks, filters, or `obs-win-capture` binaries | Violates standalone core mandate, drags C/C++ ABI/DLL packaging complexity, and exposes users to OBS scene-collection bloat | Build lean native Rust `CaptureBackend` trait over WGC/DXGI/PrintWindow + bundled `ffmpeg.exe` (`prd.txt` §14.1). |
| **Cloud Recording, Accounts & Auto-Upload** (`prd.txt` §17) | Instant web share links like Loom or ScreenRec | Destroys zero-telemetry offline privacy guarantee; introduces auth, S3/CDN cost, moderation, and upload failure states | Compress locally via Target-Size mode (e.g., 10 MB / 25 MB / 50 MB) for effortless drag-and-drop into any chat/email/issue tracker (`prd.txt` §6). |
| **Built-In Video Editing Timeline** (`prd.txt` §17) | Users often ask for trim, cut, blur, or text overlays inside the recorder | Multi-track timeline rendering, frame-accurate scrubbing, and waveform decoding triple project complexity and delay v1 indefinitely | Output clean multi-track MP4/MKV files + one-click `Play` / `Open containing folder` actions for external editors (`prd.txt` §7.3). |
| **AI Video Enhancement / Background Blur / Upscaling** (`prd.txt` §17) | Trendy checkbox marketing feature | Forces bundling multi-hundred-MB ML runtimes (ONNX/CUDA/DirectML) and ruins performance on modest Windows PCs (`prd.txt` §9) | Deliver crisp native-resolution capture + selectable hardware/two-pass compression presets. |
| **Multi-Window Composition / Scene Mixing** (`prd.txt` §17) | Overlaying webcam PiP + multiple app windows + browser sources | Requires full GPU compositor scene graph, Z-ordering, cropping transforms, and audio routing matrix (effectively rebuilding OBS) | Focus tightly on capturing a single selected application window or display source per session (`PROJECT.md`). |
| **Remote Desktop Capture / Mobile App / Browser Extension** (`prd.txt` §17) | Cross-platform or remote-host recording convenience | Completely orthogonal networking/OS/extension architectures with zero shared code with Win32 WGC/WASAPI | Commit 100% to native Windows 10 1903+ / Windows 11 x64 desktop capture (`prd.txt` §1.3). |
| **Bypassing DRM, Protected Content, or UAC Secure Desktop** (`prd.txt` §3.6, §9) | Users wanting to record protected streaming video or admin UAC dialogs | Legal/compliance liability, violates Windows security boundaries (UIPI/DRM), requires fragile kernel/hook hacks | Detect protected/elevated/UAC conditions and report `Unsupported` / `Limited` transparently (`prd.txt` §3.4, §3.6). |
| **Using `BitBlt` for Minimized Capture or Fake Recording Timers** (`prd.txt` §3.3, §14.2) | Quick "check-the-box" way to pretend minimized capture works | `BitBlt` reads composited desktop pixels rather than independent minimized window surfaces; trusting an incrementing timer produces hours of silently frozen footage | Run strict timestamp + pixel-freshness inspection (`FrameMonitor`) and transition status immediately to `Frozen` with restore prompt (`prd.txt` §3.3, §14.2). |
| **In-Process Rust FFmpeg C-FFI Bindings (`ffmpeg-next`) for v1** (`prd.txt` §10) | Avoiding subprocess pipe overhead | Complex Windows MSVC/vcpkg static linking, ABI version lock-in, and FFmpeg native segfaults crash the entire GUI + lose recovery state | Use managed `ffmpeg.exe` / `ffprobe.exe` subprocesses over bounded Windows named pipes (`prd.txt` §10, §14.3). |
| **Direct Unbounded In-Memory Frame Buffering** (`prd.txt` §9, §14.3) | Simplest producer-consumer implementation (`mpsc::unbounded_channel`) | Causes runaway RAM growth and OOM crashes during 30+ minute 1080p30/60 sessions whenever FFmpeg briefly stalls | Enforce bounded channels/queues (`frame_queue_limit`, default 5) that drop outdated frames cleanly (`prd.txt` §9, §13). |

---

## Feature Dependencies

```
[Bundled FFmpeg/FFprobe Discovery]
    ├──required by──> [Hardware Encoder Detection (NVENC/QSV/AMF)]
    ├──required by──> [Recording Muxer Pipeline (MP4/MKV)]
    ├──required by──> [Post-Record FFprobe Validation] ──> [Recording History]
    └──required by──> [Target-Size Compression Engine]
                           ├──requires──> [FFprobe Stream/Duration Inspection]
                           ├──requires──> [Bitrate + Container Overhead Calculator]
                           └──enhances──> [Recording History ("Compress" action)]

[Window Enumeration (HWND + Icons + IsIconic)]
    └──required by──> [Window Capture Backend (WGC Primary)]
                           ├──required by──> [Minimized Probing (PrintWindow w/ Timeout)]
                           └──required by──> [Frame Freshness & Frozen/Black Detector]
                                                 └──required by──> [Honest 6-State Capture Status UI]

[Display Capture Backend (DXGI Desktop Duplication)] ──┐
[Window Capture Backend (WGC + Frame Monitor)] ────────┼──> [Bounded Frame Queue + CFR Pacer]
                                                                    │
[WASAPI Endpoint Enumeration]                                       ▼
    ├──> [System Audio Loopback] ──┐                    [Timestamp Sync Engine (QPC + Sample Pos)]
    └──> [Microphone Capture] ─────┴──> [5 Audio Modes] ────────────┤
             └── [Device Invalidation / Reconnect]                  ▼
                                                        [Managed FFmpeg Pipe Muxer]
                                                                    │
[Recording State Machine (9 states)] ──governs──────────────────────┘
    └──requires──> [Temp / MKV Container Strategy] ──enables──> [Crash Recovery]

[Direct Standard MP4 Output] ──conflicts with──> [Crash Recovery on Mid-Session Failure]
[Hardware Encoders (QSV/AMF/NVENC)] ──nuance/conflict──> [Generic FFmpeg -pass 1/-pass 2 Size Accuracy]
[Blocking Win32/FFmpeg Calls on UI Thread] ──conflicts with──> [Responsive egui Render Loop]
```

### Dependency Notes

1. **Minimized-Window Capture & Freshness Detection MUST Validate First (`prd.txt` §19–20):**
   `Window Capture` + `Minimized Probing` + `Frame Freshness Monitor` form the core architectural trait (`CaptureBackend`) and highest technical risk. Because Windows DWM suspends composition surfaces on `SW_MINIMIZE` and Chromium/Electron apps throttle render loops, the frame acquisition and timestamp-validation contract must be proven before building recording muxers, audio sync, or UI screens around it.
2. **Audio/Video Synchronization Requires Independent Capture + Shared Monotonic Clock (`prd.txt` §4.3, §14.4):**
   WASAPI loopback and microphone capture frequently run at different native sample rates or experience buffer underruns (`AUDCLNT_BUFFERFLAGS_SILENT`) / device invalidation (`AUDCLNT_E_DEVICE_INVALIDATED`). Resampling, silence filling, and monotonic QPC + sample-position alignment must feed FFmpeg's named pipes from a bounded synchronizer—not directly from UI or raw device callbacks.
3. **Direct Standard MP4 Conflicts with Crash Recovery (`prd.txt` §5.2, §12):**
   Standard MP4 writes its `moov` index atom only at clean EOF; a crash or disk-full abort leaves standard MP4 unplayable. Either record temporary streams in MKV (continuously playable/recoverable) and remux cleanly to MP4 on `Finalizing`, or use fragmented MP4 flags (`-movflags frag_keyframe+empty_moov`) when recording directly to MP4 so `Recovering` actually fulfills its promise.
4. **Hardware Two-Pass Conflicts with Target-Size Precision (`prd.txt` §6.2, §5.3):**
   Traditional FFmpeg two-pass (`-pass 1` stats log → `-pass 2`) works reliably for `libx264`/`libx265` to hit exact file sizes, whereas NVIDIA NVENC's hardware `-multipass qres/fullres` operates single-pass per frame (and QSV/AMF two-pass support varies by driver/FFmpeg build). Compression presets must default to software two-pass when strict target-size accuracy is requested, or restrict hardware encoding to modes/drivers verified at runtime (`prd.txt` §6.2: "when supported and appropriate").
5. **Target-Size Compression Depends on FFprobe + Overhead Margin (`prd.txt` §6.2–6.3, §6.6):**
   Without accurate duration and stream inspection via `ffprobe.exe` plus a configurable 1–3% container overhead safety margin (`V = 8(S-O)/T - A`), compressed outputs routinely overshoot target MB limits or fail on audio-less / variable-frame-rate / tiny-duration inputs.
6. **Recording History Depends on Finalized Metadata + Compression Integration (`prd.txt` §7.3, §13):**
   Recording history stores JSON metadata independently of video files and invokes the Compression module directly (`Compress` action on any history item), updating `compression_applied` without deleting or overwriting the source clip.

---

## MVP Definition

### Launch With (v1)

Aligned directly with `prd.txt` §15 ("Definition of done") and §16 (Phases 1–8), stripped of non-essential complexity:

- [x] **Application Shell, Settings & Bundled FFmpeg/FFprobe Discovery** — `egui`/`eframe` shell, Dark/Light themes, Serde JSON config, `tracing` logs, startup `ffmpeg.exe`/`ffprobe.exe` & encoder validation (`prd.txt` §16 Phase 1).
- [x] **Window Enumeration & Display Selection** — Window list with title, process, PID, icon, dimensions, minimized state, manual/auto refresh, plus monitor/display list (`prd.txt` §16 Phase 2).
- [x] **Capture Engine + Minimized Probing & Frozen-Frame Detector** — WGC window capture, DXGI display capture, `PrintWindow` minimized probing with timeouts, timestamp/pixel freshness monitoring, and 6-state compatibility reporting (`prd.txt` §16 Phase 3, §20).
- [x] **Live Preview (Toggleable) & Basic Video Config** — FPS (`15/24/30/60/custom`), original/custom resolution scaling, cursor toggle, preview enable/disable (`prd.txt` §3.5, §9).
- [x] **Synchronized Video Recording Pipeline (MP4 & MKV)** — Bounded frame queue, CFR video named pipe to FFmpeg, quality presets, Start/Pause/Stop state machine, disk space check, non-overwrite guard, MKV crash recovery (`prd.txt` §16 Phase 4).
- [x] **Independent WASAPI Audio System** — System loopback + microphone capture, device enumeration/selection, mute, gain, live meters, disconnection/invalidation recovery, QPC/sample-position A/V sync, and 5 audio output modes (`prd.txt` §16 Phase 5).
- [x] **Hardware Encoder Detection + Software Fallback** — Runtime NVENC/QSV/AMF detection with graceful fallback to `libx264`/`libx265` (`prd.txt` §5.3, §16 Phase 8).
- [x] **Target-Size Compression Engine** — FFprobe inspection, bitrate/overhead calculation with safety margin, two-pass encoding (`libx264`/`libx265`), post-encode size verification, infeasible-size warning, 4 modes (`Target size`, `Target quality`, `Reduce by percentage`, `Custom bitrate`), cancellation (`prd.txt` §16 Phase 6).
- [x] **Recording History & File Actions** — JSON metadata store + Open, Open Folder, Play, Compress, Rename, Delete with confirmation (`prd.txt` §7.3, §13).
- [x] **Keyboard Shortcuts & Standalone Windows x64 Packaging** — Portable ZIP + installer + FFmpeg license notices (`prd.txt` §16 Phase 8).

### Add After Validation (v1.x)

Features already contemplated in `prd.txt` that carry lower priority or depend on stabilizing the v1 CFR/pipe core first:

- [ ] **Variable Frame Rate (VFR) Recording Mode** — Explicitly deferred until CFR synchronization is proven stable (`prd.txt` §14.3). Trigger: users recording long mostly-static desktop apps seeking smaller raw recordings.
- [ ] **Zero-Copy GPU Texture Sharing (`ID3D11Texture2D` → Hardware Encoder)** — Explicitly flagged as a post-v1 optimization (`prd.txt` §14.3) to eliminate CPU readback copies on 1440p/4K60 workloads. Trigger: CPU usage bottlenecks in profiling.
- [ ] **WebM Container & AV1/VP9 Encoding (`libvpx-vp9`, `libaom-av1` / HW AV1)** — Listed in §5.2–5.3 & §18, omitted from §15 Definition of Done (which requires MP4 and MKV for v1). Note `libaom-av1` is too slow for real-time capture on modest PCs and is better suited to offline compression or hardware AV1 in v1.x.
- [ ] **Arbitrary Screen Region Capture** — Mentioned conditionally in §3.5 ("Capture region where supported"). Trigger: user feedback needing cropped display sub-regions without resizing target apps.
- [ ] **Automatic MKV-to-MP4 Post-Recording Remux Option** — Combines MKV's crash resilience with universal MP4 editor compatibility in seconds without re-encoding (proven pattern from OBS).
- [ ] **SQLite Migration for Recording History** — Triggered if recording libraries grow large enough to outgrow flat JSON metadata (`prd.txt` §13).

### Future Consideration (v2+)

Deferred explicitly per `prd.txt` §17 until product-market fit and core reliability are established:

- [ ] **Multi-Window Composition / Picture-in-Picture** — Only if users outgrow single-source capture.
- [ ] **Non-Destructive Lossless Clip Trimming (Start/End In-Out Points)** — Lightweight FFmpeg stream-copy trim before target-size compression, without building a full multi-track NLE timeline.
- [ ] **Optional User-Configured Upload Targets** (e.g., local S3/WebDAV/self-hosted webhook, keeping zero telemetry and no mandatory cloud accounts).

---

## Feature Prioritization Matrix

| Feature | User Value | Implementation Cost | Priority |
|---------|------------|---------------------|----------|
| Window Enumeration + WGC Capture | HIGH | MEDIUM | P1 |
| Minimized Capture Probing + Frozen/Black Detection | HIGH | HIGH | P1 |
| DXGI Display Capture | HIGH | MEDIUM | P1 |
| Bundled FFmpeg/FFprobe Pipeline (MP4 + MKV, CFR) | HIGH | MEDIUM | P1 |
| WASAPI System Loopback + Mic + Device Selection | HIGH | MEDIUM | P1 |
| Monotonic A/V Sync + 5 Audio Output Modes | HIGH | HIGH | P1 |
| Recording State Machine + Crash Recovery | HIGH | MEDIUM-HIGH | P1 |
| Target-Size Two-Pass Compression Engine | HIGH | HIGH | P1 |
| Hardware Encoder Detection + Software Fallback | HIGH | MEDIUM | P1 |
| Live Preview (Toggleable) + FPS/Res/Cursor Config | MEDIUM-HIGH | MEDIUM | P1 |
| Audio Device Hot-Plug / Disconnection Recovery | MEDIUM-HIGH | MEDIUM-HIGH | P1 |
| Recording History (JSON) + File Actions | MEDIUM | LOW-MEDIUM | P1 |
| Dark/Light Theme + Shortcuts + Settings Persistence | MEDIUM | LOW-MEDIUM | P1 |
| Portable + Installer Packaging + FFmpeg Licenses | HIGH | LOW-MEDIUM | P1 |
| Auto-Remux Temp MKV → MP4 | MEDIUM | LOW | P2 |
| WebM (VP9/Opus) + AV1 Compression Support | LOW-MEDIUM | MEDIUM | P2 |
| Arbitrary Screen Region Capture | MEDIUM | MEDIUM | P2 |
| Variable Frame Rate (VFR) Support | LOW-MEDIUM | MEDIUM | P2 |
| Zero-Copy GPU Texture-to-Encoder Pipeline | MEDIUM | HIGH | P2 |
| SQLite Recording History Migration | LOW | LOW-MEDIUM | P3 |
| Lossless Start/End Trim Before Compression | MEDIUM | MEDIUM | P3 |

**Priority key:**
- **P1:** Must have for v1 launch (`prd.txt` §15 Definition of Done + core differentiators)
- **P2:** Should have in v1.x once core pipeline is validated
- **P3:** Nice to have, future consideration (v2+)

---

## Competitor Feature Analysis

| Feature | OBS Studio | ShareX | Win 11 Snipping Tool / Xbox Game Bar | Bandicam | Shutter Encoder / HandBrake | Universal Recorder (Our Plan) |
|---------|------------|--------|--------------------------------------|----------|-----------------------------|-------------------------------|
| **Standalone / Zero-OBS / Lightweight Native** | Heavy scene-graph suite | Lightweight utility (`.NET`, FFmpeg download) | Built into Windows OS | Commercial shareware (free tier watermarked) | Transcoders only (no screen capture) | **Native Rust + `egui`, bundled FFmpeg/FFprobe, zero OBS** |
| **Individual Window Capture** | WGC + BitBlt (occluded OK; minimized freezes) | Region/window box (FFmpeg gdigrab/ddagrab) | Snipping: drawn region only; Game Bar: active app/game only (no Desktop/Explorer) | Window/region/game hooks | N/A | **WGC primary + `PrintWindow` minimized probing** |
| **Minimized-Window Status & Frozen Detection** | Freezes silently on minimize; no frozen-frame alert | Not supported for minimized windows | Pauses/drops or captures occluded area | Not supported; no frozen-frame diagnostic | N/A | **Probes minimized capture + 6 honest compatibility states (`Active`/`Frozen`/`Limited`)** |
| **Independent System + Mic Audio & Multi-Track** | Industry-leading (up to 6 tracks, steep routing UX) | Single mixed track only | Snipping: single mixed track (sys vol scaled by master vol); Game Bar: mixed sliders | 2-track mixing/separate WAV option | N/A | **5 clean audio modes (incl. independent separate tracks) + WASAPI reconnect** |
| **Target File Size Two-Pass Compression** | No (recording bitrate only; no post-compress) | No | No | No | Shutter: built-in target size; HandBrake: removed direct target size (manual ABR 2-pass) | **Integrated FFprobe + overhead safety margin + 2-pass target-size engine (4 modes)** |
| **Crash-Safe Recording Recovery** | MKV + auto-remux to MP4 (Hybrid MP4 in newer builds) | Limited (MP4 vulnerable on crash) | Limited (MP4; Game Bar caps 30m–4h) | AVI/MP4 recovery tool | N/A | **Controlled 9-state machine + MKV crash finalization (`Recovering`)** |
| **100% Offline / Zero Telemetry** | Yes | Yes (cloud uploaders optional) | Snipping local; Windows/Xbox telemetry tie-ins | Yes | Yes | **Strict offline, zero telemetry, zero cloud accounts** |

---

## Sources

### Primary Project Specifications
- `C:/Users/Admin/Desktop/Clip Next/prd.txt` — Product Requirements Document (Sections 1–20: functional requirements FR-01..FR-23, capture states, WASAPI modes, FFmpeg/FFprobe pipeline, target-size math, state machine, testing matrix, Definition of Done, out-of-scope list, PoC recommendation).
- `C:/Users/Admin/Desktop/Clip Next/.planning/PROJECT.md` — Project brief, core value, constraints, and key architectural decisions.

### Verified External Documentation & Ecosystem References
- **Microsoft Learn — `Windows.Graphics.Capture` (`GraphicsCaptureSession.IsBorderRequired`, `IsCursorCaptureEnabled`, `GraphicsCaptureItem`)**: Confirmed WGC ties to DWM composition surfaces (works for occluded windows, halts frame delivery on `SW_MINIMIZE` when DWM tears down surfaces; `IsCursorCaptureEnabled` requires Win10 2004+, `IsBorderRequired` requires Win10/11 build 20348+ and throws `E_NOINTERFACE` on older builds).
- **Microsoft Learn — WASAPI (`IAudioClient`, `IAudioCaptureClient`, `AUDCLNT_E_DEVICE_INVALIDATED`)**: Confirmed device-invalidation lifecycle (`0x88890004`) on default playback change, USB/Bluetooth disconnect, sample-rate switch, or exclusive-mode conflict requiring interface teardown and re-acquisition.
- **Win32 `PrintWindow` (`PW_RENDERFULLCONTENT`) & Chromium/Electron Behavior**: Confirmed `PW_RENDERFULLCONTENT` improves non-minimized GPU-accelerated capture but does not reliably force minimized Chromium/Electron windows to paint, often yielding black/stale buffers.
- **OBS Studio Documentation & Knowledge Base (Window Capture, MKV vs MP4 `moov` atom, Auto-Remux)**: Verified OBS WGC vs BitBlt behavior, why standard MP4 corrupts on crash due to end-of-file `moov` atom while MKV remains recoverable, and why OBS supports multi-track audio cleanly via MKV/MP4.
- **FFmpeg Documentation (`-pass 1/-pass 2` vs `h264_nvenc`/`hevc_nvenc` `-multipass`)**: Verified two-pass bitrate math including 1–3% container overhead safety margins, and confirmed traditional `-pass 1/-pass 2` log analysis provides global bitrate accuracy whereas NVENC `-multipass qres/fullres` operates single-pass per frame.
- **Competitor Feature Documentation (ShareX, Windows 11 Snipping Tool, Xbox Game Bar, Bandicam, ScreenRec, Loom, Shutter Encoder, HandBrake)**: Verified Snipping Tool's manual-region/single-track/master-volume quirks, Xbox Game Bar's active-app restriction (no raw desktop/Explorer) and 30m–4h caps, ShareX's lack of multi-track audio, HandBrake's removal of direct target-size input in favor of CRF/manual ABR, and Shutter Encoder's integrated target-size calculator.

---
*Feature research for: Native Windows x64 Desktop Window/Display Recorder & Target-Size Video Compressor*
*Researched: 2026-11-25*
