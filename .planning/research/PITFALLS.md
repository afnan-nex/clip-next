# Pitfalls Research

**Domain:** Native Windows x64 Screen/Window Recorder & FFmpeg Pipe/Compression Application (Rust + `egui`/`eframe` + WGC/DXGI + WASAPI + Bundled FFmpeg/FFprobe)
**Researched:** 2026-11-25
**Confidence:** MEDIUM (verified via Microsoft Learn Win32/WinRT documentation, FFmpeg docs, Rust `winit`/`egui`/`windows-rs` issue analyses, and empirical validation against local `ffmpeg 9.0.2`; `Context7` MCP unavailable)

## Critical Pitfalls

### Pitfall 1: Main-Thread COM Apartment Conflict (`OleInitialize` STA vs. WinRT/WASAPI MTA)

**What goes wrong:**
Calling `RoInitialize(RO_INIT_MULTITHREADED)` or `CoInitializeEx(None, COINIT_MULTITHREADED)` before or on the `eframe`/`winit` UI thread causes `OleInitialize` inside `winit` to fail with `RPC_E_CHANGED_MODE` (`0x80010106`), panicking at startup or silently breaking Windows drag-and-drop and clipboard support. Conversely, initializing `Direct3D11CaptureFramePool::Create` on a background MTA worker thread without a `DispatcherQueue` fails or never fires `FrameArrived` because `Create` requires an active message-pumping `DispatcherQueue`.

**Why it happens:**
`winit` (underlying `eframe`) requires a Single-Threaded Apartment (STA) on the GUI thread via `OleInitialize`. Meanwhile, Windows Graphics Capture (`CreateFreeThreaded`) and WASAPI capture workers want Multi-Threaded Apartment (MTA) threads to avoid pumping Win32 UI messages or blocking the UI loop.

**How to avoid:**
- Keep the `eframe::run_native` main thread strictly untouched by WinRT/WASAPI MTA initialization; let `winit` own its STA apartment.
- Run WGC, DXGI Desktop Duplication, and WASAPI capture on dedicated `std::thread` workers that call `RoInitialize(RO_INIT_MULTITHREADED)` (for WGC) or `CoInitializeEx(None, COINIT_MULTITHREADED)` (for WASAPI) on thread entry.
- Always instantiate WGC frame pools with `Direct3D11CaptureFramePool::CreateFreeThreaded` rather than `Create` so `FrameArrived` runs on WGC's internal worker thread without needing a `DispatcherQueue`.

**Warning signs:**
- Startup panics or `HRESULT 0x80010106` (`RPC_E_CHANGED_MODE`) in debug logs.
- `FrameArrived` callback never fires after `session.StartCapture()` succeeds.
- Clipboard paste or file drag-and-drop stops working in `egui`.

**Phase to address:**
Phase 1 (Rust Foundation) for thread/apartment architecture rules, enforced in Phase 3 (Capture PoC) and Phase 5 (Audio Recording).

---

### Pitfall 2: Minimized-Window Capture Illusions, `PrintWindow` Deadlocks, and `BitBlt` Occlusion Leaks

**What goes wrong:**
1. **WGC minimization freeze:** When a target window is minimized (`IsIconic`), Windows Desktop Window Manager (DWM) suspends or tears down its offscreen composition surface, and GPU/Chromium/Electron apps explicitly throttle their render loops (`Present` stops). WGC stops firing `FrameArrived` or returns repeated stale frames while the recording timer keeps ticking.
2. **`PrintWindow(PW_RENDERFULLCONTENT)` cross-process deadlock:** Calling `PrintWindow` with `PW_RENDERFULLCONTENT` (`0x00000002`) forces synchronous cross-process IPC into the target window's UI thread and DirectComposition/GPU process. If a Chromium/Electron GPU process or target UI thread is locked, hung, or waiting on a nested message loop, `PrintWindow` blocks the calling thread indefinitely (Windows provides no timeout parameter on `PrintWindow`).
3. **`BitBlt` false positives:** `BitBlt` against a window DC captures desktop-composited screen pixels; when occluded it captures overlying windows (or `WDA_EXCLUDEFROMCAPTURE` blackout), and when minimized it returns blank/garbage or stale non-client artifacts.

**Why it happens:**
Windows provides no universal API that forces arbitrary minimized applications to keep rendering offscreen pixels. Developers either treat WGC's lack of errors as "active capture" or run `PrintWindow` on the capture/UI thread assuming it behaves like a passive texture read.

**How to avoid:**
- **Do not use `BitBlt` for minimized capture** (reserve only for opt-in legacy GDI visible-window fallback).
- **Treat frame freshness as a measured signal, not an assumption:** Track `FrameArrived` inter-arrival delta, check `IsIconic(hwnd)` and `DWMWA_CLOAKED`, and compute a lightweight fast hash (e.g., sampled pixel checksum/perceptual diff) across frames to detect both frozen frames and all-black (`WDA_MONITOR`) frames, transitioning `CaptureStatus` cleanly between `Active`, `Limited`, `Frozen`, and `Interrupted`.
- **Sandbox `PrintWindow` compatibility probes:** Never call `PrintWindow` on the UI or main capture loop. Probe first with `IsHungAppWindow(hwnd)` and `SendMessageTimeoutW(..., WM_NULL, ..., SMTO_ABORTIFHUNG, 150ms)`. Execute any `PrintWindow` fallback on an isolated, disposable worker thread with a strict watchdog timeout (e.g., 500–1000 ms); if it times out, mark that `HWND`/process as `Unsupported`/`Limited` for `PrintWindow` and do not re-invoke it.
- **Explicitly document and prompt:** Surface honest UI warnings suggesting restoring (or merely occluding behind another window rather than minimizing) apps whose renderers throttle on `IsIconic`.

**Warning signs:**
- Recorder thread hangs permanently on Windows/Electron/Chrome minimize tests or fails to cancel when user clicks Stop.
- Recording progress timer advances while output video stays frozen on the pre-minimize frame.
- `PrintWindow` returns `TRUE` with an all-black buffer on hardware-accelerated apps.

**Phase to address:**
Phase 3 (Capture Proof of Concept — must be validated before investing in full UI or compression, per PRD Section 20).

---

### Pitfall 3: WGC Runtime Traps (`IsBorderRequired`, Odd/Zero `ContentSize`, Mid-Stream Resize, HDR Washout, Teardown Deadlock)

**What goes wrong:**
- **OS build crashes on `IsBorderRequired` / `IsCursorCaptureEnabled`:** Calling `GraphicsCaptureSession::IsBorderRequired` (added in Build 20348 / Windows 11) on Windows 10 1903–22H2 (Builds 18362–19045) throws `E_NOINTERFACE` (`0x80004002`). On Windows 11, calling `IsBorderRequired(false)` from an unpackaged Win32 `.exe` without `graphicsCaptureWithoutBorder` capability or `GraphicsCaptureAccess::RequestAccessAsync(Borderless)` throws `E_ACCESSDENIED` (`0x80070005`).
- **Zero/odd `ContentSize` crashes & pipe corruption:** Minimizing or resizing a window can yield `frame.ContentSize()` of `0x0` (causing `Direct3D11CaptureFramePool::Recreate` to fail with `E_INVALIDARG` or DXGI errors) or odd dimensions (`1279x721`), which cause `libx264 -pix_fmt yuv420p` to fail immediately (`Task finished with error code: -542398533`). Worse, resizing a window mid-recording changes frame byte size, corrupting or crashing a fixed-dimensions `-f rawvideo -s WxH` FFmpeg named pipe.
- **HDR blown-out capture:** If Windows HDR is enabled and the pool uses `R16G16B16A16Float` without an HDR-to-SDR tone-mapping shader, downstream 8-bit SDR pipelines produce wildly overexposed/washed-out video and 8 bytes/pixel stride mismatches.
- **Teardown RPC deadlock:** Calling `session.Close()` while holding a mutex shared with the `FrameArrived` callback deadlocks because `Close()` performs a synchronous COM/RPC flush waiting for in-flight `FrameArrived` handlers to return.

**Why it happens:**
WinRT metadata contracts vary across Windows 10 1903+ and Windows 11, window geometry is asynchronous and unconstrained by codec macroblock rules, and `rawvideo` streams carry no per-frame resolution headers.

**How to avoid:**
- Guard `IsCursorCaptureEnabled` (Win10 2004 / 19041+) and `IsBorderRequired` (Build 20348+) using `ApiInformation::IsPropertyPresent`, and treat `E_ACCESSDENIED` on `IsBorderRequired` as non-fatal (accept the Windows yellow border gracefully).
- Initialize `D3D11CreateDevice` with `D3D11_CREATE_DEVICE_BGRA_SUPPORT` (mandatory for WinRT/DXGI surface interop).
- Request `DirectXPixelFormat::B8G8R8A8UIntNormalized` on the frame pool so DWM performs automatic HDR-to-SDR tone mapping when Windows HDR is active (deferring native 10-bit HDR capture to post-v1).
- In `FrameArrived`: ignore frames with `ContentSize.Width <= 0 || ContentSize.Height <= 0`, debounce `frame_pool.Recreate` on rapid drag-resizing (50–100 ms), subscribe to `GraphicsCaptureItem.Closed`, and **lock the recording session output canvas to even dimensions** (`width & !1`, `height & !1` or pad/letterbox scaled frames into the fixed canvas before writing to the FFmpeg pipe).
- **Teardown order & zero-lock callback:** Inside `FrameArrived`, only call `TryGetNextFrame()` and `try_send` to a bounded channel (never lock application state mutexes). On stop, close `session.Close()` first, then `frame_pool.Close()`, then drop `item` and D3D11 objects.

**Warning signs:**
- Crash when testing on Windows 10 22H2 (19045) or unpackaged Release binary on Windows 11.
- Diagonal tearing/garbled colors or broken pipe when resizing a captured browser window during recording.
- Hang when clicking Stop during active high-FPS capture.

**Phase to address:**
Phase 3 (Capture PoC) for WGC lifecycle, HDR `B8G8R8A8UIntNormalized`, and resize/zero-size guards; Phase 4 (Video Recording) for fixed even-dimension canvas normalization before piping to FFmpeg.

---

### Pitfall 4: DXGI Desktop Duplication Fails on Hybrid Laptops (`DXGI_ERROR_UNSUPPORTED`) & Secure Desktop (`DXGI_ERROR_ACCESS_LOST`)

**What goes wrong:**
On hybrid laptops (NVIDIA Optimus / AMD Switchable Graphics), creating a default D3D11 device (which Windows often binds to the high-performance dGPU) and calling `IDXGIOutput1::DuplicateOutput` on an internal laptop panel wired to the iGPU fails immediately with `DXGI_ERROR_UNSUPPORTED` (`0x887A0004`). Additionally, UAC prompts, lock screen, Ctrl+Alt+Del, fullscreen exclusive games, or monitor mode changes invalidate the duplication session with `DXGI_ERROR_ACCESS_LOST` (`0x887A0026`), while an idle desktop returns `DXGI_ERROR_WAIT_TIMEOUT` (`0x887A0027`).

**Why it happens:**
DXGI Desktop Duplication requires the `ID3D11Device` to be created on the exact `IDXGIAdapter` physically driving the target `IDXGIOutput`. Furthermore, desktop switches (Winlogon/UAC secure desktop) tear down DWM desktop access for non-SYSTEM processes.

**How to avoid:**
- Enumerate `IDXGIFactory1::EnumAdapters1` -> `EnumOutputs`, find the adapter owning the target monitor `HMONITOR`, and pass that exact `IDXGIAdapter` with `D3D_DRIVER_TYPE_UNKNOWN` into `D3D11CreateDevice`.
- Consider using WGC `CreateForMonitor` as an automatic fallback (or primary on Windows 10 2004+) when `DuplicateOutput` returns `DXGI_ERROR_UNSUPPORTED`, since WGC delegates cross-adapter copies to DWM.
- Treat `DXGI_ERROR_WAIT_TIMEOUT` as normal (reuse last frame for CFR pacing, not an error).
- On `DXGI_ERROR_ACCESS_LOST`, release `IDXGIOutputDuplication` (and recreating `ID3D11Device` if `DXGI_ERROR_DEVICE_REMOVED`/`RESET`), enter `Limited`/`Interrupted` status during UAC/lock screen, and retry with exponential backoff until desktop access returns.

**Warning signs:**
- Display capture works on desktop PCs with a single GPU, but fails immediately with `0x887A0004` on dual-GPU laptops.
- Display recording crashes or freezes permanently when a UAC elevation dialog appears.

**Phase to address:**
Phase 3 (Capture PoC) for adapter-matched display capture and `ACCESS_LOST` recovery; Phase 8 (Optimization & Release) for hybrid-GPU verification matrix.

---

### Pitfall 5: Window Enumeration Ghosts (`ApplicationFrameWindow`, Cloaked Windows, Drop-Shadow Rects, and UIPI)

**What goes wrong:**
Naive `EnumWindows` produces unusable source lists:
1. Lists dozens of hidden/suspended UWP apps and windows on other Windows 10/11 Virtual Desktops (`DWMWA_CLOAKED != 0`).
2. Shows UWP apps (Calculator, Settings, Photos) as `ApplicationFrameHost.exe` instead of the real app process, or misses their real dimensions.
3. `GetWindowRect` includes Windows 10/11 invisible resize/drop-shadow borders (typically 7px left/right/bottom).
4. Elevated Administrator windows (Task Manager, Admin PowerShell, installers) appear in `EnumWindows` with valid `HWND`s, but `OpenProcess`, `GetProcessImageFileName`, `PrintWindow`, and even WGC fail with `ERROR_ACCESS_DENIED` / `E_ACCESSDENIED` due to User Interface Privilege Isolation (UIPI).

**Why it happens:**
Win32 `IsWindowVisible` returns `TRUE` for DWM-cloaked UWP/virtual-desktop windows, UWP apps wrap `CoreWindow` inside `ApplicationFrameWindow`, and UIPI blocks unprivileged processes from inspecting or messaging higher-integrity processes.

**How to avoid:**
- Filter `EnumWindows` with: `IsWindowVisible(hwnd)`, non-empty title or valid non-tool window (`WS_EX_TOOLWINDOW` check unless alt-tab eligible), and `DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED)` returning `0`.
- Use `DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS)` for true visible bounds rather than `GetWindowRect`.
- Detect `ApplicationFrameWindow` class name and enumerate child windows (`EnumChildWindows`) to locate the `Windows.UI.Core.CoreWindow` child's PID for accurate process name and icon lookup.
- Attempt `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, ...)` (succeeds across more integrity boundaries than `PROCESS_QUERY_INFORMATION`) and explicitly mark elevated/protected windows in the UI compatibility badge (`Limited` / "Elevated — requires matching privileges") instead of crashing or hiding them silently.

**Warning signs:**
- Source picker lists "Microsoft Text Input Application", invisible Settings windows, or empty ghost entries.
- Captured window preview or dimensions show transparent/offset padding around borders.
- Selecting Task Manager throws unhandled `ACCESS_DENIED` error.

**Phase to address:**
Phase 2 (Window Enumeration) — verified before Capture PoC.

---

### Pitfall 6: WASAPI Loopback Zero-Packet Silence Gaps & Dual-Oscillator A/V Drift

**What goes wrong:**
1. **Loopback timeline collapse:** Unlike microphones, WASAPI loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`) produces **zero packets** (`GetNextPacketSize() == 0`, `AUDCLNT_S_BUFFER_EMPTY`) whenever no application on Windows is actively playing sound (it does *not* emit `AUDCLNT_BUFFERFLAGS_SILENT` packets during global silence!). Simply appending received packets to the audio pipe turns a 10-minute recording with 3 minutes of desktop silence into a 7-minute audio track — causing severe progressive A/V desync and stalling FFmpeg's `amix` or interleaver during silent stretches.
2. **Garbage audio on `SILENT` flag:** When an active app plays digital silence, WASAPI sets `AUDCLNT_BUFFERFLAGS_SILENT`; reading the uninitialized/stale `GetBuffer` pointer instead of writing explicit zeros blasts loud static noise.
3. **Multi-clock drift:** The microphone ADC crystal, playback DAC crystal, and system video QPC clock run on independent oscillators drifting by 50–300+ ppm. Over a 30–60 minute recording, trusting sample counts (`48000` samples == `1.000000s`) produces 100 ms to >1 second of drift between mic, system audio, and video.
4. **Device removal & format surprises:** Unplugging USB audio devices or changing Windows default output throws `AUDCLNT_E_DEVICE_INVALIDATED` (`0x88890004`), and surround/7.1 or 44.1 kHz playback devices break hardcoded stereo 48 kHz assumptions.

**Why it happens:**
Loopback is tied to the Windows audio render engine mix graph (which sleeps when idle), and PC audio hardware lacks word-clock synchronization across USB mics and motherboard/GPU DACs.

**How to avoid:**
- Anchor video, system loopback, and microphone streams to a single monotonic epoch (`QueryPerformanceCounter` / `QPC`).
- Run a timed pull/mixer loop (e.g., 10–20 ms cadence) or QPC gap-filler: if no loopback packet arrived across a QPC interval, synthesize exact zero-filled PCM silence frames matching elapsed QPC duration so the loopback pipe never stalls or collapses in time.
- Check `flags & AUDCLNT_BUFFERFLAGS_SILENT != 0` and `DATA_DISCONTINUITY` on every `GetBuffer` call; emit zeros instead of reading buffer memory when `SILENT` is set.
- Correlate `IAudioClock::GetPosition` (`pu64QPCPosition`) against master QPC to detect crystal drift (>5–10 ms skew) and apply lightweight linear/sinc resampling (e.g., `rubato` or adaptive sample insertion/drop in low-energy frames) before piping PCM to FFmpeg.
- Query `IAudioClient::GetMixFormat` dynamically (`WAVEFORMATEXTENSIBLE`), downmix/upmix arbitrary channel counts (`1`/`2`/`6`/`8` ch) and resample to canonical `48000 Hz` stereo `f32le`/`s16le` before FFmpeg input; catch `AUDCLNT_E_DEVICE_INVALIDATED`, release COM handles, and seamlessly emit silence while attempting device reconnection (`IMMNotificationClient`).

**Warning signs:**
- Audio starts in sync and drifts steadily out of sync after 5–20 minutes, or jumps instantly forward after periods of desktop silence.
- Recording freezes waiting for FFmpeg when muted/silent desktop audio is enabled with `amix`.
- Unplugging a headset mid-recording panics the audio thread or terminates the whole recording.

**Phase to address:**
Phase 5 (Audio Recording & Synchronization).

---

### Pitfall 7: Multi-Named-Pipe Deadlocks with FFmpeg, Console Flashes, Rawvideo Fast-Motion, and MP4 `moov` Corruption

**What goes wrong:**
1. **Multi-pipe sequential open & buffer deadlock:** FFmpeg opens multiple `-i \\.\pipe\...` inputs **sequentially from left to right** (`CreateFileW`) and probes each stream (`analyzeduration`/`probesize`) before starting the encode loop. Blocking the main thread on `ConnectNamedPipe` in the wrong order deadlocks immediately. Even with separate threads, if Pipe A's kernel buffer fills because FFmpeg's interleaver/filtergraph (`amix`) is blocked waiting on Pipe B (e.g., silent loopback or frozen minimized window), both threads deadlock permanently.
2. **`stderr` / `stdout` pipe deadlock:** Capturing `Stdio::piped()` for FFmpeg progress (`-progress pipe:1` or `stderr`) without continuously draining *both* streams on dedicated reader threads deadlocks FFmpeg once the 4 KB–64 KB OS pipe buffer fills with encoder warnings.
3. **Synchronous Windows `WriteFile` / `ConnectNamedPipe` hang on cancel:** Calling `CloseHandle` from another thread while a worker is blocked inside synchronous `ConnectNamedPipe` or `WriteFile` hangs teardown indefinitely.
4. **Console window flash:** Spawning `ffmpeg.exe` / `ffprobe.exe` from a `#![windows_subsystem = "windows"]` GUI app flashes visible black console windows unless `CREATE_NO_WINDOW` (`0x08000000`) is set.
5. **Rawvideo CFR fast-motion & color washout:** `rawvideo` has no frame timestamps. If window capture drops from 30 FPS to 5 FPS (CPU load or minimized window), feeding only 5 frames/sec into `-f rawvideo -r 30` plays back at **6x speed** and destroys A/V sync. Converting `bgra` to `yuv420p` without explicit color matrix/range defaults to BT.601 + TV/PC mismatch, causing milky/grey blacks and shifted reds.
6. **MP4 `moov` atom corruption on crash/kill:** Killing `ffmpeg.exe` via `.kill()` / `TerminateProcess` leaves MP4 files completely unplayable (`moov atom not found`) because the `moov` index is written only on clean EOF.

**Why it happens:**
Windows named pipes have finite kernel buffers and blocking semantics, rawvideo lacks presentation timestamps, and standard MP4 requires seeking backward or finalizing at EOF.

**How to avoid:**
- Create every named pipe with `FILE_FLAG_OVERLAPPED`, generous kernel buffer sizes (e.g., 4–16 MB for video, 256 KB for audio), and a dedicated thread per pipe matching FFmpeg's left-to-right `-i` order. Store `OVERLAPPED` handles and call `CancelIoEx(hPipe, &overlapped)` + `GetOverlappedResult(..., TRUE)` before `CloseHandle` on abort.
- Spawn dedicated threads to continuously drain FFmpeg's `stdout` (`-progress pipe:1`) and `stderr` from launch until exit.
- Pass `.creation_flags(0x08000000)` (`CREATE_NO_WINDOW`, **never** `DETACHED_PROCESS` which breaks `Stdio::piped()` handle inheritance) on every `Command::new("ffmpeg" / "ffprobe")`.
- Implement a **constant-tick CFR frame pacer** on the video pipe thread: emit frames at exact `1 / fps` monotonic ticks, repeating the latest frame when no fresh frame arrived (and emitting an initial frame immediately at `t=0` so FFmpeg's probing unblocks even if the window freezes early).
- Always apply explicit BT.709 color conversion and tags: `-vf "scale=in_color_matrix=bt709:out_color_matrix=bt709:in_range=pc:out_range=tv,format=yuv420p"` plus `-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv`.
- For graceful stop, close all input named pipes cleanly (signaling EOF) — or write `q\n` to stdin if stdin is reserved for control — and wait with a timeout (e.g., 10s) before force-killing. For crash resilience, record long/risky sessions to **MKV** (or fragmented MP4 `-movflags +frag_keyframe+empty_moov`) and optionally remux (`-c copy -movflags +faststart`) to MP4 during `Finalizing`.

**Warning signs:**
- FFmpeg hangs at `0` frames encoded during startup when 2+ pipes are enabled, or freezes mid-recording after ~5–15 seconds.
- Recorded video plays faster than real time whenever target app FPS dips below target recording FPS.
- Recorded UI screenshots look noticeably washed-out (grey blacks, dull blues/reds) compared to the live window.
- Force-stopping or crashing produces a large `.mp4` file that VLC refuses to open.

**Phase to address:**
Phase 4 (Video Recording & FFmpeg Pipe Engine) for pipes, CFR pacer, color tags, and graceful stop; Phase 8 (Optimization & Release) for MKV crash recovery flow.

---

### Pitfall 8: Target-Size Compression Mistakes (Hardware `-pass 1` Trap, False Encoder Probes, Overhead Overshoot, GPL Trap)

**What goes wrong:**
1. **Hardware encoders silently ignore `-pass 1` / `-pass 2`:** Empirically verified with local `ffmpeg 9.0.2`: running `ffmpeg -c:v h264_qsv -b:v 500k -pass 1 -passlogfile qsvlog -f null -` exits `0` while producing a **0-byte `qsvlog-0.log`**! Traditional two-pass (`-pass 1` / `-pass 2`) only works on software codecs (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`), while `h264_nvenc`, `h264_qsv`, and `h264_amf` ignore FFmpeg two-pass logs and instead require encoder-specific rate-control flags (`-multipass fullres`, `-look_ahead 1`, `-preanalysis 1`).
2. **False hardware encoder detection:** Running `ffmpeg -encoders` lists `h264_nvenc`, `h264_qsv`, and `h264_amf` whenever compiled into FFmpeg, even on machines with no NVIDIA/AMD/Intel GPU! (Verified locally: `ffmpeg -encoders` listed all three, yet `h264_nvenc` failed with `Cannot load nvcuda.dll` and `h264_amf` failed with `DLL amfrt64.dll failed to open`).
3. **NVENC concurrent session exhaustion:** Consumer GeForce GPUs enforce a driver limit (historically 3, up to 5–8 on recent drivers) on simultaneous NVENC sessions (`OpenEncodeSessionEx failed: out of memory`), which triggers if the user already has ShadowPlay/OBS/Discord active.
4. **Target-size math & `passlogfile` bugs:** Omitting container overhead (1–3%), using VBR audio, failing when `ffprobe` returns `duration: "N/A"` on MKV/unfinalized streams, hitting min-QP bitrate floor (overshooting tiny target sizes), leaving stale `ffmpeg2pass-0.log` / `.mbtree` / `.cutree` files in the working directory (race condition on concurrent/sequential jobs), or feeding odd-resolution sources to `yuv420p`.
5. **FFmpeg GPLv3 licensing trap:** Standard full builds (such as `ffmpeg 9.0.2-full_build` from `gyan.dev`) compile with `--enable-gpl --enable-version3` because of `libx264`/`libx265`. Bundling GPL FFmpeg alongside a closed-source/proprietary commercial product violates GPL unless open-sourced under GPL, switched to pure LGPL FFmpeg (without `libx264`/`libx265`, relying on hardware encoders / VP9 / AV1 / OpenH264), or commercially licensed.

**Why it happens:**
FFmpeg's CLI accepts global flags like `-pass 1` without rejecting encoders that ignore them, `ffmpeg -encoders` reports compile-time capabilities rather than runtime GPU/driver availability, and target-size calculation often ignores container muxing overhead and codec floors.

**How to avoid:**
- **Startup runtime encoder probe:** Test each candidate encoder with a 1-frame `256x256` null encode (`ffmpeg -f lavfi -i color=c=black:s=256x256:d=0.1 -frames:v 1 -c:v <enc> -f null -`) at startup (using `CREATE_NO_WINDOW`) and cache actual runtime availability; auto-fallback to `libx264` (or `libvpx-vp9` / `h264_mf` if LGPL) on `OpenEncodeSessionEx` / runtime errors.
- **Encoder-specific compression strategy:** Use true two-pass (`-pass 1`/`-pass 2` with unique temp `-passlogfile <temp_uuid>`) **only** for software codecs (`libx264`, `libx265`, `libvpx-vp9`, `libaom-av1`), always deleting `*.log*`, `*.mbtree`, `*.cutree` after completion. For hardware encoders in Target Size mode, run single-pass with `-multipass fullres -rc vbr` (NVENC), `-look_ahead 1 -look_ahead_depth 40` (QSV), or `-preanalysis 1` (AMF) plus VBV (`-maxrate`/`-bufsize`) — or automatically offer software 2-pass when strict size accuracy is critical.
- **Defend bitrate calculation:** Parse duration via `ffprobe` (`format.duration` with fallback to stream duration / packet scan if `"N/A"`). Account for *all* kept audio streams using strict CBR/ABR (`-b:a`), subtract a configurable 3–5% container overhead safety margin (`0.95`–`0.97` multiplier), enforce a minimum bits-per-pixel / bitrate floor warning (suggesting downscaling or lower FPS when unachievable), enforce even output dimensions (`scale=trunc(iw/2)*2:trunc(ih/2)*2`), and run post-encode size verification (`fs::metadata().len()`).
- **Decide binary licensing early:** Explicitly align Universal Recorder's license with the bundled `ffmpeg.exe` build (`GPLv3` vs pure `LGPLv2.1` build without `libx264`/`libx265`) and ship exact `bin/licenses/` disclosures and build provenance.

**Warning signs:**
- UI lists "NVENC (Hardware)" on an Intel/AMD-only laptop and crashes when recording starts.
- Hardware "2-pass" compression runs twice as slow yet yields 0-byte passlogs and misses target size by 15–40%.
- Compressing a 1080p60 10-minute clip to 10 MB produces a 40 MB file or errors in encoder init.

**Phase to address:**
Phase 1 (Foundation — startup 1-frame FFmpeg probe & licensing decision), Phase 6 (Compression Engine — bitrate math, per-encoder pass rules, temp passlogfile cleanup, validation), Phase 8 (Optimization & Release — hardware fallback & license bundle).

---

### Pitfall 9: `egui` Preview Texture Thrashing, Unbounded Frame Memory, and UI Loop Stalls

**What goes wrong:**
- Re-allocating `egui::ColorImage` and calling `ctx.load_texture(...)` on every incoming 1080p/4K frame uploads 8–33 MB per frame, saturating CPU memory bandwidth and leaking/thrashing GPU texture allocations.
- Calling `ctx.request_repaint()` unconditionally inside `App::update` pins CPU/GPU usage near 100% even when idle or recording with preview disabled.
- Calling `EnumWindows`, `GetIconInfo`, `ffprobe`, or disk I/O synchronously inside `App::update` blocks the Windows message loop (>100 ms), causing Windows "Not Responding" ghosting and preventing `eframe` from reacting to Cancel/Stop.
- Holding uncompressed BGRA frames in unbounded queues during an encoder stall consumes gigabytes of RAM within seconds (`1920x1080x4 * 60 = ~498 MB/sec`).

**Why it happens:**
Immediate-mode GUIs execute `update()` on the main Win32 message thread, and raw uncompressed desktop frames are huge compared to encoded video.

**How to avoid:**
- Allocate **one** `egui::TextureHandle` per preview size and update it in place via `texture.set(color_image, TextureOptions::LINEAR)`.
- Downsample/convert preview frames (e.g., max 640×360 or 960×540 RGBA) on the background capture/preview worker thread using a single-slot overwrite channel (drop-oldest slot of capacity 1) capped at 15–30 Hz preview updates, calling `ctx.request_repaint()` from the background thread *only* when a new preview frame lands (or `request_repaint_after` for timers/meters).
- Enforce strict bounded channels (`crossbeam_channel::bounded(frame_queue_limit)`) between capture and pipe writer, dropping stale frames on full (`try_send`) and tracking dropped frame counters honestly in telemetry.
- Move all Win32 enumeration, icon extraction, FFprobe inspection, and file operations onto background worker threads delivering snapshots to UI state.

**Warning signs:**
- RAM climbs rapidly by hundreds of MB/sec if FFmpeg stalls or runs slower than capture FPS.
- Idle GPU/CPU usage stays at 20–40% just displaying the Dashboard.
- UI freezes briefly whenever the window list refreshes or compression starts.

**Phase to address:**
Phase 1 (Foundation — bounded channel architecture), Phase 2 (Window Enumeration — off-UI worker), Phase 3 (Capture PoC — single-slot preview `TextureHandle::set`), Phase 7 (Complete UI).

---

## Technical Debt Patterns

| Shortcut | Immediate Benefit | Long-term Cost | When Acceptable |
|----------|-------------------|----------------|-----------------|
| Calling `ffmpeg -encoders` without 1-frame runtime probe | Zero startup latency, 5 lines of code | Crashes/failures on users without matching GPU drivers (`nvcuda.dll`/`amfrt64.dll` missing) | Never |
| Passing raw capture frames directly to `egui::ColorImage` at native 4K/1080p | Simple preview implementation | Massive CPU memcpy + GPU upload thrash; tanks FPS on modest laptops | Only in quick Phase 3 PoC if capped <=15 FPS; must downsample before Phase 7 |
| Skipping QPC silence synthesis for WASAPI loopback | Simpler loopback thread (just forward packets) | Complete A/V desync whenever desktop is quiet + FFmpeg pipe deadlock | Never |
| Feeding raw `FrameArrived` directly to `-f rawvideo` pipe without CFR pacer | Fewer lines than a timed frame repeater | Fast-motion video and severe A/V drift whenever target app drops FPS or minimizes | Never |
| Recording directly to `.mp4` (non-fragmented) instead of `.mkv` or frag-MP4 | Avoids post-record remux step | Any power loss, crash, or FFmpeg hang loses the entire recording (`moov` missing) | Acceptable for short MVP tests in Phase 4 if MKV recovery lands by Phase 8 |
| Hardcoding `libx264` `-pass 1`/`-pass 2` across all compression encoders | Uniform CLI builder | Hardware encoders silently ignore `-pass` (confirmed 0-byte log on `h264_qsv`) and miss target sizes | Never |
| Copying Windows `gyan.dev` GPL `ffmpeg.exe` without license audit | Instant working `libx264`/`libx265` support | GPL copyleft violation risk if distributed closed-source without compliance | Only for internal dev; must finalize before Phase 8 packaging |

## Integration Gotchas

| Integration | Common Mistake | Correct Approach |
|-------------|----------------|------------------|
| **WGC (`Windows.Graphics.Capture`)** | Using `Create()` on background MTA thread; setting `IsBorderRequired` unconditionally; reading `R16G16B16A16Float` as `BGRA8` | Use `CreateFreeThreaded()` on MTA thread; guard properties with `ApiInformation::IsPropertyPresent`; request `B8G8R8A8UIntNormalized` for automatic DWM HDR->SDR tone mapping |
| **Win32 `PrintWindow` Fallback** | Calling `PrintWindow(PW_RENDERFULLCONTENT)` on capture/UI thread assuming it returns promptly | Probe `IsHungAppWindow` + `SendMessageTimeoutW` first; run `PrintWindow` on isolated disposable thread with hard timeout (500–1000 ms) |
| **DXGI Desktop Duplication** | Creating `D3D11Device` with default adapter (`None`) and calling `DuplicateOutput` on an iGPU monitor | Enumerate `IDXGIAdapter` owning the target `IDXGIOutput` and create `ID3D11Device` specifically for that adapter; fallback to WGC display capture if unsupported |
| **WASAPI Loopback & Mic** | Reading buffer pointer when `AUDCLNT_BUFFERFLAGS_SILENT` is set; assuming 48 kHz stereo `i16` | Zero output slice on `SILENT`/`DATA_DISCONTINUITY`; inspect `GetMixFormat` (`WAVEFORMATEXTENSIBLE`) and resample/downmix to canonical format; handle `AUDCLNT_E_DEVICE_INVALIDATED` |
| **FFmpeg Named Pipes (Win32)** | Synchronous `CreateNamedPipeW` + `Stdio::piped()` without draining `stderr`; `DETACHED_PROCESS` flag | Use `FILE_FLAG_OVERLAPPED` + per-pipe thread + `CancelIoEx` on abort; drain `stdout` & `stderr` continuously; use `CREATE_NO_WINDOW` (`0x08000000`) |
| **FFmpeg `rawvideo` Color** | Piping `bgra` to `yuv420p` without matrix/range flags | Specify `-vf "scale=in_color_matrix=bt709:out_color_matrix=bt709:in_range=pc:out_range=tv,format=yuv420p"` and `-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv` |
| **FFmpeg Two-Pass Compression** | Passing `-pass 1`/`-pass 2` to `h264_nvenc`/`h264_qsv`/`h264_amf`, or omitting `-passlogfile` | Only use `-pass 1`/`-pass 2` for software codecs with unique temp `-passlogfile`; use `-multipass fullres` (NVENC), `-look_ahead 1` (QSV), `-preanalysis 1` (AMF) |
| **Windows Defender / SmartScreen** | Shipping unsigned binary spawning bundled `ffmpeg.exe` + opening named pipes + hooking screen capture | Expect SmartScreen/heuristic flags during distribution; sign both app and installer binaries with Authenticode and avoid suspicious runtime binary extraction to `%TEMP%` |

## Performance Traps

| Trap | Symptoms | Prevention | When It Breaks |
|------|----------|------------|----------------|
| **Per-frame `CPU` `Map` + `ColorImage` upload at full resolution** | 100% single-core CPU spike, dropped capture frames, UI stutter | Downscale preview off-thread (<=720p/540p), reuse single `TextureHandle::set()`, allow disabling preview during recording | 1440p/4K @ 60 FPS on 4-core laptops |
| **Unbounded or oversized raw frame queue** | RAM climbs hundreds of MB/sec when disk/CPU encoder lags | Enforce `bounded(3..=5)` channel, drop oldest/newest frame with `try_send`, reuse pre-allocated frame buffer pool (`Vec<u8>`) | Any CPU spike or slow disk during 1080p60 capture (>30 sec) |
| **Software `swscale` `BGRA -> YUV420p` single-threaded CPU bottleneck** | `ffmpeg.exe` falls behind 60 FPS even with NVENC/QSV | Pass `-filter_threads` / `-threads`, feed `nv12` or `bgr0`/`bgra` directly when hardware encoder accepts GPU/native RGB (`h264_nvenc` supports `bgra` via `-rgb_mode yuv420`), or convert in D3D11 compute/video processor before readback | 1440p60 / 4K30+ on modest CPUs |
| **Small named pipe buffer (default 4 KB–64 KB)** | Frequent kernel context switches and micro-stalls on 1080p/4K raw frames (~8.3 MB/frame) | Set `nOutBufferSize` / `nInBufferSize` in `CreateNamedPipeW` to 8–16 MB for video pipe and write full frames cleanly | 1080p60 (~498 MB/s raw BGRA) and 4K30+ |
| **Continuous `ctx.request_repaint()` in `egui`** | Idle Dashboard burns 15–35% GPU and drains laptop battery | Repaint only on input events, new preview frame delivery, or bounded timer tick (`request_repaint_after(100ms)` for meters/clocks) | Immediate on battery-powered laptops |
| **`libaom-av1` default `-cpu-used` in Compression** | Compression job appears frozen for hours at 0.2 FPS | Set explicit `-cpu-used 4..6 -row-mt 1` (or prefer `libsvtav1` / hardware `av1_nvenc`/`av1_qsv`/`av1_amf` if offered) | Any >60s 1080p clip |

## Security Mistakes

| Mistake | Risk | Prevention |
|---------|------|------------|
| **Shell invocation (`cmd /C`) or unvalidated FFmpeg path/filename interpolation** | Command/argument injection via crafted window titles (if used in filenames/metadata) or user paths | Always invoke `Command::new(&ffmpeg_exe).args([...])` directly with discrete argument strings; sanitize window titles before building filenames; reject paths containing control characters or `..` traversal |
| **Untrusted binary hijack (`ffmpeg.exe` / `nvcuda.dll` search-path hijacking)** | Arbitrary DLL/EXE execution if relying on `PATH` or current working directory | Resolve `bin/ffmpeg.exe` and `bin/ffprobe.exe` strictly relative to `std::env::current_exe().parent()` (canonicalized), verify startup signature/version, and avoid `PATH` fallback |
| **Attempting to bypass `WDA_EXCLUDEFROMCAPTURE` / `WDA_MONITOR` or UAC secure desktop** | Violates PRD security boundaries, triggers AV/EDR blocks, risks privilege escalation flaws | Detect all-black frames / `ACCESS_DENIED` cleanly and report `Limited` / `Unsupported` status without circumvention or undocumented kernel/hook tricks |
| **Overwriting existing recordings or colliding temp `passlogfile` paths** | Silent permanent data loss of user recordings or corrupted two-pass stats | Generate unique non-colliding filenames (`timestamp + counter/UUID`), check existence atomically (`OpenOptions::create_new(true)`), and isolate temp/passlog files per job ID in `temp/<job_id>/` |

## UX Pitfalls

| Pitfall | User Impact | Better Approach |
|---------|-------------|-----------------|
| **Showing "Recording (Active)" while minimized window is frozen** | User records a 30-minute meeting/tutorial only to discover 29 minutes of static frozen frame | Real-time frame freshness detector surfaces amber/red `Frozen` badge immediately + optional toast/warning prompting user to restore or un-minimize |
| **Disabling Audio or Missing Microphone crashes or blocks Recording Start** | Laptop without mic or muted/unplugged headset makes entire app unusable | Decouple video and audio readiness; allow starting with missing devices (fall back to silence or warning badge) and hot-recover on device disconnect |
| **Target-Size Compression accepts impossible targets silently** | Compressing 1 GB 4K60 video to 5 MB either crashes encoder or returns a 35 MB blurry mess | Show pre-encode feasibility check (estimated video bitrate & BPP warning); offer resolution downscale (e.g., 1080p -> 720p) or FPS reduction before running |
| **Showing raw FFmpeg CLI errors (`Task finished with error code: -542398533`)** | Users have no idea why recording failed (`yuv420p` odd dimension or NVENC session limit) | Map common FFmpeg stderr patterns (`Cannot load nvcuda.dll`, `OpenEncodeSessionEx`, `width not divisible by 2`, `No space left on device`) to plain actionable UI guidance + one-click software fallback |
| **Silent overwrites or unclickable History entries after moving files** | Users lose files or see broken history links | Verify file presence before actions (`Play`/`Compress`), mark missing files gracefully ("File moved or deleted"), and never overwrite existing recordings |

## "Looks Done But Isn't" Checklist

- [ ] **Minimized-window capture:** Often appears working on Notepad/GDI apps — verify against minimized hardware-accelerated Chrome, Edge/Electron, DX12/Vulkan app, and verify `Frozen` badge triggers within 2–3 seconds when frame hashes stop changing.
- [ ] **Window resize during recording:** Often only tested at static startup size — verify dragging the target window edge dynamically (including odd pixel widths like `1279x721` and collapsing toward `0x0`) neither crashes WGC nor corrupts the FFmpeg rawvideo stream.
- [ ] **WASAPI loopback silence gap:** Often tested while playing YouTube music — verify a 5-minute recording containing 2 minutes of complete system silence keeps microphone and video locked in A/V sync (`< 40 ms` offset at end).
- [ ] **30-minute endurance & clock drift:** Short 15-second tests hide crystal drift and memory leaks — verify a 30-minute recording holds flat RSS memory and `< 50 ms` A/V sync across both tracks.
- [ ] **Audio device hot-unplug:** Verify unplugging a USB microphone mid-recording does *not* deadlock FFmpeg's named pipe or crash the recording session.
- [ ] **Hardware encoder startup probe:** Verify on a machine *without* NVIDIA/AMD GPU (or mocked missing DLL) that `h264_nvenc`/`h264_amf` are excluded and `libx264`/QSV works automatically without error.
- [ ] **Target-size compression accuracy:** Verify compressing both static screen text and high-motion video across MP4/MKV/WebM hits `<= target_size` (never silently overshoots), cleans up all `.log`/`.mbtree`/`.cutree` temp files, and handles videos with `duration: N/A` or zero audio tracks.
- [ ] **Unpackaged GUI Release build:** Verify `#![windows_subsystem = "windows"]` Release `.exe` launches FFmpeg/FFprobe with zero flashing console windows and works on a clean Windows VM with no Rust, OBS, or system FFmpeg on `PATH`.

## Recovery Strategies

| Pitfall | Recovery Cost | Recovery Steps |
|---------|---------------|----------------|
| **FFmpeg crash or power loss during MP4 recording** | MEDIUM | Record primary capture to `.mkv` (or fragmented MP4) in `temp/`; on startup, `Recovering` state scans orphaned temp files, runs `ffprobe`, repairs/finalizes via `ffmpeg -err_detect ignore_err -i temp.mkv -c copy recovered.mp4` without deleting the temp file until verified |
| **Hardware encoder fails mid-init or hits NVENC session limit** | LOW | Catch non-zero startup/init exit before recording starts (or immediately on `OpenEncodeSessionEx` stderr), present one-click fallback to `libx264` (software) without losing source/audio configuration |
| **Named pipe deadlock or FFmpeg hang on Stop** | LOW | After closing all input pipes (EOF) or sending `q\n`, wait up to 10s; if hung, run `CancelIoEx` on all pipe handles, `child.kill()`, mark session `Recovering`, and rescue partial `.mkv` temp output |
| **Audio device disconnects mid-recording (`AUDCLNT_E_DEVICE_INVALIDATED`)** | LOW | Keep audio named pipe alive by immediately switching producer to QPC-paced silence frames while background reconnect loop attempts device re-open; notify user non-fatally |
| **Target-size compression overshoots budget** | LOW | Detect `output_bytes > target_bytes` in post-encode check; keep original intact, inform user of overshoot, and offer one-click retry with tighter safety factor (`0.90`) or downscaled resolution |

## Pitfall-to-Phase Mapping

| Pitfall | Prevention Phase | Verification |
|---------|------------------|--------------|
| **COM STA/MTA conflict (`RPC_E_CHANGED_MODE`)** | Phase 1 (Foundation) + Phase 3 (Capture PoC) | Verify `eframe` drag/drop + clipboard work while WGC MTA thread captures frames with `CreateFreeThreaded` |
| **Console window flashes & PATH hijacking** | Phase 1 (Foundation) | Verify Release GUI binary resolves relative `bin/ffmpeg.exe` with zero console flashes on Windows 10/11 |
| **Hardware encoder probe & GPL licensing decision** | Phase 1 (Foundation) | Run startup 1-frame null probe across `nvenc`/`qsv`/`amf`; document GPL vs LGPL binary strategy |
| **Enumeration ghosts (`DWMWA_CLOAKED`, UWP, shadows, UIPI)** | Phase 2 (Window Enumeration) | Verify UWP Calculator, elevated Task Manager badge, virtual desktop cloaking, and exact `DWMWA_EXTENDED_FRAME_BOUNDS` |
| **Minimized-window freeze, `PrintWindow` hang, `BitBlt` flaw** | Phase 3 (Capture PoC) | Run test matrix (normal/minimized Chrome, Notepad, GPU app, hung test window); verify `Frozen` detection & zero UI hang |
| **WGC `IsBorderRequired`, HDR, zero/odd `ContentSize`, teardown deadlock** | Phase 3 (Capture PoC) | Test on Win10/11, toggle HDR on, drag-resize window rapidly & close target mid-capture cleanly |
| **DXGI hybrid-GPU `UNSUPPORTED` & `ACCESS_LOST`** | Phase 3 (Capture PoC) | Test display capture across UAC prompt/lock screen and multi-GPU adapter enumeration |
| **Named pipe deadlocks, `stderr` stall, CFR fast-motion, BT.709 washout, MP4 `moov`** | Phase 4 (Video Recording) | Record variable-FPS/minimized window for 5+ min via multi-pipes; verify colors, real-time duration, and clean Stop + crash MKV recovery |
| **WASAPI silence gaps, `SILENT` garbage, clock drift, hot-unplug** | Phase 5 (Audio Recording) | 30-min recording with silent periods + mid-stream mic unplug; verify `< 50 ms` A/V sync and zero static blasts |
| **Compression `-pass 1` HW trap, overhead overshoot, `duration: N/A`, BPP floor** | Phase 6 (Compression Engine) | Compress static & high-motion clips across `libx264`/`qsv`/`nvenc`/`amf`, silent video, odd-dimension clip; verify `<= target_size` & clean temp dir |
| **`egui` texture upload churn & UI thread blocking** | Phase 3 (PoC) + Phase 7 (Complete UI) | Profile 1080p60 capture with preview on/off; verify idle GPU `< 5%`, flat RSS memory, and responsive Stop/Cancel |
| **SmartScreen/AV heuristics, NVENC session fallback, extended soak, licensing** | Phase 8 (Optimization & Release) | Run 30-min soak test on clean Windows VM with no system FFmpeg; verify portable + installer + `bin/licenses/` |

## Sources

- Microsoft Learn — `Windows.Graphics.Capture` (`Direct3D11CaptureFramePool::CreateFreeThreaded`, `GraphicsCaptureSession::IsBorderRequired`, `GraphicsCaptureAccess`, `GraphicsCaptureItem::Closed`): verified via web search against `learn.microsoft.com`
- Microsoft Learn — Win32 DWM & Display Affinity (`DwmGetWindowAttribute`, `DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`, `SetWindowDisplayAffinity` `WDA_MONITOR`/`WDA_EXCLUDEFROMCAPTURE`): verified via web search against `learn.microsoft.com`
- Microsoft Learn — DXGI Desktop Duplication (`IDXGIOutput1::DuplicateOutput`, `DXGI_ERROR_UNSUPPORTED` on hybrid GPU, `DXGI_ERROR_ACCESS_LOST`, `DXGI_ERROR_WAIT_TIMEOUT`): verified via web search against `learn.microsoft.com` and hybrid-GPU developer post-mortems
- Microsoft Learn — WASAPI (`IAudioCaptureClient::GetNextPacketSize`, `AUDCLNT_BUFFERFLAGS_SILENT`, `AUDCLNT_E_DEVICE_INVALIDATED`, `IAudioClock::GetPosition`): verified via web search against `learn.microsoft.com` and OBS/Rust WASAPI capture implementations
- Microsoft Learn — Win32 Named Pipes (`CreateNamedPipeW`, `FILE_FLAG_OVERLAPPED`, `CancelIoEx`, `GetOverlappedResult`) & Process Creation (`CREATE_NO_WINDOW`): verified via web search against `learn.microsoft.com` and Rust `std::os::windows::process::CommandExt` documentation
- Empirical local validation on `ffmpeg version 9.0.2-full_build-www.gyan.dev`: verified `-encoders` false-positives (`h264_nvenc` / `h264_amf` listed yet failing `nvcuda.dll` / `amfrt64.dll`), `h264_qsv` silently writing 0-byte passlogs on `-pass 1`/`-pass 2`, `libx264` failing odd dimensions (`255x255` `yuv420p`), and `libx265` `.cutree` / `libx264` `.mbtree` sidecar files
- FFmpeg documentation & community issue trackers — `rawvideo` CFR behavior, `scale` BT.709 `in_range=pc`/`out_range=tv`, NVENC `-multipass` & session limits, MP4 `moov` atom recovery, and LGPL vs GPLv3 compliance
- `winit` / `eframe` / `egui` documentation & GitHub issues — `OleInitialize` STA vs `RO_INIT_MULTITHREADED` (`RPC_E_CHANGED_MODE`), `TextureHandle::set` vs `load_texture`, `request_repaint` patterns

---
*Pitfalls research for: Universal Recorder (Clip Next) — Native Windows Rust Screen/Window Recorder & FFmpeg Compression*
*Researched: 2026-11-25*
