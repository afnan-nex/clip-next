# Phase 2: Window & Display Enumeration - Research

**Researched:** 2026-11-25
**Domain:** Win32 / DWM Window & Display Enumeration, GDI Icon Extraction, UIPI Elevation Detection, and `egui` Table/Texture Integration (Rust + `windows 0.62.2` + `egui 0.37.0`)
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Exclude Universal Recorder's own process/HWND, zero-area windows, `WS_EX_TOOLWINDOW` tool windows, and `DWMWA_CLOAKED` background/virtual-desktop ghosts (while preserving minimized UWP `DWM_CLOAKED_SHELL` windows) by default, with a **"Show tool/hidden windows"** toggle in `Capture Sources` for power-user inspection.
- **D-02:** Auto-refresh sources every **2.5 seconds** while the user is actively viewing `Capture Sources` (with an **Auto-refresh** toggle and manual **Refresh Sources** button; pause auto-refresh if toggled off), preserve the user's selected `WindowId` / display target across refreshes, and mark a disappeared window as **Closed / Missing** rather than silently switching selection.
- **D-03:** Present a dedicated **"Displays & Monitors"** card/selector row (`Entire Desktop` + individual monitors with resolution, primary badge, and DPI/position) directly above the **"Application Windows"** `TableBuilder` in `Capture Sources` so display sources are always one click away.
- **D-04:** Extract Win32 `HICON`s (`WM_GETICON` / `GetClassLongPtrW` / `SHGetFileInfoW` fallback) into RGBA bitmaps in `capture::enumeration` and cache `egui::TextureHandle`s on the UI thread (keyed by process/HWND) for inline rendering in the `Title` column.
- **D-05:** Display honest static compatibility badges before Phase 3 live capture probing: **`Ready`** (normal un-elevated visible window), **`Minimized (Experimental)`** (`IsIconic` minimized window), and **`Elevated (UIPI)`** (elevated/protected process where capture may require matching privilege).

### the agent's Discretion
- Exact Win32 `EnumWindows` / `EnumDisplayMonitors` / `QueryFullProcessImageNameW` / `OpenProcessToken` implementation details, icon cache eviction cap, and `AppSnapshot` DTO field layout as long as `SRC-01`..`SRC-03` and Phase 1 STA/MTA boundaries are preserved.

### Deferred Ideas (OUT OF SCOPE)
- Live WGC / DXGI / `PrintWindow` frame capture and pixel freshness monitoring remain scoped to Phase 3 (`CAP-01`..`CAP-05`).
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| **SRC-01** | User can view an enumerated list of running application windows showing title, process name, PID, window icon, dimensions, minimized/visible status, and capture compatibility status | `EnumWindows` + `GetWindowTextW` + `QueryFullProcessImageNameW` + `GetDIBits` `HICON`->RGBA32 extraction + `IsIconic`/`IsWindowVisible` + static compatibility badge (`Ready` / `Minimized (Experimental)` / `Elevated (UIPI)`) rendered in `ui::sources` 6-column `TableBuilder` |
| **SRC-02** | Window enumeration filters Windows shell/virtual-desktop ghosts (`DWMWA_CLOAKED`), resolves UWP `ApplicationFrameWindow` child PIDs/icons, reports accurate `DWMWA_EXTENDED_FRAME_BOUNDS` dimensions, and flags UIPI-elevated or protected windows | `DwmGetWindowAttribute(DWMWA_CLOAKED)` filtering `DWM_CLOAKED_APP`/`DWM_CLOAKED_INHERITED` and non-minimized `DWM_CLOAKED_SHELL`; `EnumChildWindows` on `ApplicationFrameWindow` to resolve `Windows.UI.Core.CoreWindow` PID; `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` for shadow-free bounds; `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `OpenProcessToken` + `GetTokenInformation(TokenElevation)` for UIPI detection |
| **SRC-03** | User can refresh the window list manually or automatically and select any supported window, entire desktop display, or individual monitor as the capture source | `EnumDisplayMonitors` + `GetMonitorInfoW(MONITORINFOEXW)` + `GetDpiForMonitor(MDT_EFFECTIVE_DPI)` + virtual desktop union (`Entire Desktop`); off-UI MTA enumeration via `UiCommand::RefreshSources`; 2.5s `ctx.request_repaint_after` timer on `Capture Sources`; persistent `SelectedSource` across refreshes with `Closed / Missing` state |
</phase_requirements>

## Project Constraints (from GEMINI.md)

- **Language & UI:** Rust with `egui`/`eframe` — native, lightweight, zero CDN/remote asset dependencies.
- **Windows APIs:** `windows` crate (`0.62.2` in `Cargo.toml`) for Win32/DWM/Shell/Security/GDI enumeration; strict STA UI / MTA media thread isolation (never import `windows` HWND/GDI types into `src/ui/*`).
- **Reliability & Safety:** Non-blocking UI thread (`EnumWindows`, `SendMessageTimeoutW`, `OpenProcess`, `GetDIBits` must run off the UI thread on the MTA worker or `tokio::task::spawn_blocking`); bounded channels; never silently overwrite state.
- **Offline & Privacy:** Full core functionality with zero internet connectivity and zero remote telemetry.
- **Engineering Gates:** `cargo check`, `cargo test`, and `cargo clippy -- -D warnings` after implementation.

## Summary

Phase 2 replaces the Phase 1 placeholder in `src/ui/sources.rs` with live Win32/DWM enumeration of running application windows, the combined `Entire Desktop` target, and individual physical monitors inside a new `src/capture/enumeration.rs` module. All Win32/DWM/GDI/Security calls execute off the UI thread on the existing COM MTA coordinator (`src/app.rs` `ur-mta-worker`, using `tokio::task::spawn_blocking` so `SendMessageTimeoutW` and `EnumWindows` never stall the async select loop) and publish immutable POD DTOs (`WindowSourceInfo`, `DisplaySourceInfo`, `SelectedSource`, `IconBitmap`) into `AppSnapshot`.

The critical technical nuances are all well-understood Win32 behaviors: (1) UWP apps are hosted inside `ApplicationFrameWindow`, where the parent PID belongs to `ApplicationFrameHost.exe` and the real app PID lives on the `Windows.UI.Core.CoreWindow` child; (2) minimized UWP apps are cloaked by the shell (`DWM_CLOAKED_SHELL`), so filtering all `DWMWA_CLOAKED != 0` windows indiscriminately hides minimized UWP apps unless `IsIconic(hwnd) && (cloaked & DWM_CLOAKED_SHELL.0) != 0` is preserved; (3) `GetWindowRect` includes invisible 7px DWM drop-shadow borders, whereas `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` returns the true visible bounds; (4) `HICON` extraction via `WM_GETICON` (with `SendMessageTimeoutW` `SMTO_ABORTIFHUNG` 100ms timeout so hung apps never freeze enumeration) -> `GetClassLongPtrW` -> `SHGetFileInfoW` requires strict RAII cleanup of `HICON`, `HDC`, and `hbmMask`/`hbmColor` `HBITMAP`s to prevent GDI handle leaks across 2.5-second refreshes; and (5) UIPI-elevated windows (`Task Manager`, Admin PowerShell) cause `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` or `OpenProcessToken` to return `ERROR_ACCESS_DENIED` or `TokenIsElevated != 0`, which must surface honestly as `Elevated (UIPI)` rather than failing enumeration.

**Primary recommendation:** Enable the 6 additional `windows 0.62.2` feature flags (`Win32_UI_WindowsAndMessaging`, `Win32_System_Threading`, `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`, `Win32_Security`, `Win32_UI_HiDpi`), implement `src/capture/enumeration.rs` with RAII GDI/HANDLE guards and `SendMessageTimeoutW` icon queries, publish POD DTOs through `AppSnapshot`, and cache `egui::TextureHandle`s in UI state keyed by icon key with an eviction cap.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Win32/DWM window & monitor enumeration (`EnumWindows`, `EnumDisplayMonitors`, `DWMWA_*`, `OpenProcessToken`) | Background MTA Worker (`src/capture/enumeration.rs`) | Coordinator (`src/app.rs`) | Prevents blocking `egui` UI render loop on `SendMessageTimeoutW` / cross-process IPC; honors `src/ui/*` isolation from `windows` HWND/GDI types (`02-CONTEXT.md:71`). |
| `HICON` -> RGBA32 bitmap extraction & GDI cleanup | Background MTA Worker (`src/capture/enumeration.rs`) | — | Keeps `HICON`/`HDC`/`HBITMAP` strictly inside `capture::enumeration` with RAII guards; UI receives only `Vec<u8>` RGBA pixels + dimensions. |
| `egui::TextureHandle` GPU upload & caching | Browser / Client UI (`src/ui/sources.rs` / `src/app.rs`) | — | `egui::Context::load_texture` must run on the UI thread; keyed by `(pid, icon_hash)` or `WindowId` with bounded eviction so 2.5s refreshes do not leak GPU textures. |
| 2.5s auto-refresh scheduling & selection stability | UI (`src/app.rs` / `src/ui/sources.rs`) | Coordinator (`src/app.rs`) | UI tracks active `NavView::CaptureSources` + `auto_refresh` toggle and dispatches `UiCommand::RefreshSources` via `ctx.request_repaint_after(2.5s)`; coordinator deduplicates in-flight refreshes. |
| Source filtering (`Search`, `Show tool/hidden windows`) & badge rendering | UI (`src/ui/sources.rs`, `src/ui/dashboard.rs`) | — | Filtering a cached `Vec<WindowSourceInfo>` in-memory on the UI thread gives instant keystroke response without re-running `EnumWindows`. |

## Standard Stack

### Core (Existing Crates — No New External Crates Needed)

Phase 2 requires **zero new external crates**. All required Win32 APIs are already covered by `windows = "0.62.2"` (`[VERIFIED: Cargo.toml:24-31]`) by adding feature flags, and UI rendering uses `eframe = "0.37.0"`, `egui = "0.37.0"`, and `egui_extras = "0.37.0"` (`[VERIFIED: Cargo.toml:19-21]`).

| Library | Version | Purpose in Phase 2 | Status |
|---------|---------|--------------------|--------|
| `windows` | `0.62.2` | `EnumWindows`, `EnumChildWindows`, `EnumDisplayMonitors`, `GetMonitorInfoW`, `GetDpiForMonitor`, `DwmGetWindowAttribute`, `OpenProcess`, `QueryFullProcessImageNameW`, `OpenProcessToken`, `GetTokenInformation`, `SendMessageTimeoutW`, `GetIconInfo`, `GetDIBits`, `SHGetFileInfoW` | Already in `Cargo.toml:24` — add feature flags |
| `egui` / `eframe` / `egui_extras` | `0.37.0` | `ColorImage::from_rgba_unmultiplied`, `Context::load_texture`, `TextureHandle`, `TableBuilder`, `ScrollArea`, `semantic_colors` badges | Already in `Cargo.toml:19-21` |
| `tokio` | `1.54.1` | `tokio::task::spawn_blocking` on MTA worker to run Win32 enumeration without blocking coordinator `select!` | Already in `Cargo.toml:34` |
| `serde` | `1.0.229` | `Serialize`/`Deserialize` on `SelectedSource` / `WindowId` / `DisplayId` DTOs | Already in `Cargo.toml:39` |

### Required `Cargo.toml` `windows 0.62.2` Feature Flag Additions

Currently `Cargo.toml:24-31` has:
```toml
windows = { version = "0.62.2", features = [
    "Win32_Foundation",
    "Win32_Storage_FileSystem",
    "Win32_System_Com",
    "Win32_System_Performance",
    "Win32_System_WinRT",
    "Win32_UI_Shell",
] }
```

Add these 6 features for Phase 2:

| Feature Flag | APIs / Types Unlocked | Confidence |
|--------------|----------------------|------------|
| `Win32_UI_WindowsAndMessaging` | `EnumWindows`, `EnumChildWindows`, `IsWindow`, `IsWindowVisible`, `IsIconic`, `GetWindowTextW`, `GetWindowTextLengthW`, `GetClassNameW`, `GetWindowLongPtrW`, `GWL_EXSTYLE`, `WS_EX_TOOLWINDOW`, `GetWindowThreadProcessId`, `GetWindowRect`, `SendMessageTimeoutW`, `SMTO_ABORTIFHUNG`, `WM_GETICON`, `ICON_SMALL`, `ICON_SMALL2`, `ICON_BIG`, `GetClassLongPtrW`, `GCLP_HICONSM`, `GCLP_HICON`, `GetIconInfo`, `DestroyIcon`, `ICONINFO`, `HICON` | `[CITED: microsoft.github.io/windows-docs-rs]` |
| `Win32_System_Threading` | `GetCurrentProcessId`, `OpenProcess`, `PROCESS_QUERY_LIMITED_INFORMATION`, `QueryFullProcessImageNameW`, `PROCESS_NAME_WIN32`, `OpenProcessToken` | `[CITED: microsoft.github.io/windows-docs-rs]` |
| `Win32_Graphics_Dwm` | `DwmGetWindowAttribute`, `DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`, `DWM_CLOAKED_APP`, `DWM_CLOAKED_SHELL`, `DWM_CLOAKED_INHERITED` | `[CITED: microsoft.github.io/windows-docs-rs]` |
| `Win32_Graphics_Gdi` | `EnumDisplayMonitors`, `GetMonitorInfoW`, `MONITORINFOEXW`, `MONITORINFO`, `HMONITOR`, `HDC`, `HBITMAP`, `CreateCompatibleDC`, `DeleteDC`, `DeleteObject`, `GetDIBits`, `BITMAPINFO`, `BITMAPINFOHEADER`, `DIB_RGB_COLORS`, `BI_RGB` | `[CITED: microsoft.github.io/windows-docs-rs]` |
| `Win32_Security` | `GetTokenInformation`, `TokenElevation`, `TOKEN_ELEVATION`, `TOKEN_QUERY` | `[CITED: microsoft.github.io/windows-docs-rs]` |
| `Win32_UI_HiDpi` | `GetDpiForMonitor`, `MDT_EFFECTIVE_DPI` (for monitor DPI badge in D-03) | `[CITED: microsoft.github.io/windows-docs-rs]` |

*(Note: `Win32_UI_Shell` is already enabled in `Cargo.toml:30` and provides `SHGetFileInfoW`, `SHFILEINFOW`, `SHGFI_ICON`, `SHGFI_SMALLICON`, `SHGFI_LARGEICON`.)*

### Package Legitimacy Audit

No new external packages are added in Phase 2 (`windows 0.62.2` and `egui 0.37.0` are already in `Cargo.toml` and verified in Phase 1).

## Architecture Patterns

### System Architecture Diagram

```
[UI Thread (COM STA) - src/app.rs & src/ui/sources.rs]
  │
  ├── User clicks "Refresh Sources" OR 2.5s timer fires while on CaptureSources
  │        │
  │        ▼  UiAction::RefreshSources -> CoordinatorCommand::Ui(UiCommand::RefreshSources)
  ├── Bounded mpsc::Sender (32) ────────────────────────────────────────┐
  │                                                                     ▼
  │                                              [MTA Worker Thread - src/app.rs]
  │                                                │  (coalesces if refresh_in_flight)
  │                                                ▼  tokio::task::spawn_blocking
  │                                              [src/capture/enumeration.rs]
  │                                                ├── EnumDisplayMonitors -> Monitors + Entire Desktop
  │                                                └── EnumWindows
  │                                                      ├── Self PID / HWND exclusion
  │                                                      ├── DWMWA_CLOAKED (keep minimized UWP DWM_CLOAKED_SHELL)
  │                                                      ├── DWMWA_EXTENDED_FRAME_BOUNDS (fallback GetWindowRect)
  │                                                      ├── ApplicationFrameWindow -> EnumChildWindows -> CoreWindow PID
  │                                                      ├── OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)
  │                                                      │     ├── QueryFullProcessImageNameW
  │                                                      │     └── OpenProcessToken -> TokenElevation (or ACCESS_DENIED -> UIPI)
  │                                                      └── HICON (SendMessageTimeoutW -> GetClassLongPtrW -> SHGetFileInfoW)
  │                                                            └── GetIconInfo + GetDIBits -> RGBA32 + RAII cleanup
  │                                                │
  │   Arc<RwLock<AppSnapshot>> + ctx.request_repaint() ◄── publishes Vec<WindowSourceInfo> + Vec<DisplaySourceInfo>
  ▼
[UI Thread Render]
  ├── Updates TextureHandle cache (keyed by icon key, bounded LRU/cap) via ctx.load_texture
  ├── Checks SelectedSource against refreshed windows -> marks Closed / Missing if absent
  └── Renders "Displays & Monitors" cards + "Application Windows" TableBuilder (filter + show-hidden toggle)
```

### Recommended Project Structure

```
src/
├── capture/
│   ├── mod.rs            # Re-exports enumeration types & functions
│   └── enumeration.rs    # Win32/DWM/GDI/Security window & display enumeration + RAII guards
├── ui/
│   ├── sources.rs        # Displays & Monitors cards + 6-col Application Windows TableBuilder + texture cache
│   └── dashboard.rs      # Selected source summary card + quick link to Capture Sources
└── utils/
    └── types.rs          # WindowSourceInfo, DisplaySourceInfo, SelectedSource, WindowCompatibility, IconBitmap, UiCommand, AppSnapshot
```

### Pattern 1: Self-Exclusion, `WS_EX_TOOLWINDOW`, and `DWMWA_CLOAKED` Filtering (D-01)

**What:** Filter out noise windows by default while still capturing their metadata when the user enables **"Show tool/hidden windows"**.
**Filtering rules:**
1. **Always exclude:**
   - `!IsWindowVisible(hwnd).as_bool()` (unless `include_hidden` is true, or keep `IsWindowVisible` as baseline and only toggle `WS_EX_TOOLWINDOW` + cloaked + zero-area? Wait: D-01 says: *"Exclude Universal Recorder's own process/HWND, zero-area windows, `WS_EX_TOOLWINDOW` tool windows, and `DWMWA_CLOAKED` background/virtual-desktop ghosts (while preserving minimized UWP `DWM_CLOAKED_SHELL` windows) by default, with a 'Show tool/hidden windows' toggle"*).
   - **Self-exclusion:** `pid == std::process::id()` (or `GetCurrentProcessId()`) — always exclude Universal Recorder's own windows so it never records itself in a feedback loop.
   - **Zero-area windows:** `width <= 0 || height <= 0` from `DWMWA_EXTENDED_FRAME_BOUNDS` (fallback `GetWindowRect`). Note: when a normal Win32 window is minimized (`IsIconic(hwnd)`), `GetWindowRect` returns `(-32000, -32000, ...)` with non-zero size (`160x28`), whereas `DWMWA_EXTENDED_FRAME_BOUNDS` may return the last restored bounds or `0x0`; if `IsIconic` and `DWMWA_EXTENDED_FRAME_BOUNDS` is `0x0`, fall back to `GetWindowPlacement` (`rcNormalPosition`) so minimized windows report their real restored dimensions instead of `0x0` or `-32000`!
   - **Empty title:** Windows with empty `GetWindowTextW` (e.g., invisible helper/message-only windows) — exclude by default, optionally include if `Show tool/hidden windows` is checked and dimensions > 0.
2. **Cloaked check (`DWMWA_CLOAKED`):**
   - Call `DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked, size_of::<u32>() as u32)`.
   - If `cloaked != 0`:
     - If `IsIconic(hwnd).as_bool() && (cloaked & DWM_CLOAKED_SHELL.0 as u32) != 0`, **preserve** by default (this is a minimized UWP app like Calculator/Settings!).
     - Otherwise, mark `is_cloaked = true` and hide unless `show_tool_hidden` is enabled.
3. **Tool window check (`WS_EX_TOOLWINDOW`):**
   - `let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;`
   - If `(ex_style & WS_EX_TOOLWINDOW.0) != 0`, mark `is_tool_window = true` and hide unless `show_tool_hidden` is enabled.

### Pattern 2: UWP `ApplicationFrameWindow` Child PID Resolution (`SRC-02`)

**What:** UWP apps (Calculator, Settings, Photos, Terminal) are hosted inside a top-level `ApplicationFrameWindow` owned by `ApplicationFrameHost.exe`.
**How to resolve:**
1. Call `GetClassNameW(hwnd, &mut class_buf)`.
2. If the class name equals `"ApplicationFrameWindow"`, call `EnumChildWindows(Some(hwnd), Some(child_proc), LPARAM(&mut child_pid as *mut u32 as isize))`.
3. Inside `child_proc`: get `GetWindowThreadProcessId(child_hwnd, Some(&mut cpid))`. If `cpid != 0 && cpid != parent_pid`:
   - Prefer a child whose class name is `"Windows.UI.Core.CoreWindow"` (or any child with `cpid != parent_pid` as fallback).
   - Store `cpid` and stop enumeration (`FALSE`).
4. Use the resolved `cpid` for `OpenProcess` -> `QueryFullProcessImageNameW`, UIPI elevation check, and `SHGetFileInfoW` icon fallback!

### Pattern 3: UIPI Elevation & Protected Process Detection (`SRC-02`, D-05)

**What:** Determine whether a window's owning process is elevated (or protected/PPL) so the UI can show `Elevated (UIPI)` honestly.
**How to detect:**
1. Call `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)`.
   - If `Err(e)` with `ERROR_ACCESS_DENIED` (`0x80070005` / `E_ACCESSDENIED`): mark `is_elevated = true` (protected/PPL or higher-integrity process inaccessible to a standard-user process).
2. If `Ok(proc_handle)` (wrapped in a `HandleGuard` calling `CloseHandle` on drop):
   - Query executable path via `QueryFullProcessImageNameW(proc_handle, PROCESS_NAME_WIN32, ...)`.
   - Call `OpenProcessToken(proc_handle, TOKEN_QUERY, &mut token_handle)`.
     - If `ERROR_ACCESS_DENIED`: mark `is_elevated = true`.
     - If `Ok`: wrap `token_handle` in `HandleGuard`, call `GetTokenInformation(token_handle, TokenElevation, Some(&mut elevation as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut ret_len)`.
     - `elevation.TokenIsElevated != 0` -> `is_elevated = true`.
3. Map to `WindowCompatibility` (`D-05`):
   - `is_elevated` -> `WindowCompatibility::ElevatedUipi` (`"Elevated (UIPI)"`)
   - `is_minimized` (`IsIconic`) -> `WindowCompatibility::MinimizedExperimental` (`"Minimized (Experimental)"`)
   - Otherwise -> `WindowCompatibility::Ready` (`"Ready"`)

### Pattern 4: Safe `HICON` Extraction & RGBA32 `GetDIBits` Conversion with RAII Cleanup (D-04)

**What:** Extract a 32-bit RGBA bitmap (`width`, `height`, `Vec<u8>`) from a window's icon without leaking GDI/USER handles or hanging on hung windows.
**Icon acquisition order:**
1. `SendMessageTimeoutW(hwnd, WM_GETICON, WPARAM(ICON_SMALL2 as usize), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut result))` -> if `0`, try `ICON_SMALL`, then `ICON_BIG`. (Note: icons returned by `WM_GETICON` are **owned by the target window** — do **not** call `DestroyIcon` on them!)
2. `GetClassLongPtrW(hwnd, GCLP_HICONSM)` -> if `0`, try `GCLP_HICON`. (Also **shared/class-owned** — do **not** call `DestroyIcon` on them!)
3. Fallback: `SHGetFileInfoW(exe_path_wide, FILE_ATTRIBUTE_NORMAL, Some(&mut shfi), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_SMALLICON)` (or `SHGFI_LARGEICON`). **Important:** `SHGetFileInfoW` with `SHGFI_ICON` **allocates a new `HICON`** that **MUST** be freed with `DestroyIcon(shfi.hIcon)`! Track `owns_icon: bool` in an `IconGuard`.

**Converting `HICON` -> RGBA32 (`GetDIBits`):**
1. Call `GetIconInfo(hicon, &mut icon_info)`. Immediately wrap `icon_info.hbmColor` and `icon_info.hbmMask` in `BitmapGuard`s calling `DeleteObject` on drop.
2. Create a memory DC via `CreateCompatibleDC(None)` wrapped in `DcGuard` calling `DeleteDC` on drop.
3. Determine dimensions (e.g., query `GetObjectW` on `hbmColor` or `hbmMask` for `BITMAP`, or request a standard `32x32` / `bmWidth x bmHeight` top-down DIB with `biHeight = -(height as i32)`, `biPlanes = 1`, `biBitCount = 32`, `biCompression = BI_RGB.0`).
4. Call `GetDIBits(hdc, hbm_color, 0, height, Some(buf.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS)`.
5. Win32 DIBs are **BGRA** in memory (`[B, G, R, A]`); swizzle `B <-> R` in-place to **RGBA** (`[R, G, B, A]`) for `egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba)`.
6. **Alpha edge case:** Some legacy Win32 icons have all-zero alpha bytes in `hbmColor` (relying on `hbmMask` 1-bit transparency). If every pixel's `A == 0`, read `hbmMask` via `GetDIBits` (or set `A = 255` where mask bit is `0` and `A = 0` where mask bit is `1`) so legacy icons don't render completely invisible!

### Pattern 5: Display & Monitor Enumeration (D-03, `SRC-03`)

**What:** Enumerate `Entire Desktop` plus each physical monitor with position, resolution, DPI scale, and primary flag.
**How:**
1. Call `EnumDisplayMonitors(None, None, Some(monitor_enum_proc), LPARAM(&mut monitors as *mut Vec<DisplaySourceInfo> as isize))`.
2. Inside `monitor_enum_proc`:
   - Initialize `MONITORINFOEXW` with `cbSize = size_of::<MONITORINFOEXW>() as u32`.
   - Call `GetMonitorInfoW(hmonitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO)`.
   - Extract `rcMonitor` (`left`, `top`, `width = right - left`, `height = bottom - top`), `is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0`, and `szDevice` (UTF-16 trimmed at null, e.g., `\\.\DISPLAY1`).
   - Query `GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)` (default to `96` if call fails). Compute scale percentage `(dpi_x * 100) / 96` (e.g., `100%`, `125%`, `150%`).
3. Compute `Entire Desktop` bounding box as the union of all `rcMonitor` rects (`min_left`, `min_top`, `max_right - min_left`, `max_bottom - min_top`) and insert it as the first `DisplaySourceInfo` (`DisplayTarget::EntireDesktop`).

### Pattern 6: 2.5s Auto-Refresh & Selection Stability (D-02)

**What:** Keep `Capture Sources` fresh every 2.5 seconds without disrupting user selection or running while on other tabs.
**How:**
1. In `UniversalRecorderApp` (UI thread):
   - Track `auto_refresh_enabled: bool` (default `true`), `last_refresh_dispatch: Instant`, and `texture_cache: HashMap<u64, egui::TextureHandle>` (with a cap, e.g. 256 entries, clearing/evicting stale entries not seen in the current snapshot).
   - When `self.current_view == NavView::CaptureSources && self.auto_refresh_enabled`:
     - If `!snapshot.enumeration_in_flight && self.last_refresh_dispatch.elapsed() >= Duration::from_millis(2500)`: dispatch `UiCommand::RefreshSources` and reset `self.last_refresh_dispatch`.
     - Call `ctx.request_repaint_after(Duration::from_millis(500))` (or remaining time until next 2.5s tick) so the timer fires even when the mouse is idle!
2. On the MTA worker (`src/app.rs`):
   - Ignore/coalesce `RefreshSources` if an enumeration is already in flight.
   - Run `capture::enumeration::enumerate_all()` inside `tokio::task::spawn_blocking`.
   - Update `snapshot.windows`, `snapshot.displays`, `snapshot.last_enumerated_at`, and check `snapshot.selected_source`:
     - If `SelectedSource::Window(win)` is currently selected and its `WindowId` is **no longer** in the new `windows` list, **keep it selected** and mark `selected_window_missing = true` (rendering **`Closed / Missing`** in `Capture Sources` and `Dashboard`) rather than silently switching selection!
     - If it reappears (e.g., transient cloak toggle), clear `selected_window_missing = false` and update its metadata.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Window drop-shadow removal | Manual `-7px` margin subtraction | `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` | Shadow widths vary by DPI scaling, Windows version, and maximized/snapped state. |
| UWP app name/PID lookup | String-matching `ApplicationFrameHost.exe` titles | `EnumChildWindows` -> `Windows.UI.Core.CoreWindow` PID | Title-based heuristics break on localized Windows or multiple open UWP windows. |
| Hung-window-safe icon query | Direct `SendMessageW(WM_GETICON)` | `SendMessageTimeoutW(..., SMTO_ABORTIFHUNG, 100, ...)` | Direct `SendMessageW` blocks the caller indefinitely if any background app is hung. |
| Table layout & column resizing | Manual `Grid` / `Horizontal` columns | `egui_extras::TableBuilder` (already scaffolded in `src/ui/sources.rs:40`) | Handles striped rows, resizable columns, and virtualized scrolling cleanly. |

## Common Pitfalls

### Pitfall 1: GDI & Token Handle Leaks on 2.5s Auto-Refresh
**What goes wrong:** `GetIconInfo` creates two `HBITMAP`s (`hbmMask`, `hbmColor`), `SHGetFileInfoW(SHGFI_ICON)` creates an `HICON`, `CreateCompatibleDC` creates an `HDC`, and `OpenProcess`/`OpenProcessToken` create `HANDLE`s. Refreshing 40 windows every 2.5s leaks ~4,000+ handles per minute if any early return skips cleanup, hitting Windows' 10,000 GDI handle-per-process limit and crashing `egui`.
**How to avoid:** Wrap every OS handle (`HANDLE`, `HDC`, `HBITMAP`, owned `HICON`) in small `Drop` RAII structs inside `src/capture/enumeration.rs`. Never call `DestroyIcon` on icons borrowed from `WM_GETICON` or `GetClassLongPtrW`.

### Pitfall 2: Minimized UWP Windows Disappearing Under `DWMWA_CLOAKED`
**What goes wrong:** Filtering `cloaked != 0` hides minimized UWP apps (Calculator, Settings, Terminal) because Windows shell cloaks them with `DWM_CLOAKED_SHELL` (`2`) when minimized.
**How to avoid:** Preserve cloaked windows when `IsIconic(hwnd).as_bool() && (cloaked & DWM_CLOAKED_SHELL.0 as u32) != 0` (D-01).

### Pitfall 3: `SendMessageW` Hanging Enumeration on Unresponsive Windows
**What goes wrong:** Calling `SendMessageW(hwnd, WM_GETICON, ...)` on a frozen app blocks the enumeration worker permanently.
**How to avoid:** Always use `SendMessageTimeoutW` with `SMTO_ABORTIFHUNG` and a short timeout (e.g., `100` ms).

### Pitfall 4: Invisible Legacy Icons (Zero Alpha Channel in `hbmColor`)
**What goes wrong:** Older Win32 apps provide 32-bpp or 24-bpp icons where `hbmColor` has `alpha = 0` for all pixels and relies on `hbmMask`. Treating raw BGRA bytes as unmultiplied RGBA makes the icon invisible in `egui`.
**How to avoid:** Check if all `A` bytes are `0` after `GetDIBits` on `hbmColor`; if so, apply `hbmMask` (or set opaque `255` for non-masked pixels).

### Pitfall 5: `egui::TextureHandle` GPU Memory Growth
**What goes wrong:** Calling `ctx.load_texture` with a new unique name on every 2.5s refresh leaks GPU textures in `wgpu`.
**How to avoid:** Cache `TextureHandle`s in a `HashMap` keyed by a stable icon key (e.g., `(WindowId, icon_fingerprint)` or `exe_path_hash`), reuse existing handles, and prune keys absent from the latest `AppSnapshot` (or cap at e.g. 256 entries).

## Code Examples

### 1. RAII `CloseHandle` & Elevation Check (`windows 0.62.2`)
```rust
// Source: microsoft.github.io/windows-docs-rs (Win32_System_Threading + Win32_Security)
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn check_pid_elevated(pid: u32) -> bool {
    let proc_handle = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(h) => HandleGuard(h),
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => return true,
        Err(_) => return false,
    };

    let mut token = HANDLE::default();
    if let Err(e) = unsafe { OpenProcessToken(proc_handle.0, TOKEN_QUERY, &mut token) } {
        return e.code() == ERROR_ACCESS_DENIED.to_hresult();
    }
    let _token_guard = HandleGuard(token);

    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    ok.is_ok() && elevation.TokenIsElevated != 0
}
```

### 2. Uploading Extracted RGBA32 Icon to `egui::TextureHandle` (`egui 0.37.0`)
```rust
// Source: docs.rs/egui (ColorImage::from_rgba_unmultiplied + Context::load_texture)
let color_image = egui::ColorImage::from_rgba_unmultiplied(
    [icon.width as usize, icon.height as usize],
    &icon.rgba,
);
let handle = ctx.load_texture(
    format!("win_icon_{key}"),
    color_image,
    egui::TextureOptions::LINEAR,
);
```

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| A1 | `windows 0.62.2` `DwmGetWindowAttribute` and `GetMonitorInfoW` accept the exact pointer casts shown in `0.58`/`0.59` docs without signature changes in `0.62.2`. | Standard Stack / Code Examples | Low — `cargo check` immediately catches any minor `windows 0.62.2` parameter wrapper difference (e.g., `BOOL` vs `Result<()>`). |
| A2 | `SHGetFileInfoW` in `windows 0.62.2` takes `FILE_ATTRIBUTE_NORMAL` from `Win32_Storage_FileSystem` (already enabled in `Cargo.toml:26`). | Standard Stack | Low — verified at compile time by `cargo check`. |

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| Rust toolchain (`cargo` / `rustc`) | Compilation & unit/integration tests | ✓ (at `$env:USERPROFILE\.cargo\bin`) | `cargo 1.100.0` / `rustc 1.100.0` | Prepend `$env:USERPROFILE\.cargo\bin` to `PATH` in shell commands |
| Windows 10/11 Desktop Session (Win32/DWM) | Live `EnumWindows` / `EnumDisplayMonitors` smoke test | ✓ | Windows x64 | Unit tests for pure filtering/selection/math run headless |

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `cargo test` (`libtest`) |
| Config file | `Cargo.toml` (`[lib]` + `tests/`) |
| Quick run command | `cargo test --lib` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| SRC-01 | DTO `Send + Sync`, window compatibility mapping (`Ready` / `Minimized (Experimental)` / `Elevated (UIPI)`), live `EnumWindows` returns >= 0 valid windows with non-empty titles and valid dimensions | unit + smoke | `cargo test capture::enumeration` | ❌ Wave 0 |
| SRC-02 | Cloaking filter preserves minimized `DWM_CLOAKED_SHELL` and excludes `DWM_CLOAKED_APP` / non-minimized `DWM_CLOAKED_SHELL`; self-PID excluded; `WS_EX_TOOLWINDOW` excluded unless `show_tool_hidden`; RGBA icon extraction produces `w * h * 4` bytes without leaking | unit | `cargo test capture::enumeration::tests` | ❌ Wave 0 |
| SRC-03 | `EnumDisplayMonitors` produces `Entire Desktop` union + >= 1 monitor; selection stability marks disappeared `WindowId` as `Closed / Missing` instead of switching; `UiAction::RefreshSources` translates to `CoordinatorCommand` | unit + smoke | `cargo test app::tests` | ✅ partial (`src/app.rs` tests) / ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo check && cargo test --lib`
- **Per wave merge:** `cargo test && cargo clippy -- -D warnings`
- **Phase gate:** Full suite green + manual Windows GUI verification of `Capture Sources` (`Displays & Monitors` cards, `Application Windows` table with inline icons, `Show tool/hidden windows` toggle, 2.5s auto-refresh, and `Closed / Missing` badge when closing a selected window) before `/gsd-verify-work`.

### Wave 0 Gaps
- [ ] `src/capture/mod.rs` and `src/capture/enumeration.rs` — unit tests for filtering predicates, `WindowCompatibility` mapping, `Entire Desktop` union rect math, and live Win32 enumeration smoke test.
- [ ] `src/utils/types.rs` — `Send + Sync` bounds test for new `WindowSourceInfo`, `DisplaySourceInfo`, `SelectedSource`, `IconBitmap` DTOs.
- [ ] `src/app.rs` — unit tests for `RefreshSources` translation and `Closed / Missing` selection preservation across snapshot updates.

## Security Domain

### Applicable ASVS Categories

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Desktop local utility — no authentication |
| V3 Session Management | no | Desktop local utility — no sessions |
| V4 Access Control | yes | Respect Windows UIPI boundaries (`PROCESS_QUERY_LIMITED_INFORMATION` only; never attempt privilege escalation or token impersonation; report `ERROR_ACCESS_DENIED` honestly as `Elevated (UIPI)`) |
| V5 Input Validation | yes | Validate all Win32 string buffer lengths (`GetWindowTextW`, `GetClassNameW`, `QueryFullProcessImageNameW`), `cbSize` struct headers, and `GetDIBits` buffer sizes (`w * h * 4` checked arithmetic) |
| V6 Cryptography | no | No cryptographic operations in Phase 2 |

### Known Threat Patterns for Win32 Enumeration

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Hung-window IPC DoS (UI/worker freeze via `SendMessageW`) | Denial of Service | Use `SendMessageTimeoutW` with `SMTO_ABORTIFHUNG` and `100ms` timeout |
| GDI / Kernel handle exhaustion on 2.5s polling | Denial of Service | Strict RAII `Drop` guards for `HANDLE`, `HDC`, `HBITMAP`, and owned `HICON` |
| Cross-thread `HWND` / GDI handle misuse | Tampering / UB | Keep all `HWND`/`HICON`/`HBITMAP` inside `capture::enumeration`; pass only POD `WindowId(isize)` and `Vec<u8>` RGBA bytes to UI |

## Sources

### Primary (HIGH confidence)
- `microsoft.github.io/windows-docs-rs` — `DwmGetWindowAttribute` (`DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`, `DWM_CLOAKED_SHELL`), `EnumDisplayMonitors`, `GetMonitorInfoW`, `MONITORINFOEXW`, `GetDpiForMonitor`, `OpenProcessToken`, `GetTokenInformation`, `TOKEN_ELEVATION`, `GetIconInfo`, `GetDIBits`, `SHGetFileInfoW`
- `docs.rs/egui` — `ColorImage::from_rgba_unmultiplied`, `Context::load_texture`, `TextureOptions`
- In-repo files: `Cargo.toml`, `src/utils/types.rs`, `src/ui/sources.rs`, `src/ui/mod.rs`, `src/ui/dashboard.rs`, `src/app.rs`, `src/lib.rs`, `.planning/phases/02-window-display-enumeration/02-CONTEXT.md`, `.planning/research/PITFALLS.md`

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — `windows 0.62.2` and `egui 0.37.0` already pinned and compiling in `Cargo.toml`.
- Architecture: HIGH — fits Phase 1 STA/MTA coordinator + `AppSnapshot` + `UiAction` pattern directly.
- Pitfalls: HIGH — Win32 `DWMWA_CLOAKED`, `ApplicationFrameWindow`, `GetDIBits` GDI cleanup, and UIPI `ERROR_ACCESS_DENIED` are thoroughly documented.

**Research date:** 2026-11-25
**Valid until:** 2026-12-25 (stable Win32 + pinned crate versions)
