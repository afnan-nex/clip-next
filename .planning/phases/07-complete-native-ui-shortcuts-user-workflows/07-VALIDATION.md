---
phase: 7
slug: complete-native-ui-shortcuts-user-workflows
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-11-26
---

# Phase 7 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | `cargo test` (built-in Rust unit + integration test harness) |
| **Config file** | `Cargo.toml` |
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib storage` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` |
| **Estimated runtime** | ~25 seconds |

---

## Sampling Rate

- **After every task commit:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --lib <module>`
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1` + `clippy --all-targets -j 1 -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 07-01-01 | 01 | 1 | HIS-02 | T-07-01 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib storage` | ✅ existing | ⬜ pending |
| 07-02-01 | 02 | 2 | UI-02, UI-03 | T-07-02 | Placeholder | unit | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib app` | ✅ existing | ⬜ pending |
| 07-03-01 | 03 | 3 | HIS-02, UI-01, UI-02, UI-03 | T-07-03 | Placeholder | unit+lint | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings` | ✅ existing | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/storage/shell.rs` — validated filename sanitization, safe rename, `ShellExecuteW` open/play, and `explorer.exe /select,` folder reveal

*Existing `cargo test` infrastructure covers all Phase 7 unit and integration verification.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Recording History 6 actions (`Open`, `Open folder`, `Play`, `Compress`, `Rename`, `Delete`) & missing-file badge | HIS-02 | Requires Explorer / media player shell launch and interactive confirmation modal | Open Recording History, test Open/Play/Open folder, Rename a clip, Compress (switches to Compression view + probes), Delete with modal, and move/delete a file on disk to verify `"Missing on disk"` + Locate/Remove |
| All 7 views, Dark/Light themes, keyboard shortcuts (`F9`, `F10`, `Ctrl+1..7`, `Ctrl+T`, `Esc`), and Settings pickers | UI-01, UI-02, UI-03 | Requires visual inspection of `egui` desktop window and live recording telemetry | Cycle `Ctrl+1..7`, toggle `Ctrl+T` Dark/Light, press `F9`/`F10` to Start/Pause/Stop recording while verifying live FPS, dropped FPS, resolution, growing `.part` size, and disk space on Dashboard and Recording |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** pending
