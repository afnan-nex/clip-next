pub mod capture;
pub mod devices;
pub mod meters;
pub mod pacer;
pub mod resampler;

pub use crate::utils::AudioOutputMode;

use ringbuf::{HeapCons, HeapRb};
use ringbuf::traits::Split;

use crate::audio::capture::{
    AudioCaptureWorkerHandle, AudioStreamKind, AudioWorkerConfig, DEFAULT_RINGBUF_SECONDS,
};
use crate::storage::AudioSettings;
use crate::utils::{AudioStreamHealth, AudioTelemetrySnapshot};

/// Recording SPSC ring buffer consumers attached to active WASAPI capture workers.
pub struct RecordingAudioConsumers {
    pub system: Option<HeapCons<f32>>,
    pub mic: Option<HeapCons<f32>>,
}

/// Coordinates independent WASAPI loopback and microphone capture workers for live metering
/// (`Audio` / `Recording` / `Dashboard` views) and recording stream attachment (`AUD-01`..`AUD-05`).
pub struct AudioCaptureManager {
    system_worker: AudioCaptureWorkerHandle,
    mic_worker: AudioCaptureWorkerHandle,
    sample_rate: u32,
}

impl AudioCaptureManager {
    /// Start live WASAPI loopback and microphone monitoring workers from `AudioSettings`.
    pub fn new(settings: &AudioSettings) -> Self {
        let mut sanitized = settings.clone();
        sanitized.clamp_validated();

        let system_worker = AudioCaptureWorkerHandle::spawn(AudioWorkerConfig {
            kind: AudioStreamKind::SystemLoopback,
            device_id: sanitized.system_audio_device.clone(),
            target_sample_rate: sanitized.sample_rate,
            muted: sanitized.system_audio_muted,
            gain_percent: 100,
            enabled: sanitized.system_audio_enabled,
        });

        let mic_worker = AudioCaptureWorkerHandle::spawn(AudioWorkerConfig {
            kind: AudioStreamKind::Microphone,
            device_id: sanitized.microphone_device.clone(),
            target_sample_rate: sanitized.sample_rate,
            muted: sanitized.microphone_muted,
            gain_percent: sanitized.microphone_gain_percent,
            enabled: sanitized.microphone_enabled,
        });

        Self {
            system_worker,
            mic_worker,
            sample_rate: sanitized.sample_rate,
        }
    }

    /// Update live audio settings; respawns a worker only if its endpoint ID or sample rate changed.
    pub fn apply_settings(&mut self, settings: &AudioSettings) {
        let mut sanitized = settings.clone();
        sanitized.clamp_validated();
        self.sample_rate = sanitized.sample_rate;

        if self.system_worker.is_finished()
            || self.system_worker.device_id() != sanitized.system_audio_device
            || self.system_worker.target_sample_rate() != sanitized.sample_rate
        {
            self.system_worker.stop_and_join();
            self.system_worker = AudioCaptureWorkerHandle::spawn(AudioWorkerConfig {
                kind: AudioStreamKind::SystemLoopback,
                device_id: sanitized.system_audio_device.clone(),
                target_sample_rate: sanitized.sample_rate,
                muted: sanitized.system_audio_muted,
                gain_percent: 100,
                enabled: sanitized.system_audio_enabled,
            });
        } else {
            self.system_worker.set_enabled(sanitized.system_audio_enabled);
            self.system_worker.set_muted(sanitized.system_audio_muted);
        }

        if self.mic_worker.is_finished()
            || self.mic_worker.device_id() != sanitized.microphone_device
            || self.mic_worker.target_sample_rate() != sanitized.sample_rate
        {
            self.mic_worker.stop_and_join();
            self.mic_worker = AudioCaptureWorkerHandle::spawn(AudioWorkerConfig {
                kind: AudioStreamKind::Microphone,
                device_id: sanitized.microphone_device.clone(),
                target_sample_rate: sanitized.sample_rate,
                muted: sanitized.microphone_muted,
                gain_percent: sanitized.microphone_gain_percent,
                enabled: sanitized.microphone_enabled,
            });
        } else {
            self.mic_worker.set_enabled(sanitized.microphone_enabled);
            self.mic_worker.set_muted(sanitized.microphone_muted);
            self.mic_worker
                .set_gain_percent(sanitized.microphone_gain_percent);
        }
    }

    /// Update only live-safe controls (mute and microphone gain) without respawning workers or
    /// detaching active recording SPSC producers.
    pub fn apply_live_controls(&self, settings: &AudioSettings) {
        let mut sanitized = settings.clone();
        sanitized.clamp_validated();
        self.system_worker.set_muted(sanitized.system_audio_muted);
        self.mic_worker.set_muted(sanitized.microphone_muted);
        self.mic_worker
            .set_gain_percent(sanitized.microphone_gain_percent);
    }

    /// Non-blocking snapshot of live system & microphone health, warnings, and peak/RMS meters (`D-04`).
    pub fn telemetry_snapshot(&self) -> AudioTelemetrySnapshot {
        let sys_shared = self.system_worker.shared();
        let mic_shared = self.mic_worker.shared();

        let system_health = sys_shared.health();
        let mic_health = mic_shared.health();

        let warning = match (sys_shared.warning(), mic_shared.warning()) {
            (Some(s), Some(m)) => Some(format!("{s} | {m}")),
            (Some(s), None) => Some(s),
            (None, Some(m)) => Some(m),
            (None, None) => None,
        };

        AudioTelemetrySnapshot {
            system_health,
            mic_health,
            system_meter: sys_shared.meters.snapshot(),
            mic_meter: mic_shared.meters.snapshot(),
            warning,
        }
    }

    /// Attach bounded `HeapRb<f32>` SPSC consumers for an active recording session (`AUD-05`, `AUD-06`).
    pub fn attach_recording_streams(&self, mode: AudioOutputMode) -> RecordingAudioConsumers {
        let capacity_samples = (self.sample_rate as usize) * 2 * DEFAULT_RINGBUF_SECONDS;

        let system = if mode.uses_system() && self.system_worker.shared().is_enabled() {
            let (prod, cons) = HeapRb::<f32>::new(capacity_samples).split();
            self.system_worker.attach_recording_producer(prod);
            Some(cons)
        } else {
            self.system_worker.detach_recording_producer();
            None
        };

        let mic = if mode.uses_mic() && self.mic_worker.shared().is_enabled() {
            let (prod, cons) = HeapRb::<f32>::new(capacity_samples).split();
            self.mic_worker.attach_recording_producer(prod);
            Some(cons)
        } else {
            self.mic_worker.detach_recording_producer();
            None
        };

        RecordingAudioConsumers { system, mic }
    }

    /// Detach any active recording SPSC consumers while keeping live monitoring meters running.
    pub fn detach_recording_streams(&self) {
        self.system_worker.detach_recording_producer();
        self.mic_worker.detach_recording_producer();
    }

    /// Configured target sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Gracefully stop and join both audio capture worker threads.
    pub fn shutdown(&mut self) {
        self.detach_recording_streams();
        self.system_worker.stop_and_join();
        self.mic_worker.stop_and_join();
    }

    /// Returns `true` if either stream is currently disabled.
    pub fn any_disabled(&self) -> bool {
        matches!(self.system_worker.shared().health(), AudioStreamHealth::Disabled)
            || matches!(self.mic_worker.shared().health(), AudioStreamHealth::Disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_capture_manager_exposes_telemetry_and_attaches_detaches_consumers() {
        let settings = AudioSettings {
            system_audio_enabled: true,
            microphone_enabled: true,
            ..Default::default()
        };

        let mut manager = AudioCaptureManager::new(&settings);
        let snap = manager.telemetry_snapshot();
        // Should return a valid snapshot immediately without blocking.
        assert!(snap.system_meter.peak_l >= 0.0);
        assert!(snap.mic_meter.peak_l >= 0.0);

        let consumers = manager.attach_recording_streams(AudioOutputMode::SeparateTracks);
        assert!(consumers.system.is_some());
        assert!(consumers.mic.is_some());

        manager.detach_recording_streams();

        let sys_only = manager.attach_recording_streams(AudioOutputMode::SystemOnly);
        assert!(sys_only.system.is_some());
        assert!(sys_only.mic.is_none());

        let none = manager.attach_recording_streams(AudioOutputMode::None);
        assert!(none.system.is_none());
        assert!(none.mic.is_none());

        manager.shutdown();
    }
}
