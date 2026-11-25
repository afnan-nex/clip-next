---
phase: 02-window-display-enumeration
fixed_at: 2026-11-25T15:24:00Z
review_path: .planning/phases/02-window-display-enumeration/02-REVIEW.md
iteration: 1
findings_in_scope: 5
fixed: 5
skipped: 0
status: all_fixed
---

# Phase 2: Code Review Fix Report

**Fixed at:** 2026-11-25T15:24:00Z
**Source review:** `.planning/phases/02-window-display-enumeration/02-REVIEW.md`
**Iteration:** 1

**Summary:**
- Findings in scope: 5 (`WR-01`, `WR-02`, `WR-03`, `WR-04`, `IN-02`; `IN-01` excluded by request)
- Fixed: 5
- Skipped: 0

## Verification Environment

- Per-fix edits and `cargo check` / `cargo clippy` / unit tests were executed inside an isolated git worktree (`gsd-reviewfix/02-61132`) and fast-forwarded onto `main`.
- Full gate verification (`cargo test --all-targets`, `cargo clippy --all-targets -- -D warnings`, `cargo build --release`) ran in the main checkout (`C:/Users/Admin/Desktop/Clip Next`) after fast-forward so `bin/ffmpeg.exe` and `bin/ffprobe.exe` were present:
  - `cargo test --all-targets`: 29/29 unit tests passed (`src/lib.rs`), 3/3 integration tests passed (`tests/ffmpeg_discovery_tests.rs`).
  - `cargo clippy --all-targets -- -D warnings`: passed with 0 warnings.
  - `cargo build --release`: passed.

## Fixed Issues

### WR-01: `spawn_blocking(enumerate_all)` runs `SHGetFileInfoW` without COM initialization (STA/MTA isolation gap)

**Files modified:** `src/app.rs`
**Commit:** `2b3555f`
**Applied fix:** Entered `ComMtaGuard::enter_mta()` inside the `tokio::task::spawn_blocking` closure in `run_source_enumeration` before calling `crate::capture::enumeration::enumerate_all()`, logging a warning if COM MTA initialization fails and dropping the guard on task completion.

### WR-02: Monochrome `HICON` decoding in `hicon_to_rgba` reads only the bottom half of `hbmMask`

**Files modified:** `src/capture/enumeration.rs`
**Commit:** `688d21a`
**Applied fix:** Updated the monochrome (`!has_color`) branch in `hicon_to_rgba` to read all `height * 2` scanlines (`mask_height = height.checked_mul(2)?`, `mask_buf_len = buf_len.checked_mul(2)?`), split the buffer into top-half AND mask and bottom-half XOR mask, and combine them via `decode_monochrome_icon_masks` with unit test coverage (`decode_monochrome_icon_masks_combines_and_xor_halves`).

### WR-03: Unfiltered `snapshot.windows` passed to `sync_icon_textures` can starve visible window icons

**Files modified:** `src/ui/mod.rs`
**Commit:** `159ef1b`
**Applied fix:** Updated `SourcesUiState::prune_and_upload_icons` (called by `sync_icon_textures`) to iterate `!w.is_tool_or_hidden` windows before `w.is_tool_or_hidden` windows without per-frame cloning, preventing >256 hidden/tool windows from starving visible application icons.

### WR-04: `query_window_bounds` prefers `DWMWA_EXTENDED_FRAME_BOUNDS` over `GetWindowPlacement` for minimized windows

**Files modified:** `src/capture/enumeration.rs`
**Commit:** `564c0fe`
**Applied fix:** Reordered `query_window_bounds` so `is_minimized` checks `GetWindowPlacement` (`rcNormalPosition`) before `DWMWA_EXTENDED_FRAME_BOUNDS`, reporting restored window dimensions rather than `-32000,-32000` `160x28` taskbar stubs.

### IN-02: Empty-title windows render a zero-width `selectable_label` when tool/hidden windows are shown

**Files modified:** `src/ui/sources.rs`
**Commit:** `48dd0d0`
**Applied fix:** Rendered `"(Untitled)"` as the `selectable_label` text whenever `win.title.trim().is_empty()` so empty-title windows always have a clickable target.

---

_Fixed: 2026-11-25T15:24:00Z_
_Fixer: the agent (gsd-code-fixer)_
_Iteration: 1_
