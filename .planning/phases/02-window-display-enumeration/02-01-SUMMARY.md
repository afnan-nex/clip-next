---
phase: 02-window-display-enumeration
plan: 01
subsystem: capture-enumeration
tags: [win32, enumwindows, enumdisplaymonitors, dto, rust, windows-crate]
requires:
  - phase: 01-foundation
    provides: STA/MTA coordinator architecture, AppSnapshot, UiCommand, WindowId(isize)
provides:
  - 6 Win32/DWM/GDI/Security/HiDpi feature flags in Cargo.toml for windows 0.62.2
  - Cross-thread Send + Sync POD source DTOs (SourceRect, IconBitmap, WindowCompatibility, WindowSourceInfo, DisplayTarget, DisplaySourceInfo, SelectedSource)
  - AppSnapshot source fields and UiCommand::RefreshSources / UiCommand::SelectSource
  - capture::enumeration module with enumerate_all(), enumerate_displays(), enumerate_windows(), compute_entire_desktop_bounds(), and decode_utf16_null_trimmed()
affects: [02-02, 02-03, capture-sources-ui, dashboard-ui]
tech-stack:
  added: []
  patterns: [POD DTO isolation across STA/MTA boundary, synchronous EnumWindows/EnumDisplayMonitors callbacks, NUL-trimmed lossy UTF-16 decoding]
key-files:
  created:
    - src/capture/mod.rs
    - src/capture/enumeration.rs
  modified:
    - Cargo.toml
    - src/lib.rs
    - src/utils/mod.rs
    - src/utils/types.rs
    - src/app.rs
key-decisions:
  - "Initialized new AppSnapshot source fields with empty defaults and added no-op coordinator match arms in src/app.rs so Plan 02-01 compiles cleanly without touching UI views yet"
  - "Re-exported new source DTOs from src/utils/mod.rs for consistent crate::utils::* imports"
patterns-established:
  - "All Win32 HWND/HMONITOR/HDC types remain confined to src/capture/*; only POD WindowId(isize) and DisplayTarget cross into src/utils/types.rs"
  - "Monitor enumeration prepends Entire Desktop using exact union rect math with safe empty-list fallback"
requirements-completed: [SRC-01, SRC-03]
status: complete
actuals:
  tasks: 2
  commits: 2
  plan_head_before: 0c006dd46b004b7b65faaceedeab3625a4e1fd2f
  plan_head_after: 7023ddabbf9009644a6c547368ec1515740dbf41
duration: 3min
completed: 2026-11-25
---

# Phase 2 Plan 01: Window & Display Enumeration Tracer Summary

**Win32 `EnumWindows` + `EnumDisplayMonitors` tracer slice with `Send + Sync` POD source DTOs, `Entire Desktop` union rect math, and UTF-16 decoding**

## Performance

- **Duration:** 3 min
- **Tasks:** 2
- **Files modified:** 7

## Accomplishments

- Enabled all 6 required `windows 0.62.2` feature flags (`Win32_UI_WindowsAndMessaging`, `Win32_System_Threading`, `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`, `Win32_Security`, `Win32_UI_HiDpi`) in `Cargo.toml` with zero new external crates.
- Defined POD source DTOs (`SourceRect`, `IconBitmap`, `WindowCompatibility`, `WindowSourceInfo`, `DisplayTarget`, `DisplaySourceInfo`, `SelectedSource`) and extended `UiCommand` and `AppSnapshot` in `src/utils/types.rs`.
- Implemented `src/capture/mod.rs` and `src/capture/enumeration.rs` with `enumerate_all()`, `enumerate_displays()` (including `Entire Desktop` bounding union and `GetDpiForMonitor` fallback), `enumerate_windows()` (preserving deterministic `z_order`), `compute_entire_desktop_bounds()`, and `decode_utf16_null_trimmed()`.
- Added unit and live Win32 smoke tests in `src/utils/types.rs` and `src/capture/enumeration.rs`; verified `cargo check --all-targets`, `cargo test --lib` (21/21 passing), and `cargo clippy --all-targets -- -D warnings` (0 warnings).

## Task Commits

Each task was committed atomically:

1. **Task 02-01-01: Tracer Slice — Enable Win32 feature flags, define POD source DTOs, and implement basic EnumWindows + EnumDisplayMonitors** - `2eca257` (`feat(02-01): enable Win32 feature flags, POD source DTOs, and basic enumeration tracer`)
2. **Task 02-01-02: Add unit and live smoke tests for DTO Send+Sync bounds, UTF-16 decoding, adjacent monitor union math, and enumeration ordering** - `7023dda` (`test(02-01): add DTO Send+Sync, UTF-16, display union, and live enumeration smoke tests`)

## Files Created/Modified

- `Cargo.toml` — Added 6 `windows 0.62.2` feature flags.
- `src/lib.rs` — Declared `pub mod capture;`.
- `src/utils/types.rs` — Added POD source DTOs, `UiCommand` variants, `AppSnapshot` source fields, and `Send + Sync` assertions.
- `src/utils/mod.rs` — Re-exported new source DTOs.
- `src/app.rs` — Initialized new `AppSnapshot` source fields and added no-op coordinator match arms for `RefreshSources` / `SelectSource`.
- `src/capture/mod.rs` — Exported `pub mod enumeration;`.
- `src/capture/enumeration.rs` — Implemented Win32 display/window enumeration tracer and unit/smoke tests.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Re-exported new source DTOs in `src/utils/mod.rs`**
- **Found during:** Task 02-01-01
- **Issue:** `src/utils/mod.rs` selectively re-exports types from `src/utils/types.rs`; adding the new DTOs to `crate::utils::*` keeps module imports consistent with Phase 1 conventions.
- **Fix:** Added `DisplaySourceInfo`, `DisplayTarget`, `IconBitmap`, `SelectedSource`, `SourceRect`, `WindowCompatibility`, and `WindowSourceInfo` to `src/utils/mod.rs` `pub use types::{ ... }`.
- **Files modified:** `src/utils/mod.rs`
- **Commit:** `2eca257`

## Issues Encountered

None.

## Next Phase Readiness

- Plan 02-02 can now build full `DWMWA_CLOAKED` filtering, UWP `ApplicationFrameWindow` child PID resolution, `DWMWA_EXTENDED_FRAME_BOUNDS`, UIPI elevation detection, and RAII `HICON` RGBA32 extraction directly on top of `src/capture/enumeration.rs`.

## Self-Check: PASSED

- `src/capture/mod.rs`: FOUND
- `src/capture/enumeration.rs`: FOUND
- `2eca257`: FOUND (ancestor of `HEAD`)
- `7023dda`: FOUND (ancestor of `HEAD`)
- `cargo check --all-targets`: PASSED
- `cargo test --lib` (21 passed, 0 failed): PASSED
- `cargo clippy --all-targets -- -D warnings`: PASSED
