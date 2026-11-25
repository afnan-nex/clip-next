---
phase: "01"
slug: "foundation-storage-logging-ffmpeg-discovery"
status: draft
nyquist_compliant: false
wave_0_complete: false
created: "2026-11-25"
---

# Phase 1 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in `cargo test` (`rustc 1.95+` test harness) + `cargo clippy` |
| **Config file** | `Cargo.toml` (`[dev-dependencies] tempfile = "3.27.0"`) — created in Wave 1 (`01-01`) |
| **Quick run command** | `cargo check --all-targets && cargo test --lib` |
| **Full suite command** | `cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings` |
| **Estimated runtime** | ~25 seconds (incremental) |

---

## Sampling Rate

- **After every task commit:** Run task `<verify>` (`cargo check --all-targets && cargo test --lib ...`)
- **After every plan wave:** Run `cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings`
- **Phase gate:** Full suite green + `cargo build --release` executed with `bin/` staged and `PATH` stripped of system FFmpeg before `/gsd-verify-work`
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 01-01-01 | 01 | 1 | FND-01, FND-02 | T-01-01, T-01-02, T-01-SC | SHA256-verified `Gyan.dev` `9.0.2-essentials` staged in `bin/` + `target/*/bin/`; `.gitignore` excludes binaries; `Cargo.toml` pins 17 audited crates; Rust `1.95+` MSVC installed | env / script | `powershell -NoProfile -Command "$ErrorActionPreference='Stop'; if (-not (Test-Path '.gitignore') -or -not (Test-Path 'Cargo.toml') -or -not (Test-Path 'bin/ffmpeg.exe') -or -not (Test-Path 'bin/ffprobe.exe') -or -not (Test-Path 'bin/licenses/ffmpeg-LICENSE.txt') -or -not (Test-Path 'target/debug/bin/ffmpeg.exe')) { exit 1 }; if (-not (& 'bin/ffmpeg.exe' -version | Select-String '9\.0\.2')) { exit 1 }; $rustBin = Join-Path $env:USERPROFILE '.cargo\bin'; if (Test-Path $rustBin) { $env:PATH = $rustBin + ';' + $env:PATH }; rustc --version; cargo --version"` | ❌ W0 | ⬜ pending |
| 01-01-02 | 01 | 1 | FND-01 | T-01-SC | Host VS 2022 Build Tools (`VCTools` `link.exe`) and Windows 10/11 SDK (`kernel32.lib`) confirmed ready for `x86_64-pc-windows-msvc` linking | checkpoint / env | `vswhere.exe -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath` | ❌ W0 | ⬜ pending |
| 01-02-01 | 02 | 2 | FND-01, FND-04 | T-01-05 | Typed `StorageError`/`DiscoveryError`/`AppError`, `Send + Sync` DTO contracts (`WindowId`, `NavView`, `AppSnapshot`, `UiCommand`, `DiscoveryReport`, `DiskCheckStatus`), and compiling `lib.rs`/`main.rs` crate roots | unit + compile | `cargo check --all-targets && cargo test --lib utils::types::tests` | ❌ W0 | ⬜ pending |
| 01-02-02 | 02 | 2 | FND-01, FND-04 | T-01-03, T-01-04 | `ComMtaGuard`/`WinrtMtaGuard` reject STA with `RPC_E_CHANGED_MODE`, `QpcClock` monotonic HNS, daily `RollingFileAppender` flushes on `WorkerGuard` drop | unit | `cargo test --lib utils::` | ❌ W0 | ⬜ pending |
| 01-03-01 | 03 | 3 | FND-01, FND-02, FND-04 | T-01-06, T-01-07 | Walking Skeleton compiles and links `eframe` `wgpu` Dark shell (STA) + MTA Tokio worker + `AppPaths` + 1-frame `CREATE_NO_WINDOW` FFmpeg tracer probe | unit + compile | `cargo check --all-targets && cargo test --lib utils::` | ❌ W0 | ⬜ pending |
| 01-03-02 | 03 | 3 | FND-01, FND-02 | T-01-06, T-01-07 | `AppPaths::resolve_with_exe_dir` fails cleanly without `bin/` (`zero PATH`), `WalkingSkeletonApp` initializes `AppSnapshot` and sends `UiCommand`, and `clippy` passes | unit + lint | `cargo check --all-targets && cargo test --lib && cargo clippy --all-targets -- -D warnings` | ❌ W0 | ⬜ pending |
| 01-04-01 | 04 | 4 | FND-03, FND-04 | T-01-08, T-01-10 | Portable-first + `%LOCALAPPDATA%` fallback (`D-05`), strict `<exe_dir>/bin/` lookup (zero `PATH`), `create_new` write probe & `GetDiskFreeSpaceExW` disk guard | unit | `cargo test --lib storage::paths::tests` | ❌ W0 | ⬜ pending |
| 01-04-02 | 04 | 4 | FND-03 | T-01-09 | 5-section `AppSettings` Serde schema, atomic `.tmp.<pid>` + `sync_all()` + retry `rename`, and `.corrupt.<ts>.json` recovery | unit | `cargo test --lib storage::` | ❌ W0 | ⬜ pending |
| 01-05-01 | 05 | 5 | FND-02 | T-01-11, T-01-12 | Bundled version probe + concurrent 1-frame `256x256` null probes (`CREATE_NO_WINDOW`, `.kill_on_drop(true)`, 5s timeout) across 15 encoders | unit | `cargo test --lib encoder::` | ❌ W0 | ⬜ pending |
| 01-05-02 | 05 | 5 | FND-02 | T-01-11, T-01-12 | Integration tests against real bundled `9.0.2` binaries (`libx264`/`libx265`/`aac`/`libopus` + hardware truth) and missing-binary zero-`PATH` failures | integration | `cargo test --test ffmpeg_discovery_tests` | ❌ W0 | ⬜ pending |
| 01-06-01 | 06 | 6 | FND-01, FND-02, FND-03, FND-04 | T-01-13 | `ui::mod` (`UiAction`, 7-view sidebar, inline view-scope arm), `ui::dashboard`, and `ui::settings` (STA `rfd` picker, theme toggle, `egui_extras` encoder table) | unit + compile | `cargo check --all-targets && cargo test --lib` | ❌ W0 | ⬜ pending |
| 01-06-02 | 06 | 6 | FND-01, FND-02, FND-03, FND-04 | T-01-13, T-01-14 | `UniversalRecorderApp` MTA coordinator (startup `probe_startup` + `validate_output_directory`), `UiAction` -> `CoordinatorCommand` round-trip, and `src/lib.rs` `run_app()` wiring | unit + compile | `cargo check --all-targets && cargo test --lib app::tests` | ❌ W0 | ⬜ pending |
| 01-07-01 | 07 | 7 | FND-01, FND-03 | T-01-15 | `Recording Settings`, `Capture Sources`, and `Audio Settings` modular views wired into `ui::mod` and persisting via `UiAction::SaveSettings` | unit + compile | `cargo check --all-targets && cargo test --lib` | ❌ W0 | ⬜ pending |
| 01-07-02 | 07 | 7 | FND-01, FND-02, FND-03, FND-04 | T-01-15, T-01-16, T-01-SC | `Compression` and `Recording History` views wired; full Phase 1 `check`/`test`/`clippy -D warnings`/`build --release` & stripped-`PATH` integration check | full suite + release | `cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings && cargo build --release` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 / Plan 01-01 Prerequisites

- [ ] Install Rust `1.95+` (`x86_64-pc-windows-msvc`) + Visual Studio 2022 `VCTools` & Windows 10/11 SDK (`01-01-01`, `01-01-02`)
- [ ] Stage `bin/ffmpeg.exe`, `bin/ffprobe.exe`, and `bin/licenses/` (`Gyan.dev` `9.0.2-essentials`) via `scripts/setup-ffmpeg.ps1` + `.gitignore` (`01-01-01`)
- [ ] Create `Cargo.toml` with `[dev-dependencies] tempfile = "3.27.0"` (`01-01-01`)

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Visual `eframe` window renders 7-view left sidebar in Dark/Light themes with live capability badges, STA `rfd` folder dialog, persisted config/RON state, and clean shutdown log flush | FND-01, FND-02, FND-03, FND-04 | Native GPU DX12 GUI rendering, native `IFileDialog` modal interaction, and visual window close without console flashes | Launch `target\release\universal-recorder.exe` with no system FFmpeg on `PATH`, confirm zero console flashes, verify Dark theme + 7-view navigation + FFmpeg `9.0.2` verified encoder table + resolved `AppPaths` (`recordings_dir`, `temp_dir`), test Light/Dark switch + `Browse...` folder picker + `Validate Disk Space`, close cleanly, verify `config/settings.json`, `config/ui_state.ron`, and `logs/universal-recorder.YYYY-MM-DD.log` flushed, and relaunch to confirm persistence |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0/Plan 01-01 prerequisite coverage
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 / Plan 01-01 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter once Plan `01-01`..`01-07` verification files are materialized

**Approval:** pending
