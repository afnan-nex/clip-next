---
phase: 01-foundation-storage-logging-ffmpeg-discovery
plan: 04
subsystem: infra
tags: [rust, windows, storage, serde, win32, disk-guard, config]
requires:
  - phase: 01-foundation-storage-logging-ffmpeg-discovery
    provides: "StorageError, DiskCheckStatus, ThemeMode DTOs (01-02) and AppPaths Walking Skeleton contract (01-03)"
provides:
  - "src/storage/paths.rs with portable-first + %LOCALAPPDATA% AppPaths resolver, strict bin/ lookup, and Win32 GetDiskFreeSpaceExW guard"
  - "src/storage/config.rs with 5-section AppSettings Serde schema, atomic temp-rename persistence, and corrupt JSON backup recovery"
  - "src/storage/mod.rs re-exporting storage::paths and storage::config APIs"
affects: [01-05, 01-06, 01-07, capture, audio, encoder, ui]
actuals:
  tokens: 10218
  tasks: 2
  commits: 2
plan_head_before: ee0d13c7d713736d493e2771caaa8ae47d5832be
plan_head_after: bbcdf2a90c673debc815e5c46901a0436eade687
tech-stack:
  added: []
  patterns:
    - "Portable-first <exe_dir> writability probe with SHGetKnownFolderPath(&FOLDERID_LocalAppData) + CoTaskMemFree fallback"
    - "Strict <exe_dir>/bin/ resolution with #[cfg(debug_assertions)] target/ manifest fallback and zero system PATH lookup"
    - "Atomic settings.json persistence via sibling .tmp.<pid>, sync_all(), and 3x PermissionDenied backoff rename retries"
    - "Corrupt settings.json preservation to settings.corrupt.<YYYYMMDD-HHMMSS>.json before restoring defaults"
key-files:
  created:
    - src/storage/paths.rs
    - src/storage/config.rs
  modified:
    - src/storage/mod.rs
key-decisions:
  - "Added AppPaths::resolve_with_fallback_root(exe_dir, fallback_root) to deterministically test LocalAppData fallback without requiring elevated Windows ACL mutations"
  - "Scoped debug-only CARGO_MANIFEST_DIR/bin/ fallback to exe_dir inside a Cargo target/{debug,release,deps} directory so resolve_with_exe_dir on arbitrary TempDir paths strictly requires <exe_dir>/bin/"
patterns-established:
  - "All output directory validation rejects NUL/control characters, probes real write access via create_new(true), and checks GetDiskFreeSpaceExW"
  - "All 5 AppSettings sections use #[serde(default)] so partial JSON files preserve user overrides while populating missing fields"
requirements-completed: [FND-03, FND-04]
coverage:
  - id: D1
    description: "Portable-first AppPaths resolution with SHGetKnownFolderPath(&FOLDERID_LocalAppData) fallback and strict executable-relative bin/ lookup"
    requirement: FND-03
    verification:
      - kind: unit
        ref: "src/storage/paths.rs#tests::strict_bin_resolution,portable_vs_readonly_fallback"
        status: pass
    human_judgment: false
  - id: D2
    description: "Output directory validation rejecting NUL/control characters, proving writability via create_new probe, and querying Win32 GetDiskFreeSpaceExW"
    requirement: FND-04
    verification:
      - kind: unit
        ref: "src/storage/paths.rs#tests::output_writability_and_disk_guard"
        status: pass
    human_judgment: false
  - id: D3
    description: "5-section AppSettings Serde schema with atomic .tmp.<pid> + sync_all() + retry-rename persistence and corrupt JSON backup recovery"
    requirement: FND-03
    verification:
      - kind: unit
        ref: "src/storage/config.rs#tests::atomic_roundtrip,partial_json_defaults,corrupt_backup_recovery"
        status: pass
    human_judgment: false
duration: 3min
completed: 2026-11-25
status: complete
---

# Phase 1 Plan 04: Storage Paths, Config & Disk Guards Summary

**Implemented and unit-tested `storage::paths` (portable-first + `SHGetKnownFolderPath` `%LOCALAPPDATA%` layout, strict `<exe_dir>/bin/` lookup, Win32 `GetDiskFreeSpaceExW` disk guard) and `storage::config` (5-section `AppSettings` schema, atomic temp-rename persistence with Defender backoff retries, and corrupt JSON backup recovery)**

## Performance

- **Duration:** ~3 min
- **Started:** 2026-11-25T12:27:07Z
- **Completed:** 2026-11-25T12:30:35Z
- **Tasks:** 2
- **Files modified:** 3 (`src/storage/paths.rs`, `src/storage/config.rs`, `src/storage/mod.rs`)

## Accomplishments

- Extracted and completed `src/storage/paths.rs` preserving the `AppPaths` public contract while adding `resolve_with_fallback_root`, `local_app_data_dir` (`SHGetKnownFolderPath(&FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG(0), None)` + `CoTaskMemFree`), `resolve_bundled_binaries` (zero `PATH` lookup; `#[cfg(debug_assertions)]` `target/` manifest fallback only), `available_disk_bytes`, and `validate_output_directory` (`InvalidPath`, `create_new` write probe, `GetDiskFreeSpaceExW`, `DEFAULT_MIN_FREE_BYTES`).
- Implemented `src/storage/config.rs` with all 5 `prd.txt` §13 sections (`GeneralSettings`, `RecordingSettings`, `AudioSettings`, `CompressionSettings`, `AdvancedSettings`) using `#[serde(default)]` and `"default"` dynamic audio device fields.
- Implemented `save_atomic` (`.tmp.<pid>` + `sync_all()` + 3 backoff retries `10ms`/`30ms`/`60ms` on `PermissionDenied`) and `load_or_default` / `load_or_default_at` (backfilling empty `output_directory` and archiving invalid JSON to `settings.corrupt.<YYYYMMDD-HHMMSS>.json` before restoring defaults).
- Verified `cargo test --lib storage::` (6/6 passing), `cargo check --all-targets`, and `cargo clippy --all-targets -- -D warnings`.

## Task Commits

Each task was committed atomically:

1. **Task 1: Implement storage::paths (portable-first + %LOCALAPPDATA%, strict bin/, writability & GetDiskFreeSpaceExW guard)** - `8a6194a` (`feat(01-04): implement storage::paths portable/AppData resolution, strict bin/, and Win32 disk guard`)
2. **Task 2: Implement storage::config (5-section Serde schema, atomic temp-rename persistence, corrupt backup recovery)** - `bbcdf2a` (`feat(01-04): implement storage::config 5-section schema, atomic persistence, and corrupt backup recovery`)

## Files Created/Modified

- `src/storage/paths.rs` - `StorageMode`, `AppPaths`, `DEFAULT_MIN_FREE_BYTES`, `local_app_data_dir`, `resolve_bundled_binaries`, `available_disk_bytes`, `validate_output_directory`, and `storage::paths::tests`
- `src/storage/config.rs` - `AppSettings`, `GeneralSettings`, `RecordingSettings`, `AudioSettings`, `CompressionSettings`, `AdvancedSettings`, `save_atomic`, `load_or_default`, `load_or_default_at`, and `storage::config::tests`
- `src/storage/mod.rs` - Module exports uniting `paths` and `config`, with `ensure_default_settings` delegating to `load_or_default`

## Decisions Made

- Added `AppPaths::resolve_with_fallback_root(exe_dir, fallback_root)` so unit tests can deterministically exercise `StorageMode::LocalAppData` without mutating Windows directory ACLs.
- Scoped the `#[cfg(debug_assertions)]` `CARGO_MANIFEST_DIR/bin/` fallback to `exe_dir` paths inside a Cargo `target/{debug,release,deps}` directory so `resolve_with_exe_dir` on arbitrary `TempDir` paths strictly enforces `<exe_dir>/bin/`.

## Deviations from Plan

None - plan executed exactly as written.

## Issues Encountered

- `SHGetKnownFolderPath` in `windows 0.62.2` requires `KNOWN_FOLDER_FLAG(0)` instead of integer `0`; updated `local_app_data_dir` accordingly before committing Task 1.

## User Setup Required

None - no external service configuration required.

## Next Phase Readiness

- `storage::paths` and `storage::config` are unit-tested and ready for Plan `01-05` (FFmpeg/FFprobe discovery) and Plan `01-06`/`01-07` UI wiring.

## Self-Check: PASSED

- All 3 files (`src/storage/paths.rs`, `src/storage/config.rs`, `src/storage/mod.rs`) exist on disk and are committed (`8a6194a`, `bbcdf2a`).
- `cargo test --lib storage::` exited 0 with 6/6 tests passing (`storage::paths::tests::*` and `storage::config::tests::*`).
- `cargo check --all-targets` exited 0.
- `cargo clippy --all-targets -- -D warnings` exited 0.

---
*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Completed: 2026-11-25*
