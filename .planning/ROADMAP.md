# Roadmap: Universal Recorder (Clip Next)

## Overview

Universal Recorder is built incrementally from the lowest-level OS and subprocess foundations outward to the complete native desktop experience. Phases 1 through 3 establish strict COM STA/MTA thread boundaries, verify bundled FFmpeg/FFprobe encoders, enumerate Windows sources cleanly, and retire the highest technical risk early by empirically proving minimized-window capture and pixel/QPC freshness detection. Phases 4 through 6 layer bounded constant-frame-rate video recording, independent dual-stream WASAPI audio synchronization, target-size two-pass compression, and independent history metadata onto the validated capture core, while Phases 7 and 8 deliver the complete 7-view `egui` interface, GPU NV12 pipeline scaling, 30+ minute soak verification, and standalone Windows x64 portable/installer packaging.

## Phases

**Phase Numbering:**
- Integer phases (1, 2, 3): Planned milestone work
- Decimal phases (2.1, 2.2): Urgent insertions (marked with INSERTED)

Decimal phases appear between their surrounding integers in numeric order.

- [ ] **Phase 1: Foundation, Storage, Logging & FFmpeg Discovery** - Establish the standalone Rust/`egui` workspace, STA/MTA isolation, atomic settings, diagnostic logs, disk guards, and 1-frame bundled FFmpeg/FFprobe capability probes.
- [ ] **Phase 2: Window & Display Enumeration** - Enumerate running windows and displays off the UI thread with cloaked/UWP filtering, accurate bounds, elevation badges, and Capture Sources selection.
- [ ] **Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation** - Prove WGC window capture, DXGI display capture, timeout-sandboxed minimized probing, 6-state frozen/black-frame detection, and single-slot live preview.
- [ ] **Phase 4: Video Recording Pipeline & Crash-Safe Muxing** - Wire capture into bounded queues, a QPC CFR pacer, overlapped video pipes, MP4/MKV presets with hardware fallback, and 9-state crash recovery.
- [ ] **Phase 5: Independent WASAPI Audio & A/V Synchronization** - Add independent WASAPI loopback and microphone capture with meters, device-loss recovery, QPC silence synthesis, resampling, and all 5 audio modes.
- [ ] **Phase 6: Target-Size Compression Engine & Recording History Metadata** - Implement FFprobe inspection, overhead-budgeted bitrate calculation, two-pass/multipass 4-mode compression into MP4/MKV/WebM, and persistent recording history metadata.
- [ ] **Phase 7: Complete Native UI, Shortcuts & User Workflows** - Deliver all 7 desktop views, Dark/Light themes, keyboard shortcuts, live recording telemetry, and full Recording History file actions.
- [ ] **Phase 8: GPU Pipeline Optimization, Soak Verification & Standalone Packaging** - Add GPU-assisted BGRA-to-NV12 conversion, validate 30+ minute endurance soak reliability, and ship portable ZIP and installer builds with FFmpeg license notices.

## Phase Details

### Phase 1: Foundation, Storage, Logging & FFmpeg Discovery
**Goal**: Establish a compiling standalone Rust (`egui`/`eframe`) Windows x64 workspace with strict STA/MTA thread isolation, persistent settings, structured diagnostic logs, output path/disk guards, and verified bundled FFmpeg/FFprobe encoder capabilities.
**Mode:** mvp
**Depends on**: Nothing (first phase)
**Requirements**: FND-01, FND-02, FND-03, FND-04
**Success Criteria** (what must be TRUE):
  1. Launching the application opens a responsive standalone `egui`/`eframe` desktop shell with multi-view navigation stubs while enforcing COM STA on the UI thread and COM MTA on worker threads without requiring OBS or internet access.
  2. On startup, the application discovers bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` relative to the executable, runs 1-frame runtime capability probes for `libx264`, `libx265`, NVENC, Quick Sync, and AMF, and reports real verified encoders rather than relying on PATH or `ffmpeg -encoders` names alone.
  3. User preferences persist atomically to `config/settings.json` via Serde across restarts (general, recording, audio, compression, advanced) with dynamic device resolution fields intact.
  4. Application writes structured diagnostic logs into `logs/` and validates output folder writability and available disk space before recording or compression starts.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate
**UI hint**: yes

### Phase 2: Window & Display Enumeration
**Goal**: Users can browse, refresh, and select accurately identified running application windows, entire desktop displays, and individual monitors with honest compatibility and elevation badges.
**Mode:** mvp
**Depends on**: Phase 1
**Requirements**: SRC-01, SRC-02, SRC-03
**Success Criteria** (what must be TRUE):
  1. Capture Sources view displays running application windows with title, process name, PID, extracted window icon, pixel dimensions, minimized/visible indicator, and initial capture compatibility status.
  2. Window enumeration excludes Windows shell/virtual-desktop ghosts (`DWMWA_CLOAKED`), resolves UWP `ApplicationFrameWindow` child PIDs/icons, reports accurate `DWMWA_EXTENDED_FRAME_BOUNDS` dimensions, and flags UIPI-elevated or protected windows.
  3. User can manually refresh or rely on periodic auto-refresh of the source list and select any supported window, entire desktop display, or individual monitor as the active capture source without UI stalls.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate
**UI hint**: yes

### Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation
**Goal**: Prove reliable window capture, display capture, minimized-window capture probing, and honest frozen/black-frame detection with a non-blocking live preview across real Windows apps before building encoding or audio pipes.
**Mode:** mvp
**Depends on**: Phase 2
**Requirements**: CAP-01, CAP-02, CAP-03, CAP-04, CAP-05
**Success Criteria** (what must be TRUE):
  1. Selecting any standard window captures live frames via WGC (`CreateFreeThreaded`, `B8G8R8A8UIntNormalized`) with OS-guarded cursor/border options and handles target resize or close transitions cleanly.
  2. Selecting a monitor or full desktop captures live frames via adapter-matched DXGI Desktop Duplication, recovering from `DXGI_ERROR_ACCESS_LOST` or falling back to WGC when needed.
  3. Minimizing a selected window triggers WGC and timeout-sandboxed `PrintWindow(PW_RENDERFULLCONTENT)` compatibility probes without blocking the UI/capture loop or falling back to `BitBlt`.
  4. Frame freshness monitoring evaluates QPC timestamps and sampled pixel hashes/luma to detect frozen or black frames and accurately displays all 6 capture statuses (`Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, `Interrupted`), prompting recovery when frames stall.
  5. Live source preview renders inside `egui` through a single non-blocking reused GPU texture slot and can be toggled off to reduce CPU/GPU usage on modest hardware.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate
**UI hint**: yes

### Phase 4: Video Recording Pipeline & Crash-Safe Muxing
**Goal**: Users can configure video capture parameters and record any validated source into MP4 or MKV through a crash-resilient 9-state lifecycle with bounded memory and constant-frame-rate timing.
**Mode:** mvp
**Depends on**: Phase 3
**Requirements**: CAP-06, REC-01, REC-02, REC-03, REC-04
**Success Criteria** (what must be TRUE):
  1. User can configure capture FPS (`15`, `24`, `30`, `60`, or custom), original or aspect-ratio-preserving custom resolution scaling, and cursor visibility for recording sessions.
  2. Starting, pausing, resuming, and stopping a recording transitions cleanly through all 9 lifecycle states (`Idle` through `Completed`, `Failed`, `Recovering`) using bounded drop-oldest queues and a constant-frame-rate QPC pacer.
  3. Bundled `ffmpeg.exe` receives raw video frames over a dedicated overlapped Windows named-pipe writer with continuous `stdout`/`stderr` draining, explicit BT.709 color tags, and clean pipe-EOF finalization without hanging or speedups.
  4. User can record MP4 (`H.264`/`H.265` + `AAC`) and MKV (`H.264`/`H.265`/`AV1` + `AAC`/`Opus`) across all 6 quality presets (`Very low` through `Custom`) using probed hardware encoders (`NVENC`, `Quick Sync`, `AMF`) with automatic offer/fallback to software (`libx264`/`libx265`) on hardware failure.
  5. Unexpected FFmpeg termination or failure preserves temporary/MKV outputs, attempts safe MKV recovery, logs diagnostics, and never silently overwrites existing files.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate

### Phase 5: Independent WASAPI Audio & A/V Synchronization
**Goal**: Capture system playback audio and microphone input independently via WASAPI with live peak/RMS metering, hot-unplug resilience, QPC silence synthesis, and drift-free A/V synchronization across all 5 audio output modes.
**Mode:** mvp
**Depends on**: Phase 4
**Requirements**: AUD-01, AUD-02, AUD-03, AUD-04, AUD-05, AUD-06
**Success Criteria** (what must be TRUE):
  1. Application dynamically enumerates playback and microphone endpoints and allows independent selection (including system default), enable/disable toggles, mute, and microphone input gain adjustment.
  2. Real-time peak and RMS level values update independently for system audio and microphone capture without blocking audio threads or video pacing.
  3. Unplugging or invalidating an active audio device (`AUDCLNT_E_DEVICE_INVALIDATED`) triggers clean recovery or status reporting without crashing an active recording.
  4. Loopback silence gaps (`AUDCLNT_S_BUFFER_EMPTY` / `AUDCLNT_BUFFERFLAGS_SILENT`) synthesize QPC-paced zeroed frames, mismatched sample rates resample cleanly, and audio/video remain synchronized to the shared monotonic QPC clock.
  5. Recordings cleanly mux all 5 audio output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`) using independent per-stream named-pipe writers.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate

### Phase 6: Target-Size Compression Engine & Recording History Metadata
**Goal**: Inspect source videos with FFprobe, compute overhead-adjusted target bitrates, execute asynchronous two-pass or multipass compression across 4 modes into MP4, MKV, or WebM with size verification, and persist independent recording history metadata.
**Mode:** mvp
**Depends on**: Phase 5
**Requirements**: CMP-01, CMP-02, CMP-03, CMP-04, HIS-01
**Success Criteria** (what must be TRUE):
  1. Bundled `ffprobe.exe` inspects source media duration, resolution, FPS, codecs, and audio streams while safely handling `duration: N/A`, variable frame rates, missing audio, and audio-only inputs.
  2. Bitrate engine computes target video bitrate `V = 8(S - O)/T - A` with configurable container overhead/safety margins, flags infeasible bitrates or low disk space, and surfaces live estimated output size and quality impact prior to encoding.
  3. Asynchronous compression supports progress reporting and cancellation across all 4 modes (`Target size` MB/GB, `Target quality`, `Reduce by percentage`, `Custom bitrate`) targeting MP4, MKV, or WebM (`VP9`/`AV1` + `Opus`), applying true 2-pass (`-pass 1`/`-pass 2` with per-job temp passlogs) for software encoders and native multipass/lookahead flags for hardware encoders.
  4. Compression verifies final output byte size against the target, reports size reduction results, and never silently deletes or overwrites the original recording.
  5. Completed recordings and compression runs persist structured metadata independently in `history.json` (behind a SQLite-ready store interface) including filename, timestamp, duration, resolution, FPS, size, audio config, format, and compression state.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate

### Phase 7: Complete Native UI, Shortcuts & User Workflows
**Goal**: Deliver all 7 responsive desktop views with Dark/Light themes, keyboard shortcuts, live recording telemetry, full Recording History actions, and actionable error/fallback feedback over non-blocking `UiCommand`/`AppSnapshot` boundaries.
**Mode:** mvp
**Depends on**: Phase 6
**Requirements**: HIS-02, UI-01, UI-02, UI-03
**Success Criteria** (what must be TRUE):
  1. Application delivers all 7 clean rectangular navigation views (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) inside a resizable desktop window with zero blocking logic inside UI render functions.
  2. Dashboard and Recording views show selected source, live preview, compatibility status, audio devices/meters, output format/destination, Start/Pause/Stop controls, timer, live/dropped FPS, captured resolution, growing file size, and available disk space.
  3. User can browse Recording History and run Open file, Open containing folder, Play recording, Compress (pre-populating the Compression view), Rename, and Delete (with confirmation), handling moved or missing files cleanly.
  4. User can toggle Dark and Light themes, invoke keyboard shortcuts, and open native file/folder pickers with zero remote assets or CDNs.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate
**UI hint**: yes

### Phase 8: GPU Pipeline Optimization, Soak Verification & Standalone Packaging
**Goal**: Scale capture throughput to sustained 1080p60/high-resolution sessions with GPU color conversion, verify 30+ minute soak reliability, and ship standalone Windows x64 portable and installer packages with complete FFmpeg license disclosures.
**Mode:** mvp
**Depends on**: Phase 7
**Requirements**: REC-05, FND-05
**Success Criteria** (what must be TRUE):
  1. GPU-assisted BGRA-to-NV12 conversion and preview downscaling (with automatic fallback when unsupported or hardware encoder sessions exhaust) sustains 1080p60/high-resolution capture without saturating CPU or pipe bandwidth.
  2. Extended 30+ minute continuous recording soak tests complete with flat bounded memory, `<50 ms` A/V drift, verified audio hot-unplug resilience, and crash-recovery checks on clean Windows x64 environments without system FFmpeg or internet access.
  3. Portable `.zip` archive and standalone Windows x64 installer embed icon/version/PerMonitorV2 metadata and ship `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/`, and `docs/ffmpeg-licensing.md` cleanly.
**Plans:** 5 plans

Plans:
- [ ] 01-01-PLAN.md — Bootstrap Rust 1.95+ MSVC toolchain, stage GPL FFmpeg 9.0.2, and create Cargo.toml + .gitignore
- [ ] 01-02-PLAN.md — Build Walking Skeleton tracer slice and utils runtime core (COM STA/MTA, QPC clock, daily logs, errors, DTOs)
- [ ] 01-03-PLAN.md — Implement portable-first storage paths, atomic 5-section settings.json persistence, and GetDiskFreeSpaceExW disk guards
- [ ] 01-04-PLAN.md — Implement concurrent bundled FFmpeg/FFprobe version & 1-frame runtime capability probing + integration tests
- [ ] 01-05-PLAN.md — Wire non-blocking 7-view eframe/wgpu desktop shell, Settings/Recording UI, and full Phase 1 no-PATH release gate

## Progress

**Execution Order:**
Phases execute in numeric order: 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8

| Phase | Plans Complete | Status | Completed |
|-------|----------------|--------|-----------|
| 1. Foundation, Storage, Logging & FFmpeg Discovery | 0/TBD | Not started | - |
| 2. Window & Display Enumeration | 0/TBD | Not started | - |
| 3. Capture Proof of Concept & Minimized-Window Freshness Validation | 0/TBD | Not started | - |
| 4. Video Recording Pipeline & Crash-Safe Muxing | 0/TBD | Not started | - |
| 5. Independent WASAPI Audio & A/V Synchronization | 0/TBD | Not started | - |
| 6. Target-Size Compression Engine & Recording History Metadata | 0/TBD | Not started | - |
| 7. Complete Native UI, Shortcuts & User Workflows | 0/TBD | Not started | - |
| 8. GPU Pipeline Optimization, Soak Verification & Standalone Packaging | 0/TBD | Not started | - |
