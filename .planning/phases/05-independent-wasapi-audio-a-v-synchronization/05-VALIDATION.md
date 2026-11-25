---
phase: 5
slug: independent-wasapi-audio-a-v-synchronization
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-11-25
---

# Phase 5 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | `cargo test` (built-in Rust unit + integration test harness) |
| **Config file** | `Cargo.toml` |
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` |
| **Estimated runtime** | ~25 seconds |

---

## Sampling Rate

- **After every task commit:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio` (or task-specific module filter)
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1` + `clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 05-01-01 | 01 | 1 | AUD-01, AUD-02, AUD-03 | T-05-01 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio` | ❌ W0 | ⬜ pending |
| 05-02-01 | 02 | 2 | AUD-04, AUD-05 | T-05-02 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio` | ❌ W0 | ⬜ pending |
| 05-03-01 | 03 | 3 | AUD-06 | T-05-03 | Placeholder | integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --test recording_pipeline` | ✅ existing | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/audio/` submodules (`devices.rs`, `meters.rs`, `resampler.rs`, `capture.rs`, `pacer.rs`, `mod.rs`)
- [ ] `tests/recording_pipeline.rs` — real bundled `bin/ffmpeg.exe` + `bin/ffprobe.exe` multi-pipe tests for all 5 audio output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`)

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Live WASAPI loopback + mic capture, meters, and hot-unplug recovery | AUD-01..AUD-04 | Requires physical/virtual Windows audio endpoints and unplugging/switching an active device | Open Audio view, verify playback & mic endpoints, play audio and speak into mic to observe peak/RMS meters, unplug/switch active device during recording and verify QPC silence synthesis + status warning without crash |
| 5 audio output modes & A/V sync in real desktop recording | AUD-05, AUD-06 | Requires real desktop playback + microphone + media player inspection | Record short clips in `Combined`, `Separate tracks`, `System only`, `Mic only`, and `None` modes and verify stream counts and A/V sync |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** pending
