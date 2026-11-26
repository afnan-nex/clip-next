---
phase: 07-complete-native-ui-shortcuts-user-workflows
reviewed: 2026-11-26T12:37:00Z
depth: standard
files_reviewed: 13
files_reviewed_list:
  - src/app.rs
  - src/recorder/mod.rs
  - src/recorder/state.rs
  - src/storage/history.rs
  - src/storage/mod.rs
  - src/storage/shell.rs
  - src/ui/dashboard.rs
  - src/ui/history.rs
  - src/ui/mod.rs
  - src/ui/recording.rs
  - src/ui/settings.rs
  - src/utils/mod.rs
  - src/utils/types.rs
findings:
  critical: 2
  warning: 6
  info: 3
  total: 11
status: issues_found
---

# Phase 7: Code Review Report

**Reviewed:** 2026-11-26T12:37:00Z
**Depth:** standard
**Files Reviewed:** 13
**Status:** issues_found

## Summary

Reviewed all 13 Rust source files modified or added in Phase 7 (`git diff a00a180..HEAD --stat`): `src/storage/history.rs`, `src/storage/shell.rs`, `src/ui/history.rs`, `src/ui/settings.rs`, `src/ui/dashboard.rs`, `src/ui/recording.rs`, `src/ui/mod.rs`, `src/app.rs`, `src/recorder/mod.rs`, `src/recorder/state.rs`, `src/storage/mod.rs`, `src/utils/mod.rs`, and `src/utils/types.rs`.

Overall architecture is solid: heavy I/O, `HistoryStore` persistence, and Win32 shell invocations are offloaded from the `egui` UI thread to the MTA Tokio worker via `spawn_blocking`, `JsonHistoryStore` uses atomic temp-file writes with retry backoff, and `validate_safe_filename` blocks common path traversal and reserved Windows device names. However, the review uncovered **2 Critical** atomicity/state-desync bugs in `HistoryStore` (`remove_entry` and `rename_entry`), **6 Warnings** covering Win32 shell/Explorer security and Unicode handling, case-only Windows renames, `egui` modal/shortcut focus conflicts, unsaved Settings folder text edits, and an unimplemented `start_minimized` setting, plus **3 Info** items.

*Note:* `~/.gemini/antigravity/gsd-core/references/necessity-review.md` was not present/readable in this environment, so `necessity:` assessment is omitted.

## Narrative Findings (AI reviewer)

## Critical Issues

### CR-01: `HistoryStore::remove_entry` persists entry removal before deleting the disk file, causing metadata loss and UI desync on failure

**File:** `src/storage/history.rs:289-311` (and `src/app.rs:1058-1089`)
**Issue:** `JsonHistoryStore::remove_entry` removes the entry from `entries` and calls `save_history_atomic(&self.path, &entries)?` *before* calling `fs::remove_file(&removed.file_path)?`. On Windows, if the recording file is locked by a media player or another process (`PermissionDenied` / sharing violation), `fs::remove_file` fails and `remove_entry` returns `Err`. Meanwhile, `history.json` has already permanently lost the entry, and `app.rs:1081-1087` does not call `refresh_history_snapshot` on error, leaving the UI out of sync with `history.json` while the file remains on disk.
**Fix:** Delete the disk file before mutating `history.json` when `delete_file` is `true` so a locked-file error leaves `history.json` intact:
```rust
let target_path = entries[idx].file_path.clone();
if delete_file && target_path.exists() {
    fs::remove_file(&target_path)?;
}
let removed = entries.remove(idx);
save_history_atomic(&self.path, &entries)?;
```

### CR-02: `HistoryStore::rename_entry` does not roll back `fs::rename` if `save_history_atomic` fails

**File:** `src/storage/history.rs:277-286`
**Issue:** `rename_entry` executes `fs::rename(&entry.file_path, &new_path)?` first and then calls `save_history_atomic(&self.path, &entries)?`. If `save_history_atomic` fails (e.g., disk full or permission error), the file on disk has already been renamed to `new_path` while `history.json` still points to the original path, orphaning the history entry as `[Missing on disk]`.
**Fix:** Save the original path and roll back `fs::rename` if `save_history_atomic` fails:
```rust
let old_path = entry.file_path.clone();
fs::rename(&old_path, &new_path)?;
entry.filename = validated_name;
if let Some(ext) = new_path.extension().and_then(|e| e.to_str()) {
    entry.format = ext.to_ascii_lowercase();
}
entry.file_path = new_path.clone();
let updated = entry.clone();

if let Err(err) = save_history_atomic(&self.path, &entries) {
    let _ = fs::rename(&new_path, &old_path);
    return Err(err);
}
Ok(updated)
```

## Warnings

### WR-01: `shell_reveal_in_explorer` uses untrusted search path (`Command::new("explorer.exe")`), lossy `path.display()`, and fails on relative/`\\?\` paths

**File:** `src/storage/shell.rs:107-117`
**Issue:**
1. `Command::new("explorer.exe")` relies on Windows `CreateProcess` search order (searching the application directory before `%SystemRoot%`), creating a CWE-426 untrusted search path risk if a malicious `explorer.exe` is placed next to the binary or in the working directory.
2. `format!("/select,{}", path.display())` uses `to_string_lossy()`, which corrupts non-UTF-8/unpaired-surrogate Windows paths, and `explorer.exe /select,` fails if `path` is relative or has a `\\?\` verbatim prefix.
**Fix:** Use Win32 `SHOpenFolderAndSelectItems` (via `windows::Win32::UI::Shell`), or resolve `%SystemRoot%\explorer.exe`, canonicalize `path` (stripping any `\\?\` prefix), and construct the argument using `std::ffi::OsString` rather than `path.display()`.

### WR-02: `shell_open_path` invokes `ShellExecuteW` without COM initialization and without file-type restrictions on relinked/renamed history entries

**File:** `src/storage/shell.rs:74-104`, `src/app.rs:995-1033`, `src/ui/history.rs:255-264`, `src/storage/history.rs:313-352`
**Issue:**
1. `ShellExecuteW` is called from `tokio::task::spawn_blocking` (`app.rs:997`, `1023`), where COM is not initialized. Windows documentation requires COM initialization (`COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE`) before `ShellExecuteW` because shell extension handlers can fail with `CO_E_NOTINITIALIZED`.
2. `Locate...` (`history.rs:256`) has no extension filter, `relink_path` (`history.rs:313`) only checks `new_path.is_file()`, and `rename_entry` allows changing the extension to arbitrary types. If `history.json` is tampered with or an executable/script (`.exe`, `.bat`, `.cmd`, `.lnk`) is relinked, clicking "Open" or "Play" passes it to `ShellExecuteW("open", ...)`, executing it (ASVS L1 input/file-type validation gap).
**Fix:** Initialize COM (`COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE`) with a RAII guard before `ShellExecuteW` on blocking tasks, and enforce an allowlist of media extensions (`mp4`, `mkv`, `mov`, `webm`, `avi`) in `relink_path`, `OpenHistoryFile`, `PlayHistoryFile`, and `rename_entry`.

### WR-03: `HistoryStore::rename_entry` rejects case-only renames on Windows

**File:** `src/storage/history.rs:262-268`
**Issue:** `if new_path.exists()` returns `true` on case-insensitive Windows NTFS when renaming a file only by letter case (e.g., `clip_01.mp4` -> `Clip_01.mp4`), causing a false `"destination file already exists"` error.
**Fix:** Allow the rename when `paths_match(&entry.file_path, &new_path)` is `true`:
```rust
if !paths_match(&entry.file_path, &new_path) && new_path.exists() {
    return Err(StorageError::InvalidPath {
        path: new_path,
        reason: "destination file already exists".to_owned(),
    });
}
```

### WR-04: Global shortcuts fire behind open History modals, Rename `TextEdit` is not auto-focused, and `Esc` dismisses `recording_notice` while typing

**File:** `src/app.rs:442-500`, `src/ui/history.rs:287-376`
**Issue:**
1. `dispatch_shortcut_intent` only gates `F9`, `F10`, `Ctrl+1..7`, and `Ctrl+T` on `input.wants_keyboard_input`. When the Delete confirmation modal (`history_ui.delete_target.is_some()`) is open, there is no `TextEdit`, so `wants_keyboard_input` is `false` and `F9`/`Ctrl+1..7` still trigger behind the modal. The same occurs in the Rename modal whenever the `TextEdit` is unfocused (including on open, because `resp.request_focus()` is never called).
2. `if input.escape_pressed` runs *before* `if input.wants_keyboard_input`, so pressing `Esc` to unfocus a `TextEdit` or close a `ComboBox` also dismisses `snapshot.recording_notice`.
**Fix:** Pass `modal_open = history_ui.rename_target.is_some() || history_ui.delete_target.is_some()` to `dispatch_shortcut_intent` and suppress global shortcuts while `modal_open` is `true`; only dismiss `recording_notice` on `Esc` when `!input.wants_keyboard_input`; call `resp.request_focus()` when the Rename modal first opens.

### WR-05: Typing into Settings "Output folder" `TextEdit` never saves or validates the new path

**File:** `src/ui/settings.rs:87-120`
**Issue:** Editing the "Output folder:" `TextEdit` updates `settings.recording.output_directory` in UI memory on `response.changed()`, but never emits `UiAction::SaveSettings` or `UiAction::ValidateOutputDir`. Unless the user also clicks "Validate Disk Space" or "Browse...", switching views or closing the app discards the typed path and leaves the worker using the old directory.
**Fix:** Emit `UiAction::SaveSettings` and `UiAction::ValidateOutputDir` when `response.lost_focus()` (or `Enter` is pressed), or provide an explicit Apply button.

### WR-06: `settings.general.start_minimized` is exposed and persisted in Settings but never applied at startup

**File:** `src/ui/settings.rs:64-72`, `src/storage/config.rs:22`, `src/lib.rs:37-58`
**Issue:** The "Start minimized" checkbox in Settings mutates and persists `settings.general.start_minimized`, but `run_app()` in `src/lib.rs` never reads it when building `eframe::NativeOptions` or initializing the viewport, making the toggle a silent no-op.
**Fix:** Configure `ViewportBuilder::with_minimized(true)` in `native_options.viewport` (or send `ViewportCommand::Minimized(true)` in the `eframe` creation closure) when `settings.general.start_minimized` is `true`.

## Info

### IN-01: `validate_safe_filename` treats a dot inside a stem without extension as an explicit extension

**File:** `src/storage/shell.rs:45-57`
**Issue:** `trimmed.rsplit_once('.')` treats `"my.vacation"` as already having extension `".vacation"` and does not append `expected_ext` (`.mp4`).
**Fix:** Document this behavior or only skip appending `expected_ext` when the suffix matches `normalized_expected_ext` or a known container extension.

### IN-02: History `TableBuilder` fixed `30.0`px row height clips wrapped action buttons on narrow windows

**File:** `src/ui/history.rs:155-275`
**Issue:** `body.row(30.0, ...)` has a fixed 30px height while the File and Actions columns use `ui.horizontal_wrapped(...)` with 6 buttons, clipping wrapped rows on narrow viewports.
**Fix:** Use non-wrapping `ui.horizontal(...)` or increase row height / minimum column width.

### IN-03: Minor metadata/disk-check target mismatches in `src/app.rs`

**File:** `src/app.rs:1475-1481`, `src/app.rs:1869-1876`
**Issue:**
1. `record_completed_recording_history` reads `width`/`height` from `snapshot.capture_metrics.source_width/height` instead of `status.telemetry.width/height` (which reflects the actual encoded output resolution when downscaling).
2. `poll_active_compression` validates `snapshot.recordings_dir` instead of `current_settings.recording.output_directory`.
**Fix:** Prefer `(status.telemetry.width, status.telemetry.height)` when non-zero in `record_completed_recording_history`, and pass `&current_settings.recording.output_directory` in `poll_active_compression`.

---

_Reviewed: 2026-11-26T12:37:00Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
