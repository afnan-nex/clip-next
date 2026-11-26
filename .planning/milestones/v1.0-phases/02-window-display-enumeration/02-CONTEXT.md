# Phase 2: Window & Display Enumeration - Context

**Gathered:** 2026-11-25
**Status:** Ready for planning

<domain>
## Phase Boundary

Deliver off-UI Win32/DWM enumeration of running application windows, entire desktop displays, and individual monitors (`capture::enumeration`), filtering Windows shell/virtual-desktop ghosts (`DWMWA_CLOAKED`), resolving UWP `ApplicationFrameWindow` child PIDs/icons, extracting cached `HICON` application icons, reporting `DWMWA_EXTENDED_FRAME_BOUNDS` dimensions, flagging UIPI-elevated/protected windows, and wiring manual + periodic refresh and source selection into `Capture Sources` and `Dashboard` (`SRC-01`, `SRC-02`, `SRC-03`).

</domain>

<decisions>
## Implementation Decisions

### Window Filtering & Self-Exclusion
- **D-01:** Exclude Universal Recorder's own process/HWND, zero-area windows, `WS_EX_TOOLWINDOW` tool windows, and `DWMWA_CLOAKED` background/virtual-desktop ghosts (while preserving minimized UWP `DWM_CLOAKED_SHELL` windows) by default, with a **"Show tool/hidden windows"** toggle in `Capture Sources` for power-user inspection.

### Auto-Refresh & Selection Stability
- **D-02:** Auto-refresh sources every **2.5 seconds** while the user is actively viewing `Capture Sources` (with an **Auto-refresh** toggle and manual **Refresh Sources** button; pause auto-refresh if toggled off), preserve the user's selected `WindowId` / display target across refreshes, and mark a disappeared window as **Closed / Missing** rather than silently switching selection.

### Displays vs Windows Layout
- **D-03:** Present a dedicated **"Displays & Monitors"** card/selector row (`Entire Desktop` + individual monitors with resolution, primary badge, and DPI/position) directly above the **"Application Windows"** `TableBuilder` in `Capture Sources` so display sources are always one click away.

### Icons & Compatibility Badges
- **D-04:** Extract Win32 `HICON`s (`WM_GETICON` / `GetClassLongPtrW` / `SHGetFileInfoW` fallback) into RGBA bitmaps in `capture::enumeration` and cache `egui::TextureHandle`s on the UI thread (keyed by process/HWND) for inline rendering in the `Title` column.
- **D-05:** Display honest static compatibility badges before Phase 3 live capture probing: **`Ready`** (normal un-elevated visible window), **`Minimized (Experimental)`** (`IsIconic` minimized window), and **`Elevated (UIPI)`** (elevated/protected process where capture may require matching privilege).

### Agent's Discretion
- Exact Win32 `EnumWindows` / `EnumDisplayMonitors` / `QueryFullProcessImageNameW` / `OpenProcessToken` implementation details, icon cache eviction cap, and `AppSnapshot` DTO field layout as long as `SRC-01`..`SRC-03` and Phase 1 STA/MTA boundaries are preserved.

</decisions>

<canonical_refs>
## Canonical References

**Downstream agents MUST read these before planning or implementing.**

### Project & Product Specifications
- `prd.txt` — §3.1 Source selection, §3.4 Capture status, §3.6 Limitations, §11 `capture::enumeration`
- `.planning/PROJECT.md` — Core value & constraints (`windows` crate, non-blocking UI)
- `.planning/REQUIREMENTS.md` — `SRC-01`, `SRC-02`, `SRC-03`
- `.planning/ROADMAP.md` — Phase 2 goal, MVP mode, and success criteria

### Architecture, Pitfalls & Phase 1 Foundation
- `.planning/research/STACK.md` — `windows 0.62.2` features for `Win32_UI_WindowsAndMessaging`, `Win32_System_Threading`, `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`
- `.planning/research/PITFALLS.md` — `DWMWA_CLOAKED`, `ApplicationFrameWindow` child `CoreWindow` PIDs, `DWMWA_EXTENDED_FRAME_BOUNDS`, UIPI `E_ACCESSDENIED`
- `src/utils/types.rs` — Existing `WindowId(isize)`, `AppSnapshot`, `UiCommand`
- `src/app.rs` & `src/ui/sources.rs` & `src/ui/dashboard.rs` — Existing Phase 1 coordinator & UI views

</canonical_refs>

<code_context>
## Existing Code Insights

### Reusable Assets
- `src/utils/types.rs`: Already defines `WindowId(pub isize)`, `AppSnapshot`, and `UiCommand`.
- `src/ui/sources.rs`: Already defines the 6-column `TableBuilder` (`Title`, `Process`, `PID`, `Dimensions`, `State`, `Compatibility`), filter box, and `Refresh Sources` button stub.
- `src/ui/mod.rs`: Provides `semantic_colors(ui)` for high-contrast Dark and Light theme badges.
- `src/app.rs`: Provides `UniversalRecorderApp`, `UiAction`, `CoordinatorCommand`, and the COM MTA Tokio coordinator thread.

### Integration Points
- Add `src/capture/mod.rs` and `src/capture/enumeration.rs` running off the UI thread (on the MTA worker / blocking pool) and publishing `Vec<WindowSourceInfo>` + `Vec<DisplaySourceInfo>` into `AppSnapshot`.
- Wire `SelectedSource` into `AppSnapshot`, `ui::sources`, and `ui::dashboard`.

</code_context>

<specifics>
## Specific Ideas

- Never import `windows` HWND/GDI types into `src/ui/*` — pass POD DTOs (`WindowId(isize)`, RGBA icon pixel bytes, strings, rects) across the `AppSnapshot` boundary.

</specifics>

<deferred>
## Deferred Ideas

- Live WGC / DXGI / `PrintWindow` frame capture and pixel freshness monitoring remain scoped to Phase 3 (`CAP-01`..`CAP-05`).

</deferred>

---

*Phase: 02-window-display-enumeration*
*Context gathered: 2026-11-25*
