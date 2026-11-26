# Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation - Context

**Gathered:** 2026-11-25
**Status:** Ready for planning

<domain>
## Phase Boundary

Prove reliable native window capture (`WGC` `CreateFreeThreaded`, `B8G8R8A8UIntNormalized`), display/monitor capture (adapter-matched `DXGI` Desktop Duplication with `DXGI_ERROR_ACCESS_LOST` recovery and WGC fallback), timeout-sandboxed minimized-window compatibility probing (`PrintWindow(PW_RENDERFULLCONTENT)` — never `BitBlt`), QPC timestamp + pixel-hash/luma freshness monitoring across all 6 capture statuses (`Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, `Interrupted`), and a non-blocking single-slot `egui` live preview (`CAP-01`..`CAP-05`).

</domain>

<decisions>
## Implementation Decisions

### Preview Lifecycle
- **D-01:** Selecting a capture source automatically starts live preview capture whenever `settings.advanced.preview_enabled` is `true`, and both **Dashboard** and **Capture Sources** expose an explicit **Disable/Enable Preview** toggle to stop/restart capture immediately without changing the selected source.

### Minimized Probing & Frozen Thresholds
- **D-02:** Use **WGC** as the primary window capture backend; when the target window is minimized (`IsIconic`) and no new/changed WGC frame arrives for **1.5 seconds**, automatically probe **`PrintWindow(PW_RENDERFULLCONTENT)`** on an isolated disposable worker thread guarded by `IsHungAppWindow` + `SendMessageTimeoutW` and a **500 ms** hard timeout (`0` `BitBlt` usage).
- **D-03:** `frame_monitor` evaluates QPC frame timestamps, sampled pixel hashes, and luma/black-frame detection: transition to **`Frozen`** if no fresh/changed non-black frame arrives for **2.5 seconds** (or if `PrintWindow` times out / returns black/stale frames while minimized), and surface an inline **"Restore Window"** suggestion.

### WGC Border & Cursor Defaults
- **D-04:** On Windows 11+ where `IGraphicsCaptureSession3` / `IsBorderRequired` is present (`ApiInformation::IsPropertyPresent`), set `IsBorderRequired(false)` by default (gracefully falling back on Windows 10 `1903–20H2` or `E_ACCESSDENIED` without failing capture), and bind `IsCursorCaptureEnabled` to `settings.recording.cursor_visible`.

### Preview Surface & Downscaling
- **D-05:** Render the live preview + 6-state capture status badge + live metrics (`Capture FPS`, `Source Dimensions`, `Active Backend: WGC/DXGI/PrintWindow`, `Last Fresh Frame`) on **Dashboard** and in a compact panel on **Capture Sources**, downscaling frames to at most **`960x540`** (preserving aspect ratio) inside a capacity-1 overwrite **`PreviewSlot`** that reuses a single `egui::TextureHandle` via `TextureHandle::set`.

### Agent's Discretion
- Exact `CaptureBackend` trait async/channel ergonomics, D3D11 staging texture pooling, sampled pixel-hash stride, and `CaptureFrame` POD layout as long as `CAP-01`..`CAP-05`, Phase 1–2 STA/MTA boundaries, and zero `windows` imports in `src/ui/*` are preserved.

</decisions>

<canonical_refs>
## Canonical References

**Downstream agents MUST read these before planning or implementing.**

### Project & Product Specifications
- `prd.txt` — §3.2 Capture methods, §3.3 Minimized-window capture, §3.4 Capture status (6 states), §3.6 Limitations, §14.1–14.2 Capture pipeline & Minimized-window strategy, §19–20 Capture validation priority
- `.planning/PROJECT.md` — Core value & constraints (`windows` crate, bounded queues, non-blocking UI)
- `.planning/REQUIREMENTS.md` — `CAP-01`..`CAP-05`
- `.planning/ROADMAP.md` — Phase 3 goal, MVP mode, and success criteria

### Architecture, Stack & Pitfalls Research
- `.planning/research/STACK.md` — `windows 0.62.2` WGC, DXGI, Direct3D11, and GDI feature flags
- `.planning/research/ARCHITECTURE.md` — `CaptureBackend` trait, `PreviewSlot` capacity-1 reuse, `frame_monitor`, QPC epoch
- `.planning/research/PITFALLS.md` — WGC `CreateFreeThreaded`, `B8G8R8A8UIntNormalized` HDR tone-mapping, zero/odd `ContentSize`, teardown order (`session.Close()` -> `frame_pool.Close()`), `PrintWindow` hang sandbox, DXGI adapter matching

### Phase 1–2 Foundation
- `src/utils/types.rs`, `src/utils/com.rs`, `src/utils/clock.rs`
- `src/capture/enumeration.rs`, `src/app.rs`, `src/ui/dashboard.rs`, `src/ui/sources.rs`

</canonical_refs>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/utils/com.rs`: `ComMtaGuard::enter_mta()` and `WinrtMtaGuard` for dedicated MTA capture threads.
- `src/utils/clock.rs`: `QpcClock` (`100ns` HNS monotonic timestamps) for frame freshness deltas.
- `src/capture/enumeration.rs`: `WindowSourceInfo`, `DisplaySourceInfo`, `SelectedSource`, and `WindowId(isize)`.
- `src/app.rs` & `src/ui/{dashboard,sources}.rs`: `AppSnapshot`, `UiAction`, `Dashboard` & `Capture Sources` views.

### Integration Points
- Add `src/capture/window_capture.rs`, `src/capture/display_capture.rs`, `src/capture/minimized_capture.rs`, `src/capture/compatibility.rs`, and `src/capture/frame_monitor.rs` implementing `CaptureBackend` on dedicated MTA worker threads, publishing `CaptureStatus` + `PreviewSlot` to `AppSnapshot` + `UniversalRecorderApp`.

</code_context>

<specifics>
## Specific Ideas

- Never use `BitBlt` as a minimized-window fallback (`prd.txt` §14.2).
- Never hold application locks inside WGC `FrameArrived` callbacks.

</specifics>

<deferred>
## Deferred Ideas

- FFmpeg video encoding pipes (`CAP-06`, `REC-01`..`REC-04`) belong to Phase 4.

</deferred>

---

*Phase: 03-capture-proof-of-concept-minimized-window-freshness-validation*
*Context gathered: 2026-11-25*
