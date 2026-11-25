---
phase: 01-foundation-storage-logging-ffmpeg-discovery
plan: 01
subsystem: infra
tags: [rust, cargo, ffmpeg, ffprobe, msvc, windows-sdk, gpl]
requires: []
provides:
  - "Cargo.toml with edition 2024, rust-version 1.95, and 17 audited Phase 1 crates"
  - ".gitignore excluding /target/, /bin/*.exe, /logs/, /temp/, /recordings/, /config/*.json"
  - "scripts/setup-ffmpeg.ps1 staging SHA256-verified Gyan.dev 9.0.2-essentials + bin/licenses/"
  - "Verified host rustc 1.100.0 (x86_64-pc-windows-msvc), VS 2022 VCTools link.exe, and Windows SDK 10.0.26100.0"
affects: [01-02, 01-03, 01-04, 01-05, 01-06, 01-07]
tech-stack:
  added: [eframe 0.37.0, egui 0.37.0, egui_extras 0.37.0, windows 0.62.2, tokio 1.54.1, tokio-util 0.7.20, crossbeam-channel 0.5.17, serde 1.0.229, serde_json 1.0.154, tracing 0.1.44, tracing-subscriber 0.3.23, tracing-appender 0.2.5, anyhow 1.0.105, thiserror 2.0.21, chrono 0.4.45, rfd 0.18.0, tempfile 3.27.0]
  patterns: [executable-relative bin staging, SHA256 download verification]
key-files:
  created:
    - .gitignore
    - scripts/setup-ffmpeg.ps1
    - Cargo.toml
    - bin/licenses/ffmpeg-LICENSE.txt
    - bin/licenses/ffmpeg-README.txt
  modified: []
key-decisions:
  - "Updated scripts/setup-ffmpeg.ps1 download URL to GitHub Release mirror (github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip) with identical SHA256 60F467265B1E312373DBCD92200C2618A74850F98D3D078E94296BB3FA2047BA because gyan.dev origin throttled to ~6 KB/s"
patterns-established:
  - "Staged FFmpeg binaries live in bin/ and mirror into target/{debug,release}/bin/ while staying excluded from git"
requirements-completed: [FND-01, FND-02]
duration: 18min
completed: 2026-11-25
---

# Phase 1 Plan 01: Environment, FFmpeg Staging & Cargo Manifest Summary

**Staged SHA256-verified Gyan.dev FFmpeg/FFprobe 9.0.2-essentials, configured `Cargo.toml` (Edition 2024, 17 crates), and verified Rust 1.100.0 + VS 2022 Build Tools + Windows 11 SDK**

## Performance

- **Duration:** ~18 min (including UAC checkpoint for VS 2022 Build Tools)
- **Tasks:** 2 (1 auto + 1 human-action checkpoint)
- **Files created:** 5 tracked (`.gitignore`, `scripts/setup-ffmpeg.ps1`, `Cargo.toml`, `bin/licenses/ffmpeg-LICENSE.txt`, `bin/licenses/ffmpeg-README.txt`)

## Accomplishments

- Created `.gitignore` excluding `/target/`, `/bin/*.exe`, `/logs/`, `/temp/`, `/recordings/`, `/config/*.json`, and `/config/*.ron` while keeping `bin/licenses/` tracked.
- Created `scripts/setup-ffmpeg.ps1` and staged SHA256-verified `Gyan.dev` `9.0.2-essentials` `ffmpeg.exe` + `ffprobe.exe` into `bin/`, `target/debug/bin/`, and `target/release/bin/` alongside GPL license notices.
- Installed `rustc 1.100.0` (`x86_64-pc-windows-msvc`) and confirmed VS 2022 Build Tools (`MSVC 14.44.35207` `link.exe`) and Windows SDK `10.0.26100.0` (`kernel32.Lib`).

## Task Commits

1. **Task 1: Create .gitignore, Cargo.toml, setup-ffmpeg.ps1, stage FFmpeg 9.0.2, install Rustup** - `ae96429` (`chore(01-01): add Cargo.toml, .gitignore, and FFmpeg 9.0.2 setup script`)
2. **Task 2: Confirm elevated VS 2022 Build Tools & Windows SDK readiness** - Verified via `vswhere.exe`, `link.exe`, and `kernel32.Lib`

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Blocking] Switched FFmpeg download URL in `scripts/setup-ffmpeg.ps1` to GitHub Release mirror**
- **Found during:** Task 1 (`scripts/setup-ffmpeg.ps1` execution)
- **Issue:** `gyan.dev` origin aborted `Invoke-WebRequest` and throttled `curl.exe` to ~6 KB/s (~5 hour ETA).
- **Fix:** Updated `scripts/setup-ffmpeg.ps1` to use `curl.exe -fSL --retry 3` against `https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip`, preserving the exact SHA256 assertion (`60F467265B1E312373DBCD92200C2618A74850F98D3D078E94296BB3FA2047BA`).
- **Verification:** SHA256 verified, `bin/ffmpeg.exe -version` reported `9.0.2-essentials_build`.

## Self-Check: PASSED

- `.gitignore`, `scripts/setup-ffmpeg.ps1`, `Cargo.toml`, `bin/ffmpeg.exe`, `bin/ffprobe.exe`, `bin/licenses/ffmpeg-LICENSE.txt`, `target/debug/bin/ffmpeg.exe`, `target/release/bin/ffmpeg.exe` all verified on disk.
- `rustc 1.100.0`, `cargo 1.100.0`, `link.exe`, and `kernel32.Lib` verified on host.
- `git status` confirms zero `.exe` or `target/` files tracked.

---
*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Completed: 2026-11-25*
