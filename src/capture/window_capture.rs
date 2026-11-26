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
use windows::Win32::Foundation::{E_ACCESSDENIED, E_HANDLE, E_INVALIDARG, HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{HRESULT, HSTRING, Interface};

use crate::capture::backend::{
    CaptureBackend, CaptureStopHandle, RawCaptureFrame, copy_d3d11_staging_bgra,
};
use crate::capture::gpu_convert::{D3D11VideoConverter, GpuConvertTarget, bgra_to_nv12_bt709};
use crate::utils::{ActiveBackend, CaptureStatus, QpcClock, WindowId, WinrtMtaGuard};

/// `ERROR_INVALID_WINDOW_HANDLE` (0x80070578) as an `HRESULT`.
const HRESULT_INVALID_WINDOW_HANDLE: HRESULT = HRESULT(0x8007_0578_u32 as i32);
/// `RO_E_CLOSED` (0x80000013) as an `HRESULT`.
const HRESULT_RO_E_CLOSED: HRESULT = HRESULT(0x8000_0013_u32 as i32);

/// Validates WGC `SizeInt32` dimensions, rejecting zero or negative values.
pub fn validate_capture_size(width: i32, height: i32) -> Option<(u32, u32)> {
    if width > 0 && height > 0 {
        Some((width as u32, height as u32))
    } else {
        None
    }
}

/// Returns `true` only when `incoming` has positive dimensions that differ from `current`.
pub fn should_recreate_pool(current: SizeInt32, incoming: SizeInt32) -> bool {
    incoming.Width > 0
        && incoming.Height > 0
        && (incoming.Width != current.Width || incoming.Height != current.Height)
}

/// Maps a WinRT/WGC `HRESULT` failure to an honest `CaptureStatus`.
pub fn classify_wgc_hresult(hr: HRESULT) -> CaptureStatus {
    if hr == E_ACCESSDENIED {
        CaptureStatus::Unsupported
    } else if hr == E_HANDLE
        || hr == E_INVALIDARG
        || hr == HRESULT_INVALID_WINDOW_HANDLE
        || hr == HRESULT_RO_E_CLOSED
    {
        CaptureStatus::Interrupted
    } else {
        CaptureStatus::Unsupported
    }
}

/// Windows Graphics Capture backend for individual application windows (`CAP-01`, `D-04`).
pub struct WgcWindowCapture {
    stop_handle: CaptureStopHandle,
}

impl WgcWindowCapture {
    /// Starts WGC window capture on a dedicated `WinrtMtaGuard` worker thread.
    pub fn start(
        window_id: WindowId,
        cursor_visible: bool,
        frame_tx: Sender<RawCaptureFrame>,
        status_tx: Option<Sender<CaptureStatus>>,
    ) -> Self {
        Self::start_with_gpu_target(
            window_id,
            cursor_visible,
            frame_tx,
            status_tx,
            Arc::new(Mutex::new(None)),
        )
    }

    /// Starts WGC window capture with a shared optional [`GpuConvertTarget`] for GPU BGRA-to-NV12 conversion.
    pub fn start_with_gpu_target(
        window_id: WindowId,
        cursor_visible: bool,
        frame_tx: Sender<RawCaptureFrame>,
        status_tx: Option<Sender<CaptureStatus>>,
        gpu_target: Arc<Mutex<Option<GpuConvertTarget>>>,
    ) -> Self {
        let stop_requested = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop_requested);
        let status_tx_err = status_tx.clone();

        let stop_handle = match thread::Builder::new()
            .name(format!("ur-wgc-win-{}", window_id.0))
            .spawn(move || {
                if let Err(err) = run_wgc_window_loop(
                    window_id,
                    cursor_visible,
                    &stop_flag,
                    &frame_tx,
                    status_tx.as_ref(),
                    &gpu_target,
                ) {
                    let mapped = classify_wgc_hresult(err.code());
                    tracing::warn!(
                        hwnd = window_id.0,
                        ?err,
                        status = ?mapped,
                        "WGC window capture exited with error"
                    );
                    if let Some(tx) = &status_tx {
                        let _ = tx.try_send(mapped);
                    }
                }
            }) {
            Ok(worker) => CaptureStopHandle::new(stop_requested, worker),
            Err(err) => {
                tracing::error!(
                    hwnd = window_id.0,
                    ?err,
                    "Failed to spawn WGC window capture thread"
                );
                if let Some(tx) = &status_tx_err {
                    let _ = tx.try_send(CaptureStatus::Interrupted);
                }
                CaptureStopHandle::stopped(stop_requested)
            }
        };

        Self { stop_handle }
    }
}

impl CaptureBackend for WgcWindowCapture {
    fn backend(&self) -> ActiveBackend {
        ActiveBackend::Wgc
    }

    fn stop(&mut self) {
        self.stop_handle.stop();
    }
}

fn run_wgc_window_loop(
    window_id: WindowId,
    cursor_visible: bool,
    stop_flag: &AtomicBool,
    frame_tx: &Sender<RawCaptureFrame>,
    status_tx: Option<&Sender<CaptureStatus>>,
    gpu_target: &Mutex<Option<GpuConvertTarget>>,
) -> windows::core::Result<()> {
    let _winrt_guard = WinrtMtaGuard::enter_mta()?;
    let clock = QpcClock::new();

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
    let hwnd = HWND(window_id.0 as *mut c_void);
    let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };

    let (wake_tx, wake_rx) = bounded::<()>(1);
    let closed_flag = Arc::new(AtomicBool::new(false));
    let closed_flag_cb = Arc::clone(&closed_flag);
    let wake_tx_closed = wake_tx.clone();
    let closed_token = item.Closed(&TypedEventHandler::new(move |_, _| {
        closed_flag_cb.store(true, Ordering::Release);
        let _ = wake_tx_closed.try_send(());
        Ok(())
    }))?;

    let raw_size = item.Size()?;
    let mut pool_size = SizeInt32 {
        Width: raw_size.Width.max(1),
        Height: raw_size.Height.max(1),
    };

    let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &winrt_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        pool_size,
    )?;
    let session: GraphicsCaptureSession = frame_pool.CreateCaptureSession(&item)?;

    // D-04: OS-guarded cursor capture and borderless capture on Win11+.
    let session_type = HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession");
    if ApiInformation::IsPropertyPresent(&session_type, &HSTRING::from("IsCursorCaptureEnabled"))
        .unwrap_or(false)
        && let Err(err) = session.SetIsCursorCaptureEnabled(cursor_visible)
    {
        tracing::debug!(?err, "SetIsCursorCaptureEnabled failed; continuing");
    }
    if ApiInformation::IsPropertyPresent(&session_type, &HSTRING::from("IsBorderRequired"))
        .unwrap_or(false)
        && let Err(err) = session.SetIsBorderRequired(false)
    {
        tracing::debug!(
            ?err,
            "SetIsBorderRequired(false) unsupported or E_ACCESSDENIED; continuing"
        );
    }

    // Zero-lock FrameArrived callback: only signals the bounded(1) wake channel.
    let wake_tx_frame = wake_tx;
    let frame_token = frame_pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
        let _ = wake_tx_frame.try_send(());
        Ok(())
    }))?;

    session.StartCapture()?;

    let mut staging_tex: Option<(u32, u32, ID3D11Texture2D)> = None;
    let mut video_converter: Option<D3D11VideoConverter> = None;
    let mut gpu_fallback_warned = false;

    while !stop_flag.load(Ordering::Acquire) {
        if closed_flag.load(Ordering::Acquire) {
            if let Some(tx) = status_tx {
                let _ = tx.try_send(CaptureStatus::Interrupted);
            }
            break;
        }

        let _ = wake_rx.recv_timeout(Duration::from_millis(100));
        if stop_flag.load(Ordering::Acquire) {
            break;
        }
        if closed_flag.load(Ordering::Acquire) {
            if let Some(tx) = status_tx {
                let _ = tx.try_send(CaptureStatus::Interrupted);
            }
            break;
        }

        while let Ok(frame) = frame_pool.TryGetNextFrame() {
            if stop_flag.load(Ordering::Acquire) {
                break;
            }

            let content_size = match frame.ContentSize() {
                Ok(sz) => sz,
                Err(_) => continue,
            };

            let Some((w, h)) = validate_capture_size(content_size.Width, content_size.Height)
            else {
                continue;
            };

            if should_recreate_pool(pool_size, content_size) {
                if let Err(err) = frame_pool.Recreate(
                    &winrt_device,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    content_size,
                ) {
                    tracing::debug!(?err, "frame_pool.Recreate failed");
                } else {
                    pool_size = content_size;
                }
            }

            let Ok(surface) = frame.Surface() else {
                continue;
            };
            let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() else {
                continue;
            };
            let Ok(src_tex) = (unsafe { access.GetInterface::<ID3D11Texture2D>() }) else {
                continue;
            };
            let mut src_desc = D3D11_TEXTURE2D_DESC::default();
            unsafe {
                src_tex.GetDesc(&mut src_desc);
            }
            let copy_w = w.min(src_desc.Width);
            let copy_h = h.min(src_desc.Height);
            if copy_w == 0 || copy_h == 0 {
                continue;
            }

            let target_opt = gpu_target.lock().ok().and_then(|g| *g);
            if let Some(target) = target_opt {
                if video_converter.is_none() && !gpu_fallback_warned {
                    match D3D11VideoConverter::new(d3d_device.clone(), d3d_context.clone()) {
                        Ok(conv) => video_converter = Some(conv),
                        Err(err) => {
                            tracing::warn!(
                                ?err,
                                "D3D11VideoConverter init failed in WGC window capture; falling back to CPU BT.709 NV12"
                            );
                            gpu_fallback_warned = true;
                        }
                    }
                }
                if let Some(conv) = video_converter.as_mut() {
                    match conv.convert_bgra_texture_to_nv12(
                        &src_tex,
                        copy_w,
                        copy_h,
                        target.width,
                        target.height,
                    ) {
                        Ok(nv12) => {
                            let _ = frame_tx.try_send(RawCaptureFrame::new_nv12(
                                target.width,
                                target.height,
                                nv12,
                                clock.now_hns(),
                                ActiveBackend::Wgc,
                            ));
                            continue;
                        }
                        Err(err) => {
                            if !gpu_fallback_warned {
                                tracing::warn!(
                                    ?err,
                                    "VideoProcessorBlt NV12 conversion failed in WGC window capture; falling back to CPU BT.709 NV12"
                                );
                                gpu_fallback_warned = true;
                            }
                            video_converter = None;
                        }
                    }
                }
            }

            let needs_new_staging = staging_tex
                .as_ref()
                .is_none_or(|(sw, sh, _)| *sw != copy_w || *sh != copy_h);
            if needs_new_staging {
                match create_staging_texture(&d3d_device, copy_w, copy_h) {
                    Ok(tex) => staging_tex = Some((copy_w, copy_h, tex)),
                    Err(err) => {
                        tracing::warn!(
                            ?err,
                            copy_w,
                            copy_h,
                            "Failed to allocate D3D11 staging texture"
                        );
                        continue;
                    }
                }
            }

            if let Some((_, _, ref staging)) = staging_tex {
                let src_box = D3D11_BOX {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: copy_w,
                    bottom: copy_h,
                    back: 1,
                };
                unsafe {
                    d3d_context.CopySubresourceRegion(
                        staging,
                        0,
                        0,
                        0,
                        0,
                        &src_tex,
                        0,
                        Some(&src_box),
                    );
                }
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                let map_res =
                    unsafe { d3d_context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) };
                if map_res.is_ok() {
                    let copy_res = unsafe {
                        copy_d3d11_staging_bgra(
                            mapped.pData.cast::<u8>(),
                            mapped.RowPitch,
                            copy_w,
                            copy_h,
                        )
                    };
                    unsafe {
                        d3d_context.Unmap(staging, 0);
                    }
                    if let Ok(bgra) = copy_res {
                        if let Some(target) = target_opt {
                            if let Ok(nv12) = bgra_to_nv12_bt709(
                                &bgra,
                                copy_w,
                                copy_h,
                                target.width,
                                target.height,
                            ) {
                                let _ = frame_tx.try_send(RawCaptureFrame::new_nv12(
                                    target.width,
                                    target.height,
                                    nv12,
                                    clock.now_hns(),
                                    ActiveBackend::Wgc,
                                ));
                            }
                        } else {
                            let _ = frame_tx.try_send(RawCaptureFrame::new_bgra(
                                copy_w,
                                copy_h,
                                bgra,
                                clock.now_hns(),
                                ActiveBackend::Wgc,
                            ));
                        }
                    }
                }
            }
        }
    }

    // Strict teardown order: remove event tokens -> session.Close() -> frame_pool.Close()
    // -> drop WinRT/D3D11 objects before WinrtMtaGuard drops.
    let _ = frame_pool.RemoveFrameArrived(frame_token);
    let _ = item.RemoveClosed(closed_token);
    let _ = session.Close();
    let _ = frame_pool.Close();

    drop(video_converter);
    drop(staging_tex);
    drop(session);
    drop(frame_pool);
    drop(item);
    drop(winrt_device);
    drop(dxgi_device);
    drop(d3d_context);
    drop(d3d_device);

    Ok(())
}

fn create_staging_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> windows::core::Result<ID3D11Texture2D> {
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
    let mut tex = None;
    unsafe {
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
    }
    tex.ok_or_else(|| windows::core::Error::from(E_HANDLE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_capture_size_rejects_zero_and_negative() {
        assert_eq!(validate_capture_size(0, 1080), None);
        assert_eq!(validate_capture_size(1920, 0), None);
        assert_eq!(validate_capture_size(-10, 100), None);
        assert_eq!(validate_capture_size(100, -10), None);
        assert_eq!(validate_capture_size(1280, 720), Some((1280, 720)));
    }

    #[test]
    fn classify_wgc_hresult_maps_access_denied_and_closed_hwnd() {
        assert_eq!(
            classify_wgc_hresult(E_ACCESSDENIED),
            CaptureStatus::Unsupported
        );
        assert_eq!(
            classify_wgc_hresult(E_HANDLE),
            CaptureStatus::Interrupted
        );
        assert_eq!(
            classify_wgc_hresult(HRESULT_INVALID_WINDOW_HANDLE),
            CaptureStatus::Interrupted
        );
        assert_eq!(
            classify_wgc_hresult(HRESULT_RO_E_CLOSED),
            CaptureStatus::Interrupted
        );
    }

    #[test]
    fn should_recreate_pool_only_on_positive_dimension_changes() {
        let cur = SizeInt32 {
            Width: 1280,
            Height: 720,
        };
        assert!(!should_recreate_pool(cur, cur));
        assert!(!should_recreate_pool(
            cur,
            SizeInt32 {
                Width: 0,
                Height: 720,
            }
        ));
        assert!(!should_recreate_pool(
            cur,
            SizeInt32 {
                Width: 1280,
                Height: -1,
            }
        ));
        assert!(should_recreate_pool(
            cur,
            SizeInt32 {
                Width: 1920,
                Height: 1080,
            }
        ));
    }
}
