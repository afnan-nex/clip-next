use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::capture::backend::{PipePixelFormat, RawCaptureFrame};
use crate::capture::gpu_convert::bgra_to_nv12_bt709;

/// Minimum supported constant frame rate.
pub const MIN_FPS: u32 = 1;
/// Maximum supported constant frame rate.
pub const MAX_FPS: u32 = 120;

/// Clamp user-configured FPS into the supported `1..=120` range (`CAP-06`).
pub fn validate_fps(fps: u32) -> u32 {
    fps.clamp(MIN_FPS, MAX_FPS)
}

/// Round a dimension down to an even positive integer (`>= 2`) required by `yuv420p` encoders.
#[inline]
pub fn ensure_even_dimension(value: u32) -> u32 {
    (value & !1).max(2)
}

/// Compute aspect-ratio-preserving even target dimensions (`CAP-06`, `D-01`).
///
/// Supports `"original"` or `"WxH"` strings (e.g. `"1280x720"`, `"1920x1080"`).
pub fn compute_target_dimensions(src_w: u32, src_h: u32, setting: &str) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (2, 2);
    }

    let trimmed = setting.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("original") {
        return (ensure_even_dimension(src_w), ensure_even_dimension(src_h));
    }

    let Some((w_str, h_str)) = trimmed.split_once(['x', 'X']) else {
        return (ensure_even_dimension(src_w), ensure_even_dimension(src_h));
    };

    let (Ok(max_w), Ok(max_h)) = (w_str.trim().parse::<u32>(), h_str.trim().parse::<u32>()) else {
        return (ensure_even_dimension(src_w), ensure_even_dimension(src_h));
    };

    if max_w < 2 || max_h < 2 {
        return (ensure_even_dimension(src_w), ensure_even_dimension(src_h));
    }

    let max_w_even = ensure_even_dimension(max_w);
    let max_h_even = ensure_even_dimension(max_h);

    let (target_w, target_h) = if (src_w as u64) * (max_h_even as u64) >= (src_h as u64) * (max_w_even as u64) {
        let scaled_h = ((src_h as f64) * (max_w_even as f64) / (src_w as f64)).round() as u32;
        (max_w_even, ensure_even_dimension(scaled_h).min(max_h_even))
    } else {
        let scaled_w = ((src_w as f64) * (max_h_even as f64) / (src_h as f64)).round() as u32;
        (ensure_even_dimension(scaled_w).min(max_w_even), max_h_even)
    };

    (target_w.max(2), target_h.max(2))
}

/// Normalize a captured BGRA32 frame to the locked `target_w x target_h` pipe geometry.
///
/// Returns `frame.bgra` directly when dimensions match, or center-crops/center-pads into
/// `scratch` when the source window resizes mid-recording.
pub fn normalize_bgra_frame<'a>(
    frame: &'a RawCaptureFrame,
    target_w: u32,
    target_h: u32,
    scratch: &'a mut Vec<u8>,
) -> &'a [u8] {
    let tw = target_w.max(2) as usize;
    let th = target_h.max(2) as usize;
    let target_bytes = tw * th * 4;

    if frame.width == target_w
        && frame.height == target_h
        && frame.bgra.len() == target_bytes
    {
        return &frame.bgra;
    }

    scratch.clear();
    scratch.resize(target_bytes, 0);

    let sw = frame.width as usize;
    let sh = frame.height as usize;
    if sw == 0 || sh == 0 || frame.bgra.len() < sw * sh * 4 {
        return scratch.as_slice();
    }

    let copy_w = sw.min(tw);
    let copy_h = sh.min(th);
    let src_x_off = sw.saturating_sub(tw) / 2;
    let src_y_off = sh.saturating_sub(th) / 2;
    let dst_x_off = tw.saturating_sub(sw) / 2;
    let dst_y_off = th.saturating_sub(sh) / 2;

    let row_copy_bytes = copy_w * 4;
    let src_stride = sw * 4;
    let dst_stride = tw * 4;

    for row in 0..copy_h {
        let src_start = (src_y_off + row) * src_stride + src_x_off * 4;
        let dst_start = (dst_y_off + row) * dst_stride + dst_x_off * 4;
        scratch[dst_start..dst_start + row_copy_bytes]
            .copy_from_slice(&frame.bgra[src_start..src_start + row_copy_bytes]);
    }

    scratch.as_slice()
}

/// Normalize a tightly packed NV12 frame to the locked even `target_w x target_h` pipe geometry.
///
/// Returns `frame.pixel_bytes()` directly when dimensions and format match, or center-crops /
/// center-pads Y (`0x10`) and UV (`0x80`) planes into `scratch` with even alignment when source
/// dimensions change mid-recording.
pub fn normalize_nv12_frame<'a>(
    frame: &'a RawCaptureFrame,
    target_w: u32,
    target_h: u32,
    scratch: &'a mut Vec<u8>,
) -> &'a [u8] {
    let tw = ensure_even_dimension(target_w) as usize;
    let th = ensure_even_dimension(target_h) as usize;
    let y_bytes = tw * th;
    let uv_bytes = tw * (th / 2);
    let target_bytes = y_bytes + uv_bytes;

    if frame.pixel_format == PipePixelFormat::Nv12
        && frame.width as usize == tw
        && frame.height as usize == th
        && frame.bgra.len() == target_bytes
    {
        return &frame.bgra;
    }

    scratch.clear();
    scratch.resize(target_bytes, 0x10);
    scratch[y_bytes..].fill(0x80);

    let sw = frame.width as usize;
    let sh = frame.height as usize;
    if sw < 2 || sh < 2 || !sw.is_multiple_of(2) || !sh.is_multiple_of(2) {
        return scratch.as_slice();
    }
    let src_y_bytes = sw * sh;
    let src_total = src_y_bytes + sw * (sh / 2);
    if frame.bgra.len() < src_total {
        return scratch.as_slice();
    }

    let copy_w = sw.min(tw) & !1;
    let copy_h = sh.min(th) & !1;
    let src_x_off = (sw.saturating_sub(tw) / 2) & !1;
    let src_y_off = (sh.saturating_sub(th) / 2) & !1;
    let dst_x_off = (tw.saturating_sub(sw) / 2) & !1;
    let dst_y_off = (th.saturating_sub(sh) / 2) & !1;

    for row in 0..copy_h {
        let src_start = (src_y_off + row) * sw + src_x_off;
        let dst_start = (dst_y_off + row) * tw + dst_x_off;
        scratch[dst_start..dst_start + copy_w]
            .copy_from_slice(&frame.bgra[src_start..src_start + copy_w]);
    }

    let uv_rows = copy_h / 2;
    let src_uv_y_off = src_y_off / 2;
    let dst_uv_y_off = dst_y_off / 2;
    for row in 0..uv_rows {
        let src_start = src_y_bytes + (src_uv_y_off + row) * sw + src_x_off;
        let dst_start = y_bytes + (dst_uv_y_off + row) * tw + dst_x_off;
        scratch[dst_start..dst_start + copy_w]
            .copy_from_slice(&frame.bgra[src_start..src_start + copy_w]);
    }

    scratch.as_slice()
}

/// Dispatch frame normalization according to `expected_format`, converting unexpected BGRA frames
/// to BT.709 NV12 on CPU if an NV12 pipe is active (`D-02`).
pub fn normalize_capture_frame<'a>(
    frame: &'a RawCaptureFrame,
    target_w: u32,
    target_h: u32,
    expected_format: PipePixelFormat,
    scratch: &'a mut Vec<u8>,
) -> &'a [u8] {
    match (expected_format, frame.pixel_format) {
        (PipePixelFormat::Bgra, PipePixelFormat::Bgra) => {
            normalize_bgra_frame(frame, target_w, target_h, scratch)
        }
        (PipePixelFormat::Nv12, PipePixelFormat::Nv12) => {
            normalize_nv12_frame(frame, target_w, target_h, scratch)
        }
        (PipePixelFormat::Nv12, PipePixelFormat::Bgra) => {
            let tw = ensure_even_dimension(target_w);
            let th = ensure_even_dimension(target_h);
            match bgra_to_nv12_bt709(&frame.bgra, frame.width, frame.height, tw, th) {
                Ok(nv12) => {
                    *scratch = nv12;
                }
                Err(_) => {
                    let y_bytes = (tw as usize) * (th as usize);
                    let total = y_bytes + (tw as usize) * ((th as usize) / 2);
                    scratch.clear();
                    scratch.resize(total, 0x10);
                    scratch[y_bytes..].fill(0x80);
                }
            }
            scratch.as_slice()
        }
        (PipePixelFormat::Bgra, PipePixelFormat::Nv12) => {
            nv12_to_bgra_into(frame, target_w, target_h, scratch);
            scratch.as_slice()
        }
    }
}

fn nv12_to_bgra_into(
    frame: &RawCaptureFrame,
    target_w: u32,
    target_h: u32,
    scratch: &mut Vec<u8>,
) {
    let tw = ensure_even_dimension(target_w) as usize;
    let th = ensure_even_dimension(target_h) as usize;
    let total = tw * th * 4;
    scratch.clear();
    scratch.resize(total, 0);

    let sw = frame.width as usize;
    let sh = frame.height as usize;
    if sw < 2 || sh < 2 || !sw.is_multiple_of(2) || !sh.is_multiple_of(2) {
        return;
    }
    let src_y_bytes = sw * sh;
    let src_total = src_y_bytes + sw * (sh / 2);
    if frame.bgra.len() < src_total {
        return;
    }

    let copy_w = sw.min(tw);
    let copy_h = sh.min(th);
    let src_x_off = sw.saturating_sub(tw) / 2;
    let src_y_off = sh.saturating_sub(th) / 2;
    let dst_x_off = tw.saturating_sub(sw) / 2;
    let dst_y_off = th.saturating_sub(sh) / 2;

    for row in 0..copy_h {
        let sy = src_y_off + row;
        let dy = dst_y_off + row;
        let y_row = sy * sw;
        let uv_row = src_y_bytes + (sy / 2) * sw;
        for col in 0..copy_w {
            let sx = src_x_off + col;
            let dx = dst_x_off + col;
            let y = frame.bgra[y_row + sx] as i32;
            let uv_idx = uv_row + (sx & !1);
            let u = frame.bgra[uv_idx] as i32;
            let v = frame.bgra[uv_idx + 1] as i32;

            let c = (y - 16).max(0);
            let d = u - 128;
            let e = v - 128;

            let r = ((298 * c + 459 * e + 128) >> 8).clamp(0, 255) as u8;
            let g = ((298 * c - 55 * d - 136 * e + 128) >> 8).clamp(0, 255) as u8;
            let b = ((298 * c + 541 * d + 128) >> 8).clamp(0, 255) as u8;

            let dst = (dy * tw + dx) * 4;
            scratch[dst] = b;
            scratch[dst + 1] = g;
            scratch[dst + 2] = r;
            scratch[dst + 3] = 255;
        }
    }
}

/// Capacity-1 non-blocking latest-frame slot between `CaptureManagerHandle` and `QpcCfrPacer`.
#[derive(Debug, Clone, Default)]
pub struct RecordingFrameSlot {
    latest: Arc<Mutex<Option<RawCaptureFrame>>>,
}

impl RecordingFrameSlot {
    /// Creates an empty capacity-1 frame slot.
    pub fn new() -> Self {
        Self::default()
    }

    /// Overwrites the slot with the newest frame without blocking capture threads.
    pub fn push_latest(&self, frame: RawCaptureFrame) {
        if let Ok(mut guard) = self.latest.lock() {
            *guard = Some(frame);
        }
    }

    /// Takes the newest frame if one arrived since the last poll.
    pub fn take_latest(&self) -> Option<RawCaptureFrame> {
        self.latest.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Monotonic QPC constant-frame-rate (CFR) pacer with Pause/Resume offset tracking (`REC-01`, `D-01`).
#[derive(Debug, Clone)]
pub struct QpcCfrPacer {
    fps: u32,
    frame_interval_hns: u64,
    session_start_hns: u64,
    anchor_hns: u64,
    anchor_frame_index: u64,
    next_tick_hns: u64,
    paused_accum_hns: u64,
    pause_started_hns: Option<u64>,
    last_frame: Option<RawCaptureFrame>,
    emitted_frames: u64,
}

impl QpcCfrPacer {
    /// Initializes a CFR pacer at `fps` starting at monotonic `now_hns`.
    pub fn new(fps: u32, now_hns: u64) -> Self {
        let fps = validate_fps(fps);
        let frame_interval_hns = (10_000_000u64 / fps as u64).max(1);
        Self {
            fps,
            frame_interval_hns,
            session_start_hns: now_hns,
            anchor_hns: now_hns,
            anchor_frame_index: 0,
            next_tick_hns: now_hns,
            paused_accum_hns: 0,
            pause_started_hns: None,
            last_frame: None,
            emitted_frames: 0,
        }
    }

    /// Computes exact rational tick deadline in HNS for `frame_index` relative to `anchor_hns`
    /// without cumulative integer-division truncation drift.
    fn tick_deadline_hns(&self, frame_index: u64) -> u64 {
        let delta_frames = frame_index.saturating_sub(self.anchor_frame_index) as u128;
        let offset_hns = (delta_frames * 10_000_000u128 / self.fps as u128) as u64;
        self.anchor_hns.saturating_add(offset_hns)
    }

    /// Configured constant frame rate.
    pub fn fps(&self) -> u32 {
        self.fps
    }

    /// Interval between ticks in 100-nanosecond (HNS) units.
    pub fn frame_interval_hns(&self) -> u64 {
        self.frame_interval_hns
    }

    /// Accumulated paused duration in 100-nanosecond (HNS) units.
    pub fn paused_accum_hns(&self) -> u64 {
        self.paused_accum_hns
    }

    /// Total frames emitted by the pacer so far.
    pub fn emitted_frames(&self) -> u64 {
        self.emitted_frames
    }

    /// Returns `true` while paused.
    pub fn is_paused(&self) -> bool {
        self.pause_started_hns.is_some()
    }

    /// Transitions the pacer into `Paused`, freezing emission and recording pause start timestamp.
    pub fn pause(&mut self, now_hns: u64) {
        if self.pause_started_hns.is_none() {
            self.pause_started_hns = Some(now_hns);
        }
    }

    /// Resumes the pacer from `Paused`, accumulating paused duration and resetting `next_tick_hns`
    /// to `now_hns` so zero catch-up burst ticks are emitted.
    pub fn resume(&mut self, now_hns: u64) {
        if let Some(started) = self.pause_started_hns.take() {
            self.paused_accum_hns = self
                .paused_accum_hns
                .saturating_add(now_hns.saturating_sub(started));
            self.anchor_hns = now_hns;
            self.anchor_frame_index = self.emitted_frames;
            self.next_tick_hns = now_hns;
        }
    }

    /// Effective active recording elapsed time (excluding paused intervals) in HNS.
    pub fn active_elapsed_hns(&self, now_hns: u64) -> u64 {
        let effective_now = self.pause_started_hns.unwrap_or(now_hns);
        effective_now
            .saturating_sub(self.session_start_hns)
            .saturating_sub(self.paused_accum_hns)
    }

    /// Effective active recording elapsed time in milliseconds.
    pub fn active_elapsed_ms(&self, now_hns: u64) -> u64 {
        self.active_elapsed_hns(now_hns) / 10_000
    }

    /// Polls whether a CFR tick is due at `now_hns`, returning either a newly captured frame
    /// or a duplicate of the last fresh frame if no new frame arrived.
    pub fn poll_tick(
        &mut self,
        now_hns: u64,
        slot: &RecordingFrameSlot,
    ) -> Option<RawCaptureFrame> {
        self.poll_tick_catchup(now_hns, slot, 1)
            .map(|(frame, _)| frame)
    }

    /// Polls whether one or more CFR ticks are due at `now_hns`, returning `(frame, repeat_count)`
    /// capped at `max_catchup.max(1)` so moderate stalls catch up without busy-spinning and
    /// extreme stalls snap cleanly without unbounded frame bursts.
    pub fn poll_tick_catchup(
        &mut self,
        now_hns: u64,
        slot: &RecordingFrameSlot,
        max_catchup: u64,
    ) -> Option<(RawCaptureFrame, u64)> {
        if self.pause_started_hns.is_some() {
            return None;
        }

        if now_hns < self.next_tick_hns {
            return None;
        }

        if let Some(fresh) = slot.take_latest() {
            self.last_frame = Some(fresh);
        }

        let Some(frame) = &self.last_frame else {
            // Do not accumulate catch-up debt before the first capture frame arrives.
            self.anchor_hns = now_hns;
            self.anchor_frame_index = self.emitted_frames;
            self.next_tick_hns = now_hns;
            return None;
        };

        let elapsed_from_anchor = now_hns.saturating_sub(self.anchor_hns);
        let target_frame_index = self.anchor_frame_index.saturating_add(
            ((elapsed_from_anchor as u128 * self.fps as u128) / 10_000_000u128) as u64,
        );
        let due_frames = target_frame_index
            .saturating_sub(self.emitted_frames)
            .saturating_add(1)
            .max(1);
        let cap = max_catchup.max(1);
        let emit_count = due_frames.min(cap);

        self.emitted_frames = self.emitted_frames.saturating_add(emit_count);
        if due_frames > cap {
            // Extreme stall beyond cap: re-anchor to `now_hns` so next tick is strictly in the future.
            self.anchor_hns = now_hns;
            self.anchor_frame_index = self.emitted_frames;
            self.next_tick_hns = self.tick_deadline_hns(self.emitted_frames.saturating_add(1));
        } else {
            self.next_tick_hns = self.tick_deadline_hns(self.emitted_frames);
        }

        Some((frame.clone(), emit_count))
    }

    /// Duration until the next scheduled tick (or `Duration::ZERO` if due now).
    pub fn time_until_next_tick(&self, now_hns: u64) -> Duration {
        if self.pause_started_hns.is_some() {
            return Duration::from_millis(20);
        }
        let delta_hns = self.next_tick_hns.saturating_sub(now_hns);
        Duration::from_nanos(delta_hns.saturating_mul(100))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::ActiveBackend;

    fn dummy_frame(width: u32, height: u32, fill: u8, qpc_hns: u64) -> RawCaptureFrame {
        RawCaptureFrame::new_bgra(
            width,
            height,
            vec![fill; (width * height * 4) as usize],
            qpc_hns,
            ActiveBackend::Wgc,
        )
    }

    #[test]
    fn target_dimensions_preserve_aspect_ratio_and_even_alignment() {
        assert_eq!(compute_target_dimensions(1920, 1080, "1280x720"), (1280, 720));
        assert_eq!(compute_target_dimensions(1279, 721, "original"), (1278, 720));
        assert_eq!(compute_target_dimensions(1920, 1080, "original"), (1920, 1080));
        assert_eq!(compute_target_dimensions(1000, 1000, "1280x720"), (720, 720));
        assert_eq!(compute_target_dimensions(1, 1, "original"), (2, 2));
    }

    #[test]
    fn validate_fps_clamps_out_of_range() {
        assert_eq!(validate_fps(0), 1);
        assert_eq!(validate_fps(30), 30);
        assert_eq!(validate_fps(240), 120);
    }

    #[test]
    fn pacer_pause_resume_accumulates_offset_without_catchup_burst() {
        let slot = RecordingFrameSlot::new();
        let interval = 10_000_000u64 / 30; // ~333_333 HNS
        let mut pacer = QpcCfrPacer::new(30, 1_000_000);

        slot.push_latest(dummy_frame(4, 4, 0x11, 1_000_000));
        let first = pacer.poll_tick(1_000_000, &slot).expect("first frame");
        assert_eq!(first.bgra[0], 0x11);

        // Duplicate last frame on next tick when no new frame arrived.
        let dup = pacer
            .poll_tick(1_000_000 + interval, &slot)
            .expect("duplicated frame");
        assert_eq!(dup.bgra[0], 0x11);
        assert_eq!(pacer.emitted_frames(), 2);

        // Pause for 5 seconds (50_000_000 HNS).
        pacer.pause(2_000_000);
        assert!(pacer.poll_tick(10_000_000, &slot).is_none());

        pacer.resume(52_000_000);
        assert_eq!(pacer.paused_accum_hns(), 50_000_000);
        assert_eq!(pacer.active_elapsed_hns(52_000_000), 1_000_000);

        // Exactly 1 tick at resume; next poll 1ms later must NOT emit a catch-up burst.
        assert!(pacer.poll_tick(52_000_000, &slot).is_some());
        assert!(pacer.poll_tick(52_010_000, &slot).is_none());
        assert_eq!(pacer.emitted_frames(), 3);
    }

    #[test]
    fn normalize_bgra_frame_handles_resize_pad_and_crop() {
        let mut scratch = Vec::new();

        // Exact match returns slice directly
        let exact = dummy_frame(4, 4, 0xAB, 0);
        let out = normalize_bgra_frame(&exact, 4, 4, &mut scratch);
        assert_eq!(out.len(), 4 * 4 * 4);
        assert_eq!(out[0], 0xAB);

        // Larger frame cropped to 2x2
        let larger = dummy_frame(4, 4, 0xCD, 0);
        let out = normalize_bgra_frame(&larger, 2, 2, &mut scratch);
        assert_eq!(out.len(), 2 * 2 * 4);
        assert!(out.iter().all(|&b| b == 0xCD));

        // Smaller frame center-padded into 4x4 (border pixels 0, center 2x2 = 0xEF)
        let smaller = dummy_frame(2, 2, 0xEF, 0);
        let out = normalize_bgra_frame(&smaller, 4, 4, &mut scratch);
        assert_eq!(out.len(), 4 * 4 * 4);
        assert_eq!(out[0], 0); // top-left border
        let center_idx = (4 + 1) * 4;
        assert_eq!(out[center_idx], 0xEF);
    }

    #[test]
    fn rational_tick_deadlines_eliminate_60fps_cumulative_drift() {
        let pacer = QpcCfrPacer::new(60, 1_000_000);
        // 1 hour at 60 FPS = 216,000 frames -> exact 3,600 seconds = 36,000,000,000 HNS
        assert_eq!(pacer.tick_deadline_hns(216_000), 1_000_000 + 36_000_000_000);
    }

    #[test]
    fn stall_catchup_advances_next_tick_past_now_without_busyspin() {
        let slot = RecordingFrameSlot::new();
        let mut pacer = QpcCfrPacer::new(60, 1_000_000);
        slot.push_latest(dummy_frame(4, 4, 0x22, 1_000_000));
        assert!(pacer.poll_tick_catchup(1_000_000, &slot, 60).is_some());

        // Simulate a 6-frame (~100ms = 1_000_000 HNS) stall at 60 FPS.
        let stall_now = 2_000_000;
        let (_frame, count) = pacer
            .poll_tick_catchup(stall_now, &slot, 60)
            .expect("catch-up should emit due frames");
        assert_eq!(count, 6);
        assert!(
            pacer.time_until_next_tick(stall_now) > Duration::ZERO,
            "next_tick_hns must be strictly in the future after catch-up"
        );
    }

    #[test]
    fn normalize_nv12_frame_handles_exact_and_resized_frames() {
        let mut scratch = Vec::new();
        let exact_nv12 = vec![0x42u8; 4 * 4 * 3 / 2];
        let exact_frame =
            RawCaptureFrame::new_nv12(4, 4, exact_nv12.clone(), 1_000, ActiveBackend::Wgc);
        let out_exact = normalize_nv12_frame(&exact_frame, 4, 4, &mut scratch);
        assert_eq!(out_exact, exact_nv12.as_slice());

        // Center-pad 4x4 NV12 into 8x8 NV12: dst_x_off=2, dst_y_off=2
        // Border Y=0x10, border UV=0x80, center Y=0x77, center UV=0x99
        let mut small_nv12 = vec![0x77u8; 4 * 4];
        small_nv12.extend(std::iter::repeat_n(0x99u8, 4 * 2));
        let small_frame =
            RawCaptureFrame::new_nv12(4, 4, small_nv12, 2_000, ActiveBackend::Wgc);
        let out_padded = normalize_nv12_frame(&small_frame, 8, 8, &mut scratch);
        assert_eq!(out_padded.len(), 8 * 8 * 3 / 2);
        // Row 0 of Y is padded with 0x10
        assert_eq!(&out_padded[0..8], &[0x10; 8]);
        // Row 2 of Y has 0x10 border, 0x77 center (cols 2..6), 0x10 border
        assert_eq!(&out_padded[16..24], &[0x10, 0x10, 0x77, 0x77, 0x77, 0x77, 0x10, 0x10]);
        // UV plane starts at 64: row 0 is border 0x80, row 1 has 0x80 border + 0x99 center + 0x80 border
        assert_eq!(&out_padded[64..72], &[0x80; 8]);
        assert_eq!(&out_padded[72..80], &[0x80, 0x80, 0x99, 0x99, 0x99, 0x99, 0x80, 0x80]);
    }

    #[test]
    fn normalize_capture_frame_converts_unexpected_bgra_on_nv12_pipe() {
        let mut scratch = Vec::new();
        let bgra = dummy_frame(4, 4, 0, 1_000);
        let out = normalize_capture_frame(&bgra, 4, 4, PipePixelFormat::Nv12, &mut scratch);
        assert_eq!(out.len(), 4 * 4 * 3 / 2);
        assert!(out[..16].iter().all(|&y| y == 16));
        assert!(out[16..].iter().all(|&uv| uv == 128));
    }

    #[test]
    fn normalize_capture_frame_converts_unexpected_nv12_on_bgra_pipe() {
        let mut scratch = Vec::new();
        let mut nv12_bytes = vec![235u8; 4 * 4];
        nv12_bytes.extend(std::iter::repeat_n(128u8, 4 * 2));
        let nv12 = RawCaptureFrame::new_nv12(4, 4, nv12_bytes, 1_000, ActiveBackend::Wgc);
        let out = normalize_capture_frame(&nv12, 4, 4, PipePixelFormat::Bgra, &mut scratch);
        assert_eq!(out.len(), 4 * 4 * 4);
        assert!(out.as_chunks::<4>().0.iter().all(|px| *px == [255, 255, 255, 255]));
    }
}
