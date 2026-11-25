use std::sync::atomic::{AtomicU32, Ordering};

use crate::utils::AudioMeterLevel;

/// Lock-free stereo peak and RMS level meter updated on audio threads and polled at 60 Hz by UI (`AUD-03`).
#[derive(Debug, Default)]
pub struct AtomicAudioMeters {
    peak_l: AtomicU32,
    peak_r: AtomicU32,
    rms_l: AtomicU32,
    rms_r: AtomicU32,
}

impl AtomicAudioMeters {
    /// Create a zeroed `AtomicAudioMeters` instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Update peak and RMS levels from an interleaved stereo `f32` PCM buffer without heap allocations.
    pub fn update_from_stereo_interleaved(&self, samples: &[f32]) {
        if samples.len() < 2 {
            return;
        }

        let mut max_l = 0.0_f32;
        let mut max_r = 0.0_f32;
        let mut sum_sq_l = 0.0_f64;
        let mut sum_sq_r = 0.0_f64;
        let mut frames = 0usize;

        for frame in samples.as_chunks::<2>().0 {
            let l = sanitize_unit(frame[0]).abs();
            let r = sanitize_unit(frame[1]).abs();
            if l > max_l {
                max_l = l;
            }
            if r > max_r {
                max_r = r;
            }
            sum_sq_l += f64::from(l) * f64::from(l);
            sum_sq_r += f64::from(r) * f64::from(r);
            frames += 1;
        }

        if frames == 0 {
            return;
        }

        let rms_l = ((sum_sq_l / frames as f64).sqrt() as f32).clamp(0.0, 1.0);
        let rms_r = ((sum_sq_r / frames as f64).sqrt() as f32).clamp(0.0, 1.0);

        self.peak_l.store(max_l.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.peak_r.store(max_r.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.rms_l.store(rms_l.to_bits(), Ordering::Relaxed);
        self.rms_r.store(rms_r.to_bits(), Ordering::Relaxed);
    }

    /// Decay current peak and RMS levels by `factor` (clamped to `[0.0, 1.0]`).
    pub fn decay(&self, factor: f32) {
        let f = if factor.is_finite() {
            factor.clamp(0.0, 1.0)
        } else {
            0.0
        };
        decay_atomic(&self.peak_l, f);
        decay_atomic(&self.peak_r, f);
        decay_atomic(&self.rms_l, f);
        decay_atomic(&self.rms_r, f);
    }

    /// Reset all meter levels to `0.0`.
    pub fn reset(&self) {
        let zero = 0.0_f32.to_bits();
        self.peak_l.store(zero, Ordering::Relaxed);
        self.peak_r.store(zero, Ordering::Relaxed);
        self.rms_l.store(zero, Ordering::Relaxed);
        self.rms_r.store(zero, Ordering::Relaxed);
    }

    /// Lock-free snapshot of current peak and RMS levels.
    pub fn snapshot(&self) -> AudioMeterLevel {
        AudioMeterLevel {
            peak_l: f32::from_bits(self.peak_l.load(Ordering::Relaxed)),
            peak_r: f32::from_bits(self.peak_r.load(Ordering::Relaxed)),
            rms_l: f32::from_bits(self.rms_l.load(Ordering::Relaxed)),
            rms_r: f32::from_bits(self.rms_r.load(Ordering::Relaxed)),
        }
    }
}

/// Apply mute and clamped gain (`0..=200%`) to interleaved `f32` samples in-place,
/// sanitizing non-finite values and soft-clipping/clamping into `[-1.0, 1.0]` (`T-05-01`).
pub fn apply_gain_and_mute(samples: &mut [f32], muted: bool, gain_percent: u32) {
    if muted {
        samples.fill(0.0);
        return;
    }

    let gain = (gain_percent.min(200) as f32) / 100.0;
    for sample in samples.iter_mut() {
        let clean = if sample.is_finite() { *sample } else { 0.0 };
        let scaled = clean * gain;
        // Soft-clipping above +/-0.95 via tanh knee, then hard-clamped to [-1.0, 1.0].
        let clipped = if scaled.abs() > 0.95 {
            scaled.tanh()
        } else {
            scaled
        };
        *sample = clipped.clamp(-1.0, 1.0);
    }
}

#[inline]
fn sanitize_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn decay_atomic(slot: &AtomicU32, factor: f32) {
    let cur = f32::from_bits(slot.load(Ordering::Relaxed));
    let next = if cur.is_finite() {
        (cur * factor).clamp(0.0, 1.0)
    } else {
        0.0
    };
    slot.store(next.to_bits(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_rms_and_decay() {
        let meters = AtomicAudioMeters::new();
        // Constant L=0.5, R=-0.25 -> peak_l=0.5, rms_l=0.5, peak_r=0.25, rms_r=0.25
        let buf = [0.5_f32, -0.25_f32, 0.5, -0.25, 0.5, -0.25, 0.5, -0.25];
        meters.update_from_stereo_interleaved(&buf);

        let snap = meters.snapshot();
        assert!((snap.peak_l - 0.5).abs() < 1e-5);
        assert!((snap.rms_l - 0.5).abs() < 1e-5);
        assert!((snap.peak_r - 0.25).abs() < 1e-5);
        assert!((snap.rms_r - 0.25).abs() < 1e-5);

        // Sine wave on L, zero on R: peak=1.0, rms=1/sqrt(2) ~= 0.7071
        let mut sine = Vec::with_capacity(2000);
        for i in 0..1000 {
            let phase = (i as f32) * std::f32::consts::TAU / 100.0;
            sine.push(phase.sin());
            sine.push(0.0);
        }
        meters.update_from_stereo_interleaved(&sine);
        let snap_sine = meters.snapshot();
        assert!((snap_sine.peak_l - 1.0).abs() < 1e-3);
        assert!((snap_sine.rms_l - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-2);
        assert_eq!(snap_sine.peak_r, 0.0);

        meters.decay(0.5);
        let decayed = meters.snapshot();
        assert!((decayed.peak_l - snap_sine.peak_l * 0.5).abs() < 1e-5);
        assert!((decayed.rms_l - snap_sine.rms_l * 0.5).abs() < 1e-5);
    }

    #[test]
    fn gain_mute_and_sanitization() {
        let mut muted_buf = [0.5_f32, -0.8, f32::NAN, f32::INFINITY];
        apply_gain_and_mute(&mut muted_buf, true, 200);
        assert_eq!(muted_buf, [0.0, 0.0, 0.0, 0.0]);

        let mut gain_buf = [0.25_f32, -0.9, 0.9, f32::NAN, f32::NEG_INFINITY];
        apply_gain_and_mute(&mut gain_buf, false, 300); // clamped to 200% (2.0x)
        assert!((gain_buf[0] - 0.5).abs() < 1e-5);
        assert!(gain_buf[1] >= -1.0 && gain_buf[1] < -0.9);
        assert!(gain_buf[2] <= 1.0 && gain_buf[2] > 0.9);
        assert_eq!(gain_buf[3], 0.0);
        assert_eq!(gain_buf[4], 0.0);
        for s in gain_buf {
            assert!(s.is_finite());
            assert!((-1.0..=1.0).contains(&s));
        }
    }

    #[test]
    fn lock_free_atomic_snapshot_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<AtomicAudioMeters>();

        let meters = AtomicAudioMeters::new();
        meters.update_from_stereo_interleaved(&[0.3, -0.6]);
        let snap = meters.snapshot();
        assert!((snap.peak_l - 0.3).abs() < 1e-5);
        assert!((snap.peak_r - 0.6).abs() < 1e-5);
        meters.reset();
        assert_eq!(meters.snapshot(), AudioMeterLevel::default());
    }
}
