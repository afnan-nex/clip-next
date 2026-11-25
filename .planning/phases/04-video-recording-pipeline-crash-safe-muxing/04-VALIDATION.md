---
phase: 4
slug: video-recording-pipeline-crash-safe-muxing
status: ready
nyquist_compliant: true
wave_0_complete: false
created: 2026-11-25
---

# Phase 4 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | `cargo test` (built-in Rust unit + integration test harness) |
| **Config file** | `Cargo.toml` |
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` |
| **Estimated runtime** | ~20 seconds |

---

## Sampling Rate

- **After every task commit:** Run task-specific `cargo test` filter (< 30s)
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 04-01-01 | 01 | 1 | CAP-06, REC-01, REC-02 | T-04-01, T-04-02, T-04-03, T-04-SC | `first_pipe_instance(true)` `<pid>_<seq>` pipe, discrete `Command::args` + `CREATE_NO_WINDOW`, bounded drop-oldest queues + stderr ring buffer | unit + integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::state; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::pacer; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --test recording_pipeline` | ❌ W0 | ⬜ pending |
| 04-01-02 | 01 | 1 | CAP-06, REC-01 | T-04-SC | `Send + Sync` DTOs and backward-compatible `#[serde(default)]` settings | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib utils::types; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --lib storage::config` | ✅ | ⬜ pending |
| 04-02-01 | 02 | 2 | REC-03 | T-04-05, T-04-SC | Clamped custom FPS (`1..=120`), CRF (`1..=51`), even-dim resolution, discrete FFmpeg flags | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::presets` | ❌ W0 | ⬜ pending |
| 04-02-02 | 02 | 2 | REC-04 | T-04-04, T-04-SC | Unique non-overwriting filenames, `.part.<ext>` atomic rename only on `Completed`, partial preservation on crash | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::recovery` | ❌ W0 | ⬜ pending |
| 04-02-03 | 02 | 2 | REC-03, REC-04 | T-04-04, T-04-05, T-04-SC | Startup HW->SW fallback, mid-recording partial preservation + `-c copy` recovery | unit + integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --test recording_pipeline` | ❌ W0 | ⬜ pending |
| 04-03-01 | 03 | 3 | CAP-06, REC-01, REC-02 | T-04-06 | Non-blocking `RecordingFrameSlot` forwarding even when `preview_enabled == false` | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib app; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture` | ✅ | ⬜ pending |
| 04-03-02 | 03 | 3 | CAP-06, REC-01, REC-02, REC-03, REC-04 | T-04-06, T-04-SC | Zero `windows` imports in `src/ui/*`; full test + clippy `-D warnings` green | unit + lint | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; if (Select-String -Path "src\ui\*.rs" -Pattern "use windows") { Write-Error "windows crate import found in src/ui"; exit 1 }` | ✅ | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/recorder/mod.rs` (+ submodules `state.rs`, `pacer.rs`, `pipe_writer.rs`, `presets.rs`, `recovery.rs`)
- [ ] `tests/recording_pipeline.rs` — real bundled `bin/ffmpeg.exe` named-pipe MP4/MKV end-to-end & crash-recovery test

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Live window/display MP4 & MKV recording with Pause/Resume & playback | REC-01, REC-02, REC-03 | Requires interactive desktop session + real DWM/WGC/DXGI frames | Select a window or display, configure FPS/resolution/preset, Start -> Pause -> Resume -> Stop, verify output plays cleanly in media player |
| Recording UI controls on Recording view & Dashboard | CAP-06, D-05 | Visual layout and interactive button/selector verification | Inspect Recording view and Dashboard Start/Pause/Stop controls, 9-state badge, elapsed timer, and recovery banner |

---

## Validation Sign-Off

- [x] All tasks have `<automated>` verify or Wave 0 dependencies
- [x] Sampling continuity: no 3 consecutive tasks without automated verify
- [x] Wave 0 covers all MISSING references
- [x] No watch-mode flags
- [x] Feedback latency < 30s
- [x] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** ready
