---
phase: 06-target-size-compression-engine-recording-history-metadata
reviewed: 2026-11-26T02:16:00Z
depth: standard
files_reviewed: 17
files_reviewed_list:
  - src/app.rs
  - src/compression/bitrate.rs
  - src/compression/job.rs
  - src/compression/mod.rs
  - src/compression/presets.rs
  - src/compression/probe.rs
  - src/lib.rs
  - src/recorder/recovery.rs
  - src/storage/config.rs
  - src/storage/history.rs
  - src/storage/mod.rs
  - src/storage/paths.rs
  - src/ui/compression.rs
  - src/ui/mod.rs
  - src/utils/mod.rs
  - src/utils/types.rs
  - tests/compression_pipeline.rs
findings:
  critical: 0
  warning: 4
  info: 4
  total: 8
status: issues_found
---

# Phase 06: Code Review Report

**Reviewed:** 2026-11-26T02:16:00Z
**Depth:** standard
**Files Reviewed:** 17
**Status:** issues_found

## Summary

Reviewed all 17 source and test files changed in Phase 6 (`5515296..HEAD`) across the compression engine (`src/compression/*`), atomic history store (`src/storage/history.rs`), coordinator integration (`src/app.rs`), and Compression UI (`src/ui/compression.rs`). Note: `necessity-review.md` was not present at `C:\Users\Admin\.gemini\antigravity\gsd-core\references\necessity-review.md`, so necessity assessment and the `necessity:` frontmatter key are omitted.

Overall, the Phase 6 implementation is solid in its core safety invariants: 2-pass `passlog` files are isolated per job in `temp/compress_<pid>_<seq>` and cleaned up on completion, error, or cancellation via `JobCleanupGuard`; `part_path` + `finalize_atomic_rename` prevents overwriting existing files; `history.json` uses mutex-serialized atomic temp-file writes with `sync_all()` and Windows `PermissionDenied` backoff retries; and `UniversalRecorderApp::drop` cancels and awaits active compression jobs cleanly. No Critical issues were found, though 4 Warnings (coordinator event-loop blocking during FFprobe, odd-dimension `yuv420p` failure, ignored `preflight_output_disk` errors, and missing `-i` flag on `ffprobe`) and 4 Info items should be addressed.

## Narrative Findings (AI reviewer)

## Warnings

### WR-01: `handle_inspect_media` blocks the coordinator event loop for up to 30 seconds

**File:** `src/app.rs:652-662`
**Issue:** `CoordinatorCommand::Ui(UiCommand::InspectMedia(path))` awaits `handle_inspect_media(...)` directly inside `run_coordinator_loop`. Because `probe_media` can run two sequential `ffprobe.exe` invocations (initial probe + Tier 5 `-count_packets` fallback), each with a 15-second timeout (`FFPROBE_TIMEOUT`), inspecting a slow or corrupt file blocks the entire `tokio::select!` loop for up to 30 seconds. During that window, live audio telemetry (`audio_telemetry_tick`), active recording polling (`telemetry_tick`), hot-plug events, and all incoming `UiCommand`s (such as `StopRecording` or `PauseRecording`) are stalled.
**Fix:** Spawn `probe_media` as a background Tokio task (similar to `start_compression_job`) and poll or await its completion via a `JoinHandle` or `mpsc` result channel inside `run_coordinator_loop` `tokio::select!`.

```rust
// Store `active_probe: Option<JoinHandle<...>>` in `run_coordinator_loop`
// and poll it in `tokio::select!` instead of `.await`ing `handle_inspect_media` inline.
```

### WR-02: `build_compression_passes` forces `yuv420p`/`nv12` without handling odd video dimensions

**File:** `src/compression/presets.rs:265-266`
**Issue:** `push_software_video_args`, `push_hardware_multipass_video_args`, and `push_target_quality_video_args` unconditionally pass `-pix_fmt yuv420p` (or `nv12` for QSV) without adding an even-dimension scale/pad filter when `probe.width` or `probe.height` is odd. Unlike live recording (`src/recorder/pacer.rs:16`), which rounds dimensions down to even integers, compressing any external or window-captured video with an odd width or height (e.g., `1281x720`) will cause `ffmpeg.exe` (`libx264`, `libx265`, etc.) to fail with `"height/width not divisible by 2"`.
**Fix:** When `probe.width % 2 != 0 || probe.height % 2 != 0`, append `-vf scale=trunc(iw/2)*2:trunc(ih/2)*2` in `build_compression_passes` (for both pass 1 and pass 2 in `TwoPass`, and in `SinglePass`).

```rust
if probe.width % 2 != 0 || probe.height % 2 != 0 {
    args.push(OsString::from("-vf"));
    args.push(OsString::from("scale=trunc(iw/2)*2:trunc(ih/2)*2"));
}
```

### WR-03: `handle_start_compression` silently ignores `Err` from `preflight_output_disk`

**File:** `src/app.rs:1301-1317`
**Issue:** `handle_start_compression` wraps `compression::preflight_output_disk(&req.output_dir, plan.estimated_output_bytes)` in `if let Ok(disk_status)`. If `preflight_output_disk` returns `Err(StorageError::InvalidPath { .. })` or `Err(StorageError::DirectoryNotWritable { .. })` (for example, an invalid path with control characters or a nonexistent/unwritable drive), the error is silently ignored and execution proceeds to `start_compression_job` without updating `guard.compression.output_disk_status`.
**Fix:** Match on both `Ok` and `Err` from `preflight_output_disk` and fail fast on `Err`:

```rust
match compression::preflight_output_disk(&req.output_dir, plan.estimated_output_bytes) {
    Ok(disk_status) => {
        let blocked = !disk_status.writable || !disk_status.sufficient;
        let msg = disk_status.message.clone();
        if let Ok(mut guard) = snapshot.write() {
            guard.compression.output_disk_status = Some(disk_status);
            if blocked {
                guard.compression.job_state = CompressionJobState::Failed;
                guard.compression.error_message = Some(msg);
            }
        }
        if blocked {
            notify_ui(ui_ctx_slot);
            return;
        }
    }
    Err(err) => {
        if let Ok(mut guard) = snapshot.write() {
            guard.compression.job_state = CompressionJobState::Failed;
            guard.compression.error_message = Some(err.to_string());
        }
        notify_ui(ui_ctx_slot);
        return;
    }
}
```

### WR-04: `run_ffprobe_json` passes `input_path` without `-i`, risking option injection on relative `-` paths

**File:** `src/compression/probe.rs:193-196`
**Issue:** `run_ffprobe_json` appends `input_path` as a bare positional argument (`.arg(input_path)`) rather than preceding it with `"-i"`. While `rfd::FileDialog` on Windows returns absolute paths, `probe_media` is a public library function; if called with a relative path whose filename begins with `-` (e.g., `-test.mp4`), `ffprobe.exe` will attempt to parse it as a CLI flag instead of an input file.
**Fix:** Pass `"-i"` before `input_path` in `run_ffprobe_json`:

```rust
cmd.args(args)
    .arg("-i")
    .arg(input_path)
```

## Info

### IN-01: Duplicated atomic JSON persistence and corrupt-backup helpers

**File:** `src/storage/history.rs:252-343`
**Issue:** `save_history_atomic` and `backup_corrupt_history` duplicate the atomic temp-file, `sync_all()`, 3-retry `PermissionDenied` rename, and corrupt-file backup logic already implemented in `src/storage/config.rs:199-345`.
**Fix:** Extract shared `save_json_atomic<T: Serialize>` and `backup_corrupt_file` helpers into `src/storage/mod.rs` (or a private `src/storage/atomic.rs` module) and reuse them in both `config.rs` and `history.rs`.

### IN-02: Synchronous `history_store` disk I/O on the Tokio coordinator thread

**File:** `src/app.rs:1150, 1364`
**Issue:** `history_store.append(...)` and `history_store.mark_compressed(...)` perform synchronous file reads, `sync_all()`, and up to 100 ms of `std::thread::sleep` backoff directly on the Tokio coordinator thread, unlike `SaveSettings` (`src/app.rs:784`) which offloads atomic file I/O to `tokio::task::spawn_blocking`.
**Fix:** Wrap `history_store.append` / `history_store.mark_compressed` calls in `tokio::task::spawn_blocking` (or make `JsonHistoryStore` shareable via `Arc`).

### IN-03: Conflicting `format_bytes` definitions across UI modules

**File:** `src/ui/compression.rs:646-656`
**Issue:** `src/ui/compression.rs` defines a private `format_bytes` using decimal base-10 (`1_000_000_000` / `1_000_000` / `1_000`), while `src/ui/mod.rs:536-545` defines `pub fn format_bytes` using binary base-2 (`1024^3` / `1024^2`), both outputting `"GB"` and `"MB"`.
**Fix:** Rename to `format_bytes_decimal` / `format_bytes_binary` (or use `"GiB"`/`"MiB"` for binary) to make the unit convention explicit.

### IN-04: Failed `probe_media` sets `CompressionJobState::Failed` with `error_message = None`

**File:** `src/app.rs:1212-1217`
**Issue:** When `probe_media` fails, `guard.compression.job_state` is set to `CompressionJobState::Failed` while `guard.compression.error_message` remains `None` (the message is placed in `probe_error`). In `src/ui/compression.rs:454-472`, Section 5 displays `Status: Failed` without a `Dismiss Error` button.
**Fix:** Keep `job_state = CompressionJobState::Idle` when `probe_media` fails (since no compression job was started) and rely on `probe_error` in Section 2.

---

_Reviewed: 2026-11-26T02:16:00Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
