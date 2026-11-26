# Phase 4: Video Recording Pipeline & Crash-Safe Muxing - Research

**Researched:** 2026-11-25
**Domain:** Rust Windows x64 video recording pipeline (QPC CFR pacer, bounded drop-oldest queues, Windows named-pipe IPC to bundled FFmpeg 9.0.2, MP4/MKV hardware & software presets, 9-state lifecycle & crash recovery)
**Confidence:** HIGH

## Summary

Phase 4 connects the validated Phase 3 capture pipeline (`CaptureManagerHandle` producing `RawCaptureFrame` BGRA32 buffers with monotonic `QpcClock` HNS timestamps) to bundled `bin/ffmpeg.exe` (`9.0.2-essentials_build-www.gyan.dev`) for constant-frame-rate (CFR) MP4 and MKV recording. All required crates (`tokio 1.54.1` with `net`, `process`, `io-util`, `sync`, `time`; `tokio-util 0.7.20`; `crossbeam-channel 0.5.17`; `windows 0.62.2`; `eframe`/`egui 0.37.0`) are already present in `Cargo.toml` — no new external dependencies are required.

The core architectural pattern is a **3-stage decoupled pipeline** running off the STA UI thread:
1. **Bounded Capture Sink + QPC CFR Pacer (`ur-pacer`):** Receives the latest `RawCaptureFrame` from `CaptureManagerHandle` via a capacity-1/bounded drop-oldest slot, normalizes frame dimensions to the session's locked even-dimension pipe geometry (`w & !1`, `h & !1`) if the target window resizes, and emits frames at exact QPC intervals (`10_000_000 / fps` HNS) while accumulating `Paused` duration in a QPC offset so output timestamps remain continuous across Pause/Resume.
2. **Overlapped Windows Named-Pipe Writer (`tokio::net::windows::named_pipe::ServerOptions`):** Creates `\\.\pipe\ur_video_<pid>_<seq>` (`first_pipe_instance(true)`, `access_outbound(true)`, `access_inbound(false)`), awaits client connection concurrently with `ffmpeg.exe` startup/exit monitoring so an early FFmpeg crash never deadlocks `connect()`, streams raw BGRA frames from a bounded drop-oldest queue, and closes the pipe handle cleanly (EOF) on `Stop` so FFmpeg flushes its muxer (`moov` / MKV cues) and exits cleanly.
3. **FFmpeg Subprocess & Crash-Safe Muxing:** Spawns bundled `bin/ffmpeg.exe` directly (never shell, `CREATE_NO_WINDOW = 0x0800_0000`), drains `stdout` (`-progress pipe:1 -nostats`) and `stderr` concurrently on background Tokio tasks, tags streams with explicit BT.709 color metadata, writes to a unique non-overwriting `.part.<ext>` temporary file, and atomically renames to the final path only on `Completed`. On unexpected exit, the partial file is preserved and MKV/fragmented-MP4 remux recovery (`-err_detect ignore_err -c copy`) is attempted through `Recovering`.

**Primary recommendation:** Use `tokio::net::windows::named_pipe::ServerOptions` for the overlapped outbound video pipe, fragmented MP4 (`+frag_keyframe+empty_moov+default_base_moof`) or MKV during live capture for crash resilience, and a dedicated QPC CFR pacer thread with a bounded drop-oldest frame slot.

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Use a monotonic QPC constant-frame-rate (CFR) pacer configured for `15`, `24`, `30`, `60`, or custom FPS (`settings.recording.fps`) and original or aspect-ratio-preserving custom resolution scaling (`settings.recording.resolution`, ensuring even dimensions for YUV420p encoding) plus `settings.recording.cursor_visible`. On each pacer tick during `Recording`, emit the latest fresh frame (or duplicate the last frame if no new frame arrived); across `Paused` -> `Recording` resume, accumulate paused duration in a QPC offset so output video timestamps are continuous with zero gap or speedup.
- **D-02:** Support **MP4** (`H.264`/`H.265`) and **MKV** (`H.264`/`H.265`/`AV1`) across all 6 quality presets (`Very low`, `Low`, `Balanced`, `High`, `Very high`, `Custom`) using probed hardware encoders (`NVENC`, `Quick Sync`, `AMF`) from Phase 1's `DiscoveryReport`. If a selected hardware encoder fails at startup/init, automatically fall back to software (`libx264`/`libx265`) and surface an informational notice; if a hardware encoder fails mid-recording, preserve the partial/MKV file first and offer a software-encoder retry.
- **D-03:** Feed raw BGRA frames (`-f rawvideo -pix_fmt bgra`) to bundled `ffmpeg.exe` (`CREATE_NO_WINDOW`) over a dedicated Windows named pipe (`\\.\pipe\ur_video_<pid>_<seq>`) from a bounded drop-oldest queue, while continuously draining `stdout`/`stderr` (`-progress pipe:1 -nostats`) on background reader tasks and tagging output streams with explicit BT.709 color metadata (`-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv`). Stop closes the video pipe cleanly (EOF) and awaits FFmpeg exit up to a bounded grace timeout before terminating.
- **D-04:** Write active recordings to a non-overwriting temporary file (`.part.<ext>` or MKV) and atomically rename to the final unique filename only on `Completed` (never silently overwriting existing recordings). On unexpected FFmpeg exit or crash, preserve the partial/MKV output, transition through `Recovering` -> `Failed`/`Completed` by attempting `ffmpeg -c copy` MKV remux recovery when applicable, and write structured diagnostics to `logs/`.
- **D-05:** Wire the **Recording** view (`Start`, `Pause`/`Resume`, `Stop`, 9-state lifecycle badge, elapsed timer, container/codec/preset/hardware-encoder selectors, FPS/resolution/cursor configuration, disk-space pre-check warning, and crash-recovery banner) plus compact `Start`/`Pause`/`Stop` controls and status badge on **Dashboard**, keeping zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact module split under `src/recorder/` (e.g., `state.rs`, `pacer.rs`, `pipe_writer.rs`, `presets.rs`, `recovery.rs`, `mod.rs`) and `ffmpeg` CLI flags per quality preset (`-crf`/`-cq`/`-qp`, `-preset`).
- Overlapped vs synchronous `WriteFile` implementation details inside the dedicated pipe writer thread (provided the UI and capture threads never block on pipe I/O).

### Deferred Ideas (OUT OF SCOPE)
- WASAPI system audio & microphone capture, meters, resampling, and A/V sync (Phase 5)
- Target-size compression & persistent recording history SQLite database (Phase 6)
- Full 7-view UI polish, global hotkeys, and system tray (Phase 7)
- GPU-assisted BGRA-to-NV12 conversion & 30-minute endurance soak tests (Phase 8)
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| CAP-06 | User can configure capture FPS (`15`, `24`, `30`, `60`, or custom), original or custom resolution with aspect-ratio-preserving scaling, and cursor visibility | Even-dimension aspect-ratio-preserving scaling math (`w & !1`, `h & !1`), custom FPS validation (`1..=120`), `RecordingSettings` extension with `#[serde(default)]`, and `CaptureManagerHandle` cursor wiring |
| REC-01 | 9-state lifecycle (`Idle`, `Initializing`, `Recording`, `Paused`, `Stopping`, `Finalizing`, `Completed`, `Failed`, `Recovering`) using bounded drop-oldest queues and a CFR QPC pacer | Explicit `RecordingState` transition table, `QpcClock`-backed CFR pacer with Pause/Resume offset accumulation, and bounded drop-oldest `FrameSlot` / channel |
| REC-02 | Feed raw video to bundled `ffmpeg.exe` over dedicated overlapped Windows named-pipe writer with continuous `stdout`/`stderr` draining and clean pipe-EOF finalization | `tokio::net::windows::named_pipe::ServerOptions` (`\\.\pipe\ur_video_<pid>_<seq>`), concurrent `BufReader` `stdout`/`stderr` tasks, pipe-EOF + bounded grace wait |
| REC-03 | Record MP4 (`H.264`/`H.265`) and MKV (`H.264`/`H.265`/`AV1`) across 6 quality presets with HW encoder selection (`NVENC`, `QSV`, `AMF`) and SW fallback (`libx264`/`libx265`) | Verified FFmpeg 9.0.2 encoder flags (`-preset`, `-cq`, `-global_quality`, `-qvbr_quality_level`, `-crf`), BT.709 tags, and startup/mid-recording fallback state machine |
| REC-04 | Preserve temporary/MKV recordings on FFmpeg crash, attempt safe MKV recovery, log failures, and never silently overwrite existing recordings | `create_new` / unique suffix filename generator, `.part.<ext>` atomic rename on `Completed`, `ffmpeg -err_detect ignore_err -i <partial> -c copy <recovered>` recovery |
</phase_requirements>

## Project Constraints (from GEMINI.md)

- **Language & UI:** Rust (`edition = "2024"`, `rust-version = "1.95"`) with `egui`/`eframe` `0.37.0`; zero `windows` crate imports in `src/ui/*`; non-blocking STA UI thread.
- **Media pipeline:** Bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` invoked as managed subprocesses (`CREATE_NO_WINDOW`, no shell, discrete `Command::args` array, no `PATH` lookup).
- **Reliability & Safety:** Bounded frame queues (drop oldest stale frames), never silently overwrite existing recordings, validate all FFmpeg arguments/paths without shell injection.
- **Offline & Privacy:** Zero internet connectivity and zero remote telemetry.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Recording UI controls, selectors, timers, badges | UI (`src/ui/recording.rs`, `src/ui/dashboard.rs`) | Coordinator (`src/app.rs`) | UI renders `AppSnapshot` and emits `UiAction` only; zero `windows` or FFmpeg logic in UI |
| 9-state lifecycle, encoder fallback, disk pre-check | Coordinator / Recorder (`src/recorder/mod.rs`, `state.rs`) | Storage (`src/storage/paths.rs`) | Runs on COM MTA Tokio worker; owns subprocess lifetime and atomic `AppSnapshot` updates |
| Frame capture & freshness monitoring | Capture (`src/capture/mod.rs`) | Recorder sink | `CaptureManagerHandle` already owns WGC/DXGI/PrintWindow; pushes latest frame to recording sink non-blockingly |
| CFR pacing, Pause/Resume offset, resize guard | Recorder Pacer (`src/recorder/pacer.rs`) | `QpcClock` (`src/utils/clock.rs`) | Dedicated thread ensures deterministic `1000/fps` ms cadence independent of UI repaints |
| Named-pipe streaming & FFmpeg I/O draining | Recorder Pipe (`src/recorder/pipe_writer.rs`) | Tokio runtime | Overlapped `NamedPipeServer` + concurrent `stdout`/`stderr` readers prevent pipe deadlocks |
| Partial file preservation & MKV/MP4 recovery | Recorder Recovery (`src/recorder/recovery.rs`) | Storage | Isolated filesystem + `ffmpeg -c copy` recovery logic with unique filename enforcement |

## Standard Stack

No new crates are needed in `Cargo.toml` [VERIFIED: `Cargo.toml:1-68`]. Phase 4 builds on the existing workspace dependencies:

| Library | Version | Purpose in Phase 4 | Verification |
|---------|---------|--------------------|--------------|
| `tokio` | `1.54.1` (`net`, `process`, `io-util`, `sync`, `time`, `macros`) | `tokio::net::windows::named_pipe::ServerOptions`, `tokio::process::Command`, concurrent `stdout`/`stderr` `BufReader` tasks | [VERIFIED: `Cargo.toml:52`] |
| `tokio-util` | `0.7.20` | `CancellationToken` for structured stop/abort propagation | [VERIFIED: `Cargo.toml:53`] |
| `crossbeam-channel` | `0.5.17` | Bounded channels between pacer and pipe writer / coordinator | [VERIFIED: `Cargo.toml:54`] |
| `windows` | `0.62.2` | `QueryPerformanceCounter`/`Frequency` (`QpcClock`), `GetDiskFreeSpaceExW` | [VERIFIED: `Cargo.toml:24-49`, `src/utils/clock.rs:1`, `src/storage/paths.rs:8`] |
| `eframe` / `egui` | `0.37.0` | Recording & Dashboard UI views | [VERIFIED: `Cargo.toml:19-21`] |
| `ffmpeg.exe` | `9.0.2-essentials_build-www.gyan.dev` | Bundled subprocess encoder & recovery remuxer | [VERIFIED: `.\bin\ffmpeg.exe -version`] |

## Architecture Patterns

### System Architecture Diagram

```
CaptureManagerHandle (WGC / DXGI / PrintWindow)
   │  (non-blocking push_drop_oldest)
   ▼
[Bounded Frame Slot (cap 1)] ──► QPC CFR Pacer Thread (ur-pacer)
                                    │  1. Pause/Resume QPC offset
                                    │  2. Duplicate last frame if idle
                                    │  3. Normalize resize to pipe WxH
                                    ▼  (bounded channel, cap = frame_queue_limit, drop-oldest)
                                [Pipe Writer Task / Thread]
                                    │  NamedPipeServer (\\.\pipe\ur_video_<pid>_<seq>)
                                    ▼
                                bundled bin\ffmpeg.exe (CREATE_NO_WINDOW)
                                    ├──► stdout (-progress pipe:1) ──► Progress Reader Task ──► AppSnapshot
                                    ├──► stderr (diagnostics)      ──► Stderr Ring Buffer   ──► logs/ + Error UI
                                    └──► .part.<ext> ──(exit 0)──► atomic rename to final unique path
                                                     └─(crash)──► Recovering (ffmpeg -c copy) ──► Failed / Completed
```

### Recommended Project Structure

```
src/
├── recorder/
│   ├── mod.rs          # RecordingSessionHandle, orchestration, 9-state coordinator integration
│   ├── state.rs        # RecordingState (9 states), transition guards, RecordingTelemetry
│   ├── pacer.rs        # QpcCfrPacer, Pause/Resume offset math, resize/letterbox normalizer, scaling math
│   ├── pipe_writer.rs  # NamedPipeServer creation, connect-with-timeout, bounded drop-oldest feeder
│   ├── presets.rs      # Container/Codec/Preset/HW-encoder selection, fallback chain, FFmpeg arg builder
│   └── recovery.rs     # Unique non-overwriting path generator, .part.<ext> rename, MKV/MP4 -c copy recovery
```

### Pattern 1: Overlapped Named Pipe + Concurrent `stdout`/`stderr` Draining (`REC-02`)

Using `tokio::net::windows::named_pipe::ServerOptions` (enabled via `tokio` `"net"` feature in `Cargo.toml:52`) avoids adding `Win32_System_Pipes` and solves the classic Windows `ConnectNamedPipe` deadlock:

1. **Create Pipe:**
   ```rust
   let pipe_name = format!(r"\\.\pipe\ur_video_{}_{}", std::process::id(), seq);
   let mut server = tokio::net::windows::named_pipe::ServerOptions::new()
       .first_pipe_instance(true)
       .access_inbound(false)
       .access_outbound(true)
       .out_buffer_size((frame_bytes * 4).clamp(1024 * 1024, 16 * 1024 * 1024) as u32)
       .create(&pipe_name)?;
   ```
   - `access_outbound(true)` + `access_inbound(false)` maps to `PIPE_ACCESS_OUTBOUND | FILE_FLAG_OVERLAPPED` [CITED: docs.rs/tokio/latest/tokio/net/windows/named_pipe/struct.ServerOptions.html].
   - `first_pipe_instance(true)` prevents pipe hijacking by another process.

2. **Spawn `ffmpeg.exe` and Connect Without Deadlock:**
   - Spawn `Command::new(ffmpeg_exe)` with `.creation_flags(CREATE_NO_WINDOW)` (`0x0800_0000` [VERIFIED: `src/encoder/discovery.rs:12`]), `.stdin(Stdio::null())`, `.stdout(Stdio::piped())`, `.stderr(Stdio::piped())`, `.kill_on_drop(true)`.
   - Immediately spawn two Tokio tasks to drain `stdout` (`BufReader::lines()`, parsing `out_time_us=`, `fps=`, `total_size=`, `speed=`, `progress=end`) and `stderr` (storing last ~50 lines in a bounded `VecDeque<String>` + logging via `tracing::warn!`). **Never** wait for FFmpeg exit before draining `stdout`/`stderr` — full OS pipe buffers (~4 KiB) will deadlock FFmpeg.
   - Await `server.connect()` inside `tokio::select!` against a `5s` startup timeout AND `child.wait()` (or a cancellation token). If FFmpeg exits immediately due to invalid flags or a broken HW driver, `connect()` is aborted cleanly instead of hanging forever.

3. **Bounded Drop-Oldest Feeder + Clean Pipe-EOF Stop:**
   - Feed frames through a bounded queue (`capacity = settings.advanced.frame_queue_limit.clamp(2, 16)`, default `5` [VERIFIED: `src/storage/config.rs:120`]). When full, pop the oldest frame (`drop_oldest`), increment `dropped_frames`, and push the newest frame.
   - Write each frame with `server.write_all(&frame_bytes).await`.
   - On `Stop`: stop the pacer, drain or flush the bounded queue, call `server.flush().await`, and **drop `server`** to close the Windows pipe handle. FFmpeg receives EOF on the rawvideo input, flushes encoder lookahead/B-frames, writes the MKV cues or MP4 `moov` atom, and exits with status `0`.
   - Await FFmpeg exit up to a bounded grace timeout (`15s`). If it exceeds the timeout, call `child.kill().await` and enter `Recovering`.

### Pattern 2: FFmpeg 9.0.2 Flags, BT.709, Containers & Quality Presets (`REC-03`)

All encoder flags below were verified directly against `.\bin\ffmpeg.exe -h encoder=<name>` and `-h muxer=mp4` on the bundled `9.0.2-essentials_build-www.gyan.dev` binary:

**Input & Color Pipeline (every recording):**
```text
-hide_banner -y
-f rawvideo -pix_fmt bgra -s <pipe_w>x<pipe_h> -r <fps> -i \\.\pipe\ur_video_<pid>_<seq>
[-vf scale=<out_w>:<out_h>:flags=lanczos]   # only when out_w != pipe_w || out_h != pipe_h
-pix_fmt yuv420p
-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv
```
- Verified global options in FFmpeg 9.0.2: `-colorspace`, `-color_primaries`, `-color_trc`, `-color_range` [VERIFIED: `.\bin\ffmpeg.exe -hide_banner -h full`].
- Note: `-y` is safe **only** because the output target is a newly generated unique `.part.<ext>` path verified not to exist.

**Container & Crash-Safety Flags:**
- **MP4** (`h264`, `h265` + `aac` in Phase 5; video-only in Phase 4):
  `-f mp4 -movflags +frag_keyframe+empty_moov+default_base_moof`
  [VERIFIED: `.\bin\ffmpeg.exe -hide_banner -h muxer=mp4`].
  *Why fragmented MP4:* Standard MP4 without fragmentation writes `moov` only at EOF; a mid-recording crash leaves an unplayable file. Fragmented MP4 writes `moof`+`mdat` at every keyframe so partial `.part.mp4` files remain recoverable.
- **MKV** (`h264`, `h265`, `av1` + `aac`/`libopus` in Phase 5; video-only in Phase 4):
  `-f matroska`
  MKV writes EBML clusters incrementally and is natively resilient to sudden termination.

**Encoder & 6-Preset Mapping (`Very low`, `Low`, `Balanced`, `High`, `Very high`, `Custom`):**

| Encoder ID | `Very low` | `Low` | `Balanced` (Default) | `High` | `Very high` |
|---|---|---|---|---|---|
| `libx264` | `-preset veryfast -crf 30` | `-preset veryfast -crf 26` | `-preset veryfast -crf 23` | `-preset fast -crf 19` | `-preset medium -crf 16` |
| `libx265` | `-preset veryfast -crf 32` | `-preset veryfast -crf 28` | `-preset veryfast -crf 24` | `-preset fast -crf 20` | `-preset medium -crf 17` |
| `libaom-av1` | `-usage realtime -cpu-used 8 -crf 42` | `-usage realtime -cpu-used 7 -crf 36` | `-usage realtime -cpu-used 6 -crf 30` | `-usage realtime -cpu-used 5 -crf 24` | `-usage realtime -cpu-used 4 -crf 20` |
| `*_nvenc` | `-preset p2 -rc vbr -cq 32` | `-preset p3 -rc vbr -cq 28` | `-preset p4 -rc vbr -cq 24` | `-preset p5 -rc vbr -cq 20` | `-preset p6 -rc vbr -cq 16` |
| `*_qsv` | `-preset veryfast -global_quality 32` | `-preset faster -global_quality 28` | `-preset fast -global_quality 24` | `-preset medium -global_quality 20` | `-preset slow -global_quality 16` |
| `*_amf` | `-preset speed -rc qvbr -qvbr_quality_level 32` | `-preset speed -rc qvbr -qvbr_quality_level 28` | `-preset balanced -rc qvbr -qvbr_quality_level 24` | `-preset quality -rc qvbr -qvbr_quality_level 20` | `-preset high_quality -rc qvbr -qvbr_quality_level 16` |

- `Custom`: uses user-configured CRF/CQ (`1..=51`, default `23`) or target bitrate (`-b:v <kbps>k -maxrate <kbps*1.5>k -bufsize <kbps*2>k`) with balanced speed preset.
- For `av1_nvenc`, `-cq` accepts `0..=63` [VERIFIED: `.\bin\ffmpeg.exe -h encoder=av1_nvenc`], so the `16..=32` range is valid across H.264/HEVC/AV1 NVENC.
- For `av1_amf`, `-preset` maps `high_quality=0`, `quality=30` (integer or named enum) [VERIFIED: `.\bin\ffmpeg.exe -h encoder=av1_amf`], while `h264_amf`/`hevc_amf` accept `speed`/`balanced`/`quality`/`high_quality` [VERIFIED: `.\bin\ffmpeg.exe -h encoder=h264_amf`].
- Add `-g <fps * 2>` (2-second keyframe interval) on all encoders so fragmented MP4 flushes `moof` fragments every 2 seconds and MKV seeking/recovery is crisp.

**Hardware Encoder Selection & Fallback (`D-02`):**
- `settings.advanced.hardware_encoding`: `"auto"`, `"nvenc"`, `"qsv"`, `"amf"`, `"software"`.
- Filter `DiscoveryReport.encoders` (`EncoderStatus::Available` [VERIFIED: `src/utils/types.rs:140-156`]) for the chosen `codec_family` (`"h264"`, `"hevc"`, `"av1"`).
- **Startup failure** (FFmpeg exits non-zero before receiving frames or within first 1–2s): automatically retry once with software fallback (`libx264` for H.264, `libx265` for HEVC, `libaom-av1` for AV1) and emit an informational banner in `AppSnapshot`.
- **Mid-recording failure** (FFmpeg exits non-zero after frames were written): transition to `Recovering`, preserve/recover the partial file first, transition to `Failed` with an actionable "Retry with Software Encoder" notice (`D-02`).

### Pattern 3: QPC CFR Pacer & Pause/Resume Timing (`REC-01`, `CAP-06`)

- `QpcClock::now_hns()` (`src/utils/clock.rs:43-45`) provides monotonic 100ns (HNS) timestamps.
- Tick interval: `frame_interval_hns = 10_000_000u64 / fps.max(1) as u64`.
- **Pause/Resume (`D-01`):**
  - Track `paused_accum_hns: u64` and `pause_started_hns: Option<u64>`.
  - On `Pause`: `pause_started_hns = Some(clock.now_hns())`. Pacer stops emitting frames to the pipe (holding the last frame), while `CaptureManagerHandle` may continue previewing.
  - On `Resume`: `paused_accum_hns += clock.now_hns().saturating_sub(start)`, `pause_started_hns = None`, and `next_tick_hns = clock.now_hns()` so no burst of catch-up frames is emitted!
  - Effective recording elapsed HNS = `now_hns - session_start_hns - paused_accum_hns`.
- **Even-Dimension Aspect-Ratio Scaling (`CAP-06`, `D-01`):**
  ```rust
  pub fn compute_target_dimensions(src_w: u32, src_h: u32, setting: &str) -> (u32, u32) {
      let even = |v: u32| (v & !1).max(2);
      if setting == "original" {
          return (even(src_w), even(src_h));
      }
      // Parse "WxH" (e.g. "1920x1080", "1280x720", or custom)
      // Fit within (max_w, max_h) preserving src_w:src_h aspect ratio, then even()
  }
  ```
- **Mid-Recording Window Resize Guard:**
  `rawvideo` pipe dimensions `pipe_w x pipe_h` are locked when FFmpeg starts. If `RawCaptureFrame` arrives with `frame.width != pipe_w || frame.height != pipe_h`, normalize (crop/center-pad with black BGRA or fast nearest-neighbor fit) into a reusable `pipe_w * pipe_h * 4` scratch buffer before pushing to the pipe.

### Pattern 4: 9-State Lifecycle & Crash Recovery (`REC-01`, `REC-04`)

```rust
pub enum RecordingState {
    Idle,
    Initializing,
    Recording,
    Paused,
    Stopping,
    Finalizing,
    Completed,
    Failed,
    Recovering,
}
```
- **Non-Overwriting Filenames (`REC-04`):**
  - Generate `Recording_YYYY-MM-DD_HH-MM-SS.<ext>`. If it already exists on disk, append `_2`, `_3`, ... until `final_path` does not exist.
  - Active temp file: `<output_dir>/.Recording_YYYY-MM-DD_HH-MM-SS.<pid>.part.<ext>` (in the same directory as `final_path` so final `std::fs::rename` is an atomic same-volume rename, never cross-device!).
- **Crash Recovery (`D-04`):**
  - On unexpected FFmpeg exit (non-zero exit code or pipe broken while `Recording`/`Paused`), transition `-> Recovering`:
    1. If `.part.<ext>` exists and `metadata.len() > 0`:
       - For MKV (or fragmented MP4), run:
         `ffmpeg.exe -hide_banner -y -err_detect ignore_err -i <part_path> -c copy <recovered_unique_path>`
         with `CREATE_NO_WINDOW` and a 30s timeout.
       - If remux succeeds (exit 0 and `recovered_unique_path.len() > 0`), remove `.part.<ext>` (or keep if remux failed), log diagnostics, and transition to `Completed` (with warning banner that recording was recovered after interruption) or `Failed` (with preserved file path!).
       - If remux fails, **keep** `.part.<ext>` on disk, log stderr to `logs/`, and transition to `Failed` with the preserved file path.

### Anti-Patterns to Avoid
- **Blocking `ConnectNamedPipe` without process monitoring:** If `ffmpeg.exe` fails on bad arguments before opening the pipe, synchronous `ConnectNamedPipe` hangs forever. Always race `server.connect()` against `child.wait()` / timeout.
- **Unbuffered/un-drained `stdout`/`stderr`:** Always spawn concurrent reader tasks before writing frames.
- **Unbounded `mpsc::unbounded_channel` for video frames:** At 1080p60 BGRA (~8 MB/frame = ~480 MB/s), an unbounded channel OOMs in seconds if FFmpeg stalls. Always use bounded drop-oldest queues (`frame_queue_limit`, default 5).
- **Writing `ffmpeg.exe` paths or user filenames via `cmd.exe /C`:** Always pass discrete arguments to `tokio::process::Command::new(&ffmpeg_exe)`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Video scaling & BGRA→YUV420p | Custom SIMD YUV converter in Phase 4 | FFmpeg `-vf scale=...:flags=lanczos -pix_fmt yuv420p` | FFmpeg's `libswscale` handles Lanczos + BT.709 matrix conversion accurately (GPU NV12 is Phase 8) |
| MP4/MKV muxing & crash repair | Custom EBML/ISOBMFF atom writer | Bundled `ffmpeg.exe` (`+frag_keyframe+empty_moov+default_base_moof`, `matroska`, `-err_detect ignore_err -c copy`) | Container muxing and broken-cluster recovery have deep edge cases |
| Named pipe overlapped I/O | Raw `OVERLAPPED` + `CreateEventW` + `GetOverlappedResult` | `tokio::net::windows::named_pipe::ServerOptions` | Built into `tokio` (`net` feature already enabled), IOCP-backed, `Send`, clean EOF on drop |
| Disk space & writability guard | Custom Win32 wrappers | Existing `storage::validate_output_directory` (`src/storage/paths.rs:280`) | Already implemented and tested with `GetDiskFreeSpaceExW` + `create_new` probe |

## Common Pitfalls

### Pitfall 1: `CaptureManagerHandle` Not Running When `preview_enabled == false`
**What goes wrong:** In `src/app.rs:403-412`, `CaptureManagerHandle` is only started when `current_settings.advanced.preview_enabled` is `true`. If a user disables preview to save CPU/GPU and clicks Start Recording, no frames would arrive!
**How to avoid:** On `StartRecording`, ensure `CaptureManagerHandle` is started (with `settings.recording.cursor_visible`) even if `preview_enabled == false`, and attach the recording frame sink to it.

### Pitfall 2: Pipe Write Stalls Blocking `CaptureManagerHandle`
**What goes wrong:** If `CaptureManagerHandle` writes directly to the named pipe or blocks on `pacer` channel send, a slow encoder stalls live preview and `FrameFreshnessMonitor`.
**How to avoid:** `CaptureManagerHandle` pushes into a capacity-1 `Arc<Mutex<Option<RawCaptureFrame>>>` (or `crossbeam_channel::bounded(1)` with drop-oldest) — never blocking.

### Pitfall 3: Odd Dimensions Breaking `yuv420p`
**What goes wrong:** Windows apps resized arbitrarily often have odd width/height (e.g. `1279x721`), causing `libx264`/`nvenc` with `-pix_fmt yuv420p` to fail with `"width not divisible by 2"`.
**How to avoid:** Enforce `(w & !1).max(2)` and `(h & !1).max(2)` on both `pipe_w/pipe_h` and `out_w/out_h` before spawning FFmpeg.

### Pitfall 4: `AMF` AV1 Preset Name Difference
**What goes wrong:** `h264_amf` and `hevc_amf` accept `-preset balanced`, whereas `av1_amf` in FFmpeg 9.0.2 only defines `high_quality` (`0`) and `quality` (`30`) [VERIFIED: `.\bin\ffmpeg.exe -h encoder=av1_amf`].
**How to avoid:** Map `av1_amf` presets explicitly to `quality` / `high_quality` (or numeric `0..=100`), tested in `presets.rs` unit tests.

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| Rust toolchain (`cargo`/`rustc`) | Build & unit tests | ✓ | `1.100.0` (in `%USERPROFILE%\.cargo\bin`) | — |
| Bundled `bin/ffmpeg.exe` | Video encoding & recovery | ✓ | `9.0.2-essentials_build-www.gyan.dev` | — |
| Bundled `bin/ffprobe.exe` | Stream verification in tests | ✓ | `9.0.2-essentials_build-www.gyan.dev` | — |

## Validation Architecture

`workflow.nyquist_validation` is `true` in `.planning/config.json:25`.

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust `cargo test` (`lib` unit tests + integration tests) |
| Config file | `Cargo.toml` |
| Quick run command | `cargo test --lib recorder` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CAP-06 | Aspect-ratio even-dim scaling & custom FPS validation | unit | `cargo test --lib recorder::pacer::tests` | ❌ Wave 0 |
| REC-01 | 9-state lifecycle transitions, QPC Pause/Resume offset, bounded drop-oldest queue | unit | `cargo test --lib recorder::state::tests` | ❌ Wave 0 |
| REC-02 | Named-pipe raw BGRA streaming to bundled `ffmpeg.exe` + clean EOF exit 0 | integration | `cargo test --test recording_pipeline` | ❌ Wave 0 |
| REC-03 | MP4/MKV preset arg generation, BT.709 tags, HW->SW fallback selection | unit | `cargo test --lib recorder::presets::tests` | ❌ Wave 0 |
| REC-04 | Non-overwriting unique filenames, `.part.<ext>` atomic rename, MKV `-c copy` recovery | integration | `cargo test --lib recorder::recovery::tests` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib recorder`
- **Per wave merge:** `cargo test && cargo clippy --all-targets -- -D warnings`
- **Phase gate:** Full suite green + manual live window/display MP4 & MKV recording check before `/gsd-verify-work`

### Wave 0 Gaps
- [ ] `src/recorder/mod.rs` (+ submodules `state.rs`, `pacer.rs`, `pipe_writer.rs`, `presets.rs`, `recovery.rs`)
- [ ] `tests/recording_pipeline.rs` — real bundled `bin/ffmpeg.exe` named-pipe MP4/MKV end-to-end & crash-recovery test

## Security Domain

`security_enforcement` is `true` and `security_asvs_level` is `1` in `.planning/config.json:50-51`.

### Applicable ASVS Categories

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Offline single-user desktop app |
| V3 Session Management | no | No remote sessions |
| V4 Access Control | yes | Named pipe `first_pipe_instance(true)` + `CREATE_NO_WINDOW`; `ffmpeg.exe` resolved strictly from `AppPaths` |
| V5 Input Validation | yes | Validate custom FPS (`1..=120`), custom resolution (even, bounded), output dir (`validate_output_directory`), and discrete `Command::args` (zero shell interpolation) |
| V6 Cryptography | no | No custom crypto |

### Known Threat Patterns for Native Subprocess & Named-Pipe Recorder

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Command / argument injection via filenames or settings | Tampering | Pass discrete `OsString`/`&str` args to `tokio::process::Command::args`; never invoke `cmd.exe` |
| Named pipe squatting by local process | Spoofing / DoS | Use `first_pipe_instance(true)` and unique `<pid>_<seq>` pipe name |
| Silent data loss / file overwrite | Tampering / Repudiation | Unique non-overwriting filename check + `.part.<ext>` atomic rename only on `Completed` |
| Unbounded memory growth / OOM DoS | Denial of Service | Bounded drop-oldest queues (`frame_queue_limit`), bounded stderr ring buffer |

## Sources

### Primary (HIGH confidence)
- `.\bin\ffmpeg.exe -version`, `-h encoder=h264_nvenc`, `-h encoder=av1_nvenc`, `-h encoder=h264_qsv`, `-h encoder=av1_qsv`, `-h encoder=h264_amf`, `-h encoder=av1_amf`, `-h encoder=libx264`, `-h encoder=libaom-av1`, `-h muxer=mp4`, `-h full` (local FFmpeg `9.0.2-essentials_build-www.gyan.dev`)
- Codebase files: `Cargo.toml`, `src/encoder/discovery.rs`, `src/storage/config.rs`, `src/storage/paths.rs`, `src/capture/mod.rs`, `src/capture/backend.rs`, `src/utils/clock.rs`, `src/utils/types.rs`, `src/app.rs`, `src/ui/recording.rs`, `src/ui/dashboard.rs`
- `prd.txt` (§3.7–3.8, §5.2–5.4, §13, §14.3–14.5)

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all crates already in `Cargo.toml` and compiled
- Architecture: HIGH — named-pipe, QPC pacer, and FFmpeg 9.0.2 flags verified against local binary and codebase
- Pitfalls: HIGH — identified directly from existing `src/app.rs` preview-only capture gating and FFmpeg 9.0.2 encoder help

**Research date:** 2026-11-25
**Valid until:** 2026-12-25 (stable local toolchain & bundled FFmpeg 9.0.2)
