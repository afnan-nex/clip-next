---
phase: 3
slug: capture-proof-of-concept-minimized-window-freshness-validati
status: draft
nyquist_compliant: false
wave_0_complete: false
created: 2026-11-25
---

# Phase 3 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | `cargo test` (built-in Rust unit + integration test harness) |
| **Config file** | `Cargo.toml` |
| **Quick run command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib` |
| **Full suite command** | `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets && C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -- -D warnings` |
| **Estimated runtime** | ~15 seconds |

---

## Sampling Rate

- **After every task commit:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --lib`
- **After every plan wave:** Run `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets && C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -- -D warnings`
- **Before `/gsd-verify-work`:** Full suite must be green
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 03-01-01 | 01 | 1 | CAP-01 | T-03-01 | Placeholder | unit | `cargo test --lib capture::window_capture` | ❌ W0 | ⬜ pending |
| 03-02-01 | 02 | 1 | CAP-02 | T-03-02 | Placeholder | unit | `cargo test --lib capture::display_capture` | ❌ W0 | ⬜ pending |
| 03-03-01 | 03 | 2 | CAP-03 | T-03-03 | Placeholder | unit | `cargo test --lib capture::minimized_capture` | ❌ W0 | ⬜ pending |
| 03-04-01 | 04 | 2 | CAP-04 | T-03-04 | Placeholder | unit | `cargo test --lib capture::frame_monitor` | ❌ W0 | ⬜ pending |
| 03-05-01 | 05 | 3 | CAP-05 | T-03-05 | Placeholder | unit | `cargo test --lib capture::preview` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `src/capture/window_capture.rs` — unit tests for WGC window capture session & border/cursor gating (`CAP-01`)
- [ ] `src/capture/display_capture.rs` — unit tests for WGC display capture & DXGI Desktop Duplication fallback (`CAP-02`)
- [ ] `src/capture/minimized_capture.rs` — unit tests for `PrintWindow(PW_RENDERFULLCONTENT)` timeout/hung-window probe (`CAP-03`)
- [ ] `src/capture/frame_monitor.rs` — unit tests for QPC freshness, FNV-1a hash stability, black-frame detection, and 6-state machine (`CAP-04`)
- [ ] `src/capture/preview.rs` — unit tests for `<= 960x540` downscale & capacity-1 `PreviewSlot` drop-oldest semantics (`CAP-05`)

*Existing `cargo test` infrastructure covers all Phase 3 verification once module test suites are added in their respective plans.*

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Live WGC capture of real Windows 10/11 application windows (Chrome, Notepad, Electron) with border suppression & cursor toggle | CAP-01, D-04 | Requires interactive desktop session, DWM compositor, and visual verification | Launch app, select a visible window in `Capture Sources`, verify live preview updates, toggle `Cursor Visible` in Settings, verify cursor appears/disappears in preview |
| Live display capture of primary & secondary monitors | CAP-02 | Requires physical/virtual monitor output in interactive desktop | Select a display in `Capture Sources`, verify full-desktop live preview & FPS metrics |
| Minimized-window `PrintWindow` probe & `Frozen` / `Limited` state transitions | CAP-03, CAP-04, D-02, D-03 | Behavior varies by target app rendering engine (GDI vs GPU/Electron/Chrome) when minimized | Select a window, minimize it, wait > 1.5s and > 2.5s, verify status badge accurately reports `Active`/`Limited` or `Frozen` + `"Restore Window"` suggestion without UI freeze |
| Live preview rendering & Disable/Enable Preview toggle on Dashboard and Capture Sources | CAP-05, D-01, D-05 | Requires visual inspection of `egui` UI texture & layout | Verify preview, 6-state badge, and FPS/resolution/dropped-frame metrics on both `Dashboard` and `Capture Sources`, and test `Disable Preview` / `Enable Preview` toggle |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter when ready

**Approval:** pending
