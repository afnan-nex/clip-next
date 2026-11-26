---
phase: 07-complete-native-ui-shortcuts-user-workflows
fixed_at: 2026-11-26T13:52:00+05:00
review_path: .planning/phases/07-complete-native-ui-shortcuts-user-workflows/07-REVIEW.md
iteration: 1
findings_in_scope: 9
fixed: 9
skipped: 0
status: all_fixed
---

# Phase 7: Code Review Fix Report

**Fixed at:** 2026-11-26T13:52:00+05:00
**Source review:** `.planning/phases/07-complete-native-ui-shortcuts-user-workflows/07-REVIEW.md`
**Iteration:** 1

**Summary:**
- Findings in scope: 9 (`CR-01`, `CR-02`, `WR-01`..`WR-06`, `IN-03`)
- Fixed: 9
- Skipped: 0

**Verification Environment:**
- Per-fix unit checks ran inside the isolated worktree (`gsd-reviewfix/07-65648`), then fast-forwarded to `main` and verified in the main checkout:
  - `cargo test --all-targets -j 1`: **136 passed, 0 failed** (`123` unit + `5` compression_pipeline + `3` ffmpeg_discovery_tests + `5` recording_pipeline)
  - `cargo clippy --all-targets -j 1 -- -D warnings`: **0 warnings**
  - `Select-String -Path "src\ui\*.rs" -Pattern "use (windows|wasapi)"`: **0 matches**

## Fixed Issues

### CR-01: `HistoryStore::remove_entry` persists entry removal before deleting the disk file, causing metadata loss and UI desync on failure

**Files modified:** `src/storage/history.rs`
**Commit:** `4bbe765`
**Applied fix:** Updated `JsonHistoryStore::remove_entry` to delete the disk file first (ignoring `ErrorKind::NotFound`) before removing the entry from `entries` and calling `save_history_atomic`, so a locked-file error leaves `history.json` intact.

### CR-02: `HistoryStore::rename_entry` does not roll back `fs::rename` if `save_history_atomic` fails

**Files modified:** `src/storage/history.rs`
**Commit:** `84bd2f4`
**Applied fix:** Saved `old_path` before `fs::rename(&old_path, &new_path)` and rolled back `let _ = fs::rename(&new_path, &old_path);` if `save_history_atomic` returns an error.

### WR-03: `HistoryStore::rename_entry` rejects case-only renames on Windows

**Files modified:** `src/storage/history.rs`
**Commit:** `84bd2f4`
**Applied fix:** Guarded the destination collision check with `!paths_match(&entry.file_path, &new_path) && new_path.exists()` so case-only renames on Windows NTFS are permitted.

### WR-01: `shell_reveal_in_explorer` uses untrusted search path (`Command::new("explorer.exe")`), lossy `path.display()`, and fails on relative/`\\?\` paths

**Files modified:** `src/storage/shell.rs`
**Commit:** `8a1d032`
**Applied fix:** Resolved `%SystemRoot%\explorer.exe` (falling back to `C:\Windows\explorer.exe`), canonicalized `path` while stripping any `\\?\` verbatim prefix in UTF-16 `OsString` space, and built `/select,` using `OsString` instead of lossy `path.display()`.

### WR-02: `shell_open_path` invokes `ShellExecuteW` without COM initialization and without file-type restrictions on relinked/renamed history entries

**Files modified:** `src/storage/shell.rs`, `src/storage/mod.rs`, `src/storage/history.rs`, `src/ui/history.rs`
**Commit:** `c12413c`
**Applied fix:** Added `ComApartmentGuard` (`CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)` + `CoUninitialize`) in `shell_open_path`, added `ALLOWED_MEDIA_EXTENSIONS` (`mp4`, `mkv`, `webm`, `mov`, `avi`, `ts`, `m4v`) and `validate_media_extension` (allowing directories such as the logs folder), enforced it in `shell_open_path`, `rename_entry`, and `relink_path`, and added the media file filter to `rfd::FileDialog` in `Locate...`.

### WR-04: Global shortcuts fire behind open History modals, Rename `TextEdit` is not auto-focused, and `Esc` dismisses `recording_notice` while typing

**Files modified:** `src/app.rs`, `src/ui/history.rs`
**Commit:** `eba55e9`
**Applied fix:** Updated `dispatch_shortcut_intent` so `Esc` closes open History modals first and only dismisses `recording_notice` when `!input.wants_keyboard_input`, suppressed `F9`/`F10`/`Ctrl+1..7`/`Ctrl+T` when `modal_open` (`rename_target.is_some() || delete_target.is_some()`), called `resp.request_focus()` when the Rename modal first opens, and updated `shortcut_dispatch_suppresses_non_escape_when_wants_keyboard_input` to cover these cases.

### WR-05: Typing into Settings "Output folder" `TextEdit` never saves or validates the new path

**Files modified:** `src/ui/settings.rs`
**Commit:** `b9175c1`
**Applied fix:** Added an `Apply` button and `lost_focus` / `Enter` handling on the Output folder `TextEdit` to emit `UiAction::SaveSettings` and `UiAction::ValidateOutputDir`.

### WR-06: `settings.general.start_minimized` is exposed and persisted in Settings but never applied at startup

**Files modified:** `src/lib.rs`
**Commit:** `0bc61c0`
**Applied fix:** Applied `cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true))` in the `eframe::run_native` creation closure when `settings.general.start_minimized` is `true`.

### IN-03: Minor metadata/disk-check target mismatches in `src/app.rs`

**Files modified:** `src/app.rs`
**Commit:** `b063682`
**Applied fix:** Updated `record_completed_recording_history` to prefer `(status.telemetry.width, status.telemetry.height)` when non-zero (falling back to `capture_metrics`), and updated `poll_active_compression` to pass `&current_settings.recording.output_directory` to `run_disk_validation`.

---

_Fixed: 2026-11-26T13:52:00+05:00_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
