---
phase: 8
slug: gpu-pipeline-optimization-soak-verification-standalone-packa
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-11-26
---

# Phase 8 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | `cargo test` (built-in Rust unit + integration test harness) + PowerShell packaging smoke check |
| **Config file** | `Cargo.toml` |
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture::gpu_convert` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` |
| **Estimated runtime** | ~30 seconds |

---

## Sampling Rate

- **After every task commit:** Run task-specific `<automated>` command
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1` + `clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green + portable `.zip` packaging check
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 08-01-01 | 01 | 1 | REC-05 | T-08-01 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture::gpu_convert` | ❌ W0 | ⬜ pending |
| 08-02-01 | 02 | 2 | REC-05 | T-08-02 | Placeholder | integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --test soak_endurance` | ❌ W0 | ⬜ pending |
| 08-03-01 | 03 | 3 | FND-05 | T-08-03 | Placeholder | packaging | `powershell -NoProfile -ExecutionPolicy Bypass -File packaging\build-portable.ps1` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/capture/gpu_convert.rs` — D3D11 Video Processor BGRA→NV12 converter + CPU `bgra_to_nv12_bt709` fallback
- [ ] `tests/soak_endurance.rs` — fast automated endurance soak + `#[ignore]` 30-minute full soak harness
- [ ] `build.rs` + `packaging/app.manifest` + `assets/icon.ico` + `docs/ffmpeg-licensing.md` + `packaging/build-portable.ps1` + `packaging/UniversalRecorder.iss`

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| 30+ minute continuous live desktop recording soak test | REC-05 | Requires 30+ minutes wall-clock execution (`#[ignore]` soak test or live app session) | Run `cargo test --test soak_endurance -- --ignored --nocapture` and/or record 30+ min desktop session; verify flat RSS memory, `<50 ms` A/V drift, and clean output |
| Inno Setup `.exe` installer build & clean VM install | FND-05 | `ISCC.exe` is not installed in the local dev environment | Install Inno Setup 6 and compile `packaging/UniversalRecorder.iss`, then test on a clean Windows x64 VM without system FFmpeg or internet |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** pending
