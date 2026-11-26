---
phase: 5
slug: independent-wasapi-audio-a-v-synchronization
status: ready
nyquist_compliant: true
wave_0_complete: true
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
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio -- -j 1` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` |
| **Estimated runtime** | ~25 seconds |

---

## Sampling Rate

- **After every task commit:** Run task-specific `cargo test --lib <module> -- -j 1`
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 05-01-01 | 01 | 1 | AUD-01, AUD-02, AUD-06 | T-05-01, T-05-SC | Clamped `AudioSettings`, POD DTOs, COM MTA enumeration, approved crates | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio::devices -- -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --lib storage::config -- -j 1` | ❌ W0 (created in 05-01) | ⬜ pending |
| 05-01-02 | 01 | 1 | AUD-03 | T-05-01, T-05-02 | Lock-free `AtomicU32` meters & `[-1.0, 1.0]` clamped gain | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio::meters -- -j 1` | ❌ W0 (created in 05-01) | ⬜ pending |
| 05-01-03 | 01 | 1 | AUD-05 | T-05-02 | Pre-allocated `rubato 5.1.0` stereo resampling | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio::resampler -- -j 1` | ❌ W0 (created in 05-01) | ⬜ pending |
| 05-02-01 | 02 | 2 | AUD-01, AUD-02, AUD-04 | T-05-03, T-05-04 | Bounded `ringbuf` SPSC & non-panicking `AUDCLNT_E_DEVICE_INVALIDATED` recovery | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio::capture -- -j 1` | ❌ W0 (created in 05-02) | ⬜ pending |
| 05-02-02 | 02 | 2 | AUD-04, AUD-05 | T-05-03 | QPC-anchored silence synthesis & pause/resume continuity | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib audio -- -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` | ❌ W0 (created in 05-02) | ⬜ pending |
| 05-03-01 | 03 | 3 | AUD-06 | T-05-05, T-05-06 | `first_pipe_instance(true)` audio pipes & discrete FFmpeg args | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::presets -- -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --lib recorder::pipe_writer -- -j 1` | ✅ existing | ⬜ pending |
| 05-03-02 | 03 | 3 | AUD-05, AUD-06 | T-05-05, T-05-06 | Concurrent multi-pipe FFmpeg+FFprobe muxing across all 5 audio modes | integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --test recording_pipeline -- -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` | ✅ existing | ⬜ pending |
| 05-04-01 | 04 | 4 | AUD-01..AUD-04 | T-05-08 | Non-blocking COM MTA coordinator & 60 Hz atomic telemetry | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib app -- -j 1` | ✅ existing | ⬜ pending |
| 05-04-02 | 04 | 4 | AUD-01..AUD-03, AUD-06 | T-05-07, T-05-08 | Zero `windows`/`wasapi` imports in `src/ui/*`; full suite + clippy | unit + lint | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` | ✅ existing | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [x] `src/audio/` submodules (`devices.rs`, `meters.rs`, `resampler.rs`, `capture.rs`, `pacer.rs`, `mod.rs`) — created in Plans `05-01` and `05-02`
- [x] `tests/recording_pipeline.rs` — extended in Plan `05-03` with real bundled `bin/ffmpeg.exe` + `bin/ffprobe.exe` multi-pipe tests for all 5 audio output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`)

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Live WASAPI loopback + mic capture, meters, and hot-unplug recovery | AUD-01..AUD-04 | Requires physical/virtual Windows audio endpoints and unplugging/switching an active device | Open Audio view, verify playback & mic endpoints, play audio and speak into mic to observe peak/RMS meters, unplug/switch active device during recording and verify QPC silence synthesis + status warning without crash |
| 5 audio output modes & A/V sync in real desktop recording | AUD-05, AUD-06 | Requires real desktop playback + microphone + media player inspection | Record short clips in `Combined`, `Separate tracks`, `System only`, `Mic only`, and `None` modes and verify stream counts and A/V sync |

---

## Validation Sign-Off

- [x] All tasks have `<automated>` verify or Wave 0 dependencies
- [x] Sampling continuity: no 3 consecutive tasks without automated verify
- [x] Wave 0 covers all MISSING references
- [x] No watch-mode flags
- [x] Feedback latency < 30s
- [x] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** pending
