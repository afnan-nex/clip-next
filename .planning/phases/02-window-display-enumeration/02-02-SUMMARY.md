---
phase: 02-window-display-enumeration
plan: 02
subsystem: capture-enumeration
tags: [win32, dwm, gdi, uwp, uipi, hicon, raii, rust]
requires:
  - phase: 02-window-display-enumeration
    provides: Win32 feature flags, POD source DTOs, and EnumWindows/EnumDisplayMonitors tracer in src/capture/enumeration.rs
provides:
  - DWMWA_CLOAKED shell/virtual-desktop ghost filtering preserving minimized UWP DWM_CLOAKED_SHELL windows
  - UWP ApplicationFrameWindow child Windows.UI.Core.CoreWindow PID resolution
  - DWMWA_EXTENDED_FRAME_BOUNDS shadow-free bounds with GetWindowPlacement rcNormalPosition fallback for minimized windows
  - UIPI elevation detection via PROCESS_QUERY_LIMITED_INFORMATION and TokenElevation without privilege escalation
  - RAII-guarded HICON acquisition (SendMessageTimeoutW 100ms -> GetClassLongPtrW -> SHGetFileInfoW) and BGRA->RGBA32 GetDIBits conversion
affects: [02-03, capture-sources-ui, phase-3-capture]
tech-stack:
  added: []
  patterns: [RAII Drop guards for HANDLE/HDC/HBITMAP/owned HICON, SMTO_ABORTIFHUNG 100ms WM_GETICON timeout, checked icon buffer math, FNV-1a icon_key caching]
key-files:
  created: []
  modified:
    - src/capture/enumeration.rs
key-decisions:
  - "Used FNV-1a 64-bit hash of exe_path (falling back to pid+hwnd) for compute_icon_key so multiple windows of the same executable share UI TextureHandle cache entries"
  - "Moved DWM_CLOAKED_APP and DWM_CLOAKED_INHERITED test imports into #[cfg(test)] mod tests to keep production build warning-free under clippy -D warnings"
patterns-established:
  - "All Win32 kernel and GDI handles in src/capture/enumeration.rs are wrapped in Drop RAII guards (HandleGuard, DcGuard, BitmapGuard, IconGuard)"
  - "Legacy zero-alpha 32-bpp HICON color bitmaps fall back to hbmMask transparency (or opaque alpha if mask read fails)"
requirements-completed: [SRC-01, SRC-02]
status: complete
actuals:
  tasks: 2
  commits: 2
  plan_head_before: 9ec76434bb025c88c944430f25530f752a93c4b1
  plan_head_after: 8c5babd598b32c6b50442ced39741d98ea4a1f7f
duration: 4min
completed: 2026-11-25
---

# Phase 2 Plan 02: Production Win32/DWM/GDI Enumeration Summary

**`DWMWA_CLOAKED` ghost filtering, UWP `ApplicationFrameWindow` child PID resolution, `DWMWA_EXTENDED_FRAME_BOUNDS` shadow-free dimensions, UIPI elevation detection, and RAII-guarded `HICON`->RGBA32 extraction**

## Performance

- **Duration:** 4 min
- **Tasks:** 2
- **Files modified:** 1

## Accomplishments

- Implemented `DWMWA_CLOAKED` filtering (`classify_cloaked_window`) that excludes `DWM_CLOAKED_APP`, `DWM_CLOAKED_INHERITED`, and non-minimized `DWM_CLOAKED_SHELL` ghosts by default while preserving minimized UWP `DWM_CLOAKED_SHELL` windows.
- Added unconditional self-PID and zero-area window exclusion (`should_exclude_by_default`), `WS_EX_TOOLWINDOW` / hidden-window flagging (`is_tool_or_hidden`), UWP `ApplicationFrameWindow` -> `Windows.UI.Core.CoreWindow` child PID resolution (`resolve_uwp_child_pid`), and `DWMWA_EXTENDED_FRAME_BOUNDS` with `GetWindowPlacement` (`rcNormalPosition`) minimized fallback.
- Implemented honest UIPI elevation detection (`query_process_info`, `classify_compatibility`) using `PROCESS_QUERY_LIMITED_INFORMATION` + `TokenElevation` without privilege escalation.
- Added RAII `Drop` guards (`HandleGuard`, `DcGuard`, `BitmapGuard`, `IconGuard`), `SendMessageTimeoutW` (`SMTO_ABORTIFHUNG`, 100ms) -> `GetClassLongPtrW` -> `SHGetFileInfoW` icon acquisition, `GetDIBits` BGRA->RGBA32 swizzling with checked dimension bounds (`1..=512`) and legacy zero-alpha `hbmMask` handling, and deterministic `compute_icon_key`.

## Task Commits

Each task was committed atomically:

1. **Task 02-02-01: Implement DWMWA_CLOAKED filtering, UWP child PID resolution, DWMWA_EXTENDED_FRAME_BOUNDS, and UIPI elevation detection** - `b74b440` (`feat(02-02): add DWMWA_CLOAKED, UWP CoreWindow PID, extended bounds, and UIPI detection`)
2. **Task 02-02-02: Implement RAII-guarded HICON extraction and BGRA->RGBA32 GetDIBits conversion** - `8c5babd` (`feat(02-02): implement RAII HICON extraction and BGRA->RGBA32 GetDIBits conversion`)

## Files Created/Modified

- `src/capture/enumeration.rs` — Added RAII handle/GDI guards, cloaking/UWP/bounds/UIPI logic, `HICON`->RGBA32 extraction, and 6 new unit tests (9 total in `capture::enumeration::tests`).

## Decisions Made

- Used FNV-1a 64-bit hash of `exe_path` (or `pid` + `hwnd` when `exe_path` is unavailable) for `compute_icon_key` so multiple windows of the same executable share UI `TextureHandle` cache entries.
- Used `as_chunks_mut::<4>()` / `as_chunks::<4>()` for pixel swizzling and mask application to satisfy `clippy::chunks_exact_to_as_chunks` under `-D warnings`.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## Next Phase Readiness

- Plan 02-03 can now wire `capture::enumeration::enumerate_all()` into the STA/MTA coordinator (`src/app.rs`), `egui::TextureHandle` icon caching, 2.5s auto-refresh, `Displays & Monitors` cards, and the 6-column `Application Windows` `TableBuilder` (`src/ui/sources.rs`, `src/ui/dashboard.rs`).

## Self-Check: PASSED

- `src/capture/enumeration.rs`: FOUND
- `b74b440`: FOUND (ancestor of `HEAD`)
- `8c5babd`: FOUND (ancestor of `HEAD`)
- `cargo test --lib capture::` (9 passed, 0 failed): PASSED
- `cargo clippy --lib -- -D warnings`: PASSED (0 warnings)
- `cargo test --lib` (27 passed, 0 failed): PASSED
