---
phase: 8
slug: gpu-pipeline-optimization-soak-verification-standalone-packa
status: ready
nyquist_compliant: true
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
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture::gpu_convert -j 1` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` |
| **Estimated runtime** | ~30 seconds |

---

## Sampling Rate

- **After every task commit:** Run task-specific `<automated>` command
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green + portable `.zip` packaging check
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 08-01-01 | 01 | 1 | REC-05 | T-08-01, T-08-02 | Checked NV12 RowPitch bounds & unconditional ManuallyDrop::drop on pInputSurface | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture::gpu_convert -j 1` | ❌ W0 | ⬜ pending |
| 08-01-02 | 01 | 1 | REC-05 | T-08-03 | Enum-constrained `-pix_fmt` (`nv12`/`bgra`) & discrete FFmpeg args | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder -j 1` | ✅ | ⬜ pending |
| 08-02-01 | 02 | 2 | REC-05 | T-08-04 | Explicit PipePixelFormat dispatch & checked NV12 slice bounds in monitor/preview | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture::frame_monitor -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture::preview -j 1` | ✅ | ⬜ pending |
| 08-02-02 | 02 | 2 | REC-05 | T-08-05 | Runtime VideoProcessorBlt failure falls back per-frame to CPU bgra_to_nv12_bt709 | unit + lint | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` | ✅ | ⬜ pending |
| 08-03-01 | 03 | 3 | REC-05 | T-08-06, T-08-SC | Bounded PrivateUsage RSS delta (<= 32 MiB), drop-oldest queue, `<50 ms` A/V drift, MKV recovery | integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --test soak_endurance -j 1` | ❌ W0 | ⬜ pending |
| 08-04-01 | 04 | 4 | FND-05 | T-08-07, T-08-SC | `asInvoker` UAC manifest & `PerMonitorV2` DPI awareness via audited `winresource 0.1.31` | build | `C:\Users\Admin\.cargo\bin\cargo.exe check --all-targets -j 1` | ❌ W0 | ⬜ pending |
| 08-04-02 | 04 | 4 | FND-05 | T-08-08 | GPLv3 FFmpeg licensing docs & `bin/licenses/*` present | file check | `Get-Item -Path "docs\ffmpeg-licensing.md","bin\licenses\ffmpeg-LICENSE.txt","bin\licenses\ffmpeg-README.txt" -ErrorAction Stop | Out-Null` | ❌ W0 | ⬜ pending |
| 08-04-03 | 04 | 4 | FND-05 | T-08-07, T-08-08 | Portable `.zip` staging fails fast if any FFmpeg binary or license file is missing | packaging | `powershell -NoProfile -ExecutionPolicy Bypass -File packaging\build-portable.ps1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; if (-not (Test-Path -Path "dist\UniversalRecorder-win64-portable.zip")) { exit 1 }` | ❌ W0 | ⬜ pending |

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
| 30+ minute continuous live desktop recording soak test | REC-05 | Requires 30+ minutes wall-clock execution (`#[ignore]` soak test or live app session) | Run `C:\Users\Admin\.cargo\bin\cargo.exe test --test soak_endurance -- --ignored --nocapture` and/or record 30+ min desktop session; verify flat RSS memory, `<50 ms` A/V drift, and clean output |
| Inno Setup `.exe` installer build & clean VM install | FND-05 | `ISCC.exe` is not installed in the local dev environment | Install Inno Setup 6 and compile `packaging/UniversalRecorder.iss`, then test on a clean Windows x64 VM without system FFmpeg or internet |

---

## Validation Sign-Off

- [x] All tasks have `<automated>` verify or Wave 0 dependencies
- [x] Sampling continuity: no 3 consecutive tasks without automated verify
- [x] Wave 0 covers all MISSING references
- [x] No watch-mode flags
- [x] Feedback latency < 30s
- [x] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** ready
