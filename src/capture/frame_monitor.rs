use std::collections::VecDeque;

use crate::capture::backend::PipePixelFormat;
use crate::capture::minimized_capture::MinimizedProbeOutcome;
use crate::utils::{ActiveBackend, CaptureMetrics, CaptureStatus};

/// Minimized-window stale frame threshold before triggering `PrintWindow` probe: 1.5 seconds in HNS (`D-02`).
pub const MINIMIZED_PROBE_THRESHOLD_HNS: u64 = 15_000_000;

/// Active `PrintWindow` fallback polling cadence while a minimized window is returning valid frames: 250 ms (`4 FPS`).
pub const MINIMIZED_ACTIVE_POLL_HNS: u64 = 2_500_000;

/// Minimized/stalled frame threshold before transitioning to `CaptureStatus::Frozen`: 2.5 seconds in HNS (`D-03`).
pub const FROZEN_THRESHOLD_HNS: u64 = 25_000_000;

/// Rolling FPS measurement window: 1.0 second in HNS.
const FPS_WINDOW_HNS: u64 = 10_000_000;

/// Strided sample grid dimension (32x32 = up to 1,024 sampled pixels).
const SAMPLE_GRID_SIZE: u32 = 32;

/// FNV-1a 64-bit offset basis and prime.
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Summary of sampled pixel hash and luma analysis for a BGRA32 frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameSampleStats {
    pub hash: u64,
    pub mean_luma: f32,
    pub max_channel: u8,
    pub is_black: bool,
}

/// Computes a strided 32x32 sampled FNV-1a `u64` hash, mean luma (`0.114*B + 0.587*G + 0.299*R`),
/// and `max_channel` over a tightly packed `width * height * 4` BGRA32 buffer.
pub fn analyze_bgra_frame(bgra: &[u8], width: u32, height: u32) -> FrameSampleStats {
    if width == 0 || height == 0 || bgra.len() < (width as usize).saturating_mul(height as usize).saturating_mul(4) {
        return FrameSampleStats {
            hash: FNV_OFFSET_BASIS,
            mean_luma: 0.0,
            max_channel: 0,
            is_black: true,
        };
    }

    let step_x = (width / SAMPLE_GRID_SIZE).max(1);
    let step_y = (height / SAMPLE_GRID_SIZE).max(1);

    let mut hash = FNV_OFFSET_BASIS;
    let mut luma_sum = 0.0_f64;
    let mut max_channel = 0_u8;
    let mut sample_count = 0_u64;

    let mut y = 0_u32;
    while y < height {
        let row_offset = (y as usize) * (width as usize) * 4;
        let mut x = 0_u32;
        while x < width {
            let idx = row_offset + (x as usize) * 4;
            let b = bgra[idx];
            let g = bgra[idx + 1];
            let r = bgra[idx + 2];
            let a = bgra[idx + 3];

            for byte in [b, g, r, a] {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(FNV_PRIME);
            }

            let luma = 0.114 * f64::from(b) + 0.587 * f64::from(g) + 0.299 * f64::from(r);
            luma_sum += luma;
            max_channel = max_channel.max(b).max(g).max(r);
            sample_count += 1;

            x += step_x;
        }
        y += step_y;
    }

    let mean_luma = if sample_count > 0 {
        (luma_sum / sample_count as f64) as f32
    } else {
        0.0
    };
    let is_black = mean_luma < 2.0 && max_channel < 8;

    FrameSampleStats {
        hash,
        mean_luma,
        max_channel,
        is_black,
    }
}

/// Computes a strided 32x32 sampled FNV-1a `u64` hash, mean luma, and `max_channel`
/// over the studio-range Y plane (`0..width*height`) of a tightly packed NV12 buffer.
pub fn analyze_nv12_frame(nv12: &[u8], width: u32, height: u32) -> FrameSampleStats {
    let Some(required_bytes) = PipePixelFormat::Nv12.frame_byte_len(width, height) else {
        return FrameSampleStats {
            hash: FNV_OFFSET_BASIS,
            mean_luma: 0.0,
            max_channel: 0,
            is_black: true,
        };
    };
    if nv12.len() < required_bytes {
        return FrameSampleStats {
            hash: FNV_OFFSET_BASIS,
            mean_luma: 0.0,
            max_channel: 0,
            is_black: true,
        };
    }

    let step_x = (width / SAMPLE_GRID_SIZE).max(1);
    let step_y = (height / SAMPLE_GRID_SIZE).max(1);

    let mut hash = FNV_OFFSET_BASIS;
    let mut luma_sum = 0.0_f64;
    let mut max_channel = 0_u8;
    let mut sample_count = 0_u64;

    let mut y = 0_u32;
    while y < height {
        let row_offset = (y as usize) * (width as usize);
        let mut x = 0_u32;
        while x < width {
            let y_val = nv12[row_offset + (x as usize)];
            hash ^= u64::from(y_val);
            hash = hash.wrapping_mul(FNV_PRIME);

            luma_sum += f64::from(y_val);
            max_channel = max_channel.max(y_val);
            sample_count += 1;

            x += step_x;
        }
        y += step_y;
    }

    let mean_luma = if sample_count > 0 {
        (luma_sum / sample_count as f64) as f32
    } else {
        0.0
    };
    let is_black = mean_luma < 18.0 && max_channel < 24;

    FrameSampleStats {
        hash,
        mean_luma,
        max_channel,
        is_black,
    }
}

/// Evaluates QPC timestamps, sampled pixel hashes, and black-frame luma to drive all 6
/// `CaptureStatus` states (`CAP-04`, `D-02`, `D-03`).
#[derive(Debug, Clone)]
pub struct FrameFreshnessMonitor {
    last_fresh_qpc_hns: Option<u64>,
    stale_since_qpc_hns: Option<u64>,
    last_hash: Option<u64>,
    last_probe_qpc_hns: Option<u64>,
    frame_timestamps: VecDeque<u64>,
    is_minimized: bool,
    probe_blocked_until_restore: bool,
    status: CaptureStatus,
    restore_suggested: bool,
    active_backend: ActiveBackend,
    source_width: u32,
    source_height: u32,
    dropped_frames: u64,
}

impl Default for FrameFreshnessMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameFreshnessMonitor {
    /// Creates a new `FrameFreshnessMonitor` in the `Available` state.
    pub fn new() -> Self {
        Self {
            last_fresh_qpc_hns: None,
            stale_since_qpc_hns: None,
            last_hash: None,
            last_probe_qpc_hns: None,
            frame_timestamps: VecDeque::with_capacity(128),
            is_minimized: false,
            probe_blocked_until_restore: false,
            status: CaptureStatus::Available,
            restore_suggested: false,
            active_backend: ActiveBackend::None,
            source_width: 0,
            source_height: 0,
            dropped_frames: 0,
        }
    }

    /// Resets monitor state for a new capture source or preview restart.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Records a dropped frame in telemetry.
    pub fn record_dropped_frame(&mut self) {
        self.dropped_frames = self.dropped_frames.saturating_add(1);
    }

    /// Returns the current `CaptureStatus`.
    pub fn status(&self) -> CaptureStatus {
        self.status
    }

    /// Returns whether the UI should surface the `"Restore Window"` suggestion (`D-03`).
    pub fn restore_suggested(&self) -> bool {
        self.restore_suggested
    }

    /// Processes an incoming BGRA32 frame and returns the updated `CaptureStatus`.
    pub fn on_frame(
        &mut self,
        bgra: &[u8],
        width: u32,
        height: u32,
        qpc_hns: u64,
        is_minimized: bool,
        backend: ActiveBackend,
    ) -> CaptureStatus {
        self.on_frame_with_format(
            bgra,
            width,
            height,
            qpc_hns,
            is_minimized,
            backend,
            PipePixelFormat::Bgra,
        )
    }

    /// Processes an incoming frame in the specified [`PipePixelFormat`] and returns the updated `CaptureStatus`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_frame_with_format(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
        qpc_hns: u64,
        is_minimized: bool,
        backend: ActiveBackend,
        format: PipePixelFormat,
    ) -> CaptureStatus {
        let was_minimized = self.is_minimized;
        self.is_minimized = is_minimized;
        self.active_backend = backend;
        self.source_width = width;
        self.source_height = height;

        if !was_minimized && is_minimized {
            self.stale_since_qpc_hns = Some(qpc_hns);
        }

        self.frame_timestamps.push_back(qpc_hns);
        self.prune_fps_window(qpc_hns);

        let stats = match format {
            PipePixelFormat::Bgra => analyze_bgra_frame(data, width, height),
            PipePixelFormat::Nv12 => analyze_nv12_frame(data, width, height),
        };
        let hash_changed = self.last_hash != Some(stats.hash);

        if !is_minimized {
            // Visible windows may legitimately emit static or briefly dark frames; keep Active.
            self.last_hash = Some(stats.hash);
            self.last_fresh_qpc_hns = Some(qpc_hns);
            self.stale_since_qpc_hns = None;
            self.probe_blocked_until_restore = false;
            self.restore_suggested = false;
            self.status = if backend == ActiveBackend::PrintWindow {
                CaptureStatus::Limited
            } else {
                CaptureStatus::Active
            };
            return self.status;
        }

        // Minimized window: require non-black content with a fresh/changed hash.
        if !stats.is_black && hash_changed {
            self.last_hash = Some(stats.hash);
            self.last_fresh_qpc_hns = Some(qpc_hns);
            self.stale_since_qpc_hns = None;
            self.probe_blocked_until_restore = false;
            self.restore_suggested = false;
            self.status = if backend == ActiveBackend::PrintWindow {
                CaptureStatus::Limited
            } else {
                CaptureStatus::Active
            };
        } else {
            let stale_anchor = self
                .stale_since_qpc_hns
                .or(self.last_fresh_qpc_hns)
                .unwrap_or(qpc_hns);
            self.stale_since_qpc_hns = Some(stale_anchor);
            if qpc_hns.saturating_sub(stale_anchor) >= FROZEN_THRESHOLD_HNS {
                self.status = CaptureStatus::Frozen;
                self.restore_suggested = true;
            }
        }

        self.status
    }

    /// Evaluates idle time when no new frame has arrived since the last tick (`D-02`, `D-03`).
    pub fn on_idle_tick(&mut self, now_hns: u64, is_minimized: bool) -> CaptureStatus {
        let was_minimized = self.is_minimized;
        self.is_minimized = is_minimized;
        self.prune_fps_window(now_hns);

        if !is_minimized {
            self.probe_blocked_until_restore = false;
            if matches!(self.status, CaptureStatus::Frozen | CaptureStatus::Limited) {
                self.status = CaptureStatus::Active;
                self.restore_suggested = false;
            }
            return self.status;
        }

        if !was_minimized {
            self.stale_since_qpc_hns = Some(now_hns);
        }

        let anchor = self
            .stale_since_qpc_hns
            .or(self.last_fresh_qpc_hns)
            .unwrap_or_else(|| {
                self.stale_since_qpc_hns = Some(now_hns);
                now_hns
            });

        if now_hns.saturating_sub(anchor) >= FROZEN_THRESHOLD_HNS {
            self.status = CaptureStatus::Frozen;
            self.restore_suggested = true;
        }

        self.status
    }

    /// Returns `true` when `is_minimized` is true and no fresh/changed frame has arrived for
    /// `1.5s` (`MINIMIZED_PROBE_THRESHOLD_HNS`), throttled to avoid redundant back-to-back probes
    /// and latched off after a `TimedOut` or `Hung` outcome until restore or a fresh WGC frame.
    pub fn should_probe_minimized(&self, now_hns: u64, is_minimized: bool) -> bool {
        if !is_minimized || self.probe_blocked_until_restore {
            return false;
        }

        if self.status == CaptureStatus::Limited
            && self.active_backend == ActiveBackend::PrintWindow
        {
            return match self.last_probe_qpc_hns {
                Some(last_probe) => now_hns.saturating_sub(last_probe) >= MINIMIZED_ACTIVE_POLL_HNS,
                None => true,
            };
        }

        let anchor = match self.stale_since_qpc_hns.or(self.last_fresh_qpc_hns) {
            Some(ts) => ts,
            None => return false,
        };

        if now_hns.saturating_sub(anchor) < MINIMIZED_PROBE_THRESHOLD_HNS {
            return false;
        }

        match self.last_probe_qpc_hns {
            Some(last_probe) => now_hns.saturating_sub(last_probe) >= MINIMIZED_PROBE_THRESHOLD_HNS,
            None => true,
        }
    }

    /// Updates monitor state from a `PrintWindow(PW_RENDERFULLCONTENT)` probe outcome (`D-02`, `D-03`).
    pub fn on_minimized_probe_result(
        &mut self,
        outcome: &MinimizedProbeOutcome,
        now_hns: u64,
    ) -> CaptureStatus {
        self.last_probe_qpc_hns = Some(now_hns);

        match outcome {
            MinimizedProbeOutcome::Frame {
                width,
                height,
                bgra,
            } => {
                let stats = analyze_bgra_frame(bgra, *width, *height);
                if !stats.is_black {
                    self.last_hash = Some(stats.hash);
                    self.last_fresh_qpc_hns = Some(now_hns);
                    self.stale_since_qpc_hns = None;
                    self.source_width = *width;
                    self.source_height = *height;
                    self.active_backend = ActiveBackend::PrintWindow;
                    self.probe_blocked_until_restore = false;
                    self.restore_suggested = false;
                    self.status = CaptureStatus::Limited;
                } else {
                    self.status = CaptureStatus::Frozen;
                    self.restore_suggested = true;
                }
            }
            MinimizedProbeOutcome::TimedOut | MinimizedProbeOutcome::Hung => {
                self.probe_blocked_until_restore = true;
                self.status = CaptureStatus::Frozen;
                self.restore_suggested = true;
            }
            MinimizedProbeOutcome::Failed => {
                self.status = CaptureStatus::Frozen;
                self.restore_suggested = true;
            }
            MinimizedProbeOutcome::InvalidWindow => {
                self.status = CaptureStatus::Interrupted;
                self.restore_suggested = false;
            }
        }

        self.status
    }

    /// Applies an explicit backend status transition (e.g., `Unsupported` on UIPI/DRM or `Interrupted` on close).
    pub fn set_backend_status(&mut self, status: CaptureStatus) {
        self.status = status;
        self.restore_suggested = matches!(status, CaptureStatus::Frozen);
    }

    /// Builds a `CaptureMetrics` snapshot for UI telemetry (`D-05`).
    pub fn metrics(&self, now_hns: u64) -> CaptureMetrics {
        let cutoff = now_hns.saturating_sub(FPS_WINDOW_HNS);
        let recent_frames = self
            .frame_timestamps
            .iter()
            .filter(|&&ts| ts >= cutoff)
            .count();

        let last_fresh_frame_ms = self
            .last_fresh_qpc_hns
            .map(|ts| now_hns.saturating_sub(ts) / 10_000);

        CaptureMetrics {
            capture_fps: recent_frames as f32,
            source_width: self.source_width,
            source_height: self.source_height,
            active_backend: self.active_backend,
            last_fresh_frame_ms,
            dropped_frames: self.dropped_frames,
            restore_suggested: self.restore_suggested,
        }
    }

    fn prune_fps_window(&mut self, now_hns: u64) {
        let cutoff = now_hns.saturating_sub(FPS_WINDOW_HNS);
        while self
            .frame_timestamps
            .front()
            .is_some_and(|&ts| ts < cutoff)
        {
            self.frame_timestamps.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_bgra(width: u32, height: u32, b: u8, g: u8, r: u8, a: u8) -> Vec<u8> {
        let mut buf = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..(width * height) {
            buf.extend_from_slice(&[b, g, r, a]);
        }
        buf
    }

    #[test]
    fn sampled_fnv1a_hash_is_deterministic_and_sensitive_to_pixel_changes() {
        let frame_a = solid_bgra(64, 64, 10, 120, 200, 255);
        let frame_b = frame_a.clone();
        let mut frame_c = frame_a.clone();
        // Mutate pixel (0, 0) which is always sampled.
        frame_c[0] = 99;

        let stats_a = analyze_bgra_frame(&frame_a, 64, 64);
        let stats_b = analyze_bgra_frame(&frame_b, 64, 64);
        let stats_c = analyze_bgra_frame(&frame_c, 64, 64);

        assert_eq!(stats_a.hash, stats_b.hash);
        assert_ne!(stats_a.hash, stats_c.hash);
        assert!(!stats_a.is_black);
    }

    #[test]
    fn black_frame_luma_detector_classifies_dark_and_bright_frames() {
        let zero_buf = solid_bgra(64, 64, 0, 0, 0, 255);
        let near_black = solid_bgra(64, 64, 1, 1, 1, 255);
        let content = solid_bgra(64, 64, 40, 80, 120, 255);

        let zero_stats = analyze_bgra_frame(&zero_buf, 64, 64);
        let near_stats = analyze_bgra_frame(&near_black, 64, 64);
        let content_stats = analyze_bgra_frame(&content, 64, 64);

        assert!(zero_stats.is_black);
        assert!(near_stats.is_black);
        assert!(!content_stats.is_black);
        assert!(content_stats.mean_luma > 50.0);
    }

    #[test]
    fn minimized_probe_at_1_5s_and_frozen_at_2_5s_while_visible_stays_active() {
        let mut monitor = FrameFreshnessMonitor::new();
        let frame1 = solid_bgra(64, 64, 20, 40, 180, 255);
        let frame2 = solid_bgra(64, 64, 30, 160, 50, 255);

        // t = 0: visible window receives a frame -> Active
        let t0 = 100_000_000;
        assert_eq!(
            monitor.on_frame(&frame1, 64, 64, t0, false, ActiveBackend::Wgc),
            CaptureStatus::Active
        );
        // Idle visible window after 3.0s remains Active and does not trigger minimized probe
        assert!(!monitor.should_probe_minimized(t0 + 30_000_000, false));
        assert_eq!(
            monitor.on_idle_tick(t0 + 30_000_000, false),
            CaptureStatus::Active
        );

        // t = 3.1s: window is minimized and emits an identical stale frame
        let t1 = t0 + 31_000_000;
        monitor.on_frame(&frame1, 64, 64, t1, true, ActiveBackend::Wgc);
        assert!(!monitor.should_probe_minimized(t1 + 10_000_000, true));

        // t1 + 1.5s: should trigger PrintWindow probe
        let t_probe = t1 + MINIMIZED_PROBE_THRESHOLD_HNS;
        assert!(monitor.should_probe_minimized(t_probe, true));

        // If PrintWindow probe returns fresh non-black content -> Limited (not Frozen)
        let limited_status = monitor.on_minimized_probe_result(
            &MinimizedProbeOutcome::Frame {
                width: 64,
                height: 64,
                bgra: frame2,
            },
            t_probe,
        );
        assert_eq!(limited_status, CaptureStatus::Limited);
        assert!(!monitor.restore_suggested());

        // If minimized window goes stale again for 2.5s -> Frozen + restore_suggested
        let t_frozen = t_probe + FROZEN_THRESHOLD_HNS;
        assert_eq!(monitor.on_idle_tick(t_frozen, true), CaptureStatus::Frozen);
        assert!(monitor.restore_suggested());

        // TimedOut probe also transitions to Frozen + restore_suggested
        let mut monitor2 = FrameFreshnessMonitor::new();
        monitor2.on_frame(&frame1, 64, 64, t0, true, ActiveBackend::Wgc);
        assert_eq!(
            monitor2.on_minimized_probe_result(&MinimizedProbeOutcome::TimedOut, t0 + 20_000_000),
            CaptureStatus::Frozen
        );
        assert!(monitor2.restore_suggested());
    }

    #[test]
    fn timed_out_or_hung_probe_latches_until_restore_or_fresh_frame() {
        let mut monitor = FrameFreshnessMonitor::new();
        let frame1 = solid_bgra(64, 64, 20, 40, 180, 255);
        let frame2 = solid_bgra(64, 64, 30, 160, 50, 255);
        let t0 = 100_000_000;

        monitor.on_frame(&frame1, 64, 64, t0, true, ActiveBackend::Wgc);
        let t_probe1 = t0 + MINIMIZED_PROBE_THRESHOLD_HNS;
        assert!(monitor.should_probe_minimized(t_probe1, true));

        // After TimedOut, probing is latched off even well past the throttle threshold.
        assert_eq!(
            monitor.on_minimized_probe_result(&MinimizedProbeOutcome::TimedOut, t_probe1),
            CaptureStatus::Frozen
        );
        assert!(!monitor.should_probe_minimized(t_probe1 + MINIMIZED_PROBE_THRESHOLD_HNS * 10, true));

        // Restoring the window clears the latch.
        assert_eq!(
            monitor.on_idle_tick(t_probe1 + MINIMIZED_PROBE_THRESHOLD_HNS * 11, false),
            CaptureStatus::Active
        );
        let t2 = t_probe1 + MINIMIZED_PROBE_THRESHOLD_HNS * 12;
        monitor.on_frame(&frame1, 64, 64, t2, true, ActiveBackend::Wgc);
        assert!(monitor.should_probe_minimized(t2 + MINIMIZED_PROBE_THRESHOLD_HNS, true));

        // Hung also latches off until a fresh non-black WGC frame arrives.
        assert_eq!(
            monitor.on_minimized_probe_result(
                &MinimizedProbeOutcome::Hung,
                t2 + MINIMIZED_PROBE_THRESHOLD_HNS,
            ),
            CaptureStatus::Frozen
        );
        assert!(!monitor.should_probe_minimized(t2 + MINIMIZED_PROBE_THRESHOLD_HNS * 5, true));

        // A fresh non-black frame while minimized resets the latch.
        let t3 = t2 + MINIMIZED_PROBE_THRESHOLD_HNS * 6;
        assert_eq!(
            monitor.on_frame(&frame2, 64, 64, t3, true, ActiveBackend::Wgc),
            CaptureStatus::Active
        );
        assert!(monitor.should_probe_minimized(t3 + MINIMIZED_PROBE_THRESHOLD_HNS, true));
    }

    fn solid_nv12(width: u32, height: u32, y: u8, u: u8, v: u8) -> Vec<u8> {
        let y_len = (width * height) as usize;
        let uv_len = y_len / 2;
        let mut buf = Vec::with_capacity(y_len + uv_len);
        buf.resize(y_len, y);
        for _ in 0..(uv_len / 2) {
            buf.push(u);
            buf.push(v);
        }
        buf
    }

    #[test]
    fn analyze_nv12_frame_detects_black_and_distinct_frames() {
        let studio_black = solid_nv12(64, 64, 16, 128, 128);
        let zero_black = solid_nv12(64, 64, 0, 128, 128);
        let bright = solid_nv12(64, 64, 180, 128, 128);
        let mut mutated = bright.clone();
        mutated[0] = 200;

        let black_stats = analyze_nv12_frame(&studio_black, 64, 64);
        let zero_stats = analyze_nv12_frame(&zero_black, 64, 64);
        let bright_stats = analyze_nv12_frame(&bright, 64, 64);
        let mutated_stats = analyze_nv12_frame(&mutated, 64, 64);

        assert!(black_stats.is_black);
        assert!(zero_stats.is_black);
        assert!(!bright_stats.is_black);
        assert!(bright_stats.mean_luma >= 179.0);
        assert_ne!(bright_stats.hash, mutated_stats.hash);

        // Truncated NV12 buffer is safely treated as black without panicking.
        let truncated = vec![200u8; 64];
        assert!(analyze_nv12_frame(&truncated, 64, 64).is_black);

        // on_frame_with_format dispatches NV12 accurately while minimized.
        let mut monitor = FrameFreshnessMonitor::new();
        assert_eq!(
            monitor.on_frame_with_format(
                &bright,
                64,
                64,
                100_000_000,
                true,
                ActiveBackend::Wgc,
                PipePixelFormat::Nv12
            ),
            CaptureStatus::Active
        );
        assert_eq!(
            monitor.on_frame_with_format(
                &studio_black,
                64,
                64,
                100_000_000 + FROZEN_THRESHOLD_HNS,
                true,
                ActiveBackend::Wgc,
                PipePixelFormat::Nv12
            ),
            CaptureStatus::Frozen
        );
    }

    #[test]
    fn static_non_black_print_window_stays_limited_and_polls_at_250ms() {
        let mut monitor = FrameFreshnessMonitor::new();
        let frame = solid_bgra(64, 64, 40, 120, 200, 255);
        let t0 = 10_000_000;

        // Visible WGC capture establishes hash.
        assert_eq!(
            monitor.on_frame(&frame, 64, 64, t0, false, ActiveBackend::Wgc),
            CaptureStatus::Active
        );

        // Window is minimized; after 1.5s PrintWindow returns the same static non-black frame.
        monitor.on_idle_tick(t0 + 1_000_000, true);
        let t_probe1 = t0 + 1_000_000 + MINIMIZED_PROBE_THRESHOLD_HNS;
        assert!(monitor.should_probe_minimized(t_probe1, true));
        assert_eq!(
            monitor.on_minimized_probe_result(
                &MinimizedProbeOutcome::Frame {
                    width: 64,
                    height: 64,
                    bgra: frame.clone(),
                },
                t_probe1,
            ),
            CaptureStatus::Limited
        );
        assert!(!monitor.restore_suggested());

        // Subsequent PrintWindow poll at +250 ms continues returning Limited even for static content.
        assert!(!monitor.should_probe_minimized(t_probe1 + 1_000_000, true));
        let t_probe2 = t_probe1 + MINIMIZED_ACTIVE_POLL_HNS;
        assert!(monitor.should_probe_minimized(t_probe2, true));
        assert_eq!(
            monitor.on_minimized_probe_result(
                &MinimizedProbeOutcome::Frame {
                    width: 64,
                    height: 64,
                    bgra: frame,
                },
                t_probe2,
            ),
            CaptureStatus::Limited
        );
    }
}
