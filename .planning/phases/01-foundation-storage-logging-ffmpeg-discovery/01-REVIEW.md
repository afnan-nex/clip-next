---
phase: 01-foundation-storage-logging-ffmpeg-discovery
reviewed: 2026-11-25T12:45:00Z
depth: standard
files_reviewed: 23
files_reviewed_list:
  - Cargo.toml
  - src/lib.rs
  - src/main.rs
  - src/app.rs
  - src/encoder/mod.rs
  - src/encoder/discovery.rs
  - src/storage/mod.rs
  - src/storage/paths.rs
  - src/storage/config.rs
  - src/utils/mod.rs
  - src/utils/clock.rs
  - src/utils/com.rs
  - src/utils/errors.rs
  - src/utils/logging.rs
  - src/utils/types.rs
  - src/ui/mod.rs
  - src/ui/dashboard.rs
  - src/ui/settings.rs
  - src/ui/sources.rs
  - src/ui/audio.rs
  - src/ui/recording.rs
  - src/ui/compression.rs
  - src/ui/history.rs
  - tests/ffmpeg_discovery_tests.rs
  - scripts/setup-ffmpeg.ps1
findings:
  critical: 2
  warning: 5
  info: 2
  total: 9
status: issues_found
---

# Phase 01: Code Review Report

**Reviewed:** 2026-11-25T12:45:00Z
**Depth:** standard
**Files Reviewed:** 25 (23 Rust/Cargo/test/script artifacts in scope + `GEMINI.md`)
**Status:** issues_found

## Summary

Reviewed the Phase 1 foundation codebase (`universal-recorder`) covering COM STA/MTA isolation, `AppPaths` portable vs. `%LOCALAPPDATA%` resolution, atomic `settings.json` persistence, daily rolling `tracing` logging, `QpcClock`, bundled FFmpeg/FFprobe discovery, the 7-view `eframe`/`egui` shell, integration tests, and `scripts/setup-ffmpeg.ps1`.

Note: `~/.gemini/antigravity/gsd-core/references/necessity-review.md` was unreadable (file does not exist), so `necessity:` is omitted from the frontmatter and necessity classification was not performed.

**Key Strengths:**
- `ComMtaGuard` and `WinrtMtaGuard` (`src/utils/com.rs`) properly enforce `!Send + !Sync`, balance `S_OK`/`S_FALSE` 1:1 with `CoUninitialize`/`RoUninitialize`, and reject `RPC_E_CHANGED_MODE` on STA threads.
- `discovery::run_binary_command` (`src/encoder/discovery.rs`) executes bundled `ffmpeg.exe`/`ffprobe.exe` directly without shell interpolation or `PATH` fallback, sets `CREATE_NO_WINDOW`, and enforces `kill_on_drop(true)` with a 5s timeout.
- `AppPaths` (`src/storage/paths.rs`) cleanly frees `SHGetKnownFolderPath` allocations with `CoTaskMemFree` and probes disk space via `GetDiskFreeSpaceExW`.

**Key Concerns (2 Critical, 5 Warnings, 2 Info):**
1. **Shutdown hang / blocking `recv()` on `current_thread` Tokio runtime (`CR-01`):** `UniversalRecorderApp::drop` joins the worker thread while `probe_startup` ignores `CancellationToken` (freezing the UI for up to 5s on exit during probing), and `run_coordinator_loop` blocks the `current_thread` Tokio runtime on synchronous `crossbeam_channel::Receiver::recv()`.
2. **Bounded channel flood & dropped settings on `DragValue` drag (`CR-02`):** Dragging `target_size` in `src/ui/compression.rs` emits `UiAction::SaveSettings` on every frame, saturating the 32-slot `cmd_tx` channel with synchronous `sync_all` + `fs::rename` + disk-probe work and silently dropping the final saved value when full.

## Narrative Findings (AI reviewer)

## Critical Issues

### CR-01: `Drop` can freeze the UI thread on shutdown and `run_coordinator_loop` blocks the `current_thread` Tokio runtime

**File:** `src/app.rs:169-212`, `src/app.rs:300-336`, `src/encoder/discovery.rs:328-448`
**Issue:**
1. `UniversalRecorderApp::drop` (`src/app.rs:169-179`) sends `UiCommand::Shutdown` via `try_send`, cancels `cancel_token`, and calls `handle.join()`. However, `probe_startup` (`src/encoder/discovery.rs:328-448`) neither receives `cancel_token` nor is wrapped in `tokio::select!`. If the user closes the app while startup probing or `ReprobeFfmpeg` is running (e.g., a hung GPU driver probe), `handle.join()` blocks the main STA UI thread for up to `PROBE_TIMEOUT` (5s).
2. `run_coordinator_loop` is an `async fn` executed via `runtime.block_on(...)` on a `current_thread` Tokio runtime (`src/app.rs:74-92`), yet it calls synchronous, blocking `crossbeam_channel::Receiver::recv()` (`src/app.rs:208`). This freezes the Tokio reactor while idle, and if `cmd_tx` was full when `drop()` called `try_send(Shutdown)`, `Shutdown` is silently dropped and the worker drains every remaining queued command before exiting.

**Fix:**
Use `tokio::sync::mpsc::channel(32)` for `cmd_tx`/`cmd_rx` (using `try_send` from the UI thread and `.await` in `run_coordinator_loop`), and `tokio::select!` against `cancel_token.cancelled()` both in the command loop and around `discovery::probe_startup(...)` so in-flight `JoinSet` probes and `kill_on_drop(true)` subprocesses are aborted immediately on shutdown:
```rust
tokio::select! {
    _ = cancel_token.cancelled() => return,
    report = discovery::probe_startup(paths.ffmpeg_exe(), paths.ffprobe_exe()) => {
        // publish report
    }
}
```

### CR-02: `DragValue` in Compression view floods bounded `cmd_tx` and drops final settings

**File:** `src/ui/compression.rs:63-71`, `src/ui/compression.rs:113-115`, `src/app.rs:133-136`
**Issue:**
In `compression::render`, `egui::DragValue::new(&mut settings.compression.target_size)` causes `changed = true` on every frame while the user drags the control. Because `if ui.button(...).clicked() || changed` emits `UiAction::SaveSettings` on every frame, dragging queues a `SaveSettings` command per frame—each performing `fs::File::create`, `sync_all`, `fs::rename`, and `validate_output_directory` on the worker thread. When the 32-slot `cmd_tx` channel fills up, `self.cmd_tx.try_send(cmd)` (`src/app.rs:134-136`) drops subsequent commands, leaving `config/settings.json` out of sync with the UI's final value.

**Fix:**
Track the `DragValue` `egui::Response` and only trigger `SaveSettings` when the drag/edit completes (`drag_stopped()` or `lost_focus()`):
```rust
let size_resp = ui.add(
    egui::DragValue::new(&mut settings.compression.target_size)
        .range(1..=100_000)
        .speed(1.0),
);
if size_resp.drag_stopped() || (size_resp.lost_focus() && size_resp.changed()) {
    changed = true;
}
```

## Warnings

### WR-01: `load_or_default` runs before `init_logging`, silently dropping startup recovery logs

**File:** `src/lib.rs:17-20`
**Issue:**
`storage::load_or_default(&paths)` is invoked at line 18 before `utils::init_logging(paths.logs_dir())` at line 20. Any `tracing::warn!` or `tracing::error!` emitted when creating initial `settings.json` or backing up corrupted JSON (`src/storage/config.rs:222, 242, 254, 270, 278`) has no registered subscriber and is silently lost.

**Fix:**
Initialize the panic hook and logging immediately after `AppPaths::resolve()?` and before `storage::load_or_default(&paths)`:
```rust
let paths = AppPaths::resolve()?;
utils::install_panic_hook();
let _log_guard = utils::init_logging(paths.logs_dir())?;
let settings = storage::load_or_default(&paths);
```

### WR-02: `probe_in_flight` can remain `true` permanently on channel drop or worker init failure

**File:** `src/app.rs:66-83`, `src/app.rs:125-136`
**Issue:**
1. `handle_actions` sets `guard.probe_in_flight = true` for `UiAction::ReprobeFfmpeg` (`src/app.rs:126-128`) before calling `self.cmd_tx.try_send(cmd)`. If `try_send` fails (channel full or worker disconnected), `probe_in_flight` stays `true` permanently, disabling all Re-probe buttons.
2. In `UniversalRecorderApp::launch` (`src/app.rs:66-83`), if `ComMtaGuard::enter_mta()` or Tokio runtime creation fails, the worker exits early while `initial_snapshot` has `probe_in_flight: true`, leaving the UI stuck in `"Probing FFmpeg..."`.

**Fix:**
Only set `guard.probe_in_flight = true` if `self.cmd_tx.try_send(cmd).is_ok()` (or let the worker set it when processing `ReprobeFfmpeg`), and in `launch()`'s worker failure branches, set `probe_in_flight = false`, populate `status_banner` with the initialization error, and call `notify_ui(&ui_ctx_slot)`.

### WR-03: `snapshot_clone()` panics on poisoned `RwLock`

**File:** `src/app.rs:141-146`
**Issue:**
`self.snapshot.read().expect("AppSnapshot RwLock poisoned")` panics and crashes the UI thread if the worker thread panics while holding the write lock, whereas all other accesses use `if let Ok(...)`.

**Fix:**
Recover the inner snapshot rather than panicking:
```rust
pub fn snapshot_clone(&self) -> AppSnapshot {
    self.snapshot
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}
```

### WR-04: `SelectView` updates `snapshot.current_view` on both UI and worker threads

**File:** `src/app.rs:120-124`, `src/app.rs:213-217`
**Issue:**
`handle_actions` mutates `snapshot.current_view` immediately on the UI thread and also enqueues `UiCommand::SelectView` to the worker thread, which mutates `snapshot.current_view` again asynchronously. Rapid view switches can cause the worker to overwrite `current_view` with a stale view and waste bounded channel slots.

**Fix:**
Handle `UiAction::SelectView` solely on the UI thread without sending a redundant `CoordinatorCommand` to the MTA worker.

### WR-05: PID-only temp/probe filenames risk intra-process and stale-PID collisions

**File:** `src/storage/config.rs:164`, `src/storage/paths.rs:233`, `src/storage/paths.rs:300`
**Issue:**
`save_atomic`, `probe_dir_writable`, and `validate_output_directory` name temporary files using only `std::process::id()`. Concurrent calls within the same process (e.g., parallel tests or overlapping saves) can collide on `.tmp.<pid>`, and an uncleaned `.ur_output_probe.<pid>` from a prior crash with a reused PID will cause `OpenOptions::create_new(true)` in `validate_output_directory` to fail with `AlreadyExists` (`DirectoryNotWritable`).

**Fix:**
Append a monotonic `AtomicU64` counter (e.g., `static NEXT_ID: AtomicU64 = AtomicU64::new(0);`) alongside `std::process::id()` in temp and probe filenames.

## Info

### IN-01: Obsolete compatibility bridge and unused helper

**File:** `src/encoder/mod.rs:12-45`, `src/storage/mod.rs:18-21`
**Issue:**
`encoder::probe_startup_tracer` is documented as a Wave 3 compatibility bridge replaced by Plan `01-06`, and neither it nor `storage::ensure_default_settings` is called anywhere in `src/` or `tests/`.
**Fix:** Remove `probe_startup_tracer` (and `ensure_default_settings` if unneeded) to keep the public surface clean.

### IN-02: Duplicate disk validation on Settings actions and `GB`/`GiB` unit label mismatch

**File:** `src/ui/settings.rs:75-83`, `src/app.rs:251-255`, `src/ui/mod.rs:73-82`, `src/storage/paths.rs:316-319`
**Issue:**
`SaveSettings` already executes `run_disk_validation` (`src/app.rs:251-255`), so emitting both `SaveSettings` and `ValidateOutputDir` on `Browse...` and `Validate Disk Space` runs the probe twice. Additionally, `ui::format_bytes` divides by `1024^3` / `1024^2` but labels the result `"GB"` / `"MB"`, while `paths.rs` labels the same divisor `"GiB"`.
**Fix:** Emit only `SaveSettings` when saving (and `ValidateOutputDir` only when validating without saving), and align unit labels (`GiB`/`MiB` or `1000`-based `GB`/`MB`).

---

_Reviewed: 2026-11-25T12:45:00Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
