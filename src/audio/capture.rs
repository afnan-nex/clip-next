use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ringbuf::HeapProd;
use ringbuf::traits::{Observer, Producer};
use wasapi::{Direction, SampleType, StreamMode, WasapiError};

use crate::audio::devices::{ensure_mta, resolve_endpoint};
use crate::audio::meters::{AtomicAudioMeters, apply_gain_and_mute};
use crate::audio::resampler::{StereoResampler, normalize_to_stereo_f32};
use crate::utils::AudioStreamHealth;

/// `AUDCLNT_E_DEVICE_INVALIDATED` HRESULT (`0x88890004`).
pub const AUDCLNT_E_DEVICE_INVALIDATED_HRESULT: u32 = 0x8889_0004;

/// `AUDCLNT_S_BUFFER_EMPTY` HRESULT (`0x08890001`).
pub const AUDCLNT_S_BUFFER_EMPTY_HRESULT: u32 = 0x0889_0001;

/// Initial backoff delay in milliseconds when recovering from `AUDCLNT_E_DEVICE_INVALIDATED`.
pub const RECOVERY_BACKOFF_MIN_MS: u64 = 250;

/// Maximum bounded backoff delay in milliseconds when retrying device open.
pub const RECOVERY_BACKOFF_MAX_MS: u64 = 2000;

/// Bounded SPSC ring buffer capacity in seconds of stereo `f32` audio (`T-05-03`).
pub const DEFAULT_RINGBUF_SECONDS: usize = 2;

/// Identifies whether a capture worker captures system loopback or microphone input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioStreamKind {
    SystemLoopback,
    Microphone,
}

impl AudioStreamKind {
    /// Human-readable stream name for logs and status warnings.
    pub fn label(self) -> &'static str {
        match self {
            AudioStreamKind::SystemLoopback => "System audio",
            AudioStreamKind::Microphone => "Microphone",
        }
    }

    /// WASAPI endpoint direction for device enumeration/resolution.
    pub fn endpoint_direction(self) -> Direction {
        match self {
            AudioStreamKind::SystemLoopback => Direction::Render,
            AudioStreamKind::Microphone => Direction::Capture,
        }
    }

    fn thread_name(self) -> &'static str {
        match self {
            AudioStreamKind::SystemLoopback => "ur-audio-sys",
            AudioStreamKind::Microphone => "ur-audio-mic",
        }
    }
}

/// Classification of WASAPI errors for non-crashing recovery (`AUD-04`, `AUD-05`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasapiErrorClass {
    DeviceInvalidated,
    BufferEmpty,
    EventTimeout,
    Other,
}

/// Returns `true` if `hresult_bits` equals `AUDCLNT_E_DEVICE_INVALIDATED` (`0x88890004`).
#[inline]
pub fn is_device_invalidated_hresult(hresult_bits: u32) -> bool {
    hresult_bits == AUDCLNT_E_DEVICE_INVALIDATED_HRESULT
}

/// Classify a `wasapi::WasapiError` into recovery/idle/other categories.
pub fn classify_wasapi_error(err: &WasapiError) -> WasapiErrorClass {
    match err {
        WasapiError::EventTimeout => WasapiErrorClass::EventTimeout,
        WasapiError::DeviceNotFound(_) => WasapiErrorClass::DeviceInvalidated,
        WasapiError::Windows(win_err) => {
            let bits = win_err.code().0 as u32;
            if is_device_invalidated_hresult(bits) {
                WasapiErrorClass::DeviceInvalidated
            } else if bits == AUDCLNT_S_BUFFER_EMPTY_HRESULT {
                WasapiErrorClass::BufferEmpty
            } else {
                WasapiErrorClass::Other
            }
        }
        _ => WasapiErrorClass::Other,
    }
}

/// Compute next bounded exponential backoff delay (`250 ms -> 500 ms -> 1000 ms -> 2000 ms`).
pub fn next_recovery_backoff_ms(current_ms: u64) -> u64 {
    if current_ms < RECOVERY_BACKOFF_MIN_MS {
        RECOVERY_BACKOFF_MIN_MS
    } else {
        current_ms
            .saturating_mul(2)
            .clamp(RECOVERY_BACKOFF_MIN_MS, RECOVERY_BACKOFF_MAX_MS)
    }
}

/// Decode raw WASAPI PCM bytes into normalized `f32` samples in `[-1.0, 1.0]`.
pub fn decode_pcm_bytes_to_f32(
    bytes: &[u8],
    sample_type: SampleType,
    bits_per_sample: u16,
    out: &mut Vec<f32>,
) {
    out.clear();
    match (sample_type, bits_per_sample) {
        (SampleType::Float, 32) => {
            let chunks = bytes.as_chunks::<4>().0;
            out.reserve(chunks.len());
            for &b in chunks {
                let v = f32::from_le_bytes(b);
                out.push(if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
            }
        }
        (SampleType::Float, 64) => {
            let chunks = bytes.as_chunks::<8>().0;
            out.reserve(chunks.len());
            for &b in chunks {
                let v = f64::from_le_bytes(b) as f32;
                out.push(if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
            }
        }
        (SampleType::Int, 16) => {
            let chunks = bytes.as_chunks::<2>().0;
            out.reserve(chunks.len());
            const SCALE: f32 = 1.0 / 32768.0;
            for &b in chunks {
                let v = f32::from(i16::from_le_bytes(b)) * SCALE;
                out.push(v.clamp(-1.0, 1.0));
            }
        }
        (SampleType::Int, 24) => {
            let chunks = bytes.as_chunks::<3>().0;
            out.reserve(chunks.len());
            const SCALE: f32 = 1.0 / 8_388_608.0;
            for &b in chunks {
                // Sign-extend 24-bit little-endian signed integer to i32.
                let raw = ((b[0] as i32) | ((b[1] as i32) << 8) | ((b[2] as i32) << 16)) << 8 >> 8;
                let v = (raw as f32) * SCALE;
                out.push(v.clamp(-1.0, 1.0));
            }
        }
        (SampleType::Int, 32) => {
            let chunks = bytes.as_chunks::<4>().0;
            out.reserve(chunks.len());
            const SCALE: f32 = 1.0 / 2_147_483_648.0;
            for &b in chunks {
                let v = (i32::from_le_bytes(b) as f32) * SCALE;
                out.push(v.clamp(-1.0, 1.0));
            }
        }
        (SampleType::Int, 8) => {
            out.reserve(bytes.len());
            for &b in bytes {
                let v = (f32::from(b) - 128.0) / 128.0;
                out.push(v.clamp(-1.0, 1.0));
            }
        }
        _ => {}
    }
}

/// Lock-free / low-contention shared telemetry and control state for one WASAPI stream.
pub struct AudioStreamSharedState {
    pub meters: AtomicAudioMeters,
    health: Mutex<AudioStreamHealth>,
    warning: Mutex<Option<String>>,
    muted: AtomicBool,
    gain_percent: AtomicU32,
    enabled: AtomicBool,
    recording_producer: Mutex<Option<HeapProd<f32>>>,
}

impl AudioStreamSharedState {
    /// Construct shared state from initial worker configuration.
    pub fn new(enabled: bool, muted: bool, gain_percent: u32) -> Self {
        let initial_health = if enabled {
            AudioStreamHealth::IdleSilence
        } else {
            AudioStreamHealth::Disabled
        };
        Self {
            meters: AtomicAudioMeters::new(),
            health: Mutex::new(initial_health),
            warning: Mutex::new(None),
            muted: AtomicBool::new(muted),
            gain_percent: AtomicU32::new(gain_percent.min(200)),
            enabled: AtomicBool::new(enabled),
            recording_producer: Mutex::new(None),
        }
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn set_gain_percent(&self, gain_percent: u32) {
        self.gain_percent.store(gain_percent.min(200), Ordering::Relaxed);
    }

    pub fn gain_percent(&self) -> u32 {
        self.gain_percent.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        if !enabled {
            self.meters.reset();
            self.set_health(AudioStreamHealth::Disabled);
            self.set_warning(None);
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_health(&self, health: AudioStreamHealth) {
        if let Ok(mut guard) = self.health.lock() {
            *guard = health;
        }
    }

    pub fn health(&self) -> AudioStreamHealth {
        self.health
            .lock()
            .map(|g| g.clone())
            .unwrap_or(AudioStreamHealth::Error("health lock poisoned".to_owned()))
    }

    pub fn set_warning(&self, warning: Option<String>) {
        if let Ok(mut guard) = self.warning.lock() {
            *guard = warning;
        }
    }

    pub fn warning(&self) -> Option<String> {
        self.warning.lock().ok().and_then(|g| g.clone())
    }

    /// Attach a bounded SPSC producer for an active recording session.
    pub fn attach_recording_producer(&self, producer: HeapProd<f32>) {
        if let Ok(mut guard) = self.recording_producer.lock() {
            *guard = Some(producer);
        }
    }

    /// Detach the active recording SPSC producer when recording stops.
    pub fn detach_recording_producer(&self) {
        if let Ok(mut guard) = self.recording_producer.lock() {
            *guard = None;
        }
    }

    /// Non-blocking push into the attached recording ring buffer (`T-05-03`).
    /// Drops excess samples rather than blocking the real-time WASAPI thread.
    pub fn push_recording_samples_nonblocking(&self, samples: &[f32]) -> usize {
        let Ok(mut guard) = self.recording_producer.try_lock() else {
            return 0;
        };
        let Some(ref mut prod) = *guard else {
            return 0;
        };
        let vacant = prod.vacant_len();
        if vacant == 0 || samples.is_empty() {
            return 0;
        }
        // Keep stereo frame alignment (even sample count).
        let to_write = (samples.len().min(vacant) / 2) * 2;
        if to_write == 0 {
            return 0;
        }
        prod.push_slice(&samples[..to_write])
    }
}

/// Configuration for spawning an independent COM MTA WASAPI capture worker.
#[derive(Debug, Clone)]
pub struct AudioWorkerConfig {
    pub kind: AudioStreamKind,
    pub device_id: String,
    pub target_sample_rate: u32,
    pub muted: bool,
    pub gain_percent: u32,
    pub enabled: bool,
}

/// Handle owning a dedicated COM MTA WASAPI capture worker thread.
pub struct AudioCaptureWorkerHandle {
    kind: AudioStreamKind,
    device_id: String,
    target_sample_rate: u32,
    stop_flag: Arc<AtomicBool>,
    shared: Arc<AudioStreamSharedState>,
    join_handle: Option<JoinHandle<()>>,
}

impl AudioCaptureWorkerHandle {
    /// Spawn a dedicated COM MTA WASAPI capture worker (`AUD-01`, `AUD-02`, `AUD-04`).
    pub fn spawn(config: AudioWorkerConfig) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(AudioStreamSharedState::new(
            config.enabled,
            config.muted,
            config.gain_percent,
        ));

        let worker_stop = Arc::clone(&stop_flag);
        let worker_shared = Arc::clone(&shared);
        let worker_cfg = config.clone();

        let join_handle = std::thread::Builder::new()
            .name(config.kind.thread_name().to_owned())
            .spawn(move || {
                run_wasapi_worker_loop(worker_cfg, worker_stop, worker_shared);
            })
            .ok();

        Self {
            kind: config.kind,
            device_id: config.device_id,
            target_sample_rate: config.target_sample_rate,
            stop_flag,
            shared,
            join_handle,
        }
    }

    pub fn kind(&self) -> AudioStreamKind {
        self.kind
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn target_sample_rate(&self) -> u32 {
        self.target_sample_rate
    }

    pub fn is_finished(&self) -> bool {
        self.join_handle
            .as_ref()
            .is_none_or(std::thread::JoinHandle::is_finished)
    }

    pub fn shared(&self) -> &Arc<AudioStreamSharedState> {
        &self.shared
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.set_muted(muted);
    }

    pub fn set_gain_percent(&self, gain_percent: u32) {
        self.shared.set_gain_percent(gain_percent);
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.shared.set_enabled(enabled);
    }

    pub fn attach_recording_producer(&self, producer: HeapProd<f32>) {
        self.shared.attach_recording_producer(producer);
    }

    pub fn detach_recording_producer(&self) {
        self.shared.detach_recording_producer();
    }

    /// Signal the worker thread to exit and join it cleanly.
    pub fn stop_and_join(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AudioCaptureWorkerHandle {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

fn run_wasapi_worker_loop(
    config: AudioWorkerConfig,
    stop_flag: Arc<AtomicBool>,
    shared: Arc<AudioStreamSharedState>,
) {
    ensure_mta();
    let mut backoff_ms = RECOVERY_BACKOFF_MIN_MS;

    while !stop_flag.load(Ordering::Relaxed) {
        if !shared.is_enabled() {
            shared.set_health(AudioStreamHealth::Disabled);
            shared.meters.reset();
            sleep_interruptible(&stop_flag, Duration::from_millis(50));
            continue;
        }

        match run_active_capture_session(&config, &stop_flag, &shared, &mut backoff_ms) {
            Ok(()) => {
                // Clean exit requested by stop_flag.
                break;
            }
            Err(SessionExit::Disabled) => {
                // Stream was disabled while active; park in the outer idle-wait loop.
                backoff_ms = RECOVERY_BACKOFF_MIN_MS;
                continue;
            }
            Err(SessionExit::DeviceInvalidated(reason)) => {
                tracing::warn!(
                    stream = config.kind.label(),
                    device_id = %config.device_id,
                    reason = %reason,
                    backoff_ms,
                    "WASAPI device invalidated; synthesizing silence and retrying"
                );
                shared.set_health(AudioStreamHealth::DisconnectedRecovering);
                shared.set_warning(Some(format!(
                    "{} disconnected ({reason}); synthesizing silence while reconnecting",
                    config.kind.label()
                )));
                shared.meters.reset();
                sleep_interruptible(&stop_flag, Duration::from_millis(backoff_ms));
                backoff_ms = next_recovery_backoff_ms(backoff_ms);
            }
            Err(SessionExit::RecoverableError(reason)) => {
                tracing::warn!(
                    stream = config.kind.label(),
                    device_id = %config.device_id,
                    reason = %reason,
                    backoff_ms,
                    "WASAPI stream error; retrying with bounded backoff"
                );
                shared.set_health(AudioStreamHealth::DisconnectedRecovering);
                shared.set_warning(Some(format!(
                    "{} unavailable ({reason}); retrying",
                    config.kind.label()
                )));
                shared.meters.reset();
                sleep_interruptible(&stop_flag, Duration::from_millis(backoff_ms));
                backoff_ms = next_recovery_backoff_ms(backoff_ms);
            }
        }
    }
}

enum SessionExit {
    Disabled,
    DeviceInvalidated(String),
    RecoverableError(String),
}

fn run_active_capture_session(
    config: &AudioWorkerConfig,
    stop_flag: &Arc<AtomicBool>,
    shared: &Arc<AudioStreamSharedState>,
    backoff_ms: &mut u64,
) -> Result<(), SessionExit> {
    let (device, fell_back) = resolve_endpoint(config.kind.endpoint_direction(), &config.device_id)
        .map_err(|e| SessionExit::RecoverableError(format!("{e:#}")))?;

    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|e| map_wasapi_exit(e, "get_iaudioclient"))?;
    let mix_fmt = audio_client
        .get_mixformat()
        .map_err(|e| map_wasapi_exit(e, "get_mixformat"))?;
    let (default_period, _min_period) = audio_client
        .get_device_period()
        .map_err(|e| map_wasapi_exit(e, "get_device_period"))?;

    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: default_period.max(200_000),
    };

    audio_client
        .initialize_client(&mix_fmt, Direction::Capture, mode, None)
        .map_err(|e| map_wasapi_exit(e, "initialize_client"))?;

    let event_handle = audio_client
        .set_get_eventhandle()
        .map_err(|e| map_wasapi_exit(e, "set_get_eventhandle"))?;
    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| map_wasapi_exit(e, "get_audiocaptureclient"))?;

    let buffer_frames = audio_client
        .get_buffer_size()
        .map_err(|e| map_wasapi_exit(e, "get_buffer_size"))? as usize;

    let in_rate = mix_fmt.get_samplespersec();
    let channels = mix_fmt.get_nchannels() as usize;
    let bits_per_sample = mix_fmt.get_bitspersample();
    let block_align = mix_fmt.get_blockalign() as usize;
    let sample_type = mix_fmt
        .get_subformat()
        .map_err(|e| map_wasapi_exit(e, "get_subformat"))?;

    let mut resampler = StereoResampler::new(in_rate, config.target_sample_rate)
        .map_err(|e| SessionExit::RecoverableError(format!("resampler init: {e:#}")))?;

    audio_client
        .start_stream()
        .map_err(|e| map_wasapi_exit(e, "start_stream"))?;

    // Healthy session started; reset recovery backoff so future disconnects retry promptly.
    *backoff_ms = RECOVERY_BACKOFF_MIN_MS;

    if fell_back {
        shared.set_warning(Some(format!(
            "{} configured device not found; using default endpoint",
            config.kind.label()
        )));
    } else {
        shared.set_warning(None);
    }
    shared.set_health(AudioStreamHealth::IdleSilence);

    let mut raw_buf = vec![0u8; buffer_frames.max(4096) * block_align.max(8)];
    let mut decoded_f32 = Vec::with_capacity(buffer_frames * channels.max(2));
    let mut stereo_buf = Vec::with_capacity(buffer_frames * 2);
    let mut resampled_buf = Vec::with_capacity(buffer_frames * 2);
    let mut last_active_at = Instant::now();

    while !stop_flag.load(Ordering::Relaxed) {
        if !shared.is_enabled() {
            let _ = audio_client.stop_stream();
            return Err(SessionExit::Disabled);
        }

        match event_handle.wait_for_event(20) {
            Ok(()) => {}
            Err(err) => match classify_wasapi_error(&err) {
                WasapiErrorClass::EventTimeout | WasapiErrorClass::BufferEmpty => {
                    shared.meters.decay(0.85);
                    if last_active_at.elapsed() >= Duration::from_millis(60) {
                        shared.set_health(AudioStreamHealth::IdleSilence);
                    }
                    continue;
                }
                WasapiErrorClass::DeviceInvalidated => {
                    return Err(SessionExit::DeviceInvalidated(err.to_string()));
                }
                WasapiErrorClass::Other => {
                    return Err(SessionExit::RecoverableError(err.to_string()));
                }
            },
        }

        loop {
            let packet_frames = match capture_client.get_next_packet_size() {
                Ok(Some(frames)) => frames,
                Ok(None) => 0,
                Err(err) => return Err(map_wasapi_exit(err, "get_next_packet_size")),
            };

            if packet_frames == 0 {
                break;
            }

            let needed_bytes = packet_frames as usize * block_align.max(1);
            if raw_buf.len() < needed_bytes {
                raw_buf.resize(needed_bytes, 0);
            }

            let (frames_read, buffer_info) = match capture_client.read_from_device(&mut raw_buf) {
                Ok(res) => res,
                Err(err) => return Err(map_wasapi_exit(err, "read_from_device")),
            };

            if frames_read == 0 {
                break;
            }

            if buffer_info.flags.silent {
                shared.meters.decay(0.85);
                if last_active_at.elapsed() >= Duration::from_millis(60) {
                    shared.set_health(AudioStreamHealth::IdleSilence);
                }
                continue;
            }

            let byte_len = frames_read as usize * block_align;
            decode_pcm_bytes_to_f32(&raw_buf[..byte_len], sample_type, bits_per_sample, &mut decoded_f32);
            normalize_to_stereo_f32(&decoded_f32, channels, &mut stereo_buf);

            resampled_buf.clear();
            if let Err(err) = resampler.process(&stereo_buf, &mut resampled_buf) {
                tracing::warn!(error = %err, "StereoResampler process failed; skipping packet");
                continue;
            }

            if resampled_buf.is_empty() {
                continue;
            }

            let muted = shared.is_muted();
            let gain = shared.gain_percent();
            apply_gain_and_mute(&mut resampled_buf, muted, gain);

            shared.meters.update_from_stereo_interleaved(&resampled_buf);
            shared.set_health(AudioStreamHealth::Active);
            last_active_at = Instant::now();

            shared.push_recording_samples_nonblocking(&resampled_buf);
        }
    }

    let _ = audio_client.stop_stream();
    Ok(())
}

fn map_wasapi_exit(err: WasapiError, stage: &str) -> SessionExit {
    match classify_wasapi_error(&err) {
        WasapiErrorClass::DeviceInvalidated => {
            SessionExit::DeviceInvalidated(format!("{stage}: {err}"))
        }
        _ => SessionExit::RecoverableError(format!("{stage}: {err}")),
    }
}

fn sleep_interruptible(stop_flag: &AtomicBool, duration: Duration) {
    let deadline = Instant::now() + duration;
    while !stop_flag.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(50)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::HeapRb;
    use ringbuf::traits::{Consumer, Split};

    #[test]
    fn device_invalidated_classification_and_backoff_bounds() {
        let inv_err = WasapiError::Windows(windows::core::Error::from_hresult(
            windows::core::HRESULT(AUDCLNT_E_DEVICE_INVALIDATED_HRESULT as i32),
        ));
        assert_eq!(
            classify_wasapi_error(&inv_err),
            WasapiErrorClass::DeviceInvalidated
        );

        let empty_err = WasapiError::Windows(windows::core::Error::from_hresult(
            windows::core::HRESULT(AUDCLNT_S_BUFFER_EMPTY_HRESULT as i32),
        ));
        assert_eq!(
            classify_wasapi_error(&empty_err),
            WasapiErrorClass::BufferEmpty
        );

        assert_eq!(
            classify_wasapi_error(&WasapiError::EventTimeout),
            WasapiErrorClass::EventTimeout
        );
        assert_eq!(
            classify_wasapi_error(&WasapiError::DeviceNotFound("missing".to_owned())),
            WasapiErrorClass::DeviceInvalidated
        );

        assert_eq!(next_recovery_backoff_ms(0), 250);
        assert_eq!(next_recovery_backoff_ms(250), 500);
        assert_eq!(next_recovery_backoff_ms(500), 1000);
        assert_eq!(next_recovery_backoff_ms(1000), 2000);
        assert_eq!(next_recovery_backoff_ms(2000), 2000);
    }

    #[test]
    fn decode_pcm_bytes_handles_f32_i16_and_i24() {
        let mut out = Vec::new();

        // f32le with NaN sanitization
        let mut f32_bytes = Vec::new();
        f32_bytes.extend_from_slice(&0.5_f32.to_le_bytes());
        f32_bytes.extend_from_slice(&f32::NAN.to_le_bytes());
        decode_pcm_bytes_to_f32(&f32_bytes, SampleType::Float, 32, &mut out);
        assert_eq!(out, vec![0.5, 0.0]);

        // i16le
        let mut i16_bytes = Vec::new();
        i16_bytes.extend_from_slice(&16384_i16.to_le_bytes());
        i16_bytes.extend_from_slice(&(-32768_i16).to_le_bytes());
        decode_pcm_bytes_to_f32(&i16_bytes, SampleType::Int, 16, &mut out);
        assert!((out[0] - 0.5).abs() < 1e-4);
        assert!((out[1] + 1.0).abs() < 1e-4);

        // i24le (-8388608 -> -1.0)
        let i24_bytes = [0x00u8, 0x00, 0x80];
        decode_pcm_bytes_to_f32(&i24_bytes, SampleType::Int, 24, &mut out);
        assert!((out[0] + 1.0).abs() < 1e-5);
    }

    #[test]
    fn shared_state_nonblocking_ringbuf_drops_overflow_without_panic() {
        let shared = AudioStreamSharedState::new(true, false, 100);
        let rb = HeapRb::<f32>::new(4); // capacity = 4 samples (2 stereo frames)
        let (prod, mut cons) = rb.split();
        shared.attach_recording_producer(prod);

        // Push 6 samples (3 stereo frames) into capacity-4 ringbuf: writes 4, drops overflow cleanly.
        let written = shared.push_recording_samples_nonblocking(&[0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
        assert_eq!(written, 4);

        let mut popped = [0.0_f32; 4];
        assert_eq!(cons.pop_slice(&mut popped), 4);
        assert_eq!(popped, [0.1, 0.2, 0.3, 0.4]);

        shared.detach_recording_producer();
        assert_eq!(shared.push_recording_samples_nonblocking(&[0.7, 0.8]), 0);
    }
}
