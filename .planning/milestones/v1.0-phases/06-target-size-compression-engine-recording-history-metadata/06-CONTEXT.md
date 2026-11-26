# Phase 6: Target-Size Compression Engine & Recording History Metadata — Context

**Gathered:** 2026-11-26
**Status:** Ready for planning
**Requirements:** CMP-01, CMP-02, CMP-03, CMP-04, HIS-01

<domain>
## Phase Boundary

Inspect source media files via bundled `ffprobe.exe` (duration, resolution, FPS, codecs, audio streams, handling `duration: N/A`, VFR, missing audio, and audio-only inputs), compute target video bitrates `V = 8(S - O)/T - A` with configurable container overhead & safety margins, execute asynchronous compression with progress & cancellation across all 4 modes (`Target size` MB/GB, `Target quality`, `Reduce by percentage`, `Custom bitrate`) targeting MP4, MKV, or WebM (`VP9`/`AV1` + `Opus`), verify final output size without overwriting/deleting originals, and persist recording & compression metadata independently in `history.json` behind a SQLite-ready `HistoryStore` trait.

Full Recording History browsing/file actions (`HIS-02`) and remaining 7-view UI polish/shortcuts (`UI-01`..`UI-03`) belong to Phase 7, and GPU NV12 + 30-minute soak testing belong to Phase 8.
</domain>

<decisions>
## Implementation Decisions

### FFprobe Inspection & Target Bitrate Math (`CMP-01`, `CMP-02`)
- **D-01:** Inspect source videos with bundled `bin/ffprobe.exe` (`-v quiet -print_format json -show_format -show_streams`) asynchronously with `CREATE_NO_WINDOW`. Handle `duration: N/A` (fallback to stream duration or packet/frame estimation), VFR (`r_frame_rate` vs `avg_frame_rate`), missing audio streams (`audio_bitrate = 0`, omit audio muxing), and reject/flag audio-only inputs cleanly before compression.
- **D-02:** Compute target video bitrate `V = 8(S - O)/T - A` where `S` is target bytes, `O` is container overhead + configurable safety margin (default `2%` + container-specific muxing overhead), `T` is duration in seconds, and `A` is total audio bitrate. Surface live estimated output size, feasibility warnings (when `V` falls below minimum usable floor or source is already smaller than target), and `GetDiskFreeSpaceExW` disk-space warnings prior to encoding.

### Two-Pass / Multipass Compression & Size Verification (`CMP-03`, `CMP-04`)
- **D-03:** Support all 4 compression modes (`Target size` MB/GB, `Target quality`, `Reduce by percentage`, `Custom bitrate`) into **MP4** (`H.264`/`H.265` + `AAC`), **MKV** (`H.264`/`H.265`/`AV1` + `AAC`/`Opus`), and **WebM** (`VP9`/`AV1` + `Opus`). Software encoders (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`) use true 2-pass (`-pass 1` / `-pass 2` with unique per-job temp passlog files cleaned up on completion/cancel); hardware encoders (`NVENC`, `Quick Sync`, `AMF`) use native multipass/lookahead + `-maxrate`/`-bufsize` (with automatic software 2-pass fallback on error).
- **D-04:** Write compressed outputs to `.part.<ext>` and atomically rename to a non-overwriting unique destination filename (never overwriting or deleting the original). Verify final output byte size against target: report exact size, compression percentage, and if target size is exceeded, keep the output and offer a one-click tighter re-encode rather than silently deleting it.

### Recording History Store & Compression UI (`HIS-01`, `CMP-01`..`CMP-04`)
- **D-05:** Define a SQLite-ready `HistoryStore` trait backed by atomic-write `history.json` (`config/history.json` or `AppPaths::history_json()`), automatically persisting completed recordings (filename, ISO-8601 timestamp, duration, resolution, FPS, size, audio config, format, compression state) and linking compressed outputs without mutating/deleting originals.
- **D-06:** Wire the **Compression** view with native file picker (`rfd`, STA UI thread), FFprobe metadata summary, 4-mode selector, MP4/MKV/WebM & encoder options, live bitrate/size estimate & feasibility/disk warnings, async progress + Cancel, and final size verification + tighter-retry banner, keeping zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact module split under `src/compression/` (e.g. `probe.rs`, `bitrate.rs`, `presets.rs`, `job.rs`, `mod.rs`) and `src/storage/history.rs`.
- Exact per-encoder two-pass / multipass FFmpeg 9.0.2 flags (`-b:v`, `-maxrate`, `-bufsize`, `-passlogfile`, `-multipass fullres` / `-rc vbr` / `-look_ahead`).
</decisions>

<canonical_refs>
## Canonical References

- `prd.txt` — §3.10 (Target-Size Compression Engine), §3.11 (Recording History), §13 (CompressionSettings)
- `.planning/REQUIREMENTS.md` — `CMP-01`..`CMP-04`, `HIS-01`
- `.planning/ROADMAP.md` — Phase 6 Goal & Success Criteria
- `src/storage/config.rs` — `CompressionSettings` (`default_mode`, `target_size`, `target_container`, `safety_margin_percent`)
- `src/storage/paths.rs` — `AppPaths` (`ffprobe_exe`, `ffmpeg_exe`, `temp_dir`, `config_dir`)
- `src/encoder/discovery.rs` — `DiscoveryReport` probed video/audio encoders & `CREATE_NO_WINDOW`
- `src/recorder/recovery.rs` — Non-overwriting unique path & atomic rename patterns
</canonical_refs>

<deferred>
## Deferred Ideas

- Full Recording History browsing & file actions (`Open file`, `Open folder`, `Play`, `Compress`, `Rename`, `Delete`) (`HIS-02`, Phase 7)
- Full 7-view UI polish, Dark/Light themes, keyboard shortcuts (`UI-01`..`UI-03`, Phase 7)
- GPU-assisted BGRA-to-NV12 conversion & 30-minute soak tests (`REC-05`, `FND-05`, Phase 8)
</deferred>
