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
| **Config file** | `Cargo.toml` (`[dev-dependencies] tempfile = "3.27.0"`) — created in Wave 0/1 |
| **Quick run command** | `cargo test --lib` |
| **Full suite command** | `cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings` |
| **Estimated runtime** | ~25 seconds (incremental) |

---

## Sampling Rate

- **After every task commit:** Run `cargo check --all-targets && cargo test --lib`
- **After every plan wave:** Run `cargo check --all-targets && cargo test --all-targets && cargo clippy --all-targets -- -D warnings`
- **Phase gate:** Full suite green + `cargo build --release` executed with `bin/` staged and `PATH` stripped of system FFmpeg before `/gsd-verify-work`
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 01-01-01 | 01 | 0 | FND-01, FND-02 | T-01-01 | SHA256-verified Gyan.dev 9.0.2-essentials binaries staged in `bin/`; Rust 1.95+ MSVC toolchain ready | env / script | `rustc --version && cargo --version && Test-Path bin/ffmpeg.exe` | ❌ W0 | ⬜ pending |
| 01-02-01 | 02 | 1 | FND-01 | — | COM STA owned by UI; `ComMtaGuard` initializes MTA and rejects STA via `RPC_E_CHANGED_MODE` | unit | `cargo test utils::com::tests` | ❌ W0 | ⬜ pending |
| 01-02-02 | 02 | 1 | FND-03, FND-04 | T-01-02 | Atomic `settings.json` write, corrupt backup, writability & `GetDiskFreeSpaceExW` disk guard, rolling log flush | unit | `cargo test storage:: && cargo test utils::logging::tests` | ❌ W0 | ⬜ pending |
| 01-03-01 | 03 | 2 | FND-02 | T-01-03 | Strict executable-relative `bin/` lookup (zero `PATH` fallback) + `CREATE_NO_WINDOW` 1-frame runtime probes | integration | `cargo test --test ffmpeg_discovery_tests` | ❌ W0 | ⬜ pending |
| 01-04-01 | 04 | 2 | FND-01, FND-02, FND-03, FND-04 | — | `eframe` `wgpu` shell with 7-view sidebar, Dark theme, `UiCommand`/`AppSnapshot` decoupling, and startup probe display | smoke + compile | `cargo check --all-targets && cargo clippy --all-targets -- -D warnings` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] Install Rust `1.95+` (`x86_64-pc-windows-msvc`) + Visual Studio 2022 `VCTools` & Windows 10/11 SDK
- [ ] Stage `bin/ffmpeg.exe`, `bin/ffprobe.exe`, and `bin/licenses/` (`Gyan.dev` `9.0.2-essentials`) via `scripts/setup-ffmpeg.ps1` + `.gitignore`
- [ ] Create `Cargo.toml` with `[dev-dependencies] tempfile = "3.27.0"`

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Visual `eframe` window renders 7-view left sidebar in Dark theme with live capability badges and closes cleanly | FND-01, FND-02 | Native GPU DX12 GUI rendering & interactive window close | Run `cargo run`, click all 7 navigation views, confirm verified encoders show (`libx264`, `libx265`, QSV/NVENC/AMF status), close window cleanly, verify `logs/*.log` flushed |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
