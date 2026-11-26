# Phase 1: Foundation, Storage, Logging & FFmpeg Discovery - Context

**Gathered:** 2026-11-25
**Status:** Ready for planning

<domain>
## Phase Boundary

Establish a compiling standalone Rust (`egui`/`eframe`) Windows x64 workspace (`utils`, `storage`, `encoder::discovery`, and minimal `ui` shell) with strict COM STA UI / COM MTA media thread separation, atomic `settings.json` persistence, structured rolling logs, output folder writability and disk-space guards, and executable-relative bundled `ffmpeg.exe`/`ffprobe.exe` 1-frame startup capability probing (`FND-01`..`FND-04`).

</domain>

<decisions>
## Implementation Decisions

### FFmpeg Binary Variant & Licensing
- **D-01:** Bundle a **GPL static FFmpeg/FFprobe build** (`Gyan.dev` `release-essentials` or `BtbN` `win64-gpl`, `9.0.x`) rather than `win64-lgpl`, keeping `libx264` and `libx265` available for universal CPU encoding and accurate 2-pass target-size compression; pair with GPL license notices in `bin/licenses/` (`FND-05` packaging completed in Phase 8) — **Reversibility:** `costly` — switching to LGPL later removes `libx264`/`libx265` software encoding presets and requires updating codec fallback logic.

### Dev Environment & Toolchain Setup
- **D-02:** Phase 1 setup automatically installs the **Rust `1.95+` (`x86_64-pc-windows-msvc`)** toolchain (required for `eframe 0.37.0` / Edition `2024`) and downloads/stages static `bin/ffmpeg.exe` + `bin/ffprobe.exe` into the workspace `bin/` directory (gitignored via `.gitignore` so executables are not committed to git) so `cargo check`, `cargo test`, `cargo clippy`, and `cargo run` execute end-to-end without relying on system `PATH`.

### GUI Renderer & Navigation Shell
- **D-03:** Use `eframe`'s default **`wgpu` (DirectX 12)** backend (`persistence`, `default_fonts`, `accesskit`) — **Reversibility:** `reversible` via `Cargo.toml` feature flags (`glow` fallback if needed).
- **D-04:** Use a **left vertical navigation sidebar** inside the clean rectangular desktop shell covering all 7 views (`Dashboard`, `Capture Sources`, `Audio Settings`, `Recording Settings`, `Compression`, `Recording History`, `Settings`) with Dark theme default (`prd.txt` §7 & §13).

### Data & Config Directory Layout
- **D-05:** Use a **portable-first with `%LOCALAPPDATA%` fallback** directory resolver: resolve `config/`, `logs/`, `recordings/`, and `temp/` relative to the executable directory whenever writable (portable `.zip` and `cargo run` dev builds), and automatically fall back to `%LOCALAPPDATA%\UniversalRecorder\` when running from a read-only directory such as `Program Files` — **Reversibility:** `costly` — path resolution underpins config, history, logs, and temp recovery paths across all modules.

### Agent's Discretion
- Exact crate minor/patch pinning (`Cargo.lock`), `tracing-appender` daily rotation filename format, initial sidebar width/styling tokens, and 1-frame startup probe timeout/staging test video parameters (`256x256` null encode) as long as `FND-01`..`FND-04` and `PITFALLS.md` safeguards are met.

</decisions>

<canonical_refs>
## Canonical References

**Downstream agents MUST read these before planning or implementing.**

### Project & Product Specifications
- `prd.txt` — Full Product Requirements Document (§1.3 Platform, §2 Architecture, §5.1 Binary distribution, §7 UI & Navigation, §11 Project structure, §13 Configuration schema, §19 Engineering rules & Critical first milestone)
- `.planning/PROJECT.md` — Core value, constraints, and key architectural decisions
- `.planning/REQUIREMENTS.md` — `FND-01`, `FND-02`, `FND-03`, `FND-04` acceptance boundaries
- `.planning/ROADMAP.md` — Phase 1 goal, MVP mode, and success criteria

### Architecture, Stack & Pitfalls Research
- `.planning/research/STACK.md` — Crate versions (`eframe 0.37.0`, `windows 0.62.2`, `tokio 1.54.1`, `serde`, `tracing`, `thiserror`/`anyhow`), `windows` feature flags, and `Gyan.dev` `release-essentials` / `BtbN` `win64-gpl` guidance
- `.planning/research/ARCHITECTURE.md` — Acyclic module boundaries (`utils`, `storage`, `encoder::discovery`, `ui`), STA/MTA rules, `UiCommand`/`AppSnapshot` contract
- `.planning/research/PITFALLS.md` — COM STA/MTA panic (`RPC_E_CHANGED_MODE`), `CREATE_NO_WINDOW` (`0x08000000`), `ffmpeg -encoders` false-positive trap vs 1-frame null probe, and GPL bundling obligations
- `.planning/research/SUMMARY.md` — Synthesized technical priorities and Phase 1 constraints

</canonical_refs>

<code_context>
## Existing Code Insights

### Reusable Assets
- None yet (greenfield Rust repository; currently contains `prd.txt` and `.planning/` artifacts).

### Established Patterns
- Strict acyclic module layout defined in `prd.txt` §11 and `.planning/research/ARCHITECTURE.md`.
- Local `ffmpeg 9.0.2-full_build` is installed on the host machine, while `rustc`/`cargo` must be installed in Phase 1 before compilation gates run.

### Integration Points
- Phase 1 establishes the `storage::paths`, `storage::config`, `utils::logging`, `encoder::discovery`, and `app.rs`/`ui` shell interfaces consumed by Phase 2 (`capture::enumeration`), Phase 3 (`CaptureBackend` PoC), and Phases 4–8.

</code_context>

<specifics>
## Specific Ideas

- Never allow `ffmpeg.exe` / `ffprobe.exe` discovery to fall back to system `PATH` (`FND-02`) — always resolve executable-relative `bin/` so standalone behavior is genuinely tested.
- Keep `bin/*.exe`, `target/`, `logs/`, `temp/`, and `recordings/` cleanly excluded in `.gitignore`.

</specifics>

<deferred>
## Deferred Ideas

None — discussion stayed within Phase 1 scope (`FND-05` final installer/license bundle remains in Phase 8).

</deferred>

---

*Phase: 01-foundation-storage-logging-ffmpeg-discovery*
*Context gathered: 2026-11-25*
