# Phase 6: Target-Size Compression Engine & Recording History Metadata - Research

**Researched:** 2026-11-26
**Domain:** FFprobe 9.0.2 media inspection, overhead-budgeted target-size bitrate calculation, FFmpeg 9.0.2 two-pass / hardware multipass compression (MP4 / MKV / WebM), atomic non-overwriting output & size verification, and SQLite-ready `history.json` metadata persistence
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Inspect source videos with bundled `bin/ffprobe.exe` (`-v quiet -print_format json -show_format -show_streams`) asynchronously with `CREATE_NO_WINDOW`. Handle `duration: N/A` (fallback to stream duration or packet/frame estimation), VFR (`r_frame_rate` vs `avg_frame_rate`), missing audio streams (`audio_bitrate = 0`, omit audio muxing), and reject/flag audio-only inputs cleanly before compression.
- **D-02:** Compute target video bitrate `V = 8(S - O)/T - A` where `S` is target bytes, `O` is container overhead + configurable safety margin (default `2%` + container-specific muxing overhead), `T` is duration in seconds, and `A` is total audio bitrate. Surface live estimated output size, feasibility warnings (when `V` falls below minimum usable floor or source is already smaller than target), and `GetDiskFreeSpaceExW` disk-space warnings prior to encoding.
- **D-03:** Support all 4 compression modes (`Target size` MB/GB, `Target quality`, `Reduce by percentage`, `Custom bitrate`) into **MP4** (`H.264`/`H.265` + `AAC`), **MKV** (`H.264`/`H.265`/`AV1` + `AAC`/`Opus`), and **WebM** (`VP9`/`AV1` + `Opus`). Software encoders (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`) use true 2-pass (`-pass 1` / `-pass 2` with unique per-job temp passlog files cleaned up on completion/cancel); hardware encoders (`NVENC`, `Quick Sync`, `AMF`) use native multipass/lookahead + `-maxrate`/`-bufsize` (with automatic software 2-pass fallback on error).
- **D-04:** Write compressed outputs to `.part.<ext>` and atomically rename to a non-overwriting unique destination filename (never overwriting or deleting the original). Verify final output byte size against target: report exact size, compression percentage, and if target size is exceeded, keep the output and offer a one-click tighter re-encode rather than silently deleting it.
- **D-05:** Define a SQLite-ready `HistoryStore` trait backed by atomic-write `history.json` (`config/history.json` or `AppPaths::history_json()`), automatically persisting completed recordings (filename, ISO-8601 timestamp, duration, resolution, FPS, size, audio config, format, compression state) and linking compressed outputs without mutating/deleting originals.
- **D-06:** Wire the **Compression** view with native file picker (`rfd`, STA UI thread), FFprobe metadata summary, 4-mode selector, MP4/MKV/WebM & encoder options, live bitrate/size estimate & feasibility/disk warnings, async progress + Cancel, and final size verification + tighter-retry banner, keeping zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact module split under `src/compression/` (e.g. `probe.rs`, `bitrate.rs`, `presets.rs`, `job.rs`, `mod.rs`) and `src/storage/history.rs`.
- Exact per-encoder two-pass / multipass FFmpeg 9.0.2 flags (`-b:v`, `-maxrate`, `-bufsize`, `-passlogfile`, `-multipass fullres` / `-rc vbr` / `-look_ahead`).

### Deferred Ideas (OUT OF SCOPE)
- Full Recording History browsing & file actions (`Open file`, `Open folder`, `Play`, `Compress`, `Rename`, `Delete`) (`HIS-02`, Phase 7)
- Full 7-view UI polish, Dark/Light themes, keyboard shortcuts (`UI-01`..`UI-03`, Phase 7)
- GPU-assisted BGRA-to-NV12 conversion & 30-minute soak tests (`REC-05`, `FND-05`, Phase 8)
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| **CMP-01** | Application inspects source videos via bundled `ffprobe.exe` (duration, resolution, FPS, codecs, audio streams, handling edge cases such as `duration: N/A`, VFR, missing audio, or audio-only inputs) | Verified `bin/ffprobe.exe` 9.0.2 JSON schema on MP4, MKV (`tags.DURATION` when stream `duration` is absent), WebM, and audio-only `.m4a`; defined multi-tier duration fallback and VFR (`r_frame_rate` vs `avg_frame_rate`) detection. |
| **CMP-02** | Compression engine calculates target video bitrate `V = 8(S - O)/T - A` with configurable container overhead/safety margin, warns on infeasible bitrates or low disk space, and shows live estimated output size and quality impact | Formalized `V = 8(S - O)/T - A` with container muxing overhead (`MP4` 0.8%, `MKV` 0.6%, `WebM` 1.0%) + configurable `safety_margin_percent` (default 2%), minimum floor warnings (`< 150 kbps`), source-already-smaller checks, and `storage::validate_output_directory` (`GetDiskFreeSpaceExW`). |
| **CMP-03** | User can compress recordings asynchronously with progress and cancellation across 4 modes (`Target size` MB/GB, `Target quality`, `Reduce by percentage`, `Custom bitrate`) targeting MP4, MKV, or WebM (`VP9`/`AV1` + `Opus`), using true 2-pass (`-pass 1`/`-pass 2` with per-job temp passlogs) for software encoders and native multipass/lookahead flags for hardware encoders | Empirically verified `bin/ffmpeg.exe` 9.0.2 2-pass flags for `libx264`, `libx265` (`-pass 1 -passlogfile` works; `-x265-params` with Windows drive `:` fails!), `libvpx-vp9`, `libaom-av1`, hardware flags (`-multipass`, `-rc`, `-look_ahead`), and `-progress pipe:1 -nostats` (`out_time_us`, `progress=end`). |
| **CMP-04** | Compression verifies final output byte size against the target, reports compression percentage/results, and never silently deletes or overwrites the original recording | Reuses `src/recorder/recovery.rs` `.part.<ext>` + `finalize_atomic_rename` (`hard_link` / `create_new`) non-overwriting pattern; computes actual byte delta, reduction %, and offers one-click tighter re-encode if target size is exceeded. |
| **HIS-01** | Application persists recording metadata independently (`history.json`, SQLite-ready store) including filename, date, duration, resolution, FPS, file size, audio config, format, and compression status | Designed `HistoryStore` trait in `src/storage/history.rs` backed by `save_atomic` (`src/storage/config.rs` pattern) at `AppPaths::history_json()`, hooked into `src/app.rs` recording completion (`poll_active_recording` / `stop_recording_session`) and compression completion. |
</phase_requirements>

## Project Constraints (from GEMINI.md)

- **Language & UI:** Rust (`edition = "2024"`, `rust-version = "1.95"`) with `egui`/`eframe` (`0.37.0`) — native, lightweight, zero CDN/remote asset dependencies.
- **Thread Boundaries:** Strict COM STA on the UI thread (`rfd` file dialogs must run on the STA UI thread) and COM MTA on the Tokio worker (`src/app.rs` coordinator). Zero `windows` crate imports in `src/ui/*`.
- **Media Pipeline:** Bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` invoked directly via `tokio::process::Command` with `CREATE_NO_WINDOW` (`0x0800_0000`), discrete argument arrays (no shell interpolation), and `kill_on_drop(true)`. Zero dependency on system FFmpeg or OBS.
- **Reliability & Safety:** Non-blocking UI thread, never silently overwrite or delete existing recordings, validate all FFmpeg arguments/paths without shell injection, and clean up per-job temp passlogs/partial files safely.
- **Offline & Privacy:** Full core functionality with zero internet connectivity and zero remote telemetry.

## Summary

Phase 6 delivers two tightly coupled capabilities: the **Target-Size Compression Engine** (`CMP-01`..`CMP-04`) and **Independent Recording History Metadata** (`HIS-01`). All required Rust dependencies—including `tokio 1.54.1`, `tokio-util 0.7.20`, `serde 1.0.229`, `serde_json 1.0.154`, `chrono 0.4.45`, `rfd 0.18.0`, and `thiserror 2.0.21`—are already declared in `Cargo.toml` [VERIFIED: Cargo.toml:52-66], and bundled `ffmpeg.exe` / `ffprobe.exe` (`9.0.2-essentials_build-www.gyan.dev`) are staged in `bin/` [VERIFIED: local binary execution]. No new external crates are required.

Empirical testing against the bundled `bin/ffprobe.exe` and `bin/ffmpeg.exe` 9.0.2 binaries surfaced two critical implementation details that prevent subtle Windows bugs:
1. **MKV stream duration absence:** In Matroska/WebM files probed by `ffprobe.exe 9.0.2`, video/audio stream objects omit the top-level `"duration"` key and instead store `"tags": { "DURATION": "00:00:02.000000000" }` alongside `format.duration` [VERIFIED: local `bin/ffprobe.exe` run]. The probe parser must check `format.duration`, then `stream.duration`, then `stream.tags.DURATION` (`HH:MM:SS.nnnnnnnnn`), then packet-count / frame-rate estimation (`nb_frames / avg_fps`), and finally a `-count_packets` fallback when all headers report `N/A`.
2. **`libx265` Windows passlog path colon bug:** Passing Windows paths like `C:\...` inside `-x265-params "pass=2:stats=C:\..."` fails with `Error setting option x265-params ... Invalid argument` because `:` is `x265-params`'s option separator [VERIFIED: local `bin/ffmpeg.exe` run]. Standard FFmpeg `-pass 1 -passlogfile <prefix>` and `-pass 2 -passlogfile <prefix>` work natively in FFmpeg 9.0.2 for **all four** software encoders (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`), creating `<prefix>-0.log` (plus `.mbtree` for x264 and `.cutree` for x265) inside a per-job `temp_dir/compress_<id>/` folder that can be removed atomically via `fs::remove_dir_all`.

**Primary recommendation:** Implement `src/compression/` (`probe.rs`, `bitrate.rs`, `presets.rs`, `job.rs`, `mod.rs`) and `src/storage/history.rs` (`HistoryStore` trait + `JsonHistoryStore`), reusing `src/recorder/recovery.rs`'s `.part.<ext>` + `finalize_atomic_rename` and `src/storage/config.rs`'s `save_atomic` patterns, and wire them through `UiAction`/`UiCommand`/`AppSnapshot` in `src/app.rs` and `src/ui/compression.rs`.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Native file picker (`rfd::FileDialog`) | Browser / Client (`src/ui/compression.rs` on STA UI thread) | — | Win32 `IFileDialog` requires COM STA (`COINIT_APARTMENTTHREADED`), which only the `eframe` UI thread satisfies. |
| FFprobe media inspection (`CMP-01`) | API / Backend (`src/compression/probe.rs` on MTA Tokio worker) | — | Subprocess I/O must never block the UI thread; runs async with `CREATE_NO_WINDOW` and timeout. |
| Bitrate calculation & feasibility (`CMP-02`) | API / Backend (`src/compression/bitrate.rs`, pure functions) | Browser / Client (instant UI preview) | Pure deterministic math can be called synchronously on UI slider/input changes for live feedback and re-validated by the worker before spawning FFmpeg. |
| 2-pass / multipass FFmpeg execution (`CMP-03`) | API / Backend (`src/compression/job.rs` on MTA Tokio worker) | — | Long-running subprocesses, `-progress pipe:1` parsing, `CancellationToken`, hardware-to-software fallback, and passlog cleanup belong off the UI thread. |
| Atomic `.part.<ext>` output & size check (`CMP-04`) | Database / Storage (`src/recorder/recovery.rs` + `src/compression/job.rs`) | — | Ensures originals are never overwritten or deleted; verifies final byte size before updating snapshot/history. |
| History persistence (`HIS-01`) | Database / Storage (`src/storage/history.rs` behind `HistoryStore` trait) | API / Backend (`src/app.rs` hooks) | Decouples `history.json` atomic persistence from future Phase 7/v2 SQLite (`rusqlite`) migration. |

## Standard Stack

All dependencies needed for Phase 6 are already present in `Cargo.toml` [VERIFIED: Cargo.toml:17-75]:

| Library | Version | Purpose in Phase 6 | Source |
|---------|---------|-------------------|--------|
| `tokio` | `1.54.1` | Async `ffprobe.exe` / `ffmpeg.exe` subprocesses, `BufReader` line streaming on `-progress pipe:1`, timeouts | `[VERIFIED: Cargo.toml:52]` |
| `tokio-util` | `0.7.20` | `CancellationToken` for aborting active inspection or 2-pass compression jobs cleanly | `[VERIFIED: Cargo.toml:53]` |
| `serde` / `serde_json` | `1.0.229` / `1.0.154` | Deserialize `ffprobe -print_format json` output; serialize `config/history.json` | `[VERIFIED: Cargo.toml:57-58]` |
| `chrono` | `0.4.45` | ISO-8601 UTC timestamps (`Utc::now().to_rfc3339()`) for `HistoryEntry` and corrupt backup suffixes | `[VERIFIED: Cargo.toml:64]` |
| `rfd` | `0.18.0` | Native Windows `FileDialog` on the STA UI thread for picking source video & output folder | `[VERIFIED: Cargo.toml:65]` |
| `thiserror` / `anyhow` | `2.0.21` / `1.0.105` | Structured `CompressionError` / `HistoryError` enums and coordinator propagation | `[VERIFIED: Cargo.toml:62-63]` |
| `tracing` | `0.1.44` | Structured logs for probe edge cases, bitrate math, pass 1/2 transitions, and size verification | `[VERIFIED: Cargo.toml:59]` |
| Bundled `ffmpeg.exe` / `ffprobe.exe` | `9.0.2` | `Gyan.dev` `9.0.2-essentials_build` static binaries in `bin/` | `[VERIFIED: local execution]` |

**No new packages are added in Phase 6.** (`Package Legitimacy Audit` not applicable — zero external package installations.)

## Architecture Patterns

### System Architecture Diagram

```
[STA UI Thread: src/ui/compression.rs]
   |-- rfd::FileDialog::new().pick_file() (STA-only)
   |-- Emits UiAction::InspectMedia(PathBuf) / StartCompression(CompressionJobRequest) / CancelCompression
   v
[Coordinator Bridge: src/app.rs (UiCommand -> MTA Tokio Worker)]
   |
   +--> [1. Probe: src/compression/probe.rs]
   |       `-- bin/ffprobe.exe -v quiet -print_format json -show_format -show_streams
   |           (handles duration: N/A, MKV tags.DURATION, VFR, no-audio, audio-only)
   |
   +--> [2. Bitrate & Disk Check: src/compression/bitrate.rs + storage::validate_output_directory]
   |       `-- V = 8(S - O)/T - A (safety_margin_percent + container overhead)
   |       `-- Checks: V >= floor, target < source, GetDiskFreeSpaceExW >= S * 1.1
   |
   +--> [3. Encode Job: src/compression/job.rs]
   |       |-- Creates temp_dir/compress_<job_id>/ for passlogs
   |       |-- Software 2-pass: Pass 1 (-pass 1 -f null NUL) -> Pass 2 (-pass 2 -> .part.<ext>)
   |       |-- Hardware multipass: Single pass (-rc vbr / -multipass / -look_ahead -> .part.<ext>)
   |       |     `-- On HW error -> automatic retry with Software 2-pass fallback
   |       |-- Streams `-progress pipe:1 -nostats` -> AppSnapshot.compression.progress (0..100%)
   |       |-- On Cancel -> kill_on_drop + remove .part.<ext> + remove job temp_dir
   |       `-- On Success -> finalize_atomic_rename(.part.<ext>, unique_final_path)
   |                      -> verify actual_bytes vs target_bytes (offer tighter retry if exceeded)
   |
   +--> [4. History Store: src/storage/history.rs]
           `-- HistoryStore::record_recording(...) / record_compression(...)
           `-- Atomic write (sibling .tmp.<pid> + sync_all + rename) -> config/history.json
```

### Recommended Project Structure

```
src/
├── compression/
│   ├── mod.rs         # Re-exports, CompressionMode, TargetContainer, CompressionRequest, CompressionResult
│   ├── probe.rs       # FFprobe JSON DTOs, duration/VFR/audio-only handling, async probe_media()
│   ├── bitrate.rs     # V = 8(S - O)/T - A engine, overhead model, feasibility & quality-impact warnings
│   ├── presets.rs     # Per-container/encoder FFmpeg 9.0.2 arg builders (2-pass SW & multipass HW)
│   └── job.rs         # Async CompressionJobHandle, -progress pipe:1 parser, HW->SW fallback, size check
└── storage/
    ├── history.rs     # HistoryStore trait, HistoryEntry, CompressionStatus, JsonHistoryStore (atomic)
    └── mod.rs         # Re-export history types & AppPaths::history_json()
```

### Pattern 1: FFprobe 9.0.2 Inspection & Edge-Case Resolution (`CMP-01`)

Verified `bin/ffprobe.exe -v quiet -print_format json -show_format -show_streams` output on MP4, MKV, WebM, and audio-only `.m4a`:
- **Format fields:** `format.duration` (string float e.g. `"2.008000"`, or `"N/A"` / absent), `format.size` (string integer bytes), `format.bit_rate` (string bps), `format.format_name` (e.g. `"matroska,webm"`, `"mov,mp4,m4a,3gp,3g2,mj2"`).
- **Stream fields:** `codec_type` (`"video"` | `"audio"` | `"subtitle"` | `"data"`), `codec_name`, `width`, `height`, `r_frame_rate` (`"30/1"`), `avg_frame_rate` (`"30/1"` or `"0/0"`), `bit_rate` (often absent in MKV/WebM!), `duration` (often absent in MKV/WebM!), `nb_frames` (often absent in MKV/WebM!), `sample_rate`, `channels`, `tags.DURATION` (present in MKV/WebM as `"HH:MM:SS.nnnnnnnnn"`).

**Edge-case handling rules:**
1. **Audio-only / No-video rejection:** Find the first stream with `codec_type == "video"` (and `disposition.attached_pic != 1` so MP3/M4A cover art is not mistaken for a video stream!). If none exists, return `CompressionError::NoVideoStream` ("Selected file contains no video stream (audio-only inputs cannot be video-compressed).").
2. **Duration resolution cascade (`duration: N/A`):**
   - Tier 1: `format.duration` parsed as positive finite `f64`.
   - Tier 2: Primary video stream's `duration` parsed as positive finite `f64`.
   - Tier 3: `tags.DURATION` (or `tags.duration`) parsed from `HH:MM:SS[.fffffffff]`.
   - Tier 4: `nb_frames / avg_fps` if both are positive.
   - Tier 5: Fallback second `ffprobe.exe` invocation with `-count_packets -show_entries stream=nb_read_packets,avg_frame_rate` (with timeout) if all header durations are `"N/A"`. If still unresolvable, return `CompressionError::UnknownDuration`.
3. **VFR detection:** Parse `r_frame_rate` and `avg_frame_rate` rational strings (`"num/den"`). If both are valid and `|r_fps - avg_fps| / avg_fps > 0.02` (2% divergence), set `is_vfr = true` and use `avg_frame_rate` as the effective FPS for bitrate/progress calculations.
4. **Missing audio:** If no `codec_type == "audio"` stream exists, set `has_audio = false`, `source_audio_bitrate_bps = 0`, and **omit** all `-c:a` / `-b:a` / audio stream mapping flags (or pass `-an`) in FFmpeg so compression succeeds cleanly without audio muxing.

### Pattern 2: Overhead-Budgeted Bitrate Engine (`CMP-02`)

Per `prd.txt` §6.3 and `06-CONTEXT.md` D-02:
$$V = \frac{8(S - O)}{T} - A$$

Where:
- $S$: Target file size in bytes. Note: support both decimal MB/GB (`1_000_000` / `1_000_000_000` per `prd.txt` §6.3 example: `300 MB = 300,000,000 bytes`) or clearly document unit base consistently across UI & math (using decimal `10^6` MB / `10^9` GB matches OS file-size target expectations and ensures `actual_bytes <= target_bytes` even on strict binary-byte checkers if safety margin is applied).
- $O$: Container muxing overhead + configurable safety margin:
  - Container overhead fraction $m_c$: `Mp4` = `0.008` (0.8% for `moov`/stbl atoms), `Mkv` = `0.006` (0.6% for EBML clusters/cues), `WebM` = `0.010` (1.0% for EBML + Opus framing).
  - Safety margin fraction $m_s$: `settings.compression.safety_margin_percent / 100.0` (default `2.0%` per D-02; add `pub safety_margin_percent: f32` with `#[serde(default = "default_safety_margin")]` to `CompressionSettings` in `src/storage/config.rs`!).
  - Total overhead $O = S \times (m_c + m_s)$.
- $T$: Duration in seconds (`> 0.0`).
- $A$: Audio bitrate in bits/sec (`0` if source has no audio; otherwise `audio_bitrate_kbps * 1000`).
- $V$: Target video bitrate in bits/sec (`(8.0 * (S - O) / T) - A`).

**4 Compression Modes (`CMP-03`):**
1. **`Target size` (MB/GB):** Uses `V = 8(S - O)/T - A` with 2-pass (SW) or multipass/VBR (HW).
2. **`Reduce by percentage` (e.g., 50%):** Computes `S = (source_size_bytes as f64 * (1.0 - reduce_percent / 100.0)) as u64`, then feeds `S` into the exact same `V = 8(S - O)/T - A` 2-pass/multipass pipeline!
3. **`Custom bitrate` (kbps):** Uses user-specified `V = custom_video_bitrate_kbps * 1000` directly in 2-pass/multipass, and estimates output size as `S_est = ((V + A) * T / 8.0) / (1.0 - m_c)`.
4. **`Target quality` (CRF / CQ):** Single-pass constant-quality mode (`-crf` for `libx264`/`libx265`/`libvpx-vp9`/`libaom-av1`, `-cq` / `-global_quality` / `-qp_i`/`-qp_p` for NVENC/QSV/AMF). Reports qualitative quality tier rather than a guaranteed byte size.

**Feasibility & Disk Warnings:**
- **Below minimum floor:** If `V < 150_000.0` (150 kbps) or `V <= 0.0`, emit a hard/prominent feasibility warning (and disable start if `V <= 0.0`, suggesting lowering audio bitrate, switching to H.265/AV1, or increasing target size).
- **Source already smaller:** If `target_bytes >= source.size_bytes` in `Target size` mode, warn `"Target size is already >= original file size; compression may not reduce size."`
- **Low disk space:** Call `storage::validate_output_directory(output_dir, required_bytes)` (`GetDiskFreeSpaceExW`) with `required_bytes = target_bytes.saturating_add(64 * 1024 * 1024)` (target + 64 MiB headroom for passlogs/muxing).

### Pattern 3: FFmpeg 9.0.2 Two-Pass & Hardware Multipass Flags (`CMP-03`)

All invocations use discrete `Vec<String>` arguments, `CREATE_NO_WINDOW` (`0x0800_0000`), `kill_on_drop(true)`, and `-progress pipe:1 -nostats`.

| Encoder | Container(s) | Pass 1 (SW only) | Pass 2 (SW) / Single-Pass (HW) |
|---------|-------------|------------------|-------------------------------|
| `libx264` | MP4, MKV | `-c:v libx264 -b:v {V}k -preset medium -pix_fmt yuv420p -pass 1 -passlogfile {log} -an -f null NUL` | `-c:v libx264 -b:v {V}k -maxrate {1.5V}k -bufsize {2V}k -preset medium -pix_fmt yuv420p -pass 2 -passlogfile {log} -movflags +faststart` (MP4) |
| `libx265` | MP4, MKV | `-c:v libx265 -b:v {V}k -preset medium -pix_fmt yuv420p -pass 1 -passlogfile {log} -an -f null NUL` | `-c:v libx265 -b:v {V}k -maxrate {1.5V}k -bufsize {2V}k -preset medium -pix_fmt yuv420p -pass 2 -passlogfile {log}` (`-tag:v hvc1` + `-movflags +faststart` for MP4) |
| `libvpx-vp9` | WebM, MKV | `-c:v libvpx-vp9 -b:v {V}k -deadline good -cpu-used 2 -row-mt 1 -pass 1 -passlogfile {log} -an -f null NUL` | `-c:v libvpx-vp9 -b:v {V}k -maxrate {1.5V}k -bufsize {2V}k -deadline good -cpu-used 2 -row-mt 1 -auto-alt-ref 1 -pass 2 -passlogfile {log}` |
| `libaom-av1` | MKV, WebM | `-c:v libaom-av1 -b:v {V}k -cpu-used 6 -row-mt 1 -pass 1 -passlogfile {log} -an -f null NUL` | `-c:v libaom-av1 -b:v {V}k -maxrate {1.5V}k -bufsize {2V}k -cpu-used 6 -row-mt 1 -pass 2 -passlogfile {log}` |
| `*_nvenc` | MP4, MKV | *(single-pass HW)* | `-c:v {id} -rc vbr -multipass fullres -b:v {V}k -maxrate {1.25V}k -bufsize {2V}k -pix_fmt yuv420p` |
| `*_qsv` | MP4, MKV | *(single-pass HW)* | `-c:v {id} -look_ahead 1 -b:v {V}k -maxrate {1.25V}k -bufsize {2V}k -pix_fmt nv12` |
| `*_amf` | MP4, MKV | *(single-pass HW)* | `-c:v {id} -rc vbr_peak -b:v {V}k -maxrate {1.25V}k -bufsize {2V}k -pix_fmt yuv420p` |

*Audio muxing:*
- MP4: `-c:a aac -b:a {A}k`
- MKV: `-c:a aac -b:a {A}k` or `-c:a libopus -b:a {A}k`
- WebM: `-c:a libopus -b:a {A}k`
- Missing audio in source: `-an` (omit audio flags).

*Progress mapping (`-progress pipe:1 -nostats`):*
FFmpeg emits `key=value` lines ending each block with `progress=continue` or `progress=end` [VERIFIED: local `bin/ffmpeg.exe` run]. Parse `out_time_us=<i64>`:
- For 2-pass software: `pass_1_frac = (out_time_us / duration_us).clamp(0.0, 1.0) * 0.5`, `pass_2_frac = 0.5 + (out_time_us / duration_us).clamp(0.0, 1.0) * 0.5`.
- For single-pass (HW or Target Quality): `(out_time_us / duration_us).clamp(0.0, 1.0)`.

### Pattern 4: Atomic Non-Overwriting Output & `HistoryStore` (`CMP-04`, `HIS-01`)

- **Output paths:** Reuse `src/recorder/recovery.rs` (`finalize_atomic_rename` [VERIFIED: src/recorder/recovery.rs:82-146]): write to a sibling `.compressed.<stem>.<pid>_<seq>.part.<ext>`, then atomically link/rename to `<stem>_compressed.<ext>` (or `<stem>_compressed_2.<ext>`, etc.) so originals and prior outputs are never overwritten.
- **Size verification:** After `finalize_atomic_rename`, read `std::fs::metadata(&final_path)?.len()`. Compare against `target_bytes`:
  - Compute `reduction_percent = (1.0 - (actual_bytes as f64 / source_bytes as f64)) * 100.0`.
  - If `target_bytes` was specified and `actual_bytes > target_bytes`, keep the output file and set `exceeded_target = true` + `suggested_tighter_margin_percent` so the UI offers a one-click "Re-encode with tighter margin" button.
- **`HistoryStore` trait (`src/storage/history.rs`):**
  ```rust
  pub trait HistoryStore: Send + Sync {
      fn load_all(&self) -> Result<Vec<HistoryEntry>, StorageError>;
      fn append(&self, entry: HistoryEntry) -> Result<(), StorageError>;
      fn mark_compressed(&self, source_path: &Path, compressed_path: PathBuf, compressed_size: u64) -> Result<(), StorageError>;
  }
  ```
  `JsonHistoryStore` persists to `AppPaths::history_json()` (`config_dir.join("history.json")`) using the exact `save_atomic` pattern (`sibling .tmp.<pid>`, `sync_all()`, `fs::rename` with 3 `PermissionDenied` retries, and corrupt backup recovery) from `src/storage/config.rs:192-256`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Media container/stream parsing | Custom MP4/MKV/WebM binary header parser | Bundled `bin/ffprobe.exe -v quiet -print_format json -show_format -show_streams` | Handles MKV EBML, fragmented MP4, VFR, and codec tags reliably. |
| Atomic non-overwriting file finalization | `fs::rename` directly over destination | `recorder::recovery::finalize_atomic_rename` | Already implements `hard_link` + `AlreadyExists` `_N` suffixing + cross-device fallback. |
| Atomic JSON persistence | `fs::write` directly to `history.json` | `save_atomic` pattern from `src/storage/config.rs` | Prevents truncated/corrupt JSON on crash or Windows AV file-lock races. |
| Disk space check | Custom Win32 FFI in `compression` | `storage::validate_output_directory` | Already wraps `GetDiskFreeSpaceExW` + `create_new` writability probe. |
| Native file picker | Custom Win32 `IFileOpenDialog` COM code | `rfd::FileDialog` on STA UI thread | Already in `Cargo.toml:65`; handles Windows Explorer dialogs cleanly. |

## Common Pitfalls

### Pitfall 1: `-x265-params` Fails on Windows Drive Letters (`C:\...`)
**What goes wrong:** Passing `-x265-params "pass=1:stats=C:\Users\...\stats.log"` causes `libx265` to fail with `Error setting option x265-params ... Invalid argument` (`exit -22`).
**Why it happens:** `x265-params` splits key=value pairs on `:`, which collides with Windows drive-letter colons (`C:`).
**How to avoid:** Use FFmpeg's standard `-pass 1 -passlogfile <prefix>` and `-pass 2 -passlogfile <prefix>` for `libx265`—verified working with `bin/ffmpeg.exe` 9.0.2 [VERIFIED: local execution].

### Pitfall 2: Passlog Sidecar Files Left Behind After 2-Pass
**What goes wrong:** `libx264` creates `<prefix>-0.log` and `<prefix>-0.log.mbtree`; `libx265` creates `<prefix>-0.log` and `<prefix>-0.log.cutree`. Deleting only `<prefix>` or `<prefix>-0.log` leaks `.mbtree`/`.cutree` files.
**How to avoid:** Place each job's passlog prefix inside a dedicated directory `temp_dir.join(format!("compress_{job_id}"))` and delete the entire directory with `std::fs::remove_dir_all` on completion, error, or cancellation.

### Pitfall 3: MKV/WebM Streams Missing `stream.duration`
**What goes wrong:** Assuming `streams[0].duration` exists in `ffprobe` JSON fails on MKV and WebM files recorded by OBS or Universal Recorder.
**How to avoid:** Always implement the 5-tier duration cascade (`format.duration` -> `stream.duration` -> `stream.tags.DURATION` -> `nb_frames / avg_fps` -> `-count_packets` fallback).

### Pitfall 4: Calling `rfd::FileDialog` from the MTA Tokio Worker
**What goes wrong:** Calling `rfd` from `ur-mta-worker` (`COINIT_MULTITHREADED`) fails or hangs Win32 `IFileDialog` (`RPC_E_CHANGED_MODE`).
**How to avoid:** Always invoke `rfd::FileDialog::new().pick_file()` inside `src/ui/compression.rs` on the `eframe` STA UI thread, then emit `UiAction::InspectMedia(path)` to the worker.

### Pitfall 5: Hardware Multipass Failure Leaving Partial Output
**What goes wrong:** `h264_nvenc` / `h264_qsv` / `h264_amf` can fail mid-init on unsupported resolutions/drivers or exhausted NVENC sessions.
**How to avoid:** Remove any 0-byte or partial `.part.<ext>` file from the failed HW attempt before automatically falling back to the software 2-pass encoder (`libx264`/`libx265`/`libvpx-vp9`/`libaom-av1`).

## Code Examples

### Verified FFprobe 9.0.2 `-progress` & 2-Pass Pattern
```rust
// Verified against bin/ffmpeg.exe 9.0.2:
// Pass 1:
//   ffmpeg -hide_banner -loglevel error -y -i <src> -c:v libx265 -b:v 1200k
//          -pass 1 -passlogfile <job_temp_dir/passlog> -an -progress pipe:1 -nostats -f null NUL
// Pass 2:
//   ffmpeg -hide_banner -loglevel error -y -i <src> -c:v libx265 -b:v 1200k
//          -maxrate 1800k -bufsize 2400k -pass 2 -passlogfile <job_temp_dir/passlog>
//          -c:a aac -b:a 128k -progress pipe:1 -nostats -f mp4 <part_path>
```

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| `bin/ffmpeg.exe` | Compression 2-pass & HW multipass (`CMP-03`) | ✓ | `9.0.2-essentials_build-www.gyan.dev` | — |
| `bin/ffprobe.exe` | Media inspection (`CMP-01`) & test verification | ✓ | `9.0.2-essentials_build-www.gyan.dev` | — |
| `NUL` Windows sink | 2-pass Pass 1 null muxer | ✓ | Windows OS built-in | — |
| Hardware encoders (`nvenc`/`qsv`/`amf`) | Optional HW multipass | Machine-dependent | Probed at startup in `DiscoveryReport` | Automatic software 2-pass fallback (`libx264`/`libx265`) |

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | `cargo test` (Rust 1.95+, Edition 2024) + `tokio::test` |
| Config file | `Cargo.toml` |
| Quick run command | `cargo test --lib compression` and `cargo test --lib history` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CMP-01 | FFprobe JSON parsing (`duration: N/A`, MKV `tags.DURATION`, VFR, no audio, audio-only rejection) | unit + integration | `cargo test --test compression_pipeline probe` | ❌ Wave 0 |
| CMP-02 | `V = 8(S - O)/T - A` math, overhead/safety margin, floor/source-smaller/disk warnings | unit | `cargo test --lib compression::bitrate` | ❌ Wave 0 |
| CMP-03 | 4 modes + MP4/MKV/WebM 2-pass (`libx264`, `libx265`, `libvpx-vp9`) + progress + cancellation | integration | `cargo test --test compression_pipeline compress` | ❌ Wave 0 |
| CMP-04 | `.part.<ext>` atomic non-overwriting rename, original untouched, size verification & tighter-retry flag | unit + integration | `cargo test --test compression_pipeline atomic` | ❌ Wave 0 |
| HIS-01 | `HistoryStore` append, `mark_compressed`, atomic `history.json` roundtrip & corrupt backup | unit | `cargo test --lib storage::history` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib` + `cargo clippy -- -D warnings`
- **Per wave merge:** `cargo test`
- **Phase gate:** Full `cargo test` + `cargo clippy -- -D warnings` green before `/gsd-verify-work`

### Wave 0 Gaps
- [ ] `tests/compression_pipeline.rs` — real `bin/ffprobe.exe` + `bin/ffmpeg.exe` integration tests for `CMP-01`, `CMP-03`, `CMP-04`
- [ ] Unit tests in `src/compression/probe.rs`, `src/compression/bitrate.rs`, `src/compression/presets.rs`, and `src/storage/history.rs`

## Security Domain

### Applicable ASVS Categories (Level 1)

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Offline local desktop app; no user accounts |
| V3 Session Management | no | No network/web sessions |
| V4 Access Control | yes (local filesystem) | Respect OS permissions; never elevate or bypass UAC/protected paths |
| V5 Input Validation | yes | Validate all user paths (`NUL`/control chars, `is_file()`), clamp bitrate/CRF/safety-margin ranges, pass discrete `Vec<String>` args to `Command::new(exe)` without shell interpolation |
| V6 Cryptography | no | No cryptographic operations |

### Known Threat Patterns for Subprocess & File Management

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Command/argument injection via crafted media filename | Tampering / EoP | Never invoke `cmd.exe` or shell strings; pass paths as discrete `OsStr` elements via `Command::arg(&path)`, with `--` or `-i` preceding input paths; use `CREATE_NO_WINDOW`. |
| Path traversal / silent overwrite of original recording | Tampering | Write to `.part.<ext>` inside validated output dir; finalize via `finalize_atomic_rename` (`hard_link` / `create_new` with `_N` suffix); never `fs::remove_file` the source video. |
| Corrupt `history.json` breaking startup | DoS | Use `save_atomic` (`tmp` + `sync_all` + `rename`) and back up unparseable JSON to `history.corrupt.<ts>.json` before recovery. |

## Sources

### Primary (HIGH confidence)
- Local `bin/ffmpeg.exe` & `bin/ffprobe.exe` (`9.0.2-essentials_build-www.gyan.dev`) empirical CLI runs (2026-11-26)
- `Cargo.toml` [VERIFIED: Cargo.toml:1-75]
- `src/storage/config.rs` (`save_atomic`, `CompressionSettings`) [VERIFIED: src/storage/config.rs:130-256]
- `src/storage/paths.rs` (`AppPaths`, `validate_output_directory`) [VERIFIED: src/storage/paths.rs:38-341]
- `src/encoder/discovery.rs` (`PROBE_CANDIDATES`, `CREATE_NO_WINDOW`) [VERIFIED: src/encoder/discovery.rs:12-146]
- `src/recorder/recovery.rs` (`finalize_atomic_rename`, `next_available_path`) [VERIFIED: src/recorder/recovery.rs:61-146]
- `src/app.rs` (`poll_active_recording`, `stop_recording_session`) [VERIFIED: src/app.rs:909-986]
- `prd.txt` §6, §7.3, §13 [VERIFIED: prd.txt:353-425, 520-542]

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all crates already in `Cargo.toml`; FFmpeg/FFprobe 9.0.2 verified locally.
- Architecture: HIGH — aligns with existing `src/app.rs` coordinator, `src/recorder/recovery.rs`, and `src/storage/config.rs`.
- Pitfalls: HIGH — `-x265-params` Windows `:` failure and MKV missing `stream.duration` were directly observed in local runs.

**Research date:** 2026-11-26
**Valid until:** 2026-12-26 (stable local binaries and pinned Cargo dependencies)
