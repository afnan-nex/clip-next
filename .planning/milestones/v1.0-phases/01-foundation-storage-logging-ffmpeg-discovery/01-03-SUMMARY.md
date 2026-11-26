---
phase: 01-foundation-storage-logging-ffmpeg-discovery
plan: 03
subsystem: infra
tags: [rust, eframe, egui, wgpu, tokio, com, storage, ffmpeg]
requires:
  - phase: 01-foundation-storage-logging-ffmpeg-discovery
    provides: "utils crate core (errors, types, com, clock, logging) and staged bin/ffmpeg.exe + bin/ffprobe.exe"
provides:
  - "src/storage/mod.rs with StorageMode, AppPaths (portable-first + %LOCALAPPDATA% fallback, strict bin/ lookup), and ensure_default_settings"
  - "src/encoder/mod.rs with CREATE_NO_WINDOW 1-frame 256x256 null libx264 probe_startup_tracer"
  - "src/lib.rs with WalkingSkeletonApp (7-view sidebar, bounded UiCommand/AppSnapshot channels) and run_app() wiring COM STA UI + COM MTA Tokio worker"
  - "src/main.rs Windows GUI subsystem entrypoint delegating to universal_recorder::run_app()"
affects: [01-04, 01-05, storage, encoder, ui]
actuals:
  tokens: 5855
  tasks: 2
  commits: 2
plan_head_before: 5f8b2c1ed6ea7e014be8bd0731b83b9ccbbc3fa5
plan_head_after: ffa98f0f8a7e50645004f96e395bfc762c2a3846
tech-stack:
  added: []
  patterns:
    - "egui 0.37.0 eframe::App::ui + egui::Panel::left + CentralPanel::default().show(ui, ...)"
    - "eframe::NativeOptions with Renderer::Wgpu, persistence_path (ui_state.ron), run_and_return: true, and Theme::Dark"
    - "COM STA main UI thread + dedicated ur-mta-worker OS thread entering ComMtaGuard::enter_mta() with Tokio current_thread runtime"
    - "Event-driven ctx.request_repaint() invoked only when AppSnapshot changes"
key-files:
  created:
    - src/storage/mod.rs
    - src/encoder/mod.rs
  modified:
    - src/lib.rs
    - src/main.rs
key-decisions:
  - "Kept AppPaths::resolve_with_exe_dir strictly executable-relative (<exe_dir>/bin/) while scoping #[cfg(debug_assertions)] CARGO_MANIFEST_DIR/bin fallback to AppPaths::resolve(), preventing test false-positives when cargo test runs under debug_assertions"
  - "Updated eframe::App implementation to egui/eframe 0.37.0 API (fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame), egui::Panel::left().exact_size(190.0).show(ui, ...), and CentralPanel::default().show(ui, ...))"
patterns-established:
  - "UI thread never blocks or initializes COM MTA; all subprocess probing runs on ur-mta-worker"
  - "Bundled ffmpeg.exe/ffprobe.exe are resolved strictly from <exe_dir>/bin/ (no PATH lookup) and invoked with CREATE_NO_WINDOW (0x0800_0000) and kill_on_drop(true)"
requirements-completed: [FND-01, FND-02, FND-04]
coverage:
  - id: D1
    description: "AppPaths portable-first (<exe_dir> writability probe + %LOCALAPPDATA%\\UniversalRecorder fallback) and strict <exe_dir>/bin/ resolution without PATH fallback"
    requirement: FND-02
    verification:
      - kind: unit
        ref: "src/storage/mod.rs#tracer_tests::resolve_with_exe_dir_fails_without_bin_even_if_path_has_ffmpeg,resolve_with_exe_dir_succeeds_portable_when_bin_present"
        status: pass
    human_judgment: false
  - id: D2
    description: "CREATE_NO_WINDOW 1-frame 256x256 null libx264 FFmpeg startup tracer probe with 5s timeout and kill_on_drop"
    requirement: FND-02
    verification:
      - kind: unit
        ref: "cargo check --all-targets"
        status: pass
    human_judgment: false
  - id: D3
    description: "WalkingSkeletonApp eframe/wgpu Dark shell with 7-view sidebar, ui_state.ron persistence, run_and_return: true, and COM STA UI / COM MTA worker isolation"
    requirement: FND-01
    verification:
      - kind: unit
        ref: "src/lib.rs#skeleton_tests::walking_skeleton_app_initializes_snapshot_and_dispatches_reprobe"
        status: pass
    human_judgment: false
  - id: D4
    description: "run_app() initializes daily non-blocking WorkerGuard logging and panic hook across run_native lifetime"
    requirement: FND-04
    verification:
      - kind: unit
        ref: "cargo test --lib utils::logging::tests::daily_non_blocking_logger_creates_and_flushes_log_file"
        status: pass
    human_judgment: false
duration: 4min
completed: 2026-11-25
status: complete
---

# Phase 1 Plan 03: Walking Skeleton Tracer Slice Summary

**Implemented and verified the end-to-end Walking Skeleton tracer slice (`AppPaths` portable/AppData resolution, `CREATE_NO_WINDOW` 1-frame `libx264` startup probe, `eframe` `wgpu` Dark 7-view shell on COM STA, and dedicated COM MTA Tokio worker)**

## Performance

- **Duration:** ~4 min
- **Started:** 2026-11-25T12:21:34Z
- **Completed:** 2026-11-25T12:25:54Z
- **Tasks:** 2
- **Files modified:** 4 (`src/storage/mod.rs`, `src/encoder/mod.rs`, `src/lib.rs`, `src/main.rs`)

## Accomplishments

- Implemented `StorageMode` (`Portable`, `LocalAppData`), `AppPaths` (`resolve`, `resolve_with_exe_dir`, writability probe, `%LOCALAPPDATA%\UniversalRecorder\` fallback, strict `<exe_dir>/bin/` lookup), and atomic `ensure_default_settings` in `src/storage/mod.rs`.
- Implemented `probe_startup_tracer` in `src/encoder/mod.rs` verifying `ffmpeg.exe` and `ffprobe.exe` on disk (zero `PATH` lookup) and running `-version` plus a 1-frame `256x256` null `libx264` encode with `CREATE_NO_WINDOW` (`0x0800_0000`), `.kill_on_drop(true)`, and a 5-second timeout.
- Implemented `WalkingSkeletonApp` and `run_app()` in `src/lib.rs` with `Renderer::Wgpu`, `persistence_path: Some(paths.config_dir().join("ui_state.ron"))`, `run_and_return: true`, `egui::Theme::Dark`, 7-view left sidebar (`NavView::ALL`), bounded `crossbeam_channel` `UiCommand`/`AppSnapshot` dispatch, `WorkerGuard` lifetime management, and a dedicated `ur-mta-worker` thread entering `ComMtaGuard::enter_mta()`.
- Wired `src/main.rs` (`windows_subsystem = "windows"`) to delegate directly to `universal_recorder::run_app()`.
- Added `storage::tracer_tests` and `skeleton_tests`; verified `cargo check --all-targets`, `cargo test --lib` (9/9 passing), and `cargo clippy --all-targets -- -D warnings` (exit 0).

## Task Commits

Each task was committed atomically:

1. **Task 1: Build Walking Skeleton end-to-end tracer slice (AppPaths + FFmpeg 1-frame tracer probe + eframe wgpu shell + main)** - `d86411c` (`feat(01-03): build Walking Skeleton tracer slice (AppPaths, FFmpeg probe, eframe shell, main)`)
2. **Task 2: Add Walking Skeleton contract tests for AppPaths strict bin resolution and channel dispatch** - `ffa98f0` (`test(01-03): add Walking Skeleton contract tests for AppPaths and channel dispatch`)

## Files Created/Modified

- `src/storage/mod.rs` - `StorageMode`, `AppPaths`, `ensure_default_settings`, and `tracer_tests`
- `src/encoder/mod.rs` - `probe_startup_tracer` with `CREATE_NO_WINDOW` and 5s timeout
- `src/lib.rs` - `WalkingSkeletonApp`, `run_app()`, MTA worker loop, and `skeleton_tests`
- `src/main.rs` - Windows GUI subsystem entrypoint calling `universal_recorder::run_app()`

## Decisions Made

- Scoped the `#[cfg(debug_assertions)]` `CARGO_MANIFEST_DIR/bin/` fallback to `AppPaths::resolve()` while keeping `AppPaths::resolve_with_exe_dir(exe_dir)` strictly `<exe_dir>/bin/` so unit tests using `TempDir` accurately fail with `StorageError::FfmpegNotFound` when `bin/` is absent.
- Used the `egui`/`eframe` `0.37.0` `App::ui` + `egui::Panel::left().exact_size(190.0).show(ui, ...)` API instead of deprecated `update`/`SidePanel`/`show_inside`.

## Deviations from Plan

None - plan executed as written (with `egui 0.37.0` API alignment in `src/lib.rs`).

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- `AppPaths` contract and `WalkingSkeletonApp` / `run_app()` spine are tested and ready for Wave 4 (`01-04` full storage/config/disk guards) and Wave 5 (`01-05` full FFmpeg/FFprobe encoder discovery).

## Self-Check: PASSED

- All 4 planned files (`src/storage/mod.rs`, `src/encoder/mod.rs`, `src/lib.rs`, `src/main.rs`) exist on disk and are committed (`d86411c`, `ffa98f0`).
- `cargo check --all-targets` exited 0.
- `cargo test --lib` exited 0 with 9/9 tests passing (`utils::*`, `storage::tracer_tests::*`, `skeleton_tests::*`).
- `cargo clippy --all-targets -- -D warnings` exited 0.

---
*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Completed: 2026-11-25*
