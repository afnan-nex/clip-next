---
phase: 6
slug: target-size-compression-engine-recording-history-metadata
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-11-26
---

# Phase 6 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | `cargo test` (built-in Rust unit + integration test harness) |
| **Config file** | `Cargo.toml` |
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib compression` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` |
| **Estimated runtime** | ~25 seconds |

---

## Sampling Rate

- **After every task commit:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --lib compression` (or `storage::history`)
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1` + `clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 06-01-01 | 01 | 1 | CMP-01, CMP-02 | T-06-01 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib compression` | ❌ W0 | ⬜ pending |
| 06-02-01 | 02 | 2 | CMP-03, CMP-04 | T-06-02 | Placeholder | integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --test compression_pipeline` | ❌ W0 | ⬜ pending |
| 06-03-01 | 03 | 3 | HIS-01 | T-06-03 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib storage::history` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/compression/` submodules (`probe.rs`, `bitrate.rs`, `presets.rs`, `job.rs`, `mod.rs`)
- [ ] `src/storage/history.rs` — SQLite-ready `HistoryStore` trait + atomic `history.json` persistence
- [ ] `tests/compression_pipeline.rs` — real bundled `bin/ffprobe.exe` & `bin/ffmpeg.exe` 2-pass MP4/MKV/WebM, size verification, and cancellation integration tests

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Compression view native `rfd` picker, live estimate, progress bar, Cancel, and tighter re-encode banner | CMP-01..CMP-04, D-06 | Requires interactive desktop window and native Win32 `IFileDialog` | Open Compression view, pick a recorded MP4/MKV, verify FFprobe summary, adjust Target size / modes, start compression, test Cancel or completion size verification |
| Completed recording auto-persistence in `config/history.json` | HIS-01, D-05 | End-to-end live capture + stop -> `history.json` check | Record a short desktop clip, stop, inspect `config/history.json` for filename, duration, resolution, FPS, size, audio config, and format |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** pending
