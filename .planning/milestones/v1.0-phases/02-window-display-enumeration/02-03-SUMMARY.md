---
phase: 02-window-display-enumeration
plan: 03
subsystem: capture-sources-ui
tags: [egui, tablebuilder, texture-cache, tokio, spawn-blocking, mta, rust]
requires:
  - phase: 02-window-display-enumeration
    provides: POD source DTOs, Win32/DWM/GDI enumeration, and HICON RGBA32 extraction in src/capture/enumeration.rs
provides:
  - Off-UI MTA source enumeration via tokio::task::spawn_blocking with startup run and 2.5s auto-refresh while viewing Capture Sources
  - Closed / Missing SelectedSource stability in apply_enumeration_result (never silently switching away from vanished WindowId)
  - Bounded 256-entry egui::TextureHandle icon cache (SourcesUiState::sync_icon_textures / prune_and_upload_icons)
  - Displays & Monitors selectable cards, 6-column Application Windows TableBuilder, and Dashboard Active Capture Source card
affects: [phase-3-capture, capture-sources-ui, dashboard-ui]
tech-stack:
  added: []
  patterns: [tokio::task::spawn_blocking MTA enumeration, bounded TextureHandle cache keyed by icon_key, Closed / Missing selection preservation, shared window_compatibility_badge helper]
key-files:
  created: []
  modified:
    - src/app.rs
    - src/ui/mod.rs
    - src/ui/sources.rs
    - src/ui/dashboard.rs
key-decisions:
  - "Moved shared compatibility badge coloring into ui::window_compatibility_badge so Capture Sources and Dashboard render identical semantic badges"
  - "Reset last_source_refresh on manual UiAction::RefreshSources dispatch so auto-refresh does not double-fire immediately after a manual refresh"
patterns-established:
  - "UI views remain 100% free of windows crate imports; all source metadata and RGBA icon bitmaps cross via AppSnapshot"
  - "SourcesUiState::prune_and_upload_icons evicts absent icon_keys before uploading new textures, capping GPU texture entries at 256"
requirements-completed: [SRC-01, SRC-03]
status: complete
actuals:
  tasks: 2
  commits: 2
  plan_head_before: b46d41eb5cdeac21ae89eda682a99646bb07d917
  plan_head_after: 6de3d9c9c544165d78e2a9c5543dc83f28ecfa83
duration: 5min
completed: 2026-11-25
---

# Phase 2 Plan 03: Capture Sources UI & MTA Coordinator Integration Summary

**Off-UI MTA `spawn_blocking` enumeration, 2.5s auto-refresh, `Closed / Missing` selection stability, bounded 256-entry `TextureHandle` icon cache, `Displays & Monitors` cards, 6-column `Application Windows` table, and `Dashboard` active source card**

## Performance

- **Duration:** 5 min
- **Tasks:** 2
- **Files modified:** 4

## Accomplishments

- Wired `run_source_enumeration` in `src/app.rs` to run `crate::capture::enumeration::enumerate_all` off the STA UI thread via `tokio::task::spawn_blocking` at startup and on `UiCommand::RefreshSources`, with `enumeration_in_flight` coalescing and 2.5-second `CaptureSources` auto-refresh (`request_repaint_after(500ms)`).
- Implemented `apply_enumeration_result` in `src/app.rs` to update window/display metadata in-place and preserve `SelectedSource::Window(w)` with `selected_window_missing = true` when a selected `WindowId` vanishes (clearing it if the window reappears).
- Added `SourcesUiState` (`filter_text`, `show_tool_hidden`, `auto_refresh_enabled`, and bounded `icon_textures` cache capped at 256 entries) and `window_compatibility_badge` in `src/ui/mod.rs`.
- Built `src/ui/sources.rs` with top filter/toggle/refresh controls, `Closed / Missing` warning banner, `Displays & Monitors` selectable cards (`Entire Desktop` + individual monitors with `Primary` badge, `WxH`, `(left, top)`, and DPI %), and the 6-column `Application Windows` `TableBuilder` with cached `16x16` icons and semantic compatibility badges.
- Added the `Active Capture Source` card in `src/ui/dashboard.rs` with `Closed / Missing` awareness and quick navigation to `Capture Sources`.

## Task Commits

Each task was committed atomically:

1. **Task 02-03-01: Wire off-UI MTA enumeration, 2.5s auto-refresh, texture cache state, and Closed / Missing selection preservation in app.rs** - `bbb2064` (`feat(02-03): wire off-UI MTA enumeration, 2.5s auto-refresh, and Closed/Missing selection stability`)
2. **Task 02-03-02: Implement Displays & Monitors cards, Application Windows TableBuilder with cached icons, and Dashboard active source summary** - `6de3d9c` (`feat(02-03): implement Displays & Monitors cards, 6-column Application Windows table with cached icons, and Dashboard active source card`)

## Files Created/Modified

- `src/app.rs` — Added `sources_ui`, `last_source_refresh`, `run_source_enumeration`, `apply_enumeration_result`, 2.5s auto-refresh timer, `RefreshSources`/`SelectSource` translation, and unit tests.
- `src/ui/mod.rs` — Added `UiAction::RefreshSources`, `UiAction::SelectSource`, `SourcesUiState` with 256-entry bounded texture cache, and `window_compatibility_badge`.
- `src/ui/sources.rs` — Implemented `Displays & Monitors` cards, 6-column `Application Windows` `TableBuilder` with cached `TextureHandle` icons, filter/toggle controls, and `Closed / Missing` banner.
- `src/ui/dashboard.rs` — Added `Active Capture Source` card with `Closed / Missing` awareness and `Select/Change Capture Source` navigation button.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## Next Phase Readiness

- Phase 2 (`Window & Display Enumeration`) is complete; Phase 3 can consume `AppSnapshot.selected_source` (`WindowId` / `DisplayTarget`) directly for WGC / DXGI Desktop Duplication / `PrintWindow` capture and pixel freshness probing.

## Self-Check: PASSED

- `src/app.rs`: FOUND
- `src/ui/mod.rs`: FOUND
- `src/ui/sources.rs`: FOUND
- `src/ui/dashboard.rs`: FOUND
- `bbb2064`: FOUND (ancestor of `HEAD`)
- `6de3d9c`: FOUND (ancestor of `HEAD`)
- Zero `windows::` imports in `src/ui/*.rs`: PASSED
- `cargo test --all-targets` (28 unit + 3 integration passed, 0 failed): PASSED
- `cargo clippy --all-targets -- -D warnings`: PASSED (0 warnings)
