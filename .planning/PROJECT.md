# Universal Recorder (Clip Next)

## What This Is

Universal Recorder is a lightweight, native Windows x64 desktop recording application written in Rust (`egui`/`eframe`). It captures individual application windows (including experimental minimized-window capture with honest compatibility and frozen-frame detection) and entire displays, records system audio and microphone input independently via WASAPI, and bundles FFmpeg/FFprobe for standalone recording and target-file-size compression without OBS Studio or internet access.

## Core Value

Reliably capture individual Windows application windows (with honest, verified status reporting—especially when attempting minimized-window capture) alongside synchronized audio, and compress recordings to a user-defined target file size without external dependencies.

## Requirements

### Validated

(None yet — ship to validate)

### Active

- [ ] Enumerate running application windows (title, process name, PID, icon, dimensions, minimized state, capture compatibility status) with manual and automatic refresh
- [ ] Capture individual application windows via Windows Graphics Capture (primary) and fallback/compatibility mechanisms
- [ ] Attempt minimized-window capture across supported applications and accurately detect/report frozen frames, black frames, and compatibility limitations (`Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, `Interrupted`)
- [ ] Capture entire desktop displays and individual monitors via DXGI Desktop Duplication
- [ ] Provide live source and recording preview with configurable FPS (15/24/30/60/custom), resolution, scaling, cursor visibility, and optional preview disabling
- [ ] Capture system audio (WASAPI loopback) and microphone input (WASAPI capture) independently with device selection, mute, input gain, live meters, disconnection/reconnection handling, and 5 audio output modes (combined, separate tracks, system only, mic only, none)
- [ ] Synchronize video frames and independent audio streams using a shared monotonic clock, bounded queues, and sample-position tracking
- [ ] Bundle `ffmpeg.exe` and `ffprobe.exe` for standalone operation (startup detection, version/encoder verification, progress parsing, crash handling)
- [ ] Encode and mux recordings in MP4 (H.264/H.265 + AAC), MKV (H.264/H.265/AV1 + AAC/Opus), and WebM (VP9/AV1 + Opus) with hardware encoder detection (NVENC, Quick Sync, AMF) and software fallback
- [ ] Provide a target-size compression engine using FFprobe inspection, bitrate/overhead budgeting, safety margins, two-pass encoding where appropriate, and post-encode size verification across 4 modes (`Target size`, `Target quality`, `Reduce by percentage`, `Custom bitrate`)
- [ ] Implement a controlled recording state machine (`Idle`, `Initializing`, `Recording`, `Paused`, `Stopping`, `Finalizing`, `Completed`, `Failed`, `Recovering`) with crash-safe recovery for temporary/MKV files
- [ ] Deliver a clean native desktop UI (`egui`/`eframe`) with dark/light themes, keyboard shortcuts, Dashboard, Capture Sources, Audio Settings, Recording Settings, Compression, Recording History (with metadata persistence and file actions), and Settings
- [ ] Persist application settings via Serde JSON and recording metadata history independently of video files
- [ ] Package standalone Windows x64 distribution (portable build + installer) with FFmpeg licensing notices

### Out of Scope

- OBS plugins — product must work completely independently of OBS Studio
- Cloud recording, online accounts, or automatic uploading — strictly local, offline, zero-telemetry standalone tool
- Video editing timeline or AI video enhancement — keep v1 focused on capture, recording, and target-size compression
- Remote desktop recording, mobile app, or browser extension — Windows desktop native only
- Multi-window composition / scene mixing — single selected window or display source per recording session
- Bypassing DRM/protected content or UAC secure desktop restrictions — must detect and report limitations cleanly without circumvention

## Context

- **Source specification**: Defined in `prd.txt` (Universal Recorder — Native Windows Window Recording Application).
- **Platform baseline**: Windows 10 1903+ and Windows 11 (x64 initially), chosen for Windows Graphics Capture API availability.
- **Technical priority / highest risk**: Section 20 of `prd.txt` emphasizes proving minimized-window capture and frozen/stale frame detection early before investing heavily in secondary screens or compression UI.
- **Toolchain environment**: `ffmpeg` 9.0.2 is present on this machine; `rustc`/`cargo` are not currently on PATH and will need to be installed/configured before Rust compilation phases.
- **Architectural discipline**: Strict separation between UI (`egui`/`eframe`) and backend capture, audio, recording, encoder, and compression threads/processes via bounded channels; UI never directly manages threads, devices, or FFmpeg processes.

## Constraints

- **Language & UI**: Rust with `egui`/`eframe` — native, lightweight, zero CDN/remote asset dependencies
- **Windows APIs**: `windows` crate for WGC, DXGI Desktop Duplication, PrintWindow compatibility probing, HWND enumeration, and WASAPI audio
- **Media pipeline**: Bundled `ffmpeg.exe` and `ffprobe.exe` invoked as managed subprocesses (raw video/PCM named pipes for live recording, two-pass/metadata CLI for compression); zero dependency on system FFmpeg or OBS
- **Reliability & Safety**: Bounded frame/audio queues (drop stale frames rather than unbounded memory growth), non-blocking UI thread, never silently overwrite existing recordings, validate all FFmpeg arguments/paths without shell injection
- **Offline & Privacy**: Full core functionality with zero internet connectivity and zero remote telemetry

## Key Decisions

| Decision | Rationale | Outcome |
|----------|-----------|---------|
| Rust + `egui`/`eframe` | Lightweight native Windows UI without Electron/web overhead or remote assets | — Pending |
| Managed FFmpeg/FFprobe subprocesses over Rust C-FFI bindings | Simplifies bundled binary management, codec discovery, crash isolation, and troubleshooting | — Pending |
| Named pipes for raw video + separate system/mic PCM streams into FFmpeg | Keeps video and audio capture decoupled with monotonic timestamp synchronization | — Pending |
| Prioritize Capture PoC & minimized-window detection early | Minimized-window behavior varies across Windows apps; validating freshness detection de-risks the whole product | — Pending |
| Vertical MVP / incremental milestone delivery | Avoids monolithic code generation; keeps `cargo check`/`test`/`clippy` green at every step | — Pending |

## Evolution

This document evolves at phase transitions and milestone boundaries.

**After each phase transition** (via `/gsd-transition`):
1. Requirements invalidated? → Move to Out of Scope with reason
2. Requirements validated? → Move to Validated with phase reference
3. New requirements emerged? → Add to Active
4. Decisions to log? → Add to Key Decisions
5. "What This Is" still accurate? → Update if drifted

**After each milestone** (via `/gsd-complete-milestone`):
1. Full review of all sections
2. Core Value check — still the right priority?
3. Audit Out of Scope — reasons still valid?
4. Update Context with current state

---
*Last updated: 2026-11-25 after initialization*
