# Phase 1: Foundation, Storage, Logging & FFmpeg Discovery - Discussion Log

> **Audit trail only.** Do not use as input to planning, research, or execution agents.
> Decisions are captured in CONTEXT.md — this log preserves the alternatives considered.

**Date:** 2026-11-25
**Phase:** 1-Foundation, Storage, Logging & FFmpeg Discovery
**Areas discussed:** FFmpeg Binary Variant & Licensing, Dev Environment & Toolchain Setup, GUI Renderer & Shell Layout, Data & Config Paths

---

## FFmpeg Binary Variant & Licensing

| Option | Description | Selected |
|--------|-------------|----------|
| GPL static build (Gyan.dev release-essentials / BtbN win64-gpl) | Includes libx264/libx265 for universal CPU fallback & 2-pass compression; ships GPL notices in bin/licenses/ | ✓ |
| LGPL build (BtbN win64-lgpl) | Avoids GPL obligations, drops libx264/libx265 (relies on NVENC/QSV/AMF + VP9/AV1) | |
| You decide | Pick the best fit for standalone Windows target-size compression | |

**User's choice:** GPL static build (`Gyan.dev` `release-essentials` / `BtbN` `win64-gpl`)
**Notes:** Retains `libx264` and `libx265` software fallbacks and reliable 2-pass target-size compression; GPL notices in `bin/licenses/` will be packaged cleanly.

---

## Dev Environment & Toolchain Setup

| Option | Description | Selected |
|--------|-------------|----------|
| Install Rust 1.95+ MSVC toolchain & stage static bin/ffmpeg.exe + ffprobe.exe automatically in Phase 1 | Sets up rustup/cargo and stages bin/*.exe so cargo check/test/run work out of the box | ✓ |
| Scaffold Rust code only | User installs Rust and places bin/*.exe manually | |

**User's choice:** Install Rust 1.95+ MSVC toolchain & stage static `bin/ffmpeg.exe` + `ffprobe.exe` automatically in Phase 1
**Notes:** Ensures immediate verification of `cargo check`, `cargo test`, `cargo clippy`, and bundled FFmpeg probing.

---

## GUI Renderer & Shell Layout

| Option | Description | Selected |
|--------|-------------|----------|
| wgpu (DX12) + Left Navigation Sidebar | Modern Windows DX12 backend with clean 7-view sidebar layout | ✓ |
| glow (OpenGL) + Left Navigation Sidebar | Lower baseline RAM (~30-55 MB) for modest/VM hardware | |
| wgpu (DX12) + Top Tab Navigation Bar | DX12 backend with horizontal tab bar instead of sidebar | |

**User's choice:** `wgpu` (DX12) + Left Navigation Sidebar
**Notes:** Matches modern Windows 10/11 DX12 (`eframe` default) and preserves future GPU preview interop while giving clean 7-view navigation.

---

## Data & Config Paths

| Option | Description | Selected |
|--------|-------------|----------|
| Portable-first with %LOCALAPPDATA% fallback | Uses exe-adjacent config/logs when writable, falls back to LocalAppData in read-only Program Files | ✓ |
| Strictly portable next to executable only | Always uses ./config, ./logs, ./recordings beside the .exe | |
| Always use %LOCALAPPDATA%/UniversalRecorder | Standard per-user AppData paths even for portable runs | |

**User's choice:** Portable-first with `%LOCALAPPDATA%` fallback
**Notes:** Supports both portable `.zip` / dev runs (`./config`, `./logs`) and installed `Program Files` deployments without UAC permission errors.

---

## Agent's Discretion
- Crate patch versions, `tracing-appender` daily file rotation details, sidebar styling tokens, and 1-frame startup probe details.

## Deferred Ideas
- None — discussion stayed within Phase 1 scope.
