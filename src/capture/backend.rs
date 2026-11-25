use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use crate::utils::ActiveBackend;

/// Raw BGRA32 captured video frame paired with its monotonic QPC timestamp (100ns HNS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawCaptureFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub qpc_hns: u64,
    pub backend: ActiveBackend,
}

/// Trait implemented by native capture backends (WGC window, DXGI display, etc.).
pub trait CaptureBackend: Send {
    /// Returns the primary backend identity.
    fn backend(&self) -> ActiveBackend;

    /// Requests deterministic teardown and waits for the worker thread to exit.
    fn stop(&mut self);
}

/// Deterministic stop/join handle for a dedicated capture worker thread.
pub struct CaptureStopHandle {
    stop_requested: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl CaptureStopHandle {
    /// Creates a new `CaptureStopHandle` from a shared stop flag and worker `JoinHandle`.
    pub fn new(stop_requested: Arc<AtomicBool>, worker: JoinHandle<()>) -> Self {
        Self {
            stop_requested,
            worker: Some(worker),
        }
    }

    /// Creates an already-stopped `CaptureStopHandle` when a worker thread could not be spawned.
    pub fn stopped(stop_requested: Arc<AtomicBool>) -> Self {
        stop_requested.store(true, Ordering::Release);
        Self {
            stop_requested,
            worker: None,
        }
    }

    /// Returns a clone of the atomic stop flag for the worker loop.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop_requested)
    }

    /// Signals the worker to exit and joins its thread if still running.
    pub fn stop(&mut self) {
        self.stop_requested.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CaptureStopHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Copies a mapped D3D11 staging texture (`DXGI_FORMAT_B8G8R8A8_UNORM`) into a tightly packed
/// `width * height * 4` BGRA buffer, validating dimensions, `RowPitch`, and checked arithmetic.
///
/// # Safety
///
/// `data` must point to a valid mapped `D3D11_MAPPED_SUBRESOURCE::pData` buffer readable for at
/// least `(height - 1) * row_pitch + width * 4` bytes for the duration of this call.
pub unsafe fn copy_d3d11_staging_bgra(
    data: *const u8,
    row_pitch: u32,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, &'static str> {
    if data.is_null() {
        return Err("D3D11 mapped staging pointer is null");
    }
    if width == 0 || height == 0 {
        return Err("Capture frame dimensions must be positive");
    }

    let w = width as usize;
    let h = height as usize;
    let pitch = row_pitch as usize;

    let row_bytes = w
        .checked_mul(4)
        .ok_or("Capture row byte size overflowed usize")?;
    if pitch < row_bytes {
        return Err("D3D11 RowPitch is smaller than width * 4");
    }

    let total_bytes = row_bytes
        .checked_mul(h)
        .ok_or("Capture total byte size overflowed usize")?;
    let mapped_len = (h - 1)
        .checked_mul(pitch)
        .and_then(|offset| offset.checked_add(row_bytes))
        .ok_or("D3D11 mapped buffer span overflowed usize")?;

    // SAFETY: Caller guarantees `data` is valid for `mapped_len` bytes while mapped.
    let src = unsafe { std::slice::from_raw_parts(data, mapped_len) };
    let mut dst = Vec::with_capacity(total_bytes);

    if pitch == row_bytes {
        dst.extend_from_slice(&src[..total_bytes]);
    } else {
        for y in 0..h {
            let start = y * pitch;
            dst.extend_from_slice(&src[start..start + row_bytes]);
        }
    }

    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_staging_handles_padded_row_pitch() {
        // 2x2 BGRA image with RowPitch = 16 (8 bytes pixel data + 8 bytes padding per row)
        let mut mapped = [0u8; 32];
        // Row 0: 2 pixels
        mapped[0..8].copy_from_slice(&[1, 2, 3, 255, 4, 5, 6, 255]);
        // Row 1 at offset 16: 2 pixels
        mapped[16..24].copy_from_slice(&[7, 8, 9, 255, 10, 11, 12, 255]);

        let out = unsafe { copy_d3d11_staging_bgra(mapped.as_ptr(), 16, 2, 2) }
            .expect("valid padded staging copy should succeed");

        assert_eq!(
            out,
            vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255]
        );
    }

    #[test]
    fn copy_staging_rejects_invalid_inputs() {
        let dummy = [0u8; 16];
        assert!(unsafe { copy_d3d11_staging_bgra(std::ptr::null(), 8, 2, 2) }.is_err());
        assert!(unsafe { copy_d3d11_staging_bgra(dummy.as_ptr(), 8, 0, 2) }.is_err());
        assert!(unsafe { copy_d3d11_staging_bgra(dummy.as_ptr(), 8, 2, 0) }.is_err());
        assert!(unsafe { copy_d3d11_staging_bgra(dummy.as_ptr(), 4, 2, 2) }.is_err());
    }
}
