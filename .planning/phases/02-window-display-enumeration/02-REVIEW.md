---
phase: 02-window-display-enumeration
reviewed: 2026-11-25T15:14:10Z
depth: standard
files_reviewed: 8
files_reviewed_list:
  - Cargo.toml
  - src/capture/mod.rs
  - src/capture/enumeration.rs
  - src/utils/types.rs
  - src/app.rs
  - src/ui/mod.rs
  - src/ui/sources.rs
  - src/ui/dashboard.rs
findings:
  critical: 0
  warning: 4
  info: 2
  total: 6
status: issues_found
---

# Phase 2: Code Review Report

**Reviewed:** 2026-11-25T15:14:10Z
**Depth:** standard
**Files Reviewed:** 8
**Status:** issues_found

## Summary

Reviewed the Phase 2 (`02-window-display-enumeration`) implementation across `Cargo.toml`, `src/capture/mod.rs`, `src/capture/enumeration.rs`, `src/utils/types.rs`, `src/app.rs`, `src/ui/mod.rs`, `src/ui/sources.rs`, and `src/ui/dashboard.rs` (plus `src/lib.rs` and `src/utils/com.rs` for STA/MTA verification).

Note: `~/.gemini/antigravity/gsd-core/references/necessity-review.md` was not present/readable, so `necessity:` is omitted from the frontmatter and necessity assessment was not performed.

**Overall Assessment:**
- **Win32/DWM/GDI handle safety:** RAII guards (`HandleGuard`, `DcGuard`, `BitmapGuard`, `IconGuard`) are well-structured and correctly distinguish owned vs. borrowed `HICON`s. Buffer size checks (`checked_rgba_buffer_len`) prevent integer overflow. However, monochrome `HICON` decoding in `hicon_to_rgba` reads only the bottom half of `hbmMask` (XOR mask) and misinterprets it as transparency.
- **UIPI compliance:** `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` and `OpenProcessToken(..., TOKEN_QUERY)` properly treat `ERROR_ACCESS_DENIED` as `is_elevated = true` (`ElevatedUipi`), and `SendMessageTimeoutW` uses `SMTO_ABORTIFHUNG` with a 100ms timeout off the UI thread.
- **STA/MTA isolation:** `ur-mta-worker` initializes `ComMtaGuard::enter_mta()`, **but** `run_source_enumeration` dispatches `enumerate_all` via `tokio::task::spawn_blocking`, which runs on Tokio's blocking threadpool where COM is **not** initialized—violating the Win32 COM precondition for `SHGetFileInfoW`.
- **Bounded texture cache:** `SourcesUiState::prune_and_upload_icons` enforces `MAX_ICON_CACHE_ENTRIES = 256` and prunes stale keys, though it processes unfiltered `snapshot.windows` before `filtered_windows`, allowing tool/hidden windows to starve visible application icons when >256 windows exist.

## Narrative Findings (AI reviewer)

## Warnings

### WR-01: `spawn_blocking(enumerate_all)` runs `SHGetFileInfoW` without COM initialization (STA/MTA isolation gap)
**Classification:** WARNING
**File:** `src/app.rs:494` (and `src/capture/enumeration.rs:605`)
**Issue:** `ComMtaGuard::enter_mta()` is entered on the `ur-mta-worker` thread (`src/app.rs:80`), but `run_source_enumeration` dispatches `crate::capture::enumeration::enumerate_all` onto Tokio's blocking threadpool via `tokio::task::spawn_blocking`. Tokio's blocking pool threads do not initialize COM. `enumerate_windows` calls `acquire_window_icon` -> `SHGetFileInfoW(..., SHGFI_ICON | SHGFI_SMALLICON)` (`src/capture/enumeration.rs:605`), whose Win32 contract requires COM to be initialized on the calling thread prior to invocation. Calling `SHGetFileInfoW` on an uninitialized thread can cause shell icon fallback to fail or behave unpredictably, contradicting the log message `"Enumerated capture sources on MTA worker"` (`src/app.rs:514`).
**Fix:** Enter `ComMtaGuard::enter_mta()` inside the `spawn_blocking` closure before calling `enumerate_all()` (balanced on drop when the blocking task finishes):
```rust
let join_result = tokio::task::spawn_blocking(|| {
    let _com_guard = match ComMtaGuard::enter_mta() {
        Ok(guard) => Some(guard),
        Err(err) => {
            tracing::warn!(error = %err, "Failed to enter COM MTA on enumeration blocking thread");
            None
        }
    };
    crate::capture::enumeration::enumerate_all()
})
.await;
```

### WR-02: Monochrome `HICON` decoding in `hicon_to_rgba` reads only the bottom half of `hbmMask`
**Classification:** WARNING
**File:** `src/capture/enumeration.rs:739-764`
**Issue:** When `hbmColor` is null (monochrome icon), `hbmMask` is a `W x (2 * H)` 1bpp bitmap containing the AND mask in the top half and the XOR mask in the bottom half. `read_top_down_bgra(dc_guard.0, mask_guard.0, width, height, &mut mask_buf)` passes `uStartScan = 0, cLines = height` to `GetDIBits`. Because `GetDIBits` always indexes `uStartScan` from the bottom of the DDB (even when `biHeight` is negative), `start = 0, cLines = height` reads only the bottom half (XOR mask), completely ignoring the AND mask, and then treats `mask_px[0] != 0` as transparent. This produces corrupted/inverted monochrome icons.
**Fix:** Read the full `height * 2` scanlines of `hbmMask` into a buffer of size `checked_rgba_buffer_len(width, height * 2)` (with `biHeight: -((height * 2) as i32)`), then combine top-half AND mask pixels with bottom-half XOR mask pixels:
```rust
// Top half [0..half_len] = AND mask, bottom half [half_len..] = XOR mask
// AND=1, XOR=0 -> transparent (0,0,0,0)
// AND=0, XOR=0 -> black (0,0,0,255)
// AND=0, XOR=1 -> white (255,255,255,255)
```

### WR-03: Unfiltered `snapshot.windows` passed to `sync_icon_textures` can starve visible window icons
**Classification:** WARNING
**File:** `src/ui/sources.rs:15` (and `src/ui/mod.rs:59-89`)
**Issue:** `sources::render` calls `sources_ui.sync_icon_textures(ui.ctx(), &snapshot.windows)` before filtering out `is_tool_or_hidden` windows. `prune_and_upload_icons` iterates the slice in Z-order and `break`s once `self.icon_textures.len() >= MAX_ICON_CACHE_ENTRIES` (256). On systems with >256 total windows, hidden/tool windows earlier in Z-order can fill the 256-entry cap and prevent visible application windows in `filtered_windows` from having their icons uploaded.
**Fix:** Compute `filtered_windows` before calling `sync_icon_textures`, or prioritize `!w.is_tool_or_hidden` windows first when uploading into `icon_textures`.

### WR-04: `query_window_bounds` prefers `DWMWA_EXTENDED_FRAME_BOUNDS` over `GetWindowPlacement` for minimized windows
**Classification:** WARNING
**File:** `src/capture/enumeration.rs:404-445`
**Issue:** For minimized Win32 windows (`is_minimized == true`), `DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, ...)` often succeeds with the minimized offscreen/taskbar stub rectangle (e.g., `160x28` at `(-32000, -32000)`). Because `bounds.width > 0 && bounds.height > 0` holds, `query_window_bounds` returns at line 420 and never reaches the `if is_minimized { GetWindowPlacement(...) }` fallback at line 424, reporting `160x28` in the UI instead of the window's restored `rcNormalPosition`.
**Fix:** Check `if is_minimized` (`GetWindowPlacement` -> `rcNormalPosition`) before `DWMWA_EXTENDED_FRAME_BOUNDS` (or ignore `DWMWA_EXTENDED_FRAME_BOUNDS` when `is_minimized` is `true` and `ext_rect.left <= -32000`).

## Info

### IN-01: `compute_icon_key` hashes only `exe_path` when present, coalescing distinct per-window icons
**Classification:** INFO
**File:** `src/capture/enumeration.rs:124-152`
**Issue:** When `exe_path` is `Some(path)`, `compute_icon_key` ignores `pid` and `hwnd`, so multiple windows from the same executable with distinct `WM_GETICON` icons (e.g., browser PWAs/profiles, Explorer folders) share whichever icon was cached first.
**Fix:** If per-window icon fidelity is desired, include `hwnd` (or a hash of the `IconBitmap` pixels) in `compute_icon_key`, or document this as intentional executable-level deduplication.

### IN-02: Empty-title windows render a zero-width `selectable_label` when tool/hidden windows are shown
**Classification:** INFO
**File:** `src/ui/sources.rs:254`
**Issue:** When `show_tool_hidden` is enabled, windows with empty `win.title` render `ui.selectable_label(is_selected, "")`, producing a tiny click target in the Title column.
**Fix:** Use a fallback display string such as `if win.title.trim().is_empty() { "(Untitled)" } else { &win.title }`.

---

_Reviewed: 2026-11-25T15:14:10Z_
_Reviewer: the agent (gsd-code-reviewer)_
_Depth: standard_
