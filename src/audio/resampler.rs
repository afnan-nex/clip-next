use anyhow::Context;
use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

/// Normalize mono, stereo, or multichannel interleaved `f32` PCM into interleaved stereo `f32`
/// clamped to `[-1.0, 1.0]` with non-finite values sanitized to `0.0` (`AUD-05`, `T-05-01`).
pub fn normalize_to_stereo_f32(input: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    if channels == 0 || input.is_empty() {
        return;
    }

    let frames = input.len() / channels;
    out.reserve(frames * 2);

    match channels {
        1 => {
            for &s in &input[..frames] {
                let clean = sanitize_sample(s);
                out.push(clean);
                out.push(clean);
            }
        }
        2 => {
            for frame in input[..frames * 2].as_chunks::<2>().0 {
                out.push(sanitize_sample(frame[0]));
                out.push(sanitize_sample(frame[1]));
            }
        }
        _ => {
            // Multichannel downmix:
            // - Ch 0: Front Left, Ch 1: Front Right
            // - Ch 2: Center (if >= 3ch) folded at -3 dB (0.7071) into L/R
            // - Ch 3: LFE (skipped to avoid mud)
            // - Ch 4/5: Surround Left/Right (if >= 6ch) folded at 0.5 into L/R
            const INV_SQRT_2: f32 = std::f32::consts::FRAC_1_SQRT_2;
            for frame in input[..frames * channels].chunks_exact(channels) {
                let mut l = sanitize_sample(frame[0]);
                let mut r = sanitize_sample(frame[1]);

                let center = sanitize_sample(frame[2]) * INV_SQRT_2;
                l += center;
                r += center;

                if channels >= 6 {
                    l += sanitize_sample(frame[4]) * 0.5;
                    r += sanitize_sample(frame[5]) * 0.5;
                }

                out.push(l.clamp(-1.0, 1.0));
                out.push(r.clamp(-1.0, 1.0));
            }
        }
    }
}

#[inline]
fn sanitize_sample(s: f32) -> f32 {
    if s.is_finite() {
        s.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Stereo `f32` sample rate converter backed by `rubato::Fft<f32>` (`5.1.0`) with a zero-overhead
/// bypass when `in_rate == out_rate` (`AUD-05`).
pub struct StereoResampler {
    in_rate: u32,
    out_rate: u32,
    resampler: Option<Fft<f32>>,
    pending_in: Vec<f32>,
    scratch_out: Vec<f32>,
}

impl StereoResampler {
    /// Default FFT chunk size in frames for steady-state audio resampling (~21.3 ms at 48 kHz).
    pub const DEFAULT_CHUNK_FRAMES: usize = 1024;

    /// Construct a `StereoResampler` converting from `in_rate` Hz to `out_rate` Hz.
    pub fn new(in_rate: u32, out_rate: u32) -> anyhow::Result<Self> {
        anyhow::ensure!(in_rate > 0 && out_rate > 0, "sample rates must be > 0");

        if in_rate == out_rate {
            return Ok(Self {
                in_rate,
                out_rate,
                resampler: None,
                pending_in: Vec::new(),
                scratch_out: Vec::new(),
            });
        }

        let resampler = Fft::<f32>::new(
            in_rate as usize,
            out_rate as usize,
            Self::DEFAULT_CHUNK_FRAMES,
            2,
            FixedSync::Input,
        )
        .context("initialize rubato::Fft stereo resampler")?;

        let max_in = resampler.input_frames_max();
        let max_out = resampler.output_frames_max();

        Ok(Self {
            in_rate,
            out_rate,
            resampler: Some(resampler),
            pending_in: Vec::with_capacity(max_in * 4),
            scratch_out: vec![0.0_f32; max_out * 2],
        })
    }

    /// Configured input sample rate in Hz.
    pub fn in_rate(&self) -> u32 {
        self.in_rate
    }

    /// Configured output sample rate in Hz.
    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }

    /// Process interleaved stereo `f32` input samples and append resampled stereo `f32` frames to `out`.
    pub fn process(&mut self, stereo_in: &[f32], out: &mut Vec<f32>) -> anyhow::Result<()> {
        let Some(ref mut resampler) = self.resampler else {
            out.extend_from_slice(stereo_in);
            return Ok(());
        };

        let usable_samples = (stereo_in.len() / 2) * 2;
        if usable_samples == 0 {
            return Ok(());
        }
        self.pending_in
            .extend_from_slice(&stereo_in[..usable_samples]);

        loop {
            let needed_frames = resampler.input_frames_next();
            let needed_samples = needed_frames * 2;
            if self.pending_in.len() < needed_samples {
                break;
            }

            let out_capacity_frames = self.scratch_out.len() / 2;
            let in_adapter =
                InterleavedSlice::new(&self.pending_in[..needed_samples], 2, needed_frames)
                    .context("create rubato input InterleavedSlice")?;
            let mut out_adapter =
                InterleavedSlice::new_mut(&mut self.scratch_out[..], 2, out_capacity_frames)
                    .context("create rubato output InterleavedSlice")?;

            let (_frames_read, frames_written) = resampler
                .process_into_buffer(&in_adapter, &mut out_adapter, None)
                .context("rubato process_into_buffer")?;

            out.extend_from_slice(&self.scratch_out[..frames_written * 2]);

            let remaining = self.pending_in.len() - needed_samples;
            self.pending_in.copy_within(needed_samples.., 0);
            self.pending_in.truncate(remaining);
        }

        Ok(())
    }

    /// Flush any remaining buffered input frames by zero-padding to the next FFT chunk.
    pub fn flush(&mut self, out: &mut Vec<f32>) -> anyhow::Result<()> {
        let Some(ref mut resampler) = self.resampler else {
            return Ok(());
        };
        if self.pending_in.is_empty() {
            return Ok(());
        }

        let needed_frames = resampler.input_frames_next();
        let needed_samples = needed_frames * 2;
        if self.pending_in.len() < needed_samples {
            self.pending_in.resize(needed_samples, 0.0);
        }

        let out_capacity_frames = self.scratch_out.len() / 2;
        let in_adapter =
            InterleavedSlice::new(&self.pending_in[..needed_samples], 2, needed_frames)
                .context("create rubato flush InterleavedSlice")?;
        let mut out_adapter =
            InterleavedSlice::new_mut(&mut self.scratch_out[..], 2, out_capacity_frames)
                .context("create rubato flush InterleavedSlice")?;

        let (_frames_read, frames_written) = resampler
            .process_into_buffer(&in_adapter, &mut out_adapter, None)
            .context("rubato flush process_into_buffer")?;

        out.extend_from_slice(&self.scratch_out[..frames_written * 2]);
        self.pending_in.clear();
        Ok(())
    }

    /// Clear any buffered input samples without emitting output.
    pub fn reset(&mut self) {
        self.pending_in.clear();
        if let Some(ref mut resampler) = self.resampler {
            resampler.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_mono_stereo_and_5_1() {
        let mut out = Vec::new();

        // Mono -> Stereo
        normalize_to_stereo_f32(&[0.25, -0.5, f32::NAN], 1, &mut out);
        assert_eq!(out, vec![0.25, 0.25, -0.5, -0.5, 0.0, 0.0]);

        // Stereo -> Stereo
        normalize_to_stereo_f32(&[0.4, -0.8, 1.5, -2.0], 2, &mut out);
        assert_eq!(out, vec![0.4, -0.8, 1.0, -1.0]);

        // 5.1 (6ch) -> Stereo
        // FL=0.2, FR=0.3, FC=0.5, LFE=0.9 (ignored), BL=0.2, BR=0.4
        let six_ch = [0.2_f32, 0.3, 0.5, 0.9, 0.2, 0.4];
        normalize_to_stereo_f32(&six_ch, 6, &mut out);
        assert_eq!(out.len(), 2);
        let expected_l = 0.2 + 0.5 * std::f32::consts::FRAC_1_SQRT_2 + 0.2 * 0.5;
        let expected_r = 0.3 + 0.5 * std::f32::consts::FRAC_1_SQRT_2 + 0.4 * 0.5;
        assert!((out[0] - expected_l).abs() < 1e-5);
        assert!((out[1] - expected_r).abs() < 1e-5);
    }

    #[test]
    fn resample_44100_to_48000_produces_expected_ratio() {
        let mut resampler = StereoResampler::new(44100, 48000).expect("create resampler");
        // Feed 1 second (44100 stereo frames) of a 440 Hz sine wave.
        let in_frames = 44100usize;
        let mut input = Vec::with_capacity(in_frames * 2);
        for i in 0..in_frames {
            let sample = (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / 44100.0).sin() * 0.5;
            input.push(sample);
            input.push(-sample);
        }

        let mut output = Vec::new();
        for chunk in input.chunks(512 * 2) {
            resampler.process(chunk, &mut output).expect("process chunk");
        }
        resampler.flush(&mut output).expect("flush");

        let out_frames = output.len() / 2;
        // Expect ~48000 frames (within 1 chunk tolerance due to flush padding).
        assert!(
            (47000..=49500).contains(&out_frames),
            "unexpected resampled frame count: {out_frames}"
        );
        for s in &output {
            assert!(s.is_finite());
        }
    }

    #[test]
    fn bypass_when_rates_match() {
        let mut resampler = StereoResampler::new(48000, 48000).expect("create bypass resampler");
        let input = vec![0.1_f32, -0.2, 0.3, -0.4, 0.5, -0.6];
        let mut output = Vec::new();
        resampler.process(&input, &mut output).expect("bypass process");
        assert_eq!(output, input);
    }
}
