use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::capture::backend::PipePixelFormat;
use crate::utils::PreviewFrame;

/// Maximum preview width in pixels (D-05).
pub const PREVIEW_MAX_WIDTH: u32 = 960;
/// Maximum preview height in pixels (D-05).
pub const PREVIEW_MAX_HEIGHT: u32 = 540;

/// Computes aspect-preserving target dimensions capped at `(max_w, max_h)` without upscaling.
pub fn compute_preview_dimensions(
    src_w: u32,
    src_h: u32,
    max_w: u32,
    max_h: u32,
) -> Option<(u32, u32)> {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return None;
    }

    if src_w <= max_w && src_h <= max_h {
        return Some((src_w, src_h));
    }

    let scale_x = max_w as f64 / src_w as f64;
    let scale_y = max_h as f64 / src_h as f64;
    let scale = scale_x.min(scale_y);

    let dst_w = ((src_w as f64 * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((src_h as f64 * scale).round() as u32).clamp(1, max_h);
    Some((dst_w, dst_h))
}

/// Downscales a tightly packed BGRA32 buffer to at most `(max_w, max_h)` preserving aspect ratio
/// and swizzling BGRA -> unmultiplied RGBA32 with checked buffer bounds.
pub fn downscale_bgra_to_rgba(
    src_bgra: &[u8],
    src_w: u32,
    src_h: u32,
    max_w: u32,
    max_h: u32,
) -> Option<PreviewFrame> {
    let (dst_w, dst_h) = compute_preview_dimensions(src_w, src_h, max_w, max_h)?;

    let src_pixel_count = (src_w as usize).checked_mul(src_h as usize)?;
    let required_src_bytes = src_pixel_count.checked_mul(4)?;
    if src_bgra.len() < required_src_bytes {
        return None;
    }

    let dst_pixel_count = (dst_w as usize).checked_mul(dst_h as usize)?;
    let dst_bytes = dst_pixel_count.checked_mul(4)?;
    let mut rgba = vec![0u8; dst_bytes];

    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;

    for dy in 0..dh {
        let sy = (dy * sh) / dh;
        let src_row_base = sy * sw;
        let dst_row_base = dy * dw;

        for dx in 0..dw {
            let sx = (dx * sw) / dw;
            let src_idx = (src_row_base + sx) * 4;
            let dst_idx = (dst_row_base + dx) * 4;

            rgba[dst_idx] = src_bgra[src_idx + 2]; // R
            rgba[dst_idx + 1] = src_bgra[src_idx + 1]; // G
            rgba[dst_idx + 2] = src_bgra[src_idx]; // B
            rgba[dst_idx + 3] = src_bgra[src_idx + 3]; // A
        }
    }

    Some(PreviewFrame {
        width: dst_w,
        height: dst_h,
        rgba,
    })
}

/// Downscales a tightly packed studio-range BT.709 NV12 buffer to at most `(max_w, max_h)`
/// preserving aspect ratio and converting `(Y, U, V)` samples to unmultiplied RGBA32.
pub fn downscale_nv12_to_rgba(
    src_nv12: &[u8],
    src_w: u32,
    src_h: u32,
    max_w: u32,
    max_h: u32,
) -> Option<PreviewFrame> {
    let required_src_bytes = PipePixelFormat::Nv12.frame_byte_len(src_w, src_h)?;
    if src_nv12.len() < required_src_bytes {
        return None;
    }

    let (dst_w, dst_h) = compute_preview_dimensions(src_w, src_h, max_w, max_h)?;
    let dst_pixel_count = (dst_w as usize).checked_mul(dst_h as usize)?;
    let dst_bytes = dst_pixel_count.checked_mul(4)?;
    let mut rgba = vec![0u8; dst_bytes];

    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let y_plane_len = sw * sh;

    for dy in 0..dh {
        let sy = (dy * sh) / dh;
        let y_row_base = sy * sw;
        let uv_row_base = y_plane_len + (sy / 2) * sw;
        let dst_row_base = dy * dw;

        for dx in 0..dw {
            let sx = (dx * sw) / dw;
            let y_val = src_nv12[y_row_base + sx] as f32;
            let uv_idx = uv_row_base + (sx / 2) * 2;
            let u_val = src_nv12[uv_idx] as f32 - 128.0;
            let v_val = src_nv12[uv_idx + 1] as f32 - 128.0;

            let c = 1.164_383_6 * (y_val - 16.0);
            let r = (c + 1.792_741 * v_val).round().clamp(0.0, 255.0) as u8;
            let g = (c - 0.213_249 * u_val - 0.532_909 * v_val)
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = (c + 2.112_402 * u_val).round().clamp(0.0, 255.0) as u8;

            let dst_idx = (dst_row_base + dx) * 4;
            rgba[dst_idx] = r;
            rgba[dst_idx + 1] = g;
            rgba[dst_idx + 2] = b;
            rgba[dst_idx + 3] = 255;
        }
    }

    Some(PreviewFrame {
        width: dst_w,
        height: dst_h,
        rgba,
    })
}

/// Capacity-1 overwrite preview slot shared between capture worker (producer) and UI (consumer).
pub struct PreviewSlot {
    latest: Mutex<Option<PreviewFrame>>,
    dirty: AtomicBool,
    enabled: AtomicBool,
}

impl PreviewSlot {
    /// Creates a new `PreviewSlot` with the given initial `enabled` state.
    pub fn new(enabled: bool) -> Self {
        Self {
            latest: Mutex::new(None),
            dirty: AtomicBool::new(false),
            enabled: AtomicBool::new(enabled),
        }
    }

    /// Publishes a new preview frame, overwriting any unread frame.
    ///
    /// Returns `false` and drops the frame immediately when preview is disabled.
    pub fn publish(&self, frame: PreviewFrame) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let mut guard = self
            .latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(frame);
        self.dirty.store(true, Ordering::Release);
        true
    }

    /// Takes the latest frame if a new one was published since the last read.
    pub fn take_if_dirty(&self) -> Option<PreviewFrame> {
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return None;
        }
        let mut guard = self
            .latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.take()
    }

    /// Enables or disables preview publishing. Disabling clears any pending frame.
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        if !enabled {
            self.clear();
        }
    }

    /// Returns whether preview publishing is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    /// Clears any buffered preview frame and resets the dirty flag.
    pub fn clear(&self) {
        self.dirty.store(false, Ordering::Release);
        let mut guard = self
            .latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = None;
    }
}

impl Default for PreviewSlot {
    fn default() -> Self {
        Self::new(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_preserving_downscale_math() {
        assert_eq!(
            compute_preview_dimensions(1920, 1080, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT),
            Some((960, 540))
        );
        assert_eq!(
            compute_preview_dimensions(3840, 2160, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT),
            Some((960, 540))
        );
        // 4:3 window taller than 540: height-constrained to 720x540
        assert_eq!(
            compute_preview_dimensions(800, 600, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT),
            Some((720, 540))
        );
        // Smaller than max: no upscaling
        assert_eq!(
            compute_preview_dimensions(640, 480, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT),
            Some((640, 480))
        );
        // Tall portrait window: height-constrained
        assert_eq!(
            compute_preview_dimensions(1000, 2000, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT),
            Some((270, 540))
        );
        // Zero dimensions rejected
        assert_eq!(compute_preview_dimensions(0, 1080, 960, 540), None);
        assert_eq!(compute_preview_dimensions(1920, 0, 960, 540), None);
    }

    #[test]
    fn downscale_swizzles_bgra_to_rgba() {
        // 4x2 BGRA image (2x2 -> 2x2 when max >= 4x2)
        let bgra = vec![
            10, 20, 30, 255, // pixel (0,0): B=10, G=20, R=30, A=255
            40, 50, 60, 128, // pixel (1,0): B=40, G=50, R=60, A=128
        ];
        let frame =
            downscale_bgra_to_rgba(&bgra, 2, 1, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT)
                .expect("valid swizzle should succeed");
        assert_eq!(frame.width, 2);
        assert_eq!(frame.height, 1);
        assert_eq!(frame.rgba, vec![30, 20, 10, 255, 60, 50, 40, 128]);
    }

    #[test]
    fn downscale_rejects_short_buffer() {
        let short = vec![0u8; 4];
        assert!(downscale_bgra_to_rgba(&short, 2, 2, 960, 540).is_none());
    }

    #[test]
    fn preview_slot_capacity_one_overwrite_and_disable() {
        let slot = PreviewSlot::new(true);
        assert!(slot.take_if_dirty().is_none());

        let first = PreviewFrame {
            width: 2,
            height: 2,
            rgba: vec![1; 16],
        };
        let second = PreviewFrame {
            width: 4,
            height: 2,
            rgba: vec![2; 32],
        };

        assert!(slot.publish(first));
        assert!(slot.publish(second.clone()));

        let taken = slot.take_if_dirty().expect("dirty frame should be present");
        assert_eq!(taken, second);
        assert!(slot.take_if_dirty().is_none());

        // Disabling drops new frames and clears any buffered frame
        assert!(slot.publish(second));
        slot.set_enabled(false);
        assert!(!slot.is_enabled());
        assert!(slot.take_if_dirty().is_none());
        assert!(!slot.publish(PreviewFrame {
            width: 1,
            height: 1,
            rgba: vec![9, 9, 9, 255],
        }));
        assert!(slot.take_if_dirty().is_none());
    }

    #[test]
    fn downscale_nv12_converts_bt709_colors_and_rejects_short_buffer() {
        // 4x2 pure red in studio-range BT.709 NV12: Y=63, U=102, V=240
        let mut nv12 = vec![63u8; 8];
        nv12.extend_from_slice(&[102, 240, 102, 240]);

        let frame = downscale_nv12_to_rgba(&nv12, 4, 2, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT)
            .expect("valid NV12 buffer should convert");
        assert_eq!(frame.width, 4);
        assert_eq!(frame.height, 2);
        assert_eq!(frame.rgba.len(), 4 * 2 * 4);
        assert!(frame.rgba[0] >= 250);
        assert!(frame.rgba[1] <= 5);
        assert!(frame.rgba[2] <= 5);
        assert_eq!(frame.rgba[3], 255);

        // Downscaling 1920x1080 NV12 preserves 16:9 aspect ratio <= 960x540
        let hd_nv12 = vec![128u8; 1920 * 1080 * 3 / 2];
        let hd_frame =
            downscale_nv12_to_rgba(&hd_nv12, 1920, 1080, PREVIEW_MAX_WIDTH, PREVIEW_MAX_HEIGHT)
                .expect("1080p NV12 should downscale");
        assert_eq!(hd_frame.width, 960);
        assert_eq!(hd_frame.height, 540);

        // Truncated buffer returns None
        assert!(downscale_nv12_to_rgba(&nv12[..8], 4, 2, 960, 540).is_none());
        // Odd dimensions return None
        assert!(downscale_nv12_to_rgba(&nv12, 3, 2, 960, 540).is_none());
    }
}
