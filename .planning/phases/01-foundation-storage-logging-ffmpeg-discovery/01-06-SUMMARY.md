---
phase: 01-foundation-storage-logging-ffmpeg-discovery
plan: 06
subsystem: ui
tags: [rust, eframe, egui, egui_extras, rfd, crossbeam-channel, tokio, windows, com-sta, com-mta]

requires:
  - phase: 01-foundation-storage-logging-ffmpeg-discovery
    provides: "AppPaths, AppSettings, save_atomic, validate_output_directory (01-04) and encoder::discovery::probe_startup (01-05)"
provides:
  - "src/ui/mod.rs with UiAction, apply_theme, 7-view left Panel sidebar, encoder_status_badge, and render_active_view"
  - "src/ui/dashboard.rs rendering live FFmpeg/FFprobe discovery summary, encoder pills, storage mode, and output disk guard"
  - "src/ui/settings.rs rendering Dark/Light theme switcher, STA rfd folder picker, live disk validation, resolved AppPaths, and egui_extras::TableBuilder encoder matrix"
  - "src/app.rs with UniversalRecorderApp, CoordinatorCommand, and COM MTA Tokio coordinator actor"
  - "src/lib.rs wired with UniversalRecorderApp (Renderer::Wgpu, ui_state.ron, run_and_return: true)"
affects: [01-07, capture, audio, encoder, compression, ui]

actuals:
  tokens: 12538
  tasks: 2
  commits: 2
plan_head_before: ba3dc5e00f0a4c33cc4c4f7189d2957148e8966c
plan_head_after: 4b6ff8b9acb922f0cb6b1b1ceab3b17c4274d09b

tech-stack:
  added: []
  patterns:
    - "Unidirectional presentation boundary: src/ui/* reads immutable AppSnapshot and emits Vec<UiAction> without importing windows COM/subprocess APIs or src/app.rs"
    - "STA native rfd::FileDialog::pick_folder() isolated inside src/ui/settings.rs; disk/config/FFmpeg work routed to COM MTA Tokio worker"
    - "Reactive repainting: egui::Context::request_repaint() invoked strictly from the MTA coordinator when AppSnapshot changes"

key-files:
  created:
    - src/ui/mod.rs
    - src/ui/dashboard.rs
    - src/ui/settings.rs
    - src/app.rs
  modified:
    - src/lib.rs

key-decisions:
  - "Used tokio_util::sync::CancellationToken with ComMtaGuard::enter_mta() on the coordinator worker thread for structured shutdown alongside UiCommand::Shutdown"
  - "Replaced WalkingSkeletonApp in src/lib.rs with UniversalRecorderApp::launch() applying persisted ThemeMode on CreationContext before setting ui_ctx_slot"

patterns-established:
  - "All UI views return Vec<UiAction> translated by UniversalRecorderApp::translate_action into bounded CoordinatorCommand messages"
  - "Startup MTA coordinator executes both validate_output_directory and discovery::probe_startup off the UI thread"

requirements-completed: [FND-01, FND-02, FND-03, FND-04]

coverage:
  - id: D1
    description: "7-view sidebar navigation, Dashboard operational overview, and Settings view (theme switch, STA rfd picker, resolved AppPaths, egui_extras encoder table)"
    requirement: FND-01
    verification:
      - kind: unit
        ref: "cargo check --all-targets && cargo test --lib"
        status: pass
    human_judgment: false
  - id: D2
    description: "UniversalRecorderApp STA UI <-> COM MTA Tokio coordinator bridge translating UiAction to bounded CoordinatorCommand and executing startup disk + FFmpeg discovery"
    requirement: FND-02
    verification:
      - kind: unit
        ref: "src/app.rs#tests::snapshot_clones_and_preserves_resolved_paths,ui_action_translates_to_coordinator_command_over_bounded_channel"
        status: pass
    human_judgment: false

duration: 4min
completed: 2026-11-25
status: complete
---

# Phase 1 Plan 06: UniversalRecorderApp & Dashboard/Settings UI Summary

**Replaced the Walking Skeleton UI stub with the production `UniversalRecorderApp` COM STA/MTA coordinator bridge (`src/app.rs`) and `src/ui/` presentation shell (`mod.rs`, `dashboard.rs`, `settings.rs`) wired into `src/lib.rs`**

## Performance

- **Duration:** ~4 min
- **Started:** 2026-11-25T12:35:13Z
- **Completed:** 2026-11-25T12:39:00Z
- **Tasks:** 2
- **Files modified:** 5 (`src/ui/mod.rs`, `src/ui/dashboard.rs`, `src/ui/settings.rs`, `src/app.rs`, `src/lib.rs`)

## Accomplishments

- Created `src/ui/mod.rs` (`UiAction`, `apply_theme`, 7-view `render_sidebar`, `encoder_status_badge`, `format_bytes`, and `render_active_view` dispatching `Dashboard` and `Settings` while rendering Phase-1 scope cards inline for the remaining 5 views).
- Created `src/ui/dashboard.rs` rendering live FFmpeg/FFprobe discovery status, verified encoder badges, storage mode, configured recording profile, output disk guard status, and quick action buttons.
- Created `src/ui/settings.rs` rendering Dark/Light theme switching, STA-thread `rfd::FileDialog::new().pick_folder()` output folder selection, live disk validation, complete resolved `AppPaths` readout, and an `egui_extras::TableBuilder` encoder capability matrix.
- Created `src/app.rs` (`UniversalRecorderApp`, `CoordinatorCommand`, COM MTA Tokio worker executing startup `validate_output_directory` and `discovery::probe_startup`, `save_atomic` persistence, and `app::tests`) and wired `run_app()` in `src/lib.rs` with `Renderer::Wgpu`, `ui_state.ron`, and `run_and_return: true`.

## Task Commits

Each task was committed atomically:

1. **Task 1: Create ui::mod (UiAction + 7-view sidebar), ui::dashboard, and ui::settings, and export pub mod ui in src/lib.rs** - `052c295` (`feat(01-06): add ui::mod, ui::dashboard, and ui::settings views`)
2. **Task 2: Build UniversalRecorderApp coordinator bridge (src/app.rs) and wire run_app() in src/lib.rs** - `4b6ff8b` (`feat(01-06): build UniversalRecorderApp coordinator bridge and wire run_app()`)

## Files Created/Modified

- `src/ui/mod.rs` - `UiAction`, `apply_theme`, `render_sidebar`, `encoder_status_badge`, `format_bytes`, `render_active_view`
- `src/ui/dashboard.rs` - Dashboard operational overview view
- `src/ui/settings.rs` - Settings view with theme switcher, STA `rfd` folder picker, disk guard, resolved `AppPaths` grid, and `egui_extras::TableBuilder` encoder table
- `src/app.rs` - `UniversalRecorderApp`, `CoordinatorCommand`, COM MTA Tokio coordinator loop, `Drop` shutdown, and `app::tests`
- `src/lib.rs` - Exports `app`, `ui`, `encoder`, `storage`, `utils` and launches `UniversalRecorderApp` in `run_app()`

## Decisions Made

- Used `tokio_util::sync::CancellationToken` alongside `UiCommand::Shutdown` on the MTA coordinator worker thread for structured shutdown in `Drop`.
- Applied persisted `settings.general.theme` on `CreationContext` inside `eframe::run_native` before populating `ui_ctx_slot`.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

- `egui::Panel::show_inside` and `egui::CentralPanel::show_inside` emitted deprecation warnings in `egui 0.37.0`; switched to `.show(ui, ...)` before committing Task 1.
- `tokio::select!` in `src/app.rs` required the `tokio/macros` feature not enabled in `Cargo.toml`; replaced with `if !cancel_token.is_cancelled()` check before `run_discovery_probe` so `Cargo.toml` dependencies remain unchanged.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- `UniversalRecorderApp` + `Dashboard` + `Settings` desktop shell compiles cleanly with zero warnings and passes `app::tests`, ready for Plan `01-07`.

## Self-Check: PASSED

- All 5 files (`src/ui/mod.rs`, `src/ui/dashboard.rs`, `src/ui/settings.rs`, `src/app.rs`, `src/lib.rs`) exist on disk and are committed (`052c295`, `4b6ff8b`).
- `cargo check --all-targets` exited 0.
- `cargo test --lib app::tests` exited 0 with 2/2 tests passing.
- `cargo clippy --all-targets -- -D warnings` exited 0.

---
*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Completed: 2026-11-25*
