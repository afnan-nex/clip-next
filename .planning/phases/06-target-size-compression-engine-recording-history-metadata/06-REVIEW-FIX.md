---
phase: 06-target-size-compression-engine-recording-history-metadata
fixed_at: 2026-11-26T02:27:00Z
review_path: .planning/phases/06-target-size-compression-engine-recording-history-metadata/06-REVIEW.md
iteration: 1
findings_in_scope: 6
fixed: 6
skipped: 0
status: all_fixed
---

# Phase 06: Code Review Fix Report

**Fixed at:** 2026-11-26T02:27:00Z
**Source review:** `.planning/phases/06-target-size-compression-engine-recording-history-metadata/06-REVIEW.md`
**Iteration:** 1

**Summary:**
- Findings in scope (`WR-01`..`WR-04`, `IN-02`, `IN-04`): 6
- Fixed: 6
- Skipped: 0
- Out-of-scope Info findings left in `06-REVIEW.md`: `IN-01`, `IN-03`

## Fixed Issues

### WR-01: `handle_inspect_media` blocks the coordinator event loop for up to 30 seconds

**Files modified:** `src/app.rs`
**Commit:** `f5bb72c`
**Applied fix:** Replaced inline `handle_inspect_media(...).await` in `run_coordinator_loop` with `spawn_inspect_media`, which cancels any superseded in-flight probe via a child `CancellationToken` and runs `compression::probe_media` inside `tokio::spawn`, sending `MediaProbeCompleted` back over a bounded `mpsc::channel(4)` handled in `tokio::select!` by `handle_media_probe_completed`.

### WR-02: `build_compression_passes` forces `yuv420p`/`nv12` without handling odd video dimensions

**Files modified:** `src/compression/presets.rs`
**Commit:** `e50721f`, `49d9e2b`
**Applied fix:** Added `push_even_scale_filter_if_odd` (using `!probe.width.is_multiple_of(2) || !probe.height.is_multiple_of(2)`) to emit `-vf scale=trunc(iw/2)*2:trunc(ih/2)*2` across `TargetQuality`, hardware `SinglePass`, and both passes of software `TwoPass` in `build_compression_passes`. Added unit test `odd_dimensions_emit_even_scaling_filter`.

### WR-03: `handle_start_compression` silently ignores `Err` from `preflight_output_disk`

**Files modified:** `src/app.rs`
**Commit:** `4df6867`
**Applied fix:** Replaced `if let Ok(disk_status)` with an exhaustive `match` on `compression::preflight_output_disk(...)`; on `Err(err)`, sets `CompressionJobState::Failed` and `error_message = Some(err.to_string())`, notifies the UI, and returns early.

### WR-04: `run_ffprobe_json` passes `input_path` without `-i`, risking option injection on relative `-` paths

**Files modified:** `src/compression/probe.rs`
**Commit:** `b9be7c5`
**Applied fix:** Added `.arg("-i")` immediately before `.arg(input_path)` in `run_ffprobe_json`, covering both the main probe and the `-count_packets` fallback.

### IN-02: Synchronous `history_store` disk I/O on the Tokio coordinator thread

**Files modified:** `src/app.rs`
**Commit:** `f7cad07`
**Applied fix:** Changed `history_store` in `run_coordinator_loop` to `Arc<dyn HistoryStore>` and offloaded both `history_store.append` (in `record_completed_recording_history`, now `async`) and `history_store.mark_compressed` (in `poll_active_compression`) to `tokio::task::spawn_blocking`.

### IN-04: Failed `probe_media` sets `CompressionJobState::Failed` with `error_message = None`

**Files modified:** `src/app.rs`
**Commit:** `f5bb72c`
**Applied fix:** Populated `guard.compression.error_message = Some(msg.clone())` alongside `guard.compression.probe_error = Some(msg)` when `probe_media` returns `Err(err)` in `handle_media_probe_completed`, ensuring the UI's `Dismiss Error` control is rendered when inspection fails.

## Verification

- **Isolated worktree (`rf-06-68356-1795641433`):**
  - `cargo check --all-targets -j 1` — passed.
  - `cargo clippy --all-targets -j 1 -- -D warnings` — passed (0 warnings).
  - `Select-String -Path "src\ui\*.rs" -Pattern "use (windows|wasapi)"` — 0 matches.
  - `cargo test --lib compression::presets -j 1` — 5/5 passed (including `odd_dimensions_emit_even_scaling_filter`).
  - `cargo test --all-targets -j 1` — 108/109 unit tests passed (`recorder::recovery::tests::recover_partial_recording_preserves_corrupt_partial_on_failure` failed only because the worktree's `target` build dir lacked `bin/ffmpeg.exe`).
- **Main checkout (after fast-forward merge of `gsd-reviewfix/06-1795641433` into `main`):**
  - `cargo test --test compression_pipeline -j 1` — 5/5 integration tests passed.
  - Note: `cargo test --lib -j 1` in the main checkout encountered `rustc-LLVM ERROR: out of memory` due to low host free virtual memory (~2.25 GB free commit charge) after the `49d9e2b` edit.

---

_Fixed: 2026-11-26T02:27:00Z_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
