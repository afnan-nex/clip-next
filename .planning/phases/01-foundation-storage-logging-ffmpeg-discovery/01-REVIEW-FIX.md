---
phase: 01-foundation-storage-logging-ffmpeg-discovery
fixed_at: 2026-11-25T12:55:00Z
review_path: .planning/phases/01-foundation-storage-logging-ffmpeg-discovery/01-REVIEW.md
iteration: 1
findings_in_scope: 7
fixed: 7
skipped: 0
status: all_fixed
---

# Phase 01: Code Review Fix Report

**Fixed at:** 2026-11-25T12:55:00Z
**Source review:** `.planning/phases/01-foundation-storage-logging-ffmpeg-discovery/01-REVIEW.md`
**Iteration:** 1

**Summary:**
- Findings in scope: 7 (`CR-01`, `CR-02`, `WR-01`, `WR-02`, `WR-03`, `WR-04`, `WR-05`)
- Fixed: 7
- Skipped: 0

**Verification:**
- Per-fix `cargo check --all-targets` ran inside the isolated worktree (`rf-01-48700-*`) before each atomic commit.
- Post-merge full verification ran in the main checkout after fast-forwarding `main` to `ad25a84`:
  - `cargo test --all-targets`: 18 unit tests + 3 integration tests (`tests/ffmpeg_discovery_tests.rs`) passed.
  - `cargo clippy --all-targets -- -D warnings`: passed with 0 warnings.
  - `cargo build --release`: succeeded.

## Fixed Issues

### CR-01: `Drop` can freeze the UI thread on shutdown and `run_coordinator_loop` blocks the `current_thread` Tokio runtime

**Files modified:** `Cargo.toml`, `Cargo.lock`, `src/encoder/discovery.rs`, `src/encoder/mod.rs`, `src/app.rs`
**Commit:** `6dde769`
**Applied fix:** Added `probe_startup_with_cancel` in `src/encoder/discovery.rs` using `tokio::select!` on `cancel.cancelled()` for both version probes (`tokio::join!`) and the 15-encoder `JoinSet` (`join_set.abort_all()` + `kill_on_drop(true)`), keeping `probe_startup` as a wrapper. Switched `UniversalRecorderApp` coordinator channel from `crossbeam_channel` to `tokio::sync::mpsc::channel(32)`, used `tokio::select!` on `cancel_token.cancelled()` in `run_coordinator_loop`, and cancelled `cancel_token` before `try_send(Shutdown)` in `Drop`. Enabled `tokio`'s `macros` feature and added `probe_startup_with_cancel_returns_none_when_cancelled` unit test.

### CR-02: `DragValue` in Compression view floods bounded `cmd_tx` and drops final settings

**Files modified:** `src/ui/compression.rs`, `src/app.rs`
**Commit:** `03fa187`
**Applied fix:** Updated `src/ui/compression.rs` to trigger `SaveSettings` for the `egui::DragValue` only when `size_resp.drag_stopped() || size_resp.lost_focus() || (size_resp.changed() && !size_resp.dragged())`. Added `pending_save: Option<Box<AppSettings>>` coalescing and `flush_pending_save` in `src/app.rs` so rapid edits retain the latest `AppSettings` and retry via `ctx.request_repaint()` if `cmd_tx` is full.

### WR-01: `load_or_default` runs before `init_logging`, silently dropping startup recovery logs

**Files modified:** `src/lib.rs`
**Commit:** `9d36be2`
**Applied fix:** Moved `utils::install_panic_hook()` and `utils::init_logging(paths.logs_dir())?` immediately after `AppPaths::resolve()?` and before `storage::load_or_default(&paths)`.

### WR-02: `probe_in_flight` can remain `true` permanently on channel drop or worker init failure

**Files modified:** `src/app.rs`
**Commit:** `b02c30f`
**Applied fix:** Updated `UniversalRecorderApp::launch` worker failure branches (`ComMtaGuard::enter_mta()` and Tokio runtime build) to set `probe_in_flight = false`, populate `status_banner` with the initialization error, and call `notify_ui(&ui_ctx_slot)`. Updated `handle_actions` to set `probe_in_flight = true` for `UiAction::ReprobeFfmpeg` only when `self.cmd_tx.try_send(cmd).is_ok()`.

### WR-03: `snapshot_clone()` panics on poisoned `RwLock`

**Files modified:** `src/app.rs`
**Commit:** `68227b3`
**Applied fix:** Replaced `.expect("AppSnapshot RwLock poisoned")` in `UniversalRecorderApp::snapshot_clone` with `.unwrap_or_else(|poisoned| poisoned.into_inner())`.

### WR-04: `SelectView` updates `snapshot.current_view` on both UI and worker threads

**Files modified:** `src/ui/mod.rs`, `src/app.rs`
**Commit:** `959a9d9`
**Applied fix:** Moved `current_view: NavView` ownership to `UniversalRecorderApp` on the UI thread, passed `self.current_view` to `ui::render_sidebar` and `ui::render_active_view`, made `translate_action(UiAction::SelectView(_))` return `None`, and removed `snapshot.current_view` mutations from both `handle_actions` and `run_coordinator_loop`.

### WR-05: PID-only temp/probe filenames risk intra-process and stale-PID collisions

**Files modified:** `src/storage/config.rs`, `src/storage/paths.rs`
**Commit:** `ad25a84`
**Applied fix:** Added monotonic `AtomicU64` sequence counters (`NEXT_TEMP_ID` in `src/storage/config.rs` and `NEXT_PROBE_ID` in `src/storage/paths.rs`) appended alongside `std::process::id()` for `.tmp` and `.write_probe`/`.ur_output_probe` filenames.

---

_Fixed: 2026-11-25T12:55:00Z_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
