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
| 06-01-01 | 01 | 1 | CMP-01, CMP-02 | T-06-01 | Reject NUL/control chars in path; invoke `ffprobe.exe` via discrete args + `CREATE_NO_WINDOW` | integration (tracer) | `C:\Users\Admin\.cargo\bin\cargo.exe test --test compression_pipeline tracer` | ❌ W0 | ⬜ pending |
| 06-01-02 | 01 | 1 | CMP-01 | T-06-01 | Reject audio-only (`attached_pic != 1`), resolve `N/A` duration cascade & VFR safely | unit + integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib compression::probe; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe test --test compression_pipeline probe` | ❌ W0 | ⬜ pending |
| 06-01-03 | 01 | 1 | CMP-02 | T-06-02 | Guard `duration <= 0`/non-finite values, clamp margins/CRF/bitrates, check disk space | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib compression::bitrate` | ❌ W0 | ⬜ pending |
| 06-03-01 | 03 | 1 | HIS-01 | T-06-05 | Atomic `.tmp.<pid>.<seq>` + `sync_all` + `rename` writes and `history.corrupt.<ts>.json` backup | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib storage::history` | ❌ W0 | ⬜ pending |
| 06-03-02 | 03 | 1 | HIS-01 | T-06-SC | Re-export `HistoryStore` DTOs cleanly with zero new crates | check | `C:\Users\Admin\.cargo\bin\cargo.exe check --all-targets -j 1` | ✅ | ⬜ pending |
| 06-02-01 | 02 | 2 | CMP-03 | T-06-03 | Discrete FFmpeg arg builders with `-passlogfile` (no `-x265-params` colon bug) | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib compression::presets` | ❌ W0 | ⬜ pending |
| 06-02-02 | 02 | 2 | CMP-03, CMP-04 | T-06-03, T-06-04 | `.part.<ext>` + `finalize_atomic_rename` non-overwriting output; clean passlog dir on finish/cancel | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib compression::job` | ❌ W0 | ⬜ pending |
| 06-02-03 | 02 | 2 | CMP-03, CMP-04 | T-06-03, T-06-04 | Real `ffmpeg.exe` 2-pass MP4/MKV/WebM, non-overwrite, size check, and cancel cleanup | integration | `C:\Users\Admin\.cargo\bin\cargo.exe test --test compression_pipeline` | ❌ W0 | ⬜ pending |
| 06-04-01 | 04 | 3 | CMP-01..CMP-04 | T-06-06 | `Send + Sync` DTOs separating UI and MTA worker threads | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib utils::types` | ✅ | ⬜ pending |
| 06-04-02 | 04 | 3 | CMP-01..CMP-04, HIS-01 | T-06-06, T-06-07 | Re-validate paths/params on MTA worker; persist completed recordings/compressions to `history.json` | check | `C:\Users\Admin\.cargo\bin\cargo.exe check --all-targets -j 1` | ✅ | ⬜ pending |
| 06-04-03 | 04 | 3 | CMP-01..CMP-04 | T-06-06 | `rfd` on STA UI thread only; zero `windows` crate imports in `src/ui/*` | full suite + clippy | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` | ✅ | ⬜ pending |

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
