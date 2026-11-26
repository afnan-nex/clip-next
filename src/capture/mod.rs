pub mod backend;
pub mod compatibility;
pub mod display_capture;
pub mod enumeration;
pub mod frame_monitor;
pub mod gpu_convert;
pub mod minimized_capture;
pub mod preview;
pub mod window_capture;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{RecvTimeoutError, bounded};
use eframe::egui;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, IsIconic, IsWindow, SW_RESTORE, ShowWindow, WINDOWPLACEMENT,
};

pub use compatibility::{CaptureStatusDescriptor, describe_status, status_guidance};
pub use display_capture::DxgiDisplayCapture;
pub use frame_monitor::{
    FROZEN_THRESHOLD_HNS, FrameFreshnessMonitor, MINIMIZED_PROBE_THRESHOLD_HNS,
    analyze_bgra_frame, analyze_nv12_frame,
};
pub use gpu_convert::GpuConvertTarget;
pub use minimized_capture::{MinimizedProbeOutcome, probe_minimized_window};
pub use preview::{
    PREVIEW_MAX_HEIGHT, PREVIEW_MAX_WIDTH, PreviewSlot, downscale_bgra_to_rgba,
    downscale_nv12_to_rgba,
};
pub use window_capture::WgcWindowCapture;

use crate::capture::backend::{
    CaptureBackend, CaptureStopHandle, PipePixelFormat, RawCaptureFrame,
};
use crate::recorder::RecordingFrameSlot;
use crate::utils::{
    AppSnapshot, QpcClock, SelectedSource, WindowId,
};
pub use crate::utils::{ActiveBackend, CaptureMetrics, CaptureStatus, PreviewFrame};

/// Restores a minimized Win32 window via `ShowWindow(hwnd, SW_RESTORE)`.
///
/// Returns `true` if `window_id` refers to a valid window handle.
pub fn restore_minimized_window(window_id: WindowId) -> bool {
    let hwnd = HWND(window_id.0 as *mut c_void);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
    }
    true
}

/// Queries the restored/normal dimensions (`rcNormalPosition`) of `window_id` via `GetWindowPlacement`.
pub fn query_window_normal_dimensions(window_id: WindowId) -> Option<(u32, u32)> {
    let hwnd = HWND(window_id.0 as *mut c_void);
    let mut placement = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: `IsWindow` validates `hwnd`, and `placement.length` is initialized.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        if GetWindowPlacement(hwnd, &mut placement).is_ok() {
            let width =
                (placement.rcNormalPosition.right - placement.rcNormalPosition.left).max(0) as u32;
            let height =
                (placement.rcNormalPosition.bottom - placement.rcNormalPosition.top).max(0) as u32;
            if width >= 2 && height >= 2 {
                return Some((width, height));
            }
        }
    }
    None
}

/// Manages an active native capture session (`WgcWindowCapture` or `DxgiDisplayCapture`),
/// running `FrameFreshnessMonitor`, minimized-window `PrintWindow` probing (`D-02`),
/// capacity-1 `PreviewSlot` publishing (`D-05`), and non-blocking `RecordingFrameSlot` forwarding.
pub struct CaptureManagerHandle {
    stop_handle: CaptureStopHandle,
    recording_sink: Arc<Mutex<Option<Arc<RecordingFrameSlot>>>>,
    gpu_target: Arc<Mutex<Option<GpuConvertTarget>>>,
}

impl CaptureManagerHandle {
    /// Starts a live capture session for `source` on a dedicated coordinator worker thread.
    pub fn start(
        source: SelectedSource,
        cursor_visible: bool,
        preview_slot: Arc<PreviewSlot>,
        snapshot: Arc<RwLock<AppSnapshot>>,
        ui_ctx_slot: Arc<OnceLock<egui::Context>>,
    ) -> Self {
        Self::start_with_recording_sink(
            source,
            cursor_visible,
            preview_slot,
            None,
            snapshot,
            ui_ctx_slot,
        )
    }

    /// Starts a live capture session with an optional `RecordingFrameSlot` attached immediately.
    pub fn start_with_recording_sink(
        source: SelectedSource,
        cursor_visible: bool,
        preview_slot: Arc<PreviewSlot>,
        initial_sink: Option<Arc<RecordingFrameSlot>>,
        snapshot: Arc<RwLock<AppSnapshot>>,
        ui_ctx_slot: Arc<OnceLock<egui::Context>>,
    ) -> Self {
        let stop_requested = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop_requested);
        let snapshot_err = Arc::clone(&snapshot);
        let ui_ctx_err = Arc::clone(&ui_ctx_slot);
        let recording_sink = Arc::new(Mutex::new(initial_sink));
        let sink_for_worker = Arc::clone(&recording_sink);
        let gpu_target = Arc::new(Mutex::new(None));
        let gpu_target_for_worker = Arc::clone(&gpu_target);

        let stop_handle = match thread::Builder::new()
            .name("ur-capture-manager".to_string())
            .spawn(move || {
                run_capture_manager_loop(
                    source,
                    cursor_visible,
                    &stop_flag,
                    &preview_slot,
                    &sink_for_worker,
                    gpu_target_for_worker,
                    &snapshot,
                    &ui_ctx_slot,
                );
            }) {
            Ok(worker) => CaptureStopHandle::new(stop_requested, worker),
            Err(err) => {
                tracing::error!(?err, "Failed to spawn capture manager thread");
                if let Ok(mut guard) = snapshot_err.write() {
                    guard.capture_status = CaptureStatus::Interrupted;
                }
                if let Some(ctx) = ui_ctx_err.get() {
                    ctx.request_repaint();
                }
                CaptureStopHandle::stopped(stop_requested)
            }
        };

        Self {
            stop_handle,
            recording_sink,
            gpu_target,
        }
    }

    /// Attaches or detaches the non-blocking `RecordingFrameSlot` sink.
    pub fn set_recording_sink(&self, sink: Option<Arc<RecordingFrameSlot>>) {
        if let Ok(mut guard) = self.recording_sink.lock() {
            *guard = sink;
        }
    }

    /// Configures the active GPU BGRA-to-NV12 conversion target (`Some`) or restores
    /// native BGRA preview mode (`None`).
    pub fn set_gpu_convert_target(&self, target: Option<GpuConvertTarget>) {
        if let Ok(mut guard) = self.gpu_target.lock() {
            *guard = target;
        }
    }

    /// Deterministically stops the active capture session and joins its worker thread.
    pub fn stop(&mut self) {
        self.set_gpu_convert_target(None);
        self.set_recording_sink(None);
        self.stop_handle.stop();
    }
}

fn forward_frame_to_recording_sink(
    recording_sink: &Mutex<Option<Arc<RecordingFrameSlot>>>,
    frame: RawCaptureFrame,
) {
    let sink = recording_sink.lock().ok().and_then(|guard| guard.clone());
    if let Some(slot) = sink {
        slot.push_latest(frame);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_capture_manager_loop(
    source: SelectedSource,
    cursor_visible: bool,
    stop_flag: &AtomicBool,
    preview_slot: &PreviewSlot,
    recording_sink: &Mutex<Option<Arc<RecordingFrameSlot>>>,
    gpu_target: Arc<Mutex<Option<GpuConvertTarget>>>,
    snapshot: &RwLock<AppSnapshot>,
    ui_ctx_slot: &OnceLock<egui::Context>,
) {
    let (frame_tx, frame_rx) = bounded::<RawCaptureFrame>(2);
    let (status_tx, status_rx) = bounded::<CaptureStatus>(8);

    let mut backend: Box<dyn CaptureBackend> = match &source {
        SelectedSource::Window(win) => Box::new(WgcWindowCapture::start_with_gpu_target(
            win.id,
            cursor_visible,
            frame_tx,
            Some(status_tx),
            gpu_target,
        )),
        SelectedSource::Display(disp) => Box::new(DxgiDisplayCapture::start_with_gpu_target(
            disp.target,
            cursor_visible,
            frame_tx,
            Some(status_tx),
            gpu_target,
        )),
    };

    let clock = QpcClock::new();
    let mut monitor = FrameFreshnessMonitor::new();
    let mut last_status = monitor.status();
    let mut last_snapshot_push = Instant::now() - Duration::from_secs(1);

    while !stop_flag.load(Ordering::Acquire) {
        let is_minimized = match &source {
            SelectedSource::Window(win) => {
                let hwnd = HWND(win.id.0 as *mut c_void);
                unsafe { IsIconic(hwnd).as_bool() }
            }
            SelectedSource::Display(_) => false,
        };

        while let Ok(status) = status_rx.try_recv() {
            monitor.set_backend_status(status);
        }

        let mut frame_published = false;
        match frame_rx.recv_timeout(Duration::from_millis(80)) {
            Ok(mut frame) => {
                while let Ok(newer) = frame_rx.try_recv() {
                    monitor.record_dropped_frame();
                    frame = newer;
                }

                monitor.on_frame_with_format(
                    frame.pixel_bytes(),
                    frame.width,
                    frame.height,
                    frame.qpc_hns,
                    is_minimized,
                    frame.backend,
                    frame.pixel_format,
                );

                if preview_slot.is_enabled() {
                    let preview_opt = match frame.pixel_format {
                        PipePixelFormat::Bgra => downscale_bgra_to_rgba(
                            frame.pixel_bytes(),
                            frame.width,
                            frame.height,
                            PREVIEW_MAX_WIDTH,
                            PREVIEW_MAX_HEIGHT,
                        ),
                        PipePixelFormat::Nv12 => downscale_nv12_to_rgba(
                            frame.pixel_bytes(),
                            frame.width,
                            frame.height,
                            PREVIEW_MAX_WIDTH,
                            PREVIEW_MAX_HEIGHT,
                        ),
                    };
                    if let Some(preview) = preview_opt {
                        frame_published = preview_slot.publish(preview);
                    }
                }

                forward_frame_to_recording_sink(recording_sink, frame);

                if maybe_probe_minimized(
                    &source,
                    is_minimized,
                    &clock,
                    &mut monitor,
                    preview_slot,
                    recording_sink,
                ) {
                    frame_published = true;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let now_hns = clock.now_hns();
                monitor.on_idle_tick(now_hns, is_minimized);

                frame_published = maybe_probe_minimized(
                    &source,
                    is_minimized,
                    &clock,
                    &mut monitor,
                    preview_slot,
                    recording_sink,
                );
            }
            Err(RecvTimeoutError::Disconnected) => {
                while let Ok(status) = status_rx.try_recv() {
                    monitor.set_backend_status(status);
                }
                if !matches!(
                    monitor.status(),
                    CaptureStatus::Interrupted | CaptureStatus::Unsupported
                ) {
                    monitor.set_backend_status(CaptureStatus::Interrupted);
                }
                push_capture_snapshot(&monitor, &clock, snapshot, ui_ctx_slot);
                break;
            }
        }

        let current_status = monitor.status();
        if current_status != last_status
            || frame_published
            || last_snapshot_push.elapsed() >= Duration::from_millis(200)
        {
            push_capture_snapshot(&monitor, &clock, snapshot, ui_ctx_slot);
            last_status = current_status;
            last_snapshot_push = Instant::now();
        }
    }

    backend.stop();
}

fn maybe_probe_minimized(
    source: &SelectedSource,
    is_minimized: bool,
    clock: &QpcClock,
    monitor: &mut FrameFreshnessMonitor,
    preview_slot: &PreviewSlot,
    recording_sink: &Mutex<Option<Arc<RecordingFrameSlot>>>,
) -> bool {
    let now_hns = clock.now_hns();
    if let SelectedSource::Window(win) = source
        && monitor.should_probe_minimized(now_hns, is_minimized)
    {
        let outcome = probe_minimized_window(win.id);
        let probe_now_hns = clock.now_hns();
        let status_after = monitor.on_minimized_probe_result(&outcome, probe_now_hns);

        if status_after != CaptureStatus::Frozen
            && let MinimizedProbeOutcome::Frame {
                width,
                height,
                bgra,
            } = outcome
        {
            let mut preview_published = false;
            if preview_slot.is_enabled()
                && let Some(preview) = downscale_bgra_to_rgba(
                    &bgra,
                    width,
                    height,
                    PREVIEW_MAX_WIDTH,
                    PREVIEW_MAX_HEIGHT,
                )
            {
                preview_published = preview_slot.publish(preview);
            }

            let has_sink = recording_sink
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .is_some();
            if has_sink {
                forward_frame_to_recording_sink(
                    recording_sink,
                    RawCaptureFrame::new_bgra(
                        width,
                        height,
                        bgra,
                        probe_now_hns,
                        ActiveBackend::PrintWindow,
                    ),
                );
            }
            return preview_published;
        }
    }
    false
}

fn push_capture_snapshot(
    monitor: &FrameFreshnessMonitor,
    clock: &QpcClock,
    snapshot: &RwLock<AppSnapshot>,
    ui_ctx_slot: &OnceLock<egui::Context>,
) {
    let now_hns = clock.now_hns();
    let metrics = monitor.metrics(now_hns);
    let status = monitor.status();

    if let Ok(mut guard) = snapshot.write() {
        guard.capture_status = status;
        guard.capture_metrics = metrics;
    }
    if let Some(ctx) = ui_ctx_slot.get() {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_sink_receives_frames_independently_of_preview() {
        let sink_holder: Mutex<Option<Arc<RecordingFrameSlot>>> = Mutex::new(None);
        let slot = Arc::new(RecordingFrameSlot::new());
        *sink_holder.lock().expect("lock") = Some(Arc::clone(&slot));

        let frame = RawCaptureFrame::new_bgra(
            4,
            4,
            vec![0xAA; 64],
            123_456,
            ActiveBackend::Wgc,
        );
        forward_frame_to_recording_sink(&sink_holder, frame.clone());
        let popped = slot.take_latest().expect("frame should be forwarded");
        assert_eq!(popped, frame);
    }
}
