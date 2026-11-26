use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Sender, bounded};
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{E_ACCESSDENIED, E_HANDLE, HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_UNSUPPORTED, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput,
    IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{HRESULT, HSTRING, Interface};

use crate::capture::backend::{
    CaptureBackend, CaptureStopHandle, RawCaptureFrame, copy_d3d11_staging_bgra,
};
use crate::capture::gpu_convert::{D3D11VideoConverter, GpuConvertTarget, bgra_to_nv12_bt709};
use crate::utils::{ActiveBackend, CaptureStatus, DisplayTarget, QpcClock, WinrtMtaGuard};

/// Bounded backoff schedule (ms) for `DXGI_ERROR_ACCESS_LOST` recovery.
const ACCESS_LOST_BACKOFF_MS: [u64; 3] = [100, 250, 500];

/// Returns bounded backoff in milliseconds for `DXGI_ERROR_ACCESS_LOST` retry `attempt` (0-indexed).
pub fn next_access_lost_backoff_ms(attempt: u32) -> u64 {
    let idx = (attempt as usize).min(ACCESS_LOST_BACKOFF_MS.len() - 1);
    ACCESS_LOST_BACKOFF_MS[idx]
}

/// Returns `true` when `DuplicateOutput` should fall back to WGC `CreateForMonitor`.
pub fn should_fallback_to_wgc(hr: HRESULT) -> bool {
    hr == DXGI_ERROR_UNSUPPORTED || hr == E_ACCESSDENIED
}

/// Outcome of a single `IDXGIOutputDuplication::AcquireNextFrame` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcquireOutcome {
    FrameReady,
    TimeoutHeartbeat,
    AccessLost,
    Fatal(HRESULT),
}

impl AcquireOutcome {
    /// Maps an acquire outcome to the corresponding `CaptureStatus` signal.
    pub fn to_capture_status(self) -> CaptureStatus {
        match self {
            AcquireOutcome::FrameReady | AcquireOutcome::TimeoutHeartbeat => CaptureStatus::Active,
            AcquireOutcome::AccessLost => CaptureStatus::Interrupted,
            AcquireOutcome::Fatal(hr) => {
                if should_fallback_to_wgc(hr) {
                    CaptureStatus::Unsupported
                } else {
                    CaptureStatus::Interrupted
                }
            }
        }
    }
}

/// Classifies `IDXGIOutputDuplication::AcquireNextFrame` `HRESULT` into an `AcquireOutcome`.
pub fn classify_acquire_result(hr: HRESULT) -> AcquireOutcome {
    if hr.is_ok() {
        AcquireOutcome::FrameReady
    } else if hr == DXGI_ERROR_WAIT_TIMEOUT {
        AcquireOutcome::TimeoutHeartbeat
    } else if hr == DXGI_ERROR_ACCESS_LOST {
        AcquireOutcome::AccessLost
    } else {
        AcquireOutcome::Fatal(hr)
    }
}

/// Adapter-matched DXGI Desktop Duplication backend with `ACCESS_LOST` recovery and WGC monitor fallback (`CAP-02`).
pub struct DxgiDisplayCapture {
    stop_handle: CaptureStopHandle,
}

impl DxgiDisplayCapture {
    /// Starts display capture on a dedicated `WinrtMtaGuard` worker thread.
    pub fn start(
        target: DisplayTarget,
        cursor_visible: bool,
        frame_tx: Sender<RawCaptureFrame>,
        status_tx: Option<Sender<CaptureStatus>>,
    ) -> Self {
        Self::start_with_gpu_target(
            target,
            cursor_visible,
            frame_tx,
            status_tx,
            Arc::new(Mutex::new(None)),
        )
    }

    /// Starts display capture with a shared optional [`GpuConvertTarget`] for GPU BGRA-to-NV12 conversion.
    pub fn start_with_gpu_target(
        target: DisplayTarget,
        cursor_visible: bool,
        frame_tx: Sender<RawCaptureFrame>,
        status_tx: Option<Sender<CaptureStatus>>,
        gpu_target: Arc<Mutex<Option<GpuConvertTarget>>>,
    ) -> Self {
        let stop_requested = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop_requested);
        let status_tx_err = status_tx.clone();

        let stop_handle = match thread::Builder::new()
            .name("ur-dxgi-display".to_string())
            .spawn(move || {
                if let Err(err) = run_display_capture_loop(
                    target,
                    cursor_visible,
                    &stop_flag,
                    &frame_tx,
                    status_tx.as_ref(),
                    &gpu_target,
                ) {
                    tracing::warn!(?target, ?err, "Display capture exited with error");
                    if let Some(tx) = &status_tx {
                        let status = if should_fallback_to_wgc(err.code()) {
                            CaptureStatus::Unsupported
                        } else {
                            CaptureStatus::Interrupted
                        };
                        let _ = tx.try_send(status);
                    }
                }
            }) {
            Ok(worker) => CaptureStopHandle::new(stop_requested, worker),
            Err(err) => {
                tracing::error!(?target, ?err, "Failed to spawn DXGI display capture thread");
                if let Some(tx) = &status_tx_err {
                    let _ = tx.try_send(CaptureStatus::Interrupted);
                }
                CaptureStopHandle::stopped(stop_requested)
            }
        };

        Self { stop_handle }
    }
}

impl CaptureBackend for DxgiDisplayCapture {
    fn backend(&self) -> ActiveBackend {
        ActiveBackend::Dxgi
    }

    fn stop(&mut self) {
        self.stop_handle.stop();
    }
}

fn resolve_target_hmonitor(target: DisplayTarget) -> HMONITOR {
    match target {
        DisplayTarget::Monitor(raw) if raw != 0 => HMONITOR(raw as *mut c_void),
        DisplayTarget::EntireDesktop | DisplayTarget::Monitor(_) => unsafe {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        },
    }
}

fn find_adapter_and_output(
    target_monitor: HMONITOR,
) -> windows::core::Result<(IDXGIAdapter1, IDXGIOutput)> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut adapter_index = 0u32;
    let mut first_output: Option<(IDXGIAdapter1, IDXGIOutput)> = None;

    while let Ok(adapter) = unsafe { factory.EnumAdapters1(adapter_index) } {
        let mut output_index = 0u32;
        while let Ok(output) = unsafe { adapter.EnumOutputs(output_index) } {
            if let Ok(desc) = unsafe { output.GetDesc() } {
                if first_output.is_none() {
                    first_output = Some((adapter.clone(), output.clone()));
                }
                if desc.Monitor == target_monitor {
                    return Ok((adapter, output));
                }
            }
            output_index += 1;
        }
        adapter_index += 1;
    }

    first_output.ok_or_else(|| windows::core::Error::from(DXGI_ERROR_UNSUPPORTED))
}

fn create_device_for_adapter(
    adapter: &IDXGIAdapter1,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let dxgi_adapter: IDXGIAdapter = adapter.cast()?;
    let mut device_opt: Option<ID3D11Device> = None;
    let mut context_opt: Option<ID3D11DeviceContext> = None;

    unsafe {
        D3D11CreateDevice(
            Some(&dxgi_adapter),
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device_opt),
            None,
            Some(&mut context_opt),
        )?;
    }

    let device = device_opt.ok_or_else(|| windows::core::Error::from(E_HANDLE))?;
    let context = context_opt.ok_or_else(|| windows::core::Error::from(E_HANDLE))?;
    Ok((device, context))
}

fn run_display_capture_loop(
    target: DisplayTarget,
    cursor_visible: bool,
    stop_flag: &AtomicBool,
    frame_tx: &Sender<RawCaptureFrame>,
    status_tx: Option<&Sender<CaptureStatus>>,
    gpu_target: &Mutex<Option<GpuConvertTarget>>,
) -> windows::core::Result<()> {
    let _winrt_guard = WinrtMtaGuard::enter_mta()?;
    let clock = QpcClock::new();
    let target_monitor = resolve_target_hmonitor(target);

    let (adapter, output) = find_adapter_and_output(target_monitor)?;
    let (d3d_device, d3d_context) = create_device_for_adapter(&adapter)?;
    let output1: IDXGIOutput1 = output.cast()?;

    let mut dupl: Option<IDXGIOutputDuplication> = None;
    let mut staging_cache: Option<(u32, u32, ID3D11Texture2D)> = None;
    let mut video_converter: Option<D3D11VideoConverter> = None;
    let mut gpu_fallback_warned = false;
    let mut access_lost_attempt = 0u32;

    while !stop_flag.load(Ordering::Acquire) {
        if dupl.is_none() {
            match unsafe { output1.DuplicateOutput(&d3d_device) } {
                Ok(new_dupl) => {
                    dupl = Some(new_dupl);
                    access_lost_attempt = 0;
                    if let Some(tx) = status_tx {
                        let _ = tx.try_send(CaptureStatus::Active);
                    }
                }
                Err(err) if should_fallback_to_wgc(err.code()) => {
                    tracing::info!(
                        ?err,
                        "DXGI DuplicateOutput unsupported/denied; falling back to WGC CreateForMonitor"
                    );
                    drop(video_converter);
                    return run_wgc_monitor_fallback(
                        target_monitor,
                        cursor_visible,
                        stop_flag,
                        frame_tx,
                        status_tx,
                        &clock,
                        gpu_target,
                    );
                }
                Err(err) if err.code() == DXGI_ERROR_ACCESS_LOST => {
                    if let Some(tx) = status_tx {
                        let _ = tx.try_send(CaptureStatus::Interrupted);
                    }
                    let wait_ms = next_access_lost_backoff_ms(access_lost_attempt);
                    access_lost_attempt = access_lost_attempt.saturating_add(1);
                    sleep_interruptible(Duration::from_millis(wait_ms), stop_flag);
                    continue;
                }
                Err(err) => return Err(err),
            }
        }

        let Some(active_dupl) = dupl.as_ref() else {
            continue;
        };

        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let acquire_hr = match unsafe { active_dupl.AcquireNextFrame(100, &mut frame_info, &mut resource) } {
            Ok(()) => HRESULT(0),
            Err(err) => err.code(),
        };

        match classify_acquire_result(acquire_hr) {
            AcquireOutcome::FrameReady => {
                access_lost_attempt = 0;
                if let Some(res) = resource
                    && let Ok(texture) = res.cast::<ID3D11Texture2D>()
                {
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    unsafe { texture.GetDesc(&mut desc) };
                    if desc.Width > 0
                        && desc.Height > 0
                        && let Some(raw_frame) = capture_texture_frame(
                            &d3d_device,
                            &d3d_context,
                            &texture,
                            desc.Width,
                            desc.Height,
                            &mut staging_cache,
                            &mut video_converter,
                            &mut gpu_fallback_warned,
                            gpu_target,
                            clock.now_hns(),
                            ActiveBackend::Dxgi,
                        )
                    {
                        let _ = frame_tx.try_send(raw_frame);
                    }
                }
                let _ = unsafe { active_dupl.ReleaseFrame() };
                if let Some(tx) = status_tx {
                    let _ = tx.try_send(CaptureStatus::Active);
                }
            }
            AcquireOutcome::TimeoutHeartbeat => {
                if let Some(tx) = status_tx {
                    let _ = tx.try_send(CaptureStatus::Active);
                }
            }
            AcquireOutcome::AccessLost => {
                let _ = unsafe { active_dupl.ReleaseFrame() };
                dupl = None;
                staging_cache = None;
                if let Some(tx) = status_tx {
                    let _ = tx.try_send(CaptureStatus::Interrupted);
                }
                let wait_ms = next_access_lost_backoff_ms(access_lost_attempt);
                access_lost_attempt = access_lost_attempt.saturating_add(1);
                sleep_interruptible(Duration::from_millis(wait_ms), stop_flag);
            }
            AcquireOutcome::Fatal(hr) => {
                let _ = unsafe { active_dupl.ReleaseFrame() };
                drop(dupl);
                if should_fallback_to_wgc(hr) {
                    drop(video_converter);
                    return run_wgc_monitor_fallback(
                        target_monitor,
                        cursor_visible,
                        stop_flag,
                        frame_tx,
                        status_tx,
                        &clock,
                        gpu_target,
                    );
                }
                return Err(windows::core::Error::from(hr));
            }
        }
    }

    Ok(())
}

fn run_wgc_monitor_fallback(
    target_monitor: HMONITOR,
    cursor_visible: bool,
    stop_flag: &AtomicBool,
    frame_tx: &Sender<RawCaptureFrame>,
    status_tx: Option<&Sender<CaptureStatus>>,
    clock: &QpcClock,
    gpu_target: &Mutex<Option<GpuConvertTarget>>,
) -> windows::core::Result<()> {
    let mut d3d_device_opt: Option<ID3D11Device> = None;
    let mut d3d_context_opt: Option<ID3D11DeviceContext> = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d3d_device_opt),
            None,
            Some(&mut d3d_context_opt),
        )?;
    }

    let d3d_device = d3d_device_opt.ok_or_else(|| windows::core::Error::from(E_HANDLE))?;
    let d3d_context = d3d_context_opt.ok_or_else(|| windows::core::Error::from(E_HANDLE))?;
    let multithread: ID3D11Multithread = d3d_device.cast()?;
    unsafe {
        let _ = multithread.SetMultithreadProtected(true);
    }

    let dxgi_device: IDXGIDevice = d3d_device.cast()?;
    let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)? };
    let winrt_device: IDirect3DDevice = inspectable.cast()?;

    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(target_monitor)? };
    let mut pool_size = item.Size()?;
    if pool_size.Width <= 0 || pool_size.Height <= 0 {
        pool_size = SizeInt32 { Width: 1, Height: 1 };
    }

    let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &winrt_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        pool_size,
    )?;
    let session = frame_pool.CreateCaptureSession(&item)?;
    configure_wgc_session_options(&session, cursor_visible);

    let (wake_tx, wake_rx) = bounded::<()>(1);
    let item_closed = Arc::new(AtomicBool::new(false));
    let item_closed_cb = Arc::clone(&item_closed);

    let frame_token = frame_pool.FrameArrived(&TypedEventHandler::<
        Direct3D11CaptureFramePool,
        windows::core::IInspectable,
    >::new(move |_, _| {
        let _ = wake_tx.try_send(());
        Ok(())
    }))?;

    let closed_token = item.Closed(&TypedEventHandler::<
        GraphicsCaptureItem,
        windows::core::IInspectable,
    >::new(move |_, _| {
        item_closed_cb.store(true, Ordering::Release);
        Ok(())
    }))?;

    struct WgcFallbackTeardown<'a> {
        frame_pool: &'a Direct3D11CaptureFramePool,
        item: &'a GraphicsCaptureItem,
        session: &'a GraphicsCaptureSession,
        frame_token: i64,
        closed_token: i64,
    }

    impl Drop for WgcFallbackTeardown<'_> {
        fn drop(&mut self) {
            let _ = self.frame_pool.RemoveFrameArrived(self.frame_token);
            let _ = self.item.RemoveClosed(self.closed_token);
            let _ = self.session.Close();
            let _ = self.frame_pool.Close();
        }
    }

    let _teardown = WgcFallbackTeardown {
        frame_pool: &frame_pool,
        item: &item,
        session: &session,
        frame_token,
        closed_token,
    };

    session.StartCapture()?;
    if let Some(tx) = status_tx {
        let _ = tx.try_send(CaptureStatus::Active);
    }

    let mut staging_cache: Option<(u32, u32, ID3D11Texture2D)> = None;
    let mut video_converter: Option<D3D11VideoConverter> = None;
    let mut gpu_fallback_warned = false;

    while !stop_flag.load(Ordering::Acquire) && !item_closed.load(Ordering::Acquire) {
        let _ = wake_rx.recv_timeout(Duration::from_millis(50));
        if stop_flag.load(Ordering::Acquire) || item_closed.load(Ordering::Acquire) {
            break;
        }

        while let Ok(frame) = frame_pool.TryGetNextFrame() {
            if stop_flag.load(Ordering::Acquire) {
                break;
            }

            let Ok(content_size) = frame.ContentSize() else {
                continue;
            };
            if content_size.Width <= 0 || content_size.Height <= 0 {
                continue;
            }

            if content_size.Width != pool_size.Width || content_size.Height != pool_size.Height {
                if let Err(err) = frame_pool.Recreate(
                    &winrt_device,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    content_size,
                ) {
                    tracing::debug!(?err, "display fallback frame_pool.Recreate failed");
                } else {
                    pool_size = content_size;
                    staging_cache = None;
                }
            }

            let Ok(surface) = frame.Surface() else {
                continue;
            };
            let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() else {
                continue;
            };
            let Ok(texture) = (unsafe { access.GetInterface::<ID3D11Texture2D>() }) else {
                continue;
            };
            if let Some(raw_frame) = capture_texture_frame(
                &d3d_device,
                &d3d_context,
                &texture,
                content_size.Width as u32,
                content_size.Height as u32,
                &mut staging_cache,
                &mut video_converter,
                &mut gpu_fallback_warned,
                gpu_target,
                clock.now_hns(),
                ActiveBackend::Wgc,
            ) {
                let _ = frame_tx.try_send(raw_frame);
            }
        }
    }

    drop(_teardown);

    if item_closed.load(Ordering::Acquire)
        && let Some(tx) = status_tx
    {
        let _ = tx.try_send(CaptureStatus::Interrupted);
    }

    Ok(())
}

fn configure_wgc_session_options(session: &GraphicsCaptureSession, cursor_visible: bool) {
    let class_name = HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession");
    let cursor_prop = HSTRING::from("IsCursorCaptureEnabled");
    if ApiInformation::IsPropertyPresent(&class_name, &cursor_prop).unwrap_or(false) {
        let _ = session.SetIsCursorCaptureEnabled(cursor_visible);
    }

    let border_prop = HSTRING::from("IsBorderRequired");
    if ApiInformation::IsPropertyPresent(&class_name, &border_prop).unwrap_or(false) {
        let _ = session.SetIsBorderRequired(false);
    }
}

#[allow(clippy::too_many_arguments)]
fn capture_texture_frame(
    d3d_device: &ID3D11Device,
    d3d_context: &ID3D11DeviceContext,
    src_texture: &ID3D11Texture2D,
    src_w: u32,
    src_h: u32,
    staging_cache: &mut Option<(u32, u32, ID3D11Texture2D)>,
    video_converter: &mut Option<D3D11VideoConverter>,
    gpu_fallback_warned: &mut bool,
    gpu_target: &Mutex<Option<GpuConvertTarget>>,
    qpc_hns: u64,
    backend: ActiveBackend,
) -> Option<RawCaptureFrame> {
    let target_opt = gpu_target.lock().ok().and_then(|g| *g);
    if let Some(target) = target_opt {
        if video_converter.is_none() && !*gpu_fallback_warned {
            match D3D11VideoConverter::new(d3d_device.clone(), d3d_context.clone()) {
                Ok(conv) => *video_converter = Some(conv),
                Err(err) => {
                    tracing::warn!(
                        ?err,
                        "D3D11VideoConverter init failed in display capture; falling back to CPU BT.709 NV12"
                    );
                    *gpu_fallback_warned = true;
                }
            }
        }
        if let Some(conv) = video_converter.as_mut() {
            match conv.convert_bgra_texture_to_nv12(
                src_texture,
                src_w,
                src_h,
                target.width,
                target.height,
            ) {
                Ok(nv12) => {
                    return Some(RawCaptureFrame::new_nv12(
                        target.width,
                        target.height,
                        nv12,
                        qpc_hns,
                        backend,
                    ));
                }
                Err(err) => {
                    if !*gpu_fallback_warned {
                        tracing::warn!(
                            ?err,
                            "VideoProcessorBlt NV12 conversion failed in display capture; falling back to CPU BT.709 NV12"
                        );
                        *gpu_fallback_warned = true;
                    }
                    *video_converter = None;
                }
            }
        }
    }

    let bgra = copy_texture_to_bgra(
        d3d_device,
        d3d_context,
        src_texture,
        src_w,
        src_h,
        staging_cache,
    )
    .ok()?;

    if let Some(target) = target_opt {
        let nv12 = bgra_to_nv12_bt709(&bgra, src_w, src_h, target.width, target.height).ok()?;
        Some(RawCaptureFrame::new_nv12(
            target.width,
            target.height,
            nv12,
            qpc_hns,
            backend,
        ))
    } else {
        Some(RawCaptureFrame::new_bgra(
            src_w,
            src_h,
            bgra,
            qpc_hns,
            backend,
        ))
    }
}

fn copy_texture_to_bgra(
    d3d_device: &ID3D11Device,
    d3d_context: &ID3D11DeviceContext,
    src_texture: &ID3D11Texture2D,
    width: u32,
    height: u32,
    staging_cache: &mut Option<(u32, u32, ID3D11Texture2D)>,
) -> windows::core::Result<Vec<u8>> {
    let needs_new = !matches!(
        staging_cache,
        Some((cw, ch, _)) if *cw == width && *ch == height
    );

    if needs_new {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut new_staging: Option<ID3D11Texture2D> = None;
        unsafe { d3d_device.CreateTexture2D(&desc, None, Some(&mut new_staging))? };
        let staging = new_staging.ok_or_else(|| windows::core::Error::from(E_HANDLE))?;
        *staging_cache = Some((width, height, staging));
    }

    let (_, _, staging) = staging_cache
        .as_ref()
        .ok_or_else(|| windows::core::Error::from(E_HANDLE))?;

    unsafe { d3d_context.CopyResource(staging, src_texture) };

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { d3d_context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))? };

    let copy_res = unsafe {
        copy_d3d11_staging_bgra(mapped.pData.cast::<u8>(), mapped.RowPitch, width, height)
    };
    unsafe { d3d_context.Unmap(staging, 0) };

    copy_res.map_err(|_| windows::core::Error::from(E_HANDLE))
}

fn sleep_interruptible(duration: Duration, stop_flag: &AtomicBool) {
    let step = Duration::from_millis(25);
    let mut remaining = duration;
    while !remaining.is_zero() && !stop_flag.load(Ordering::Acquire) {
        let chunk = remaining.min(step);
        thread::sleep(chunk);
        remaining = remaining.saturating_sub(chunk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::S_OK;

    #[test]
    fn access_lost_backoff_is_monotonic_and_capped() {
        assert_eq!(next_access_lost_backoff_ms(0), 100);
        assert_eq!(next_access_lost_backoff_ms(1), 250);
        assert_eq!(next_access_lost_backoff_ms(2), 500);
        assert_eq!(next_access_lost_backoff_ms(10), 500);
    }

    #[test]
    fn fallback_classification_matches_unsupported_and_access_denied() {
        assert!(should_fallback_to_wgc(DXGI_ERROR_UNSUPPORTED));
        assert!(should_fallback_to_wgc(E_ACCESSDENIED));
        assert!(!should_fallback_to_wgc(DXGI_ERROR_ACCESS_LOST));
        assert!(!should_fallback_to_wgc(DXGI_ERROR_WAIT_TIMEOUT));
    }

    #[test]
    fn acquire_result_classifies_timeout_heartbeat_and_access_lost() {
        let ok = classify_acquire_result(S_OK);
        assert_eq!(ok, AcquireOutcome::FrameReady);
        assert_eq!(ok.to_capture_status(), CaptureStatus::Active);

        let timeout = classify_acquire_result(DXGI_ERROR_WAIT_TIMEOUT);
        assert_eq!(timeout, AcquireOutcome::TimeoutHeartbeat);
        assert_eq!(timeout.to_capture_status(), CaptureStatus::Active);

        let lost = classify_acquire_result(DXGI_ERROR_ACCESS_LOST);
        assert_eq!(lost, AcquireOutcome::AccessLost);
        assert_eq!(lost.to_capture_status(), CaptureStatus::Interrupted);

        let denied = classify_acquire_result(E_ACCESSDENIED);
        assert_eq!(denied, AcquireOutcome::Fatal(E_ACCESSDENIED));
        assert_eq!(denied.to_capture_status(), CaptureStatus::Unsupported);
    }
}
