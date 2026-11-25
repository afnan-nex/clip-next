# Phase 4: Video Recording Pipeline & Crash-Safe Muxing — Context

**Gathered:** 2026-11-25
**Status:** Ready for planning
**Requirements:** CAP-06, REC-01, REC-02, REC-03, REC-04

<domain>
## Phase Boundary

Wire live capture frames into bounded drop-oldest queues, a monotonic QPC constant-frame-rate (CFR) pacer, dedicated overlapped Windows named-pipe video writer threads feeding bundled `ffmpeg.exe` (with continuous `stdout`/`stderr` draining, BT.709 color tags, and clean pipe-EOF finalization), MP4/MKV container and 6-tier quality preset encoding with hardware encoder selection and software fallback, 9-state recording lifecycle management, crash-safe temporary/MKV preservation & recovery, and Phase 4 UI controls.

Audio capture/mixing (WASAPI loopback/mic) belongs to Phase 5 (`AUD-01`..`AUD-06`), target-size compression/history DB belongs to Phase 6 (`CMP-*`, `HIS-01`), and GPU NV12 conversion belongs to Phase 8 (`REC-05`).
</domain>

<decisions>
## Implementation Decisions

### CFR Pacer & Pause/Resume Timing (`REC-01`, `CAP-06`)
- **D-01:** Use a monotonic QPC constant-frame-rate (CFR) pacer configured for `15`, `24`, `30`, `60`, or custom FPS (`settings.recording.fps`) and original or aspect-ratio-preserving custom resolution scaling (`settings.recording.resolution`, ensuring even dimensions for YUV420p encoding) plus `settings.recording.cursor_visible`. On each pacer tick during `Recording`, emit the latest fresh frame (or duplicate the last frame if no new frame arrived); across `Paused` -> `Recording` resume, accumulate paused duration in a QPC offset so output video timestamps are continuous with zero gap or speedup.

### Hardware Encoder Selection & Software Fallback (`REC-03`)
- **D-02:** Support **MP4** (`H.264`/`H.265`) and **MKV** (`H.264`/`H.265`/`AV1`) across all 6 quality presets (`Very low`, `Low`, `Balanced`, `High`, `Very high`, `Custom`) using probed hardware encoders (`NVENC`, `Quick Sync`, `AMF`) from Phase 1's `DiscoveryReport`. If a selected hardware encoder fails at startup/init, automatically fall back to software (`libx264`/`libx265`) and surface an informational notice; if a hardware encoder fails mid-recording, preserve the partial/MKV file first and offer a software-encoder retry.

### Named-Pipe IPC & Crash-Safe Muxing (`REC-02`, `REC-04`)
- **D-03:** Feed raw BGRA frames (`-f rawvideo -pix_fmt bgra`) to bundled `ffmpeg.exe` (`CREATE_NO_WINDOW`) over a dedicated Windows named pipe (`\\.\pipe\ur_video_<pid>_<seq>`) from a bounded drop-oldest queue, while continuously draining `stdout`/`stderr` (`-progress pipe:1 -nostats`) on background reader tasks and tagging output streams with explicit BT.709 color metadata (`-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv`). Stop closes the video pipe cleanly (EOF) and awaits FFmpeg exit up to a bounded grace timeout before terminating.
- **D-04:** Write active recordings to a non-overwriting temporary file (`.part.<ext>` or MKV) and atomically rename to the final unique filename only on `Completed` (never silently overwriting existing recordings). On unexpected FFmpeg exit or crash, preserve the partial/MKV output, transition through `Recovering` -> `Failed`/`Completed` by attempting `ffmpeg -c copy` MKV remux recovery when applicable, and write structured diagnostics to `logs/`.

### Phase 4 Recording & Configuration UI (`CAP-06`, `REC-01`..`REC-04`)
- **D-05:** Wire the **Recording** view (`Start`, `Pause`/`Resume`, `Stop`, 9-state lifecycle badge, elapsed timer, container/codec/preset/hardware-encoder selectors, FPS/resolution/cursor configuration, disk-space pre-check warning, and crash-recovery banner) plus compact `Start`/`Pause`/`Stop` controls and status badge on **Dashboard**, keeping zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact module split under `src/recorder/` (e.g., `state.rs`, `pacer.rs`, `pipe_writer.rs`, `presets.rs`, `recovery.rs`, `mod.rs`) and `ffmpeg` CLI flags per quality preset (`-crf`/`-cq`/`-qp`, `-preset`).
- Overlapped vs synchronous `WriteFile` implementation details inside the dedicated pipe writer thread (provided the UI and capture threads never block on pipe I/O).
</decisions>

<canonical_refs>
## Canonical References

- `prd.txt` — §3.7–3.8 (Recording Pipeline & Presets), §13 (RecordingSettings), §14.3–14.5 (Named Pipes, QPC Pacer, Crash Recovery)
- `.planning/REQUIREMENTS.md` — `CAP-06`, `REC-01`, `REC-02`, `REC-03`, `REC-04`
- `.planning/ROADMAP.md` — Phase 4 Goal & Success Criteria
- `src/encoder/discovery.rs` — Startup `DiscoveryReport` & `CREATE_NO_WINDOW`
- `src/storage/config.rs` — `RecordingSettings` (`format`, `video_codec`, `fps`, `resolution`, `output_directory`, `cursor_visible`)
- `src/capture/mod.rs` — `CaptureManagerHandle` and `RawCaptureFrame` producer pipeline
</canonical_refs>

<deferred>
## Deferred Ideas

- WASAPI system audio & microphone capture, meters, resampling, and A/V sync (Phase 5)
- Target-size compression & persistent recording history SQLite database (Phase 6)
- Full 7-view UI polish, global hotkeys, and system tray (Phase 7)
- GPU-assisted BGRA-to-NV12 conversion & 30-minute endurance soak tests (Phase 8)
</deferred>
