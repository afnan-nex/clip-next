# Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation - Research

**Researched:** 2026-11-25
**Domain:** Native Windows x64 Capture (`WGC`, `DXGI` Desktop Duplication, `PrintWindow` sandbox), QPC/Pixel-Hash Freshness Monitoring, Single-Slot `egui` Live Preview (`windows 0.62.2`, `eframe`/`egui 0.37.0`)
**Confidence:** HIGH (verified against `windows 0.62.2` and `epaint 0.37.0` crate sources, existing Phase 1–2 codebase, and project architecture/pitfalls docs)

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Selecting a capture source automatically starts live preview capture whenever `settings.advanced.preview_enabled` is `true`, and both **Dashboard** and **Capture Sources** expose an explicit **Disable/Enable Preview** toggle to stop/restart capture immediately without changing the selected source.
- **D-02:** Use **WGC** as the primary window capture backend; when the target window is minimized (`IsIconic`) and no new/changed WGC frame arrives for **1.5 seconds**, automatically probe **`PrintWindow(PW_RENDERFULLCONTENT)`** on an isolated disposable worker thread guarded by `IsHungAppWindow` + `SendMessageTimeoutW` and a **500 ms** hard timeout (`0` `BitBlt` usage).
- **D-03:** `frame_monitor` evaluates QPC frame timestamps, sampled pixel hashes, and luma/black-frame detection: transition to **`Frozen`** if no fresh/changed non-black frame arrives for **2.5 seconds** (or if `PrintWindow` times out / returns black/stale frames while minimized), and surface an inline **"Restore Window"** suggestion.
- **D-04:** On Windows 11+ where `IGraphicsCaptureSession3` / `IsBorderRequired` is present (`ApiInformation::IsPropertyPresent`), set `IsBorderRequired(false)` by default (gracefully falling back on Windows 10 `1903–20H2` or `E_ACCESSDENIED` without failing capture), and bind `IsCursorCaptureEnabled` to `settings.recording.cursor_visible`.
- **D-05:** Render the live preview + 6-state capture status badge + live metrics (`Capture FPS`, `Source Dimensions`, `Active Backend: WGC/DXGI/PrintWindow`, `Last Fresh Frame`) on **Dashboard** and in a compact panel on **Capture Sources**, downscaling frames to at most **`960x540`** (preserving aspect ratio) inside a capacity-1 overwrite **`PreviewSlot`** that reuses a single `egui::TextureHandle` via `TextureHandle::set`.

### the agent's Discretion
- Exact `CaptureBackend` trait async/channel ergonomics, D3D11 staging texture pooling, sampled pixel-hash stride, and `CaptureFrame` POD layout as long as `CAP-01`..`CAP-05`, Phase 1–2 STA/MTA boundaries, and zero `windows` imports in `src/ui/*` are preserved.

### Deferred Ideas (OUT OF SCOPE)
- FFmpeg video encoding pipes (`CAP-06`, `REC-01`..`REC-04`) belong to Phase 4.
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| **CAP-01** | Application captures individual windows using Windows Graphics Capture (`CreateFreeThreaded`, `B8G8R8A8UIntNormalized`) with OS-guarded cursor/border options and clean resize/close handling | Verified `windows 0.62.2` WGC APIs (`Direct3D11CaptureFramePool::CreateFreeThreaded`, `DirectXPixelFormat::B8G8R8A8UIntNormalized`, `IGraphicsCaptureItemInterop::CreateForWindow`, `ApiInformation::IsPropertyPresent`, `GraphicsCaptureItem::Closed`, `Recreate`, strict `session.Close()` -> `frame_pool.Close()` teardown). |
| **CAP-02** | Application captures entire displays and individual monitors via adapter-matched DXGI Desktop Duplication with `DXGI_ERROR_ACCESS_LOST` recovery and WGC fallback | Verified `IDXGIOutput1::DuplicateOutput`, `IDXGIOutputDuplication::AcquireNextFrame`/`ReleaseFrame`, `D3D11CreateDevice` adapter matching via `IDXGIFactory1::EnumAdapters1` -> `EnumOutputs`, `DXGI_ERROR_ACCESS_LOST` retry loop, and `IGraphicsCaptureItemInterop::CreateForMonitor` WGC fallback. |
| **CAP-03** | Application attempts minimized-window capture for supported windows via WGC and timeout-sandboxed `PrintWindow(PW_RENDERFULLCONTENT)` compatibility probes without blocking the capture manager or using `BitBlt` as a fake minimized solution | Verified `IsHungAppWindow`, `SendMessageTimeoutW`, and `PrintWindow` in `windows::Win32::Storage::Xps` (`Win32_Storage_Xps` feature) with `PRINT_WINDOW_FLAGS(2u32)` (`PW_RENDERFULLCONTENT`) on an isolated disposable thread with 500 ms `recv_timeout` and zero `BitBlt`. |
| **CAP-04** | Application monitors incoming frame QPC timestamps and sampled pixel hashes/luma to detect frozen and black frames and accurately report the 6 capture statuses (`Available`, `Active`, `Limited`, `Frozen`, `Unsupported`, `Interrupted`) | `QpcClock` (`src/utils/clock.rs`) 100ns HNS timeline + sampled FNV-1a pixel hash & average luma detector in `frame_monitor.rs`, mapping cleanly to 6-state `CaptureStatus` with 1.5 s minimized probe trigger and 2.5 s `Frozen` threshold + inline "Restore Window" guidance. |
| **CAP-05** | Application displays a live source/recording preview using a non-blocking single-slot reused GPU texture with an option to disable preview for low-resource systems | Capacity-1 overwrite `PreviewSlot` (RGBA `<= 960x540` aspect-preserving downscale on capture worker), `egui::TextureHandle::set` (`epaint 0.37.0`), and `settings.advanced.preview_enabled` toggle on Dashboard & Capture Sources. |
</phase_requirements>

## Project Constraints (from GEMINI.md)

- **Language & UI:** Rust (`1.95+`, Edition `2024`, `x86_64-pc-windows-msvc`) with `eframe`/`egui 0.37.0` — native, lightweight, zero CDN/remote asset dependencies.
- **Windows APIs:** Official `windows = "0.62.2"` crate only (no `winapi`, no `cpal`, no `windows-capture` wrapper).
- **STA/MTA Thread Isolation:** Main `eframe` UI thread remains strictly COM STA (`OleInitialize`); WGC, DXGI, and capture coordinator run on dedicated MTA worker threads (`ComMtaGuard::enter_mta()` / `WinrtMtaGuard::enter_mta()`).
- **Strict Acyclic Layering:** `src/ui/*` must NEVER import `windows` capture/COM/WinRT APIs; UI communicates with the coordinator solely via `UiAction` -> `CoordinatorCommand`, `AppSnapshot`, and `PreviewSlot`.
- **Reliability & Safety:** Bounded frame queues/slots (drop stale frames rather than unbounded memory growth), non-blocking UI thread, zero `BitBlt` for minimized-window capture, zero locks held inside WGC `FrameArrived` callbacks.
- **Offline & Privacy:** Full core functionality with zero internet connectivity and zero remote telemetry.

## Summary

Phase 3 proves the entire capture and freshness-detection core before Phase 4 introduces FFmpeg named pipes or Phase 5 adds WASAPI audio. All required external crates (`eframe`/`egui 0.37.0`, `windows 0.62.2`, `crossbeam-channel 0.5.17`, `tokio 1.54.1`, `tracing 0.1.44`, `thiserror 2.0.21`) are already in `Cargo.toml` — Phase 3 only needs additional `windows 0.62.2` feature flags enabled.

Direct inspection of the cached `windows-0.62.2` crate source revealed two critical compile-time details that would otherwise cause build failures:
1. **`PrintWindow` lives in `windows::Win32::Storage::Xps` (`Win32_Storage_Xps` feature)**, not `Win32_UI_WindowsAndMessaging` or `Win32_Graphics_Gdi`. Furthermore, `PW_RENDERFULLCONTENT` is not emitted as a named constant in `windows 0.62.2` (only `PW_CLIENTONLY = PRINT_WINDOW_FLAGS(1u32)` is present), so `PW_RENDERFULLCONTENT` must be defined as `const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2u32);` `[VERIFIED: windows-0.62.2/src/Windows/Win32/Storage/Xps/mod.rs:55-58,12586]`.
2. **`ApiInformation::IsPropertyPresent` requires the `Foundation_Metadata` feature** in addition to `Foundation` `[VERIFIED: windows-0.62.2/Cargo.toml:Foundation_Metadata]`.

**Primary recommendation:** Implement a clean `CaptureBackend` + `CaptureManager` session on a dedicated WinRT MTA worker thread (`WinrtMtaGuard::enter_mta()`) that feeds timestamped `RawCaptureFrame`s through `FrameFreshnessMonitor` into a capacity-1 `PreviewSlot` (`<= 960x540` RGBA), updating `AppSnapshot` with the 6-state `CaptureStatus` and live metrics while reusing a single `egui::TextureHandle::set` on the STA UI thread.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| **WGC Window Capture & Resize/Close** | `capture/` (Dedicated MTA worker) | `app.rs` (Coordinator lifecycle) | WinRT `CreateFreeThreaded` and `ID3D11Device` require MTA COM/WinRT initialization and deterministic teardown away from `winit` STA. |
| **DXGI Display Duplication & WGC Fallback** | `capture/` (Dedicated MTA worker) | — | Adapter-matched `ID3D11Device` + `AcquireNextFrame` loop and `DXGI_ERROR_ACCESS_LOST` recovery are synchronous/blocking DXGI operations. |
| **Minimized `PrintWindow` Probe** | `capture/` (Isolated disposable thread) | — | `PrintWindow(PW_RENDERFULLCONTENT)` can block cross-process on hung GPU/UI threads; isolating it on a disposable thread with a 500 ms timeout protects both the capture loop and UI. |
| **QPC Freshness, Hash & Luma Monitoring** | `capture/frame_monitor.rs` | `utils/clock.rs` (`QpcClock`) | Evaluating QPC deltas, sampled pixel hashes, and black-frame luma right after staging readback avoids shipping stale/black frames to preview and computes `CaptureStatus` atomically. |
| **Preview Downscaling & Capacity-1 Slot** | `capture/` (Downscale) + `PreviewSlot` | `ui/` (Texture upload & draw) | Downscaling to `<= 960x540` RGBA off-thread keeps UI `update()` <1 ms; `ui/` only calls `TextureHandle::set` when `dirty` is true. |
| **Preview Toggle & Source Selection** | `app.rs` (`CoordinatorCommand`) | `ui/dashboard.rs`, `ui/sources.rs` | `ui/` emits `UiAction::SetPreviewEnabled(bool)` / `UiAction::SelectSource(...)`; `app.rs` starts/stops the capture session without blocking UI. |

## Standard Stack

No new external crates are required for Phase 3. All functionality is provided by existing `Cargo.toml` dependencies with expanded `windows 0.62.2` feature flags.

### Core (Existing + Feature Flag Additions)
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| **`windows`** | `0.62.2` | WGC, D3D11, DXGI Desktop Duplication, `PrintWindow`, `ApiInformation` | Official Microsoft Win32/COM/WinRT projections; already in `Cargo.toml` `[VERIFIED: Cargo.toml:24-37]`. |
| **`eframe` + `egui`** | `0.37.0` | Live preview rendering via `TextureHandle::set` + status/metrics UI | Already in `Cargo.toml`; `TextureHandle::set` verified in `epaint 0.37.0` `[VERIFIED: Cargo.toml:19-21]`. |
| **`crossbeam-channel`** | `0.5.17` | Bounded frame/event channels + `recv_timeout(500ms)` for `PrintWindow` sandbox | Already in `Cargo.toml` `[VERIFIED: Cargo.toml:42]`. |
| **`tokio` / `tokio-util`** | `1.54.1` / `0.7.20` | Coordinator command loop & `CancellationToken` | Already in `Cargo.toml` `[VERIFIED: Cargo.toml:40-41]`. |

### Required `windows 0.62.2` Feature Flag Additions in `Cargo.toml`

Verified directly against `windows-0.62.2/Cargo.toml` `[VERIFIED: windows-0.62.2/Cargo.toml]`:
```toml
# Add to existing `windows.features` in Cargo.toml:
"Foundation",
"Foundation_Metadata",
"Graphics_Capture",
"Graphics_DirectX",
"Graphics_DirectX_Direct3D11",
"Win32_Graphics_Direct3D",
"Win32_Graphics_Direct3D11",
"Win32_Graphics_Dxgi",
"Win32_Graphics_Dxgi_Common",
"Win32_Storage_Xps",
"Win32_System_WinRT_Direct3D11",
"Win32_System_WinRT_Graphics_Capture",
```
*(Keep all existing Phase 1–2 features: `Win32_Foundation`, `Win32_Graphics_Dwm`, `Win32_Graphics_Gdi`, `Win32_Security`, `Win32_Storage_FileSystem`, `Win32_System_Com`, `Win32_System_Performance`, `Win32_System_Threading`, `Win32_System_WinRT`, `Win32_UI_HiDpi`, `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`.)*

## Package Legitimacy Audit

Phase 3 adds **zero** new external crates to `Cargo.toml` (only enabling additional feature flags on `windows = "0.62.2"`, which is already audited and present in `Cargo.lock`).

| Package | Registry | Age | Downloads | Source Repo | Verdict | Disposition |
|---------|----------|-----|-----------|-------------|---------|-------------|
| `windows` (`0.62.2`) | crates.io | Existing | Official MSFT | `github.com/microsoft/windows-rs` | [OK] | Approved (already in `Cargo.toml`) |

## Architecture Patterns

### System Architecture Diagram

```
  [UiAction::SelectSource / SetPreviewEnabled]
                       │
                       ▼
            app.rs (Coordinator Loop)
            │  starts/stops CaptureSession on MTA thread
            ▼
  ┌─────────────────────────────────────────────────────────┐
  │ Dedicated Capture Worker Thread (WinrtMtaGuard::enter)  │
  │                                                         │
  │  Window Target ──► WGC (CreateFreeThreaded, BGRA8)      │
  │                      │ (if IsIconic & stale > 1.5s)     │
  │                      ▼                                  │
  │               Isolated PrintWindow Thread               │
  │               (IsHungAppWindow + SendMessageTimeoutW    │
  │                + PrintWindow(PW_RENDERFULLCONTENT)      │
  │                + 500ms recv_timeout, 0 BitBlt)          │
  │                                                         │
  │  Display Target ─► Adapter-Matched DXGI Duplication     │
  │                      │ (if ACCESS_LOST -> backoff retry │
  │                      │  if UNSUPPORTED -> WGC Monitor)  │
  └──────────────────────┬──────────────────────────────────┘
                         │ Raw BGRA Frame + QPC HNS
                         ▼
             frame_monitor.rs (QPC delta, sampled FNV-1a
             hash, luma/black-frame check -> 6-state
             CaptureStatus; 2.5s stale/black -> Frozen)
                         │
            ┌────────────┴────────────┐
            ▼                         ▼
   AppSnapshot (RwLock)      PreviewSlot (Capacity-1
   CaptureTelemetry +        overwrite Mutex<Option<PreviewFrame>>
   CaptureStatus             downscaled <= 960x540 RGBA)
            │                         │
            └────────────┬────────────┘
                         │ ctx.request_repaint()
                         ▼
       ui/dashboard.rs & ui/sources.rs (STA Thread)
       Single egui::TextureHandle::set() + 6-state badge
```

### Recommended Project Structure

```
src/
├── utils/
│   └── types.rs                 # Add CaptureStatus (6 states), ActiveBackend, CaptureTelemetry, PreviewFrame
├── capture/
│   ├── mod.rs                   # Export backend, compatibility, display_capture, frame_monitor, minimized_capture, preview, window_capture
│   ├── backend.rs               # CaptureBackend trait, CaptureFrame, CaptureStopHandle, D3D11 staging copy helper
│   ├── window_capture.rs        # WGC window capture (CreateFreeThreaded, B8G8R8A8UIntNormalized, resize/close, border/cursor guards)
│   ├── display_capture.rs       # Adapter-matched DXGI Desktop Duplication + ACCESS_LOST recovery + WGC monitor fallback
│   ├── minimized_capture.rs     # Isolated disposable PrintWindow(PW_RENDERFULLCONTENT) probe (500ms timeout, 0 BitBlt)
│   ├── compatibility.rs         # Maps WGC/DXGI/PrintWindow outcomes + OS/UIPI checks to 6-state CaptureStatus
│   ├── frame_monitor.rs         # QPC freshness deltas, sampled pixel hash, luma/black-frame detector, 1.5s/2.5s thresholds
│   └── preview.rs               # Aspect-preserving <=960x540 BGRA->RGBA downscaler + capacity-1 PreviewSlot
├── app.rs                       # Manage CaptureSession lifecycle on source select / preview_enabled toggle / shutdown
└── ui/
    ├── mod.rs                   # Add UiAction::SetPreviewEnabled(bool), UiAction::RestoreMinimizedWindow(WindowId), capture_status_badge()
    ├── dashboard.rs             # Live preview panel + 6-state badge + metrics + Enable/Disable Preview + Restore Window button
    └── sources.rs               # Compact live preview panel + 6-state badge + metrics + Enable/Disable Preview
```

### Pattern 1: WGC Window Capture (`window_capture.rs`)
- **Thread & Device Setup:** Spawn a dedicated `std::thread` entering `WinrtMtaGuard::enter_mta()` (`src/utils/com.rs`). Create an `ID3D11Device` with `D3D11_CREATE_DEVICE_BGRA_SUPPORT` (required for WinRT interop), enable `ID3D10Multithread::SetMultithreadProtected(true)` (since `CreateFreeThreaded` invokes `FrameArrived` on a WinRT thread-pool thread), and wrap it with `CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)?.cast::<IDirect3DDevice>()?`.
- **Capture Item Creation:** Use `windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow::<GraphicsCaptureItem>(hwnd)`. Subscribe to `item.Closed(...)` to set an `AtomicBool` (`closed`) immediately.
- **Pool & Session:** Call `Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, initial_size)` — `B8G8R8A8UIntNormalized` guarantees automatic DWM HDR-to-SDR tone mapping.
- **OS-Guarded Border & Cursor Options (D-04):**
  - Check `ApiInformation::IsPropertyPresent(&HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession"), &HSTRING::from("IsCursorCaptureEnabled"))` before calling `session.SetIsCursorCaptureEnabled(cursor_visible)`.
  - Check `ApiInformation::IsPropertyPresent(&HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession"), &HSTRING::from("IsBorderRequired"))` before calling `session.SetIsBorderRequired(false)`. Ignore `Err` (especially `E_ACCESSDENIED` `0x80070005` on unpackaged Win11 apps without `graphicsCaptureWithoutBorder` capability) — log at `debug`/`warn` and continue capture.
- **Zero-Lock `FrameArrived` & Resize Handling:** Inside `FrameArrived`, do NOT lock any application mutex; simply increment a counter or `try_send(())` on a `bounded(1)` notification channel to wake the capture worker thread. The capture worker thread calls `frame_pool.TryGetNextFrame()`, checks `ContentSize` (`width > 0 && height > 0`), and if `ContentSize != current_pool_size` (debounced ~50 ms or on size change), calls `frame_pool.Recreate(&winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, new_size)`.
- **Strict Teardown Order:** On stop/drop, remove event tokens (`RemoveFrameArrived`, `RemoveClosed`), call `session.Close()`, then `frame_pool.Close()`, then drop `item` and D3D11 objects before `WinrtMtaGuard` drops.

### Pattern 2: Adapter-Matched DXGI Desktop Duplication + WGC Fallback (`display_capture.rs`)
- **Single Monitor (`DisplayTarget::Monitor(hmonitor_isize)`):**
  1. Create `IDXGIFactory1` via `CreateDXGIFactory1`.
  2. Enumerate `factory.EnumAdapters1(i)` -> `adapter.EnumOutputs(j)` -> `output.GetDesc()` and match `desc.Monitor == HMONITOR(hmonitor_isize as *mut c_void)`.
  3. Create `ID3D11Device` passing `Some(&adapter)` and `D3D_DRIVER_TYPE_UNKNOWN` (never `None` + `D3D_DRIVER_TYPE_HARDWARE`, which fails with `DXGI_ERROR_UNSUPPORTED` on hybrid iGPU/dGPU laptops).
  4. Cast `IDXGIOutput` -> `IDXGIOutput1`, call `output1.DuplicateOutput(&d3d_device)`.
  5. If `DuplicateOutput` returns `DXGI_ERROR_UNSUPPORTED` (`0x887A0004`), automatically fall back to WGC `IGraphicsCaptureItemInterop::CreateForMonitor::<GraphicsCaptureItem>(hmonitor)`.
- **`EntireDesktop` (`DisplayTarget::EntireDesktop`):**
  - DXGI `DuplicateOutput` captures a single `IDXGIOutput` per duplication instance. For `EntireDesktop` on multi-monitor setups, either composite all monitor outputs into the union `SourceRect` canvas OR capture the primary monitor via DXGI when single-monitor and composite/WGC-fallback on multi-monitor. (If `monitors.len() == 1`, `EntireDesktop` is identical to that single monitor's `HMONITOR`).
- **Frame Loop & `DXGI_ERROR_ACCESS_LOST` Recovery:**
  - Call `dupl.AcquireNextFrame(100, &mut frame_info, &mut desktop_resource)`.
  - `DXGI_ERROR_WAIT_TIMEOUT` (`0x887A0027`): normal idle desktop — do not treat as error; update monitor heartbeat so static visible desktops remain `Active` (desktop duplication only emits frames on screen change, unlike minimized windows!).
  - `DXGI_ERROR_ACCESS_LOST` (`0x887A0026`): UAC/lock screen/mode switch — call `ReleaseFrame()` if needed, drop `dupl`, report `CaptureStatus::Interrupted` or `Limited`, and retry `DuplicateOutput` with exponential backoff (e.g., 100ms -> 250ms -> 500ms) until access returns.

### Pattern 3: Timeout-Sandboxed Minimized `PrintWindow` Probe (`minimized_capture.rs`)
- **Trigger (D-02):** Only invoked when capturing a window (`SelectedSource::Window`), `IsIconic(hwnd)` is `true`, and WGC has produced no new/changed frame for **1.5 seconds**.
- **Pre-Flight Hang Guard:**
  1. `IsWindow(Some(hwnd))` — if false, transition immediately to `Interrupted`.
  2. `IsHungAppWindow(hwnd)` — if true, do NOT call `PrintWindow`; report `Limited`/`Frozen` immediately.
  3. `SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 150, None)` — if it fails/times out, abort probe.
- **Isolated Disposable Thread + 500 ms Hard Timeout:**
  - Spawn a disposable `std::thread` with a `crossbeam_channel::bounded(1)` response channel.
  - Inside the thread: query `GetWindowPlacement(hwnd)` for `rcNormalPosition` dimensions (since minimized `GetWindowRect` is offscreen `-32000,-32000`), create a compatible DC + 32-bit top-down `CreateDIBSection` (negative `biHeight` so rows are top-to-bottom BGRA), call `PrintWindow(hwnd, mem_dc, PW_RENDERFULLCONTENT)` (`PRINT_WINDOW_FLAGS(2u32)`), and send the BGRA bytes back.
  - Wait on `rx.recv_timeout(Duration::from_millis(500))`. If it times out, abandon the thread (do NOT `join()` on the capture loop — it's disposable!) and mark `PrintWindow` timed out so `frame_monitor` transitions to `Frozen` / `Limited` without wedging.
  - **Zero `BitBlt`:** Never call `BitBlt`.

### Pattern 4: `frame_monitor.rs` — QPC Freshness, Pixel Hash, Luma & 6-State `CaptureStatus`
- **6-State `CaptureStatus` (in `src/utils/types.rs`):**
  - `Available` — Source selected, preview disabled or initializing.
  - `Active` — Receiving fresh, non-black frames (or visible/non-minimized DXGI/WGC idle desktop).
  - `Limited` — Capturing via degraded path (e.g., `PrintWindow` fallback working while minimized, or elevated/UIPI partial access, or recovering from `DXGI_ERROR_ACCESS_LOST`).
  - `Frozen` — Target is minimized (`IsIconic`) or stalled and no fresh/changed non-black frame has arrived for **2.5 seconds** (or `PrintWindow` timed out / returned black/identical pixels). UI surfaces inline **"Restore Window"** suggestion.
  - `Unsupported` — DRM/UIPI `E_ACCESSDENIED` or hardware/API unsupported with no fallback.
  - `Interrupted` — Target window closed (`GraphicsCaptureItem::Closed` / `!IsWindow`), monitor disconnected, or `DXGI_ERROR_ACCESS_LOST` active.
- **Sampled Pixel Hash + Luma Check:**
  - Sample a strided grid (e.g., 32x32 = 1,024 pixels across the BGRA frame) in microseconds: compute FNV-1a `u64` hash AND mean luma `Y = (0.114*B + 0.587*G + 0.299*R)`.
  - Consider a frame "black" if `mean_luma < 2.0` AND `max_channel < 8` across all sampled pixels.
  - Note: A visible, non-minimized window (e.g. Notepad sitting idle) legitimately stops emitting WGC `FrameArrived` events when nothing changes on screen! Therefore, the **2.5s `Frozen` rule** should trigger when `is_minimized` is `true` (or when `PrintWindow` returns black/unchanged while minimized, or when a previously active stream stalls unexpectedly while minimized), whereas a static non-minimized window remains `Active` (with `Last Fresh Frame` timestamp updating honestly).

### Pattern 5: Capacity-1 `PreviewSlot` & Single `TextureHandle::set` (`preview.rs`)
- **Off-Thread Downscale:** On the capture worker thread (throttled to ~20–30 FPS max for preview), downscale BGRA to `<= 960x540` preserving aspect ratio using fast bilinear or nearest-neighbor box sampling while simultaneously swizzling BGRA -> RGBA into a `PreviewFrame { width: u32, height: u32, rgba: Vec<u8> }`.
- **Capacity-1 Overwrite Slot:**
  ```rust
  pub struct PreviewSlot {
      latest: std::sync::Mutex<Option<PreviewFrame>>,
      dirty: std::sync::atomic::AtomicBool,
      enabled: std::sync::atomic::AtomicBool,
  }
  ```
  `publish()` checks `enabled`, overwrites `*latest.lock() = Some(frame)`, sets `dirty = true`, and calls `egui_ctx.request_repaint()`.
- **UI Texture Reuse (`epaint 0.37.0`):**
  In `UniversalRecorderApp` / preview widget: store `Option<egui::TextureHandle>`. When `take_if_dirty()` returns `Some(frame)`:
  - Convert to `egui::ColorImage::from_rgba_unmultiplied([frame.width as usize, frame.height as usize], &frame.rgba)`.
  - If `self.preview_texture.as_ref().is_some_and(|t| t.size() == [frame.width as usize, frame.height as usize])`, call `texture.set(image, egui::TextureOptions::LINEAR)` `[VERIFIED: epaint-0.37.0/src/texture_handle.rs:70]`.
  - Otherwise call `ctx.load_texture("live_preview", image, egui::TextureOptions::LINEAR)` and store it.

### Anti-Patterns to Avoid
- **Locking inside `FrameArrived`:** Causes RPC/COM deadlock when `session.Close()` flushes callbacks.
- **Calling `PrintWindow` on the capture or UI thread:** Hangs the entire app if a target Chrome/Electron/hung process deadlocks.
- **Using `BitBlt` for minimized windows:** Captures desktop occlusion garbage instead of window content.
- **Using `Direct3D11CaptureFramePool::Create` on an MTA thread:** Deadlocks without a `DispatcherQueue`; always use `CreateFreeThreaded`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Window surface capture | Custom GDI/DWM hooking | `Windows.Graphics.Capture` (`CreateFreeThreaded`) | Hardware-accelerated, handles DPI, per-window isolation, HDR->SDR via `B8G8R8A8UIntNormalized`. |
| Display capture | GDI `GetDC(NULL)` + `BitBlt` | Adapter-matched `IDXGIOutputDuplication` + WGC `CreateForMonitor` fallback | `BitBlt` is slow (~15 FPS at 4K) and misses cursor/hardware overlays; DXGI/WGC are GPU-native. |
| OS version checks for WGC | Registry/OS-build string parsing | `ApiInformation::IsPropertyPresent` | Official WinRT capability check; avoids brittle Windows 10/11 build-number math. |

## Common Pitfalls

### Pitfall 1: `PW_RENDERFULLCONTENT` Missing Constant in `windows 0.62.2`
- **What goes wrong:** `use windows::Win32::Storage::Xps::PW_RENDERFULLCONTENT` fails to compile.
- **Why it happens:** `windows 0.62.2` only generates `PW_CLIENTONLY = PRINT_WINDOW_FLAGS(1u32)` in `Win32::Storage::Xps` `[VERIFIED: windows-0.62.2/src/Windows/Win32/Storage/Xps/mod.rs:12586]`.
- **How to avoid:** Define `const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2u32);` in `minimized_capture.rs`.

### Pitfall 2: D3D11 Staging Texture Row Pitch (`RowPitch != width * 4`)
- **What goes wrong:** Copying `mapped.pData` as a contiguous `width * height * 4` slice produces diagonal shearing/skewed colors on GPUs whose `D3D11_MAPPED_SUBRESOURCE::RowPitch` has alignment padding.
- **How to avoid:** Always iterate row-by-row `0..height` advancing by `mapped.RowPitch as usize` and copying `width as usize * 4` bytes per row.

### Pitfall 3: `GraphicsCaptureItem` Zero `ContentSize` During Minimize/Resize
- **What goes wrong:** Passing `SizeInt32 { Width: 0, Height: 0 }` to `frame_pool.Recreate(...)` fails with `E_INVALIDARG`.
- **How to avoid:** Guard `if size.Width <= 0 || size.Height <= 0 { continue; }` before `Recreate` or staging copy.

### Pitfall 4: `D3D11CreateDevice` Without `D3D11_CREATE_DEVICE_BGRA_SUPPORT` or `SetMultithreadProtected`
- **What goes wrong:** `CreateDirect3D11DeviceFromDXGIDevice` or `ID3D11DeviceContext` access across `FrameArrived` / worker threads fails or races.
- **How to avoid:** Always pass `D3D11_CREATE_DEVICE_BGRA_SUPPORT` and call `d3d_device.cast::<ID3D10Multithread>()?.SetMultithreadProtected(true)`.

## Code Examples

### Verified `windows 0.62.2` WGC + Interop Signatures
```rust
// Source: Verified in windows-0.62.2/src/Windows/Graphics/Capture/mod.rs
//         and Win32/System/WinRT/{Direct3D11,Graphics/Capture}/mod.rs
use windows::Foundation::Metadata::ApiInformation;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{HSTRING, Interface};

let dxgi_device: IDXGIDevice = d3d_device.cast()?;
let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)? };
let winrt_device: IDirect3DDevice = inspectable.cast()?;

let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };
let size = item.Size()?;

let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
    &winrt_device,
    DirectXPixelFormat::B8G8R8A8UIntNormalized,
    2,
    size,
)?;
let session: GraphicsCaptureSession = pool.CreateCaptureSession(&item)?;

let session_type = HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession");
if ApiInformation::IsPropertyPresent(&session_type, &HSTRING::from("IsCursorCaptureEnabled")).unwrap_or(false) {
    let _ = session.SetIsCursorCaptureEnabled(cursor_visible);
}
if ApiInformation::IsPropertyPresent(&session_type, &HSTRING::from("IsBorderRequired")).unwrap_or(false) {
    let _ = session.SetIsBorderRequired(false); // Ignore E_ACCESSDENIED on unpackaged Win11
}
session.StartCapture()?;
```

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| A1 | Per-application minimized behavior (e.g., Notepad vs Chrome vs Electron) on the target machine will yield a mix of `Active`/`Limited`/`Frozen` results under WGC + `PrintWindow`. | Summary / Validation | No code risk — `frame_monitor` is explicitly designed to report whichever state is empirically observed. |

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| `rustc` / `cargo` (`C:\Users\Admin\.cargo\bin\`) | Build & `cargo test` | ✓ | `1.100.0` | Invoke via full path `C:\Users\Admin\.cargo\bin\cargo.exe` if not on shell `PATH` |
| `windows` crate (`0.62.2`) | WGC / DXGI / `PrintWindow` | ✓ | `0.62.2` | Cached in `C:\Users\Admin\.cargo\registry\src\...` |
| `eframe` / `egui` (`0.37.0`) | Live preview texture | ✓ | `0.37.0` | Cached in Cargo registry |

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `cargo test` (`rustc 1.100.0`) |
| Config file | `Cargo.toml` |
| Quick run command | `C:\Users\Admin\.cargo\bin\cargo.exe test --lib capture` |
| Full suite command | `C:\Users\Admin\.cargo\bin\cargo.exe test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CAP-01 | WGC `SizeInt32` validation, odd/zero guard, `CaptureStatus` transitions on `Closed` | unit | `cargo test --lib capture::window_capture` | ❌ Wave 0 |
| CAP-02 | DXGI `ACCESS_LOST` backoff / `UNSUPPORTED` fallback state machine | unit | `cargo test --lib capture::display_capture` | ❌ Wave 0 |
| CAP-03 | `PrintWindow` 500ms timeout sandbox & zero-`BitBlt` guard | unit | `cargo test --lib capture::minimized_capture` | ❌ Wave 0 |
| CAP-04 | `frame_monitor` QPC staleness (1.5s probe, 2.5s `Frozen`), pixel hash diff, black-frame luma | unit | `cargo test --lib capture::frame_monitor` | ❌ Wave 0 |
| CAP-05 | `PreviewSlot` capacity-1 overwrite, `enabled=false` drop, `<=960x540` aspect downscale | unit | `cargo test --lib capture::preview` | ❌ Wave 0 |
| CAP-01..05 | Live WGC/DXGI/`PrintWindow` across real Windows apps (Notepad, Chrome, Explorer, minimized) | manual-only (GUI/DWM) | Run app & verify preview + 6-state badges | Manual UAT |

### Sampling Rate
- **Per task commit:** `C:\Users\Admin\.cargo\bin\cargo.exe test --lib`
- **Per wave merge:** `C:\Users\Admin\.cargo\bin\cargo.exe test` and `cargo clippy -- -D warnings`
- **Phase gate:** Full suite green + live UAT across real visible/minimized Windows apps before `/gsd-verify-work`

### Wave 0 Gaps
- [ ] `src/capture/frame_monitor.rs` — unit tests for QPC 1.5s/2.5s thresholds, pixel hash change detection, and black-frame luma detection
- [ ] `src/capture/preview.rs` — unit tests for aspect-preserving `<= 960x540` downscale math, BGRA->RGBA swizzle, and `PreviewSlot` capacity-1 overwrite
- [ ] `src/capture/minimized_capture.rs` — unit test for 500ms timeout sandbox with a simulated hung worker

## Security Domain

### Applicable ASVS Categories

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Offline desktop utility, no auth |
| V3 Session Management | no | No web/network sessions |
| V4 Access Control | yes | Respect Windows UIPI & `WDA_EXCLUDEFROMCAPTURE` / `WDA_MONITOR` boundaries; never bypass elevated/DRM windows — report `Unsupported` / `Limited` honestly |
| V5 Input Validation | yes | Validate frame dimensions (`width > 0 && height > 0`), `RowPitch >= width * 4`, checked buffer arithmetic (`checked_mul`) before slice indexing/copying |
| V6 Cryptography | no | Non-cryptographic FNV-1a hash used solely for pixel-change detection |

### Known Threat Patterns for Native Win32 Capture

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Cross-process `PrintWindow` hang / DoS | Denial of Service | Pre-check `IsHungAppWindow` + `SendMessageTimeoutW(150ms)` and run `PrintWindow` on an isolated disposable thread with 500ms `recv_timeout` |
| Integer overflow / OOB read on GPU `RowPitch` or icon/frame dimensions | Tampering / Memory Safety | Checked arithmetic (`checked_mul`) and explicit row-by-row pitch bounds validation before `slice::from_raw_parts` |
| Unbounded frame queue OOM | Denial of Service | Capacity-1 `PreviewSlot` overwrite and bounded channels |

## Sources

### Primary (HIGH confidence)
- `C:\Users\Admin\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\windows-0.62.2\Cargo.toml` — Verified exact feature flags (`Foundation_Metadata`, `Win32_Storage_Xps`, `Graphics_Capture`, etc.)
- `C:\Users\Admin\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\windows-0.62.2\src\Windows\Graphics\Capture\mod.rs` — Verified `Direct3D11CaptureFramePool::CreateFreeThreaded`, `Recreate`, `TryGetNextFrame`, `GraphicsCaptureSession::SetIsBorderRequired`, `SetIsCursorCaptureEnabled`, `Close`
- `C:\Users\Admin\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\windows-0.62.2\src\Windows\Win32\Storage\Xps\mod.rs` — Verified `PrintWindow` location and absence of `PW_RENDERFULLCONTENT` constant
- `C:\Users\Admin\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\epaint-0.37.0\src\texture_handle.rs` — Verified `TextureHandle::set` signature
- Existing codebase (`Cargo.toml`, `src/utils/com.rs`, `src/utils/clock.rs`, `src/utils/types.rs`, `src/app.rs`, `src/capture/enumeration.rs`)

## Metadata

**Confidence breakdown:**
- Standard stack & `windows 0.62.2` APIs: HIGH — verified directly against cached crate source files
- Architecture & patterns: HIGH — aligned with `03-CONTEXT.md` and Phase 1–2 foundations
- Pitfalls & Validation: HIGH — backed by verified Win32/WinRT contracts and existing test setup

**Research date:** 2026-11-25
**Valid until:** 2026-12-25 (30 days — pinned crate versions)
