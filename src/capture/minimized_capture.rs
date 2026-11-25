use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{RecvTimeoutError, bounded};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, IsHungAppWindow, IsWindow, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SendMessageTimeoutW, WINDOWPLACEMENT, WM_NULL,
};

use crate::utils::WindowId;

/// `PW_RENDERFULLCONTENT` (0x00000002) is not emitted as a named constant in `windows 0.62.2`.
pub const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2u32);

/// Hard timeout for isolated `PrintWindow(PW_RENDERFULLCONTENT)` probes (`D-02`, `T-03-03`).
pub const MINIMIZED_PROBE_TIMEOUT: Duration = Duration::from_millis(500);

/// Pre-flight `SendMessageTimeoutW` timeout in milliseconds.
const PREFLIGHT_PING_TIMEOUT_MS: u32 = 150;

/// Maximum probe dimensions to prevent oversized GDI DIB allocations.
const MAX_PROBE_DIMENSION: i32 = 7680;

/// Result of a timeout-sandboxed minimized-window compatibility probe (`CAP-03`, `D-02`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinimizedProbeOutcome {
    Frame {
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
    Failed,
    TimedOut,
    Hung,
    InvalidWindow,
}

static PROBE_IN_FLIGHT: LazyLock<Arc<AtomicBool>> =
    LazyLock::new(|| Arc::new(AtomicBool::new(false)));

struct ProbeInFlightGuard(Arc<AtomicBool>);

impl Drop for ProbeInFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Runs `work` on an isolated disposable thread and enforces `timeout` without joining a hung worker.
///
/// At most one probe thread may be in flight globally; if a previous hung probe has not exited yet,
/// this returns `MinimizedProbeOutcome::TimedOut` immediately without spawning another thread.
pub fn probe_with_timeout<F>(timeout: Duration, work: F) -> MinimizedProbeOutcome
where
    F: FnOnce() -> MinimizedProbeOutcome + Send + 'static,
{
    probe_with_timeout_guarded(&PROBE_IN_FLIGHT, timeout, work)
}

fn probe_with_timeout_guarded<F>(
    in_flight: &Arc<AtomicBool>,
    timeout: Duration,
    work: F,
) -> MinimizedProbeOutcome
where
    F: FnOnce() -> MinimizedProbeOutcome + Send + 'static,
{
    if in_flight
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return MinimizedProbeOutcome::TimedOut;
    }

    let in_flight_worker = Arc::clone(in_flight);
    let (tx, rx) = bounded::<MinimizedProbeOutcome>(1);
    if thread::Builder::new()
        .name("ur-printwindow-probe".to_string())
        .spawn(move || {
            let _guard = ProbeInFlightGuard(in_flight_worker);
            let outcome = work();
            let _ = tx.try_send(outcome);
        })
        .is_err()
    {
        in_flight.store(false, Ordering::Release);
        return MinimizedProbeOutcome::Failed;
    }

    match rx.recv_timeout(timeout) {
        Ok(outcome) => outcome,
        Err(RecvTimeoutError::Timeout) => MinimizedProbeOutcome::TimedOut,
        Err(RecvTimeoutError::Disconnected) => MinimizedProbeOutcome::Failed,
    }
}

/// Probes a minimized window using `PrintWindow(PW_RENDERFULLCONTENT)` on an isolated disposable
/// thread guarded by `IsHungAppWindow`, `SendMessageTimeoutW`, and a 500 ms hard timeout (`CAP-03`).
pub fn probe_minimized_window(window_id: WindowId) -> MinimizedProbeOutcome {
    let hwnd = HWND(window_id.0 as *mut c_void);

    if unsafe { !IsWindow(Some(hwnd)).as_bool() } {
        return MinimizedProbeOutcome::InvalidWindow;
    }

    if unsafe { IsHungAppWindow(hwnd).as_bool() } {
        return MinimizedProbeOutcome::Hung;
    }

    let ping_res = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            PREFLIGHT_PING_TIMEOUT_MS,
            None,
        )
    };
    if ping_res.0 == 0 {
        return MinimizedProbeOutcome::Hung;
    }

    let raw_hwnd = window_id.0;
    probe_with_timeout(MINIMIZED_PROBE_TIMEOUT, move || {
        capture_print_window_bgra(HWND(raw_hwnd as *mut c_void))
    })
}

struct ScreenDcGuard(HDC);

impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
}

struct MemDcGuard(HDC);

impl Drop for MemDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);

impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

struct SelectGuard {
    dc: HDC,
    prev: HGDIOBJ,
}

impl Drop for SelectGuard {
    fn drop(&mut self) {
        if !self.dc.is_invalid() && !self.prev.is_invalid() {
            unsafe {
                let _ = SelectObject(self.dc, self.prev);
            }
        }
    }
}

fn capture_print_window_bgra(hwnd: HWND) -> MinimizedProbeOutcome {
    let mut placement = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if unsafe { GetWindowPlacement(hwnd, &mut placement) }.is_err() {
        return MinimizedProbeOutcome::Failed;
    }

    let rect = placement.rcNormalPosition;
    let raw_w = rect.right.saturating_sub(rect.left);
    let raw_h = rect.bottom.saturating_sub(rect.top);
    if raw_w <= 0 || raw_h <= 0 {
        return MinimizedProbeOutcome::Failed;
    }
    let width = raw_w.clamp(1, MAX_PROBE_DIMENSION);
    let height = raw_h.clamp(1, MAX_PROBE_DIMENSION);

    let screen_dc = ScreenDcGuard(unsafe { GetDC(None) });
    if screen_dc.0.is_invalid() {
        return MinimizedProbeOutcome::Failed;
    }

    let mem_dc = MemDcGuard(unsafe { CreateCompatibleDC(Some(screen_dc.0)) });
    if mem_dc.0.is_invalid() {
        return MinimizedProbeOutcome::Failed;
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative height creates a top-down DIB matching BGRA row order.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut c_void = ptr::null_mut();
    let dib_res = unsafe {
        CreateDIBSection(
            Some(mem_dc.0),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        )
    };
    let Ok(bitmap) = dib_res else {
        return MinimizedProbeOutcome::Failed;
    };
    let bitmap_guard = BitmapGuard(bitmap);
    if bits_ptr.is_null() {
        return MinimizedProbeOutcome::Failed;
    }

    let prev = unsafe { SelectObject(mem_dc.0, HGDIOBJ(bitmap_guard.0.0)) };
    if prev.is_invalid() {
        return MinimizedProbeOutcome::Failed;
    }
    let _select_guard = SelectGuard {
        dc: mem_dc.0,
        prev,
    };

    let printed = unsafe { PrintWindow(hwnd, mem_dc.0, PW_RENDERFULLCONTENT) };
    if !printed.as_bool() {
        return MinimizedProbeOutcome::Failed;
    }

    let w_usize = width as usize;
    let h_usize = height as usize;
    let Some(total_bytes) = w_usize.checked_mul(h_usize).and_then(|px| px.checked_mul(4)) else {
        return MinimizedProbeOutcome::Failed;
    };

    // SAFETY: `CreateDIBSection` allocated `width * height * 4` bytes for a 32-bit top-down DIB.
    let bgra = unsafe { std::slice::from_raw_parts(bits_ptr.cast::<u8>(), total_bytes) }.to_vec();

    MinimizedProbeOutcome::Frame {
        width: width as u32,
        height: height as u32,
        bgra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn probe_times_out_within_500ms_without_joining_hung_worker() {
        let guard = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        let outcome = probe_with_timeout_guarded(&guard, MINIMIZED_PROBE_TIMEOUT, || {
            // Simulate a hung third-party window exceeding the 500 ms sandbox.
            thread::sleep(Duration::from_millis(2_500));
            MinimizedProbeOutcome::Failed
        });
        let elapsed = start.elapsed();

        assert_eq!(outcome, MinimizedProbeOutcome::TimedOut);
        assert!(
            elapsed >= Duration::from_millis(450) && elapsed < Duration::from_millis(1_200),
            "expected ~500ms timeout without joining hung thread, got {elapsed:?}"
        );
    }

    #[test]
    fn repeated_probe_while_in_flight_does_not_spawn_second_thread() {
        use std::sync::atomic::AtomicUsize;

        let guard = Arc::new(AtomicBool::new(false));
        let spawn_count = Arc::new(AtomicUsize::new(0));
        let (release_tx, release_rx) = bounded::<()>(1);

        let count_first = Arc::clone(&spawn_count);
        let first = probe_with_timeout_guarded(&guard, Duration::from_millis(50), move || {
            count_first.fetch_add(1, Ordering::SeqCst);
            let _ = release_rx.recv_timeout(Duration::from_secs(2));
            MinimizedProbeOutcome::Failed
        });
        assert_eq!(first, MinimizedProbeOutcome::TimedOut);
        assert_eq!(spawn_count.load(Ordering::SeqCst), 1);

        // While the first probe is still in flight, a second probe must not spawn a new thread.
        let count_second = Arc::clone(&spawn_count);
        let start = Instant::now();
        let second = probe_with_timeout_guarded(&guard, Duration::from_millis(500), move || {
            count_second.fetch_add(1, Ordering::SeqCst);
            MinimizedProbeOutcome::Failed
        });
        assert_eq!(second, MinimizedProbeOutcome::TimedOut);
        assert!(start.elapsed() < Duration::from_millis(50));
        assert_eq!(spawn_count.load(Ordering::SeqCst), 1);

        // Unblock the first probe and wait briefly for its guard to drop.
        let _ = release_tx.send(());
        let wait_start = Instant::now();
        while guard.load(Ordering::Acquire) && wait_start.elapsed() < Duration::from_secs(1) {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!guard.load(Ordering::Acquire));
    }

    #[test]
    fn source_contains_zero_prohibited_gdi_blit_calls() {
        let src = include_str!("minimized_capture.rs");
        let prohibited = concat!("Bit", "Blt");
        assert!(
            !src.contains(prohibited),
            "minimized_capture.rs must never use {prohibited}"
        );
        assert_eq!(PW_RENDERFULLCONTENT, PRINT_WINDOW_FLAGS(2u32));
    }
}
