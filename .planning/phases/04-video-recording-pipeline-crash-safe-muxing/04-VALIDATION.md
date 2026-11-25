---
phase: 4
slug: video-recording-pipeline-crash-safe-muxing
status: draft
nyquist_compliant: false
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

- **After every task commit:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder` (or task-specific module filter)
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1` + `clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 04-01-01 | 01 | 1 | REC-01, CAP-06 | T-04-01 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::state` | ❌ W0 | ⬜ pending |
| 04-02-01 | 02 | 1 | REC-03 | T-04-02 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::presets` | ❌ W0 | ⬜ pending |
| 04-03-01 | 03 | 2 | REC-02, REC-04 | T-04-03 | Placeholder | integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --test recording_pipeline` | ❌ W0 | ⬜ pending |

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

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** pending
