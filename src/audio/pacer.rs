use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ringbuf::HeapCons;
use ringbuf::traits::Consumer;

/// Fixed audio pacing chunk duration in milliseconds (20 ms = 50 chunks/sec).
pub const AUDIO_CHUNK_MS: u32 = 20;

/// QPC-anchored sample-position audio pacer with silence synthesis and pause/resume continuity (`AUD-05`, `D-02`, `D-03`).
pub struct QpcAudioPacer {
    sample_rate: u32,
    chunk_frames: usize,
    chunk_samples: usize,
    session_start_hns: u64,
    anchor_hns: u64,
    anchor_frame_index: u64,
    emitted_frames: u64,
    paused_accum_hns: u64,
    pause_started_hns: Option<u64>,
    paused_flag: Arc<AtomicBool>,
    scratch_f32: Vec<f32>,
}

impl QpcAudioPacer {
    /// Construct a `QpcAudioPacer` anchored at `now_hns` for `sample_rate` Hz stereo `f32le`.
    pub fn new(sample_rate: u32, now_hns: u64, paused_flag: Arc<AtomicBool>) -> Self {
        let rate = if sample_rate == 44100 { 44100 } else { 48000 };
        let chunk_frames = (rate / (1000 / AUDIO_CHUNK_MS)).max(1) as usize;
        let chunk_samples = chunk_frames * 2;
        Self {
            sample_rate: rate,
            chunk_frames,
            chunk_samples,
            session_start_hns: now_hns,
            anchor_hns: now_hns,
            anchor_frame_index: 0,
            emitted_frames: 0,
            paused_accum_hns: 0,
            pause_started_hns: None,
            paused_flag,
            scratch_f32: vec![0.0_f32; chunk_samples],
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn chunk_frames(&self) -> usize {
        self.chunk_frames
    }

    pub fn chunk_bytes(&self) -> usize {
        self.chunk_samples * std::mem::size_of::<f32>()
    }

    pub fn emitted_frames(&self) -> u64 {
        self.emitted_frames
    }

    pub fn paused_accum_hns(&self) -> u64 {
        self.paused_accum_hns
    }

    pub fn anchor_hns(&self) -> u64 {
        self.anchor_hns
    }

    /// Active recording duration in HNS excluding paused intervals.
    pub fn active_elapsed_hns(&self, now_hns: u64) -> u64 {
        let effective_now = self.pause_started_hns.unwrap_or(now_hns);
        effective_now
            .saturating_sub(self.session_start_hns)
            .saturating_sub(self.paused_accum_hns)
    }

    /// Explicitly transition into `Paused` at `now_hns`.
    pub fn pause(&mut self, now_hns: u64) {
        self.paused_flag.store(true, Ordering::Relaxed);
        if self.pause_started_hns.is_none() {
            self.pause_started_hns = Some(now_hns);
        }
    }

    /// Explicitly resume from `Paused` at `now_hns`, shifting `anchor_hns` so no burst is emitted.
    pub fn resume(&mut self, now_hns: u64) {
        self.paused_flag.store(false, Ordering::Relaxed);
        if let Some(started) = self.pause_started_hns.take() {
            self.paused_accum_hns = self
                .paused_accum_hns
                .saturating_add(now_hns.saturating_sub(started));
            self.anchor_hns = now_hns;
            self.anchor_frame_index = self.emitted_frames;
        }
    }

    /// Poll for the next 20 ms stereo `f32le` chunk at `now_hns`, draining `consumer` if paused
    /// or padding any deficit with `0.0_f32` silence when `consumer` is empty.
    pub fn next_chunk_bytes(
        &mut self,
        now_hns: u64,
        consumer: &mut HeapCons<f32>,
    ) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        if self.poll_chunk_into(now_hns, consumer, &mut out) {
            Some(out)
        } else {
            None
        }
    }

    /// Zero-allocation variant of `next_chunk_bytes` that writes the 20 ms `f32le` chunk into `out`.
    pub fn poll_chunk_into(
        &mut self,
        now_hns: u64,
        consumer: &mut HeapCons<f32>,
        out: &mut Vec<u8>,
    ) -> bool {
        if self.paused_flag.load(Ordering::Relaxed) {
            if self.pause_started_hns.is_none() {
                self.pause_started_hns = Some(now_hns);
            }
            consumer.clear();
            return false;
        }

        if let Some(started) = self.pause_started_hns.take() {
            self.paused_accum_hns = self
                .paused_accum_hns
                .saturating_add(now_hns.saturating_sub(started));
            self.anchor_hns = now_hns;
            self.anchor_frame_index = self.emitted_frames;
        }

        let elapsed_from_anchor = now_hns.saturating_sub(self.anchor_hns);
        let target_frames = self.anchor_frame_index.saturating_add(
            ((elapsed_from_anchor as u128 * self.sample_rate as u128) / 10_000_000u128) as u64,
        );

        if target_frames.saturating_sub(self.emitted_frames) < self.chunk_frames as u64 {
            return false;
        }

        let read = consumer.pop_slice(&mut self.scratch_f32[..self.chunk_samples]);
        // Keep stereo frame alignment if an odd sample count was ever present.
        let aligned_read = (read / 2) * 2;
        if aligned_read < self.chunk_samples {
            self.scratch_f32[aligned_read..self.chunk_samples].fill(0.0);
        }

        self.emitted_frames = self.emitted_frames.saturating_add(self.chunk_frames as u64);
        out.clear();
        out.extend_from_slice(bytemuck::cast_slice(&self.scratch_f32[..self.chunk_samples]));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::HeapRb;
    use ringbuf::traits::{Observer, Producer, Split};

    #[test]
    fn synthesizes_exact_zeroed_f32le_chunks_when_ringbuf_empty() {
        let rb = HeapRb::<f32>::new(48000 * 2);
        let (_prod, mut cons) = rb.split();
        let paused = Arc::new(AtomicBool::new(false));
        let mut pacer = QpcAudioPacer::new(48000, 1_000_000, paused);

        // 20 ms = 200_000 HNS -> 960 stereo frames = 7680 bytes
        assert_eq!(pacer.chunk_frames(), 960);
        assert_eq!(pacer.chunk_bytes(), 7680);

        // Before 20 ms has elapsed, no chunk is due.
        assert!(pacer.next_chunk_bytes(1_100_000, &mut cons).is_none());

        // At +40 ms (400_000 HNS), 2 chunks should be emitted sequentially.
        let c1 = pacer
            .next_chunk_bytes(1_400_000, &mut cons)
            .expect("first silence chunk");
        assert_eq!(c1.len(), 7680);
        assert!(c1.iter().all(|&b| b == 0));

        let c2 = pacer
            .next_chunk_bytes(1_400_000, &mut cons)
            .expect("second silence chunk");
        assert_eq!(c2.len(), 7680);
        assert!(c2.iter().all(|&b| b == 0));

        assert!(pacer.next_chunk_bytes(1_400_000, &mut cons).is_none());
        assert_eq!(pacer.emitted_frames(), 1920);
    }

    #[test]
    fn pause_drains_ringbuf_and_resume_shifts_anchor_without_burst() {
        let rb = HeapRb::<f32>::new(48000 * 2);
        let (mut prod, mut cons) = rb.split();
        let paused = Arc::new(AtomicBool::new(false));
        let mut pacer = QpcAudioPacer::new(48000, 1_000_000, Arc::clone(&paused));

        // Emit 1 chunk at +20 ms (1_200_000 HNS).
        let _ = prod.push_slice(&vec![0.25_f32; 960 * 2]);
        let chunk = pacer
            .next_chunk_bytes(1_200_000, &mut cons)
            .expect("active chunk");
        let floats: &[f32] = bytemuck::cast_slice(&chunk);
        assert!((floats[0] - 0.25).abs() < 1e-6);
        assert_eq!(pacer.emitted_frames(), 960);

        // Pause at 1_300_000 HNS and push samples while paused.
        paused.store(true, Ordering::Relaxed);
        let _ = prod.push_slice(&vec![0.5_f32; 960 * 2]);
        assert!(pacer.next_chunk_bytes(1_300_000, &mut cons).is_none());
        assert_eq!(cons.occupied_len(), 0, "paused pacer must drain ringbuf");
        assert_eq!(pacer.emitted_frames(), 960);

        // Resume 5 seconds later (51_300_000 HNS).
        paused.store(false, Ordering::Relaxed);
        assert!(
            pacer.next_chunk_bytes(51_300_000, &mut cons).is_none(),
            "resume must shift anchor_hns without emitting a 5s burst"
        );
        assert_eq!(pacer.paused_accum_hns(), 50_000_000);
        assert_eq!(pacer.active_elapsed_hns(51_300_000), 300_000);

        // 20 ms after resume (51_500_000 HNS), exactly 1 chunk is due.
        assert!(pacer.next_chunk_bytes(51_500_000, &mut cons).is_some());
        assert!(pacer.next_chunk_bytes(51_500_000, &mut cons).is_none());
        assert_eq!(pacer.emitted_frames(), 1920);
    }
}
