pub mod backend;
pub mod compatibility;
pub mod display_capture;
pub mod enumeration;
pub mod frame_monitor;
pub mod minimized_capture;
pub mod preview;
pub mod window_capture;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{RecvTimeoutError, bounded};
use eframe::egui;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, SW_RESTORE, ShowWindow};

pub use compatibility::{CaptureStatusDescriptor, describe_status, status_guidance};
pub use display_capture::DxgiDisplayCapture;
pub use frame_monitor::{
    FROZEN_THRESHOLD_HNS, FrameFreshnessMonitor, MINIMIZED_PROBE_THRESHOLD_HNS, analyze_bgra_frame,
};
pub use minimized_capture::{MinimizedProbeOutcome, probe_minimized_window};
pub use preview::{PREVIEW_MAX_HEIGHT, PREVIEW_MAX_WIDTH, PreviewSlot, downscale_bgra_to_rgba};
pub use window_capture::WgcWindowCapture;

use crate::capture::backend::{CaptureBackend, CaptureStopHandle, RawCaptureFrame};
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

/// Manages an active native capture session (`WgcWindowCapture` or `DxgiDisplayCapture`),
/// running `FrameFreshnessMonitor`, minimized-window `PrintWindow` probing (`D-02`),
/// and capacity-1 `PreviewSlot` publishing (`D-05`).
pub struct CaptureManagerHandle {
    stop_handle: CaptureStopHandle,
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
        let stop_requested = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop_requested);
        let snapshot_err = Arc::clone(&snapshot);
        let ui_ctx_err = Arc::clone(&ui_ctx_slot);

        let stop_handle = match thread::Builder::new()
            .name("ur-capture-manager".to_string())
            .spawn(move || {
                run_capture_manager_loop(
                    source,
                    cursor_visible,
                    &stop_flag,
                    &preview_slot,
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

        Self { stop_handle }
    }

    /// Deterministically stops the active capture session and joins its worker thread.
    pub fn stop(&mut self) {
        self.stop_handle.stop();
    }
}

fn run_capture_manager_loop(
    source: SelectedSource,
    cursor_visible: bool,
    stop_flag: &AtomicBool,
    preview_slot: &PreviewSlot,
    snapshot: &RwLock<AppSnapshot>,
    ui_ctx_slot: &OnceLock<egui::Context>,
) {
    let (frame_tx, frame_rx) = bounded::<RawCaptureFrame>(2);
    let (status_tx, status_rx) = bounded::<CaptureStatus>(8);

    let mut backend: Box<dyn CaptureBackend> = match &source {
        SelectedSource::Window(win) => Box::new(WgcWindowCapture::start(
            win.id,
            cursor_visible,
            frame_tx,
            Some(status_tx),
        )),
        SelectedSource::Display(disp) => Box::new(DxgiDisplayCapture::start(
            disp.target,
            cursor_visible,
            frame_tx,
            Some(status_tx),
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

                monitor.on_frame(
                    &frame.bgra,
                    frame.width,
                    frame.height,
                    frame.qpc_hns,
                    is_minimized,
                    frame.backend,
                );

                if preview_slot.is_enabled()
                    && let Some(preview) = downscale_bgra_to_rgba(
                        &frame.bgra,
                        frame.width,
                        frame.height,
                        PREVIEW_MAX_WIDTH,
                        PREVIEW_MAX_HEIGHT,
                    )
                {
                    frame_published = preview_slot.publish(preview);
                }

                if maybe_probe_minimized(
                    &source,
                    is_minimized,
                    &clock,
                    &mut monitor,
                    preview_slot,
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
) -> bool {
    let now_hns = clock.now_hns();
    if let SelectedSource::Window(win) = source
        && monitor.should_probe_minimized(now_hns, is_minimized)
    {
        let outcome = probe_minimized_window(win.id);
        let probe_now_hns = clock.now_hns();
        let status_after = monitor.on_minimized_probe_result(&outcome, probe_now_hns);

        if status_after != CaptureStatus::Frozen
            && preview_slot.is_enabled()
            && let MinimizedProbeOutcome::Frame {
                width,
                height,
                bgra,
            } = outcome
            && let Some(preview) = downscale_bgra_to_rgba(
                &bgra,
                width,
                height,
                PREVIEW_MAX_WIDTH,
                PREVIEW_MAX_HEIGHT,
            )
        {
            return preview_slot.publish(preview);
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
