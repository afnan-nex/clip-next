---
phase: "02"
slug: "window-display-enumeration"
status: draft
nyquist_compliant: false
wave_0_complete: false
created: "2026-11-25"
---

# Phase 2 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in `cargo test` (`rustc 1.100.0` `libtest`) + `cargo clippy` |
| **Config file** | `Cargo.toml` (`[lib]` + `tests/`) |
| **Quick run command** | `cargo check --all-targets && cargo test --lib` |
| **Full suite command** | `cargo test --all-targets && cargo clippy --all-targets -- -D warnings` |
| **Estimated runtime** | ~15 seconds (incremental) |

---

## Sampling Rate

- **After every task commit:** Run `cargo check --all-targets && cargo test --lib`
- **After every plan wave:** Run `cargo test --all-targets && cargo clippy --all-targets -- -D warnings`
- **Phase gate:** Full suite green + manual Windows GUI verification of `Capture Sources` (`Displays & Monitors` cards, `Application Windows` table with inline icons, `Show tool/hidden windows` toggle, 2.5s auto-refresh, `Closed / Missing` badge) before `/gsd-verify-work`
- **Max feedback latency:** 30 seconds

---

## Per-Task Verification Map

| Task ID | Plan | Wave | Requirement | Threat Ref | Secure Behavior | Test Type | Automated Command | File Exists | Status |
|---------|------|------|-------------|------------|-----------------|-----------|-------------------|-------------|--------|
| 02-01-01 | 01 | 1 | SRC-01, SRC-03 | T-02-01, T-02-02 | `windows 0.62.2` feature flags (`Win32_UI_WindowsAndMessaging`, `Win32_System_Threading`, `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`, `Win32_Security`, `Win32_UI_HiDpi`), `Send + Sync` POD DTOs, and basic `EnumWindows` + `EnumDisplayMonitors` tracer | compile | `cargo check --all-targets` | ✅ partial | ⬜ pending |
| 02-01-02 | 01 | 1 | SRC-01, SRC-03 | T-02-01, T-02-02 | DTO `Send + Sync` bounds, UTF-16→UTF-8 decoding, `Entire Desktop` adjacent monitor union rect math, zero-monitor fallback, and live `EnumWindows` Z-order smoke test | unit + smoke | `cargo test --lib utils::types::tests && cargo test --lib capture::enumeration::tests` | ❌ W0 | ⬜ pending |
| 02-02-01 | 02 | 2 | SRC-01, SRC-02 | T-02-03 | `capture::enumeration` window filtering (`DWMWA_CLOAKED` preserving minimized UWP `DWM_CLOAKED_SHELL`, `ApplicationFrameWindow` child `CoreWindow`, `DWMWA_EXTENDED_FRAME_BOUNDS`, `PROCESS_QUERY_LIMITED_INFORMATION` UIPI detection) | unit + smoke | `cargo test --lib capture::enumeration::tests` | ❌ W0 | ⬜ pending |
| 02-02-02 | 02 | 2 | SRC-01, SRC-02 | T-02-04, T-02-05 | RAII `Drop` guards (`HandleGuard`, `DcGuard`, `BitmapGuard`, `IconGuard`), `SendMessageTimeoutW` (`SMTO_ABORTIFHUNG`, 100ms), and RGBA32 `HICON` `GetDIBits` extraction with checked buffer bounds | unit + lint | `cargo test --lib capture:: && cargo clippy --lib -- -D warnings` | ❌ W0 | ⬜ pending |
| 02-03-01 | 03 | 3 | SRC-03 | T-02-06, T-02-07 | Off-UI MTA `spawn_blocking` enumeration + 2.5s auto-refresh cadence + `SelectedSource` `Closed / Missing` stability | unit + compile | `cargo test --lib app::tests` | ✅ partial | ⬜ pending |
| 02-03-02 | 03 | 3 | SRC-01, SRC-03 | T-02-06, T-02-07 | `Capture Sources` (`Displays & Monitors` cards, `Application Windows` table with cached `TextureHandle` icons, `Show tool/hidden windows` toggle) & `Dashboard` active source summary | full suite + lint | `cargo test --all-targets && cargo clippy --all-targets -- -D warnings` | ✅ partial | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- Existing Rust test infrastructure from Phase 1 covers Phase 2 (`Cargo.toml` + `tempfile`).

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Live `Capture Sources` UI shows Displays & Monitors cards, Application Windows table with real app `HICON` icons, `Show tool/hidden windows` toggle, 2.5s auto-refresh, and `Closed / Missing` badge when closing a selected window | SRC-01, SRC-02, SRC-03 | Live Win32 desktop window session & `egui` texture rendering | Launch `universal-recorder.exe`, open `Capture Sources`, select a running app (e.g. Notepad), verify icon/dimensions/`Ready` badge, minimize it to verify `Minimized (Experimental)`, close it to verify `Closed / Missing` preserved on selection, and select `Entire Desktop` / monitor card to verify `Dashboard` sync |

---

## Validation Sign-Off

- [x] All tasks have `<automated>` verify
- [x] Sampling continuity: no 3 consecutive tasks without automated verify
- [x] No watch-mode flags
- [x] Feedback latency < 30s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
