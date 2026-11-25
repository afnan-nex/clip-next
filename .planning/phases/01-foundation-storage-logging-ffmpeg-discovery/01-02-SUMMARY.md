---
phase: 01-foundation-storage-logging-ffmpeg-discovery
plan: 02
subsystem: infra
tags: [rust, com, winrt, qpc, tracing, thiserror, serde, dto]
requires:
  - phase: 01-foundation-storage-logging-ffmpeg-discovery
    provides: "Cargo.toml, Rust 1.100.0 toolchain, MSVC linker, Windows 11 SDK"
provides:
  - "src/utils/errors.rs with typed StorageError, DiscoveryError, and AppError"
  - "src/utils/types.rs with Send + Sync DTO contracts (WindowId, NavView, ThemeMode, AppSnapshot, UiCommand, DiscoveryReport, DiskCheckStatus)"
  - "src/utils/com.rs with RAII ComMtaGuard and WinrtMtaGuard enforcing MTA/STA isolation"
  - "src/utils/clock.rs with monotonic QueryPerformanceCounter 100ns HNS clock"
  - "src/utils/logging.rs with daily non-blocking RollingFileAppender, WorkerGuard, and panic hook"
  - "Compiling src/lib.rs and Windows GUI subsystem src/main.rs crate roots"
affects: [01-03, 01-04, 01-05, 01-06, 01-07, capture, audio, encoder, storage, ui]
actuals:
  tokens: 4279
  tasks: 2
  commits: 2
plan_head_before: e28773b4f9033b419e66f24906e8446c50e69454
plan_head_after: ebcb978363617c80d0844ded451ceafd214faea7
tech-stack:
  added: []
  patterns:
    - "RAII COM/WinRT MTA apartment guards (ComMtaGuard, WinrtMtaGuard) rejecting STA with RPC_E_CHANGED_MODE"
    - "Acyclic utils layer with zero storage/encoder/ui dependencies"
    - "100ns HNS monotonic QPC timeline (u128 intermediate scaling)"
    - "Daily non-blocking rolling file logger with caller-owned WorkerGuard"
key-files:
  created:
    - src/utils/errors.rs
    - src/utils/types.rs
    - src/utils/com.rs
    - src/utils/clock.rs
    - src/utils/logging.rs
    - src/utils/mod.rs
    - src/lib.rs
    - src/main.rs
    - Cargo.lock
  modified: []
key-decisions:
  - "Confirmed windows 0.62.2 RoInitialize(RO_INIT_MULTITHREADED) returns windows::core::Result<()> and matched WinrtMtaGuard Drop 1:1 with RoUninitialize()"
  - "Marked ComMtaGuard and WinrtMtaGuard !Send + !Sync via PhantomData<*const ()> so apartment uninitialization always occurs on the initializing thread"
patterns-established:
  - "Cross-thread HWND references use WindowId(pub isize) instead of raw *mut c_void"
  - "All 7 NavView variants and Send + Sync DTOs live in utils::types without UI or storage coupling"
requirements-completed: [FND-01, FND-04]
coverage:
  - id: D1
    description: "Typed StorageError, DiscoveryError, and AppError domain enums via thiserror"
    requirement: FND-04
    verification:
      - kind: unit
        ref: "cargo check --all-targets"
        status: pass
    human_judgment: false
  - id: D2
    description: "Send + Sync DTO contracts (WindowId, 7-view NavView, ThemeMode, DiscoveryReport, DiskCheckStatus, AppSnapshot, UiCommand)"
    requirement: FND-01
    verification:
      - kind: unit
        ref: "src/utils/types.rs#nav_views_count_seven,send_sync_dto_bounds"
        status: pass
    human_judgment: false
  - id: D3
    description: "RAII ComMtaGuard and WinrtMtaGuard enforcing STA/MTA apartment isolation"
    requirement: FND-01
    verification:
      - kind: unit
        ref: "src/utils/com.rs#mta_guard_succeeds_on_fresh_worker_thread,mta_guard_rejects_sta_thread"
        status: pass
    human_judgment: false
  - id: D4
    description: "Monotonic QpcClock in 100ns HNS units backed by Win32 QueryPerformanceCounter"
    requirement: FND-01
    verification:
      - kind: unit
        ref: "src/utils/clock.rs#qpc_clock_is_positive_and_monotonic"
        status: pass
    human_judgment: false
  - id: D5
    description: "Daily non-blocking rolling file logger (WorkerGuard flush) and tracing panic hook"
    requirement: FND-04
    verification:
      - kind: unit
        ref: "src/utils/logging.rs#daily_non_blocking_logger_creates_and_flushes_log_file"
        status: pass
    human_judgment: false
duration: 4min
completed: 2026-11-25
status: complete
---

# Phase 1 Plan 02: Utils Foundation & Crate Roots Summary

**Implemented and unit-tested the acyclic `src/utils/` foundation (`errors`, `types`, `com`, `clock`, `logging`, `mod`) alongside compiling `src/lib.rs` and Windows GUI subsystem `src/main.rs` crate roots**

## Performance

- **Duration:** ~4 min
- **Started:** 2026-11-25T12:16:37Z
- **Completed:** 2026-11-25T12:20:53Z
- **Tasks:** 2
- **Files created:** 9 (`src/utils/errors.rs`, `src/utils/types.rs`, `src/utils/com.rs`, `src/utils/clock.rs`, `src/utils/logging.rs`, `src/utils/mod.rs`, `src/lib.rs`, `src/main.rs`, `Cargo.lock`)

## Accomplishments

- Implemented `StorageError`, `DiscoveryError`, and `AppError` in `src/utils/errors.rs` using `thiserror` with `#[from]` conversions.
- Implemented all Phase 1 `Send + Sync` DTO contracts in `src/utils/types.rs` (`WindowId(pub isize)`, 7-view `NavView`, `ThemeMode`, `EncoderStatus`, `EncoderCapability`, `DiscoveryReport`, `DiskCheckStatus`, `AppSnapshot`, `UiCommand`) with zero UI or storage dependencies.
- Implemented `ComMtaGuard` and `WinrtMtaGuard` in `src/utils/com.rs`, balancing `S_OK`/`S_FALSE` 1:1 with `CoUninitialize`/`RoUninitialize` and rejecting STA threads with `RPC_E_CHANGED_MODE` (`0x80010106`).
- Implemented `QpcClock` in `src/utils/clock.rs` using Win32 `QueryPerformanceCounter` / `QueryPerformanceFrequency` with `u128` 100ns HNS conversion.
- Implemented `init_logging`, `build_non_blocking_writer`, and `install_panic_hook` in `src/utils/logging.rs` using daily `RollingFileAppender` (`.log`) and `tracing_appender::non_blocking`.
- Verified `cargo check --all-targets`, `cargo test --lib utils::` (6/6 passing), and `cargo clippy --all-targets -- -D warnings`.

## Task Commits

Each task was committed atomically:

1. **Task 1: Create utils::errors, utils::types, initial utils::mod, and compiling src/lib.rs and src/main.rs roots** - `58508a4` (`feat(01-02): add utils errors, Send+Sync DTO types, and crate roots`)
2. **Task 2: Implement utils::com (STA/MTA guards), utils::clock (QPC HNS), and utils::logging (daily non-blocking + panic hook)** - `ebcb978` (`feat(01-02): add COM/WinRT MTA guards, QPC HNS clock, and daily non-blocking logger`)

## Files Created/Modified

- `src/utils/errors.rs` - Typed `StorageError`, `DiscoveryError`, and `AppError` enums
- `src/utils/types.rs` - `Send + Sync` DTO contracts (`WindowId`, `NavView`, `ThemeMode`, `AppSnapshot`, `UiCommand`, `DiscoveryReport`, `DiskCheckStatus`) and unit tests
- `src/utils/com.rs` - RAII `ComMtaGuard` and `WinrtMtaGuard` with STA/MTA worker-thread unit tests
- `src/utils/clock.rs` - Monotonic `QpcClock` (100ns HNS) with unit test
- `src/utils/logging.rs` - Daily non-blocking rolling file logger (`WorkerGuard`) and panic hook with flush unit test
- `src/utils/mod.rs` - `utils` module root re-exporting all 5 submodules
- `src/lib.rs` - Library crate root exporting `pub mod utils;`
- `src/main.rs` - Windows GUI subsystem entrypoint (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`)
- `Cargo.lock` - Locked dependency graph generated by `cargo check`

## Decisions Made

- Verified `windows 0.62.2` `RoInitialize(RO_INIT_MULTITHREADED)` returns `windows::core::Result<()>` and implemented `WinrtMtaGuard::Drop` to balance successful initialization 1:1 with `RoUninitialize()`.
- Marked `ComMtaGuard` and `WinrtMtaGuard` `!Send + !Sync` (`PhantomData<*const ()>`) so COM/WinRT apartment guards cannot be moved across threads before `Drop`.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

None.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- `crate::utils::*` is fully compiled, unit-tested, and ready for Plan `01-03` (`storage`, `encoder::discovery`, `ui`, `app.rs`, and `main.rs` wiring).

## Self-Check: PASSED

- All 8 planned `src/` files and `Cargo.lock` exist on disk and are committed (`58508a4`, `ebcb978`).
- `cargo check --all-targets` exited 0.
- `cargo test --lib utils::` exited 0 with 6/6 tests passing (`utils::types::tests`, `utils::clock::tests`, `utils::com::tests`, `utils::logging::tests`).
- `cargo clippy --all-targets -- -D warnings` exited 0.

---
*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Completed: 2026-11-25*
