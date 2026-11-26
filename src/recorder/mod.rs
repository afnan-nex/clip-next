pub mod pacer;
pub mod pipe_writer;
pub mod presets;
pub mod recovery;
pub mod state;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle as StdJoinHandle;
use std::time::Duration;

use ringbuf::{HeapCons, HeapRb};
use ringbuf::traits::Split;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::audio::pacer::QpcAudioPacer;
use crate::capture::backend::PipePixelFormat;
use crate::capture::gpu_convert::{GpuConvertTarget, probe_nv12_video_processor_support};
use crate::storage::{RecordingSettings, validate_output_directory};
use crate::utils::{AudioOutputMode, DiscoveryReport, QpcClock};

pub use pacer::{
    MAX_FPS, MIN_FPS, QpcCfrPacer, RecordingFrameSlot, compute_target_dimensions,
    ensure_even_dimension, normalize_bgra_frame, normalize_capture_frame, normalize_nv12_frame,
    validate_fps,
};
pub use pipe_writer::{
    AudioPipeKind, AudioPipeSpec, BoundedPipeQueue, NamedPipeVideoWriter, PipeProgress,
    PipeStopReport, build_audio_pipe_specs,
};
pub use presets::{
    AudioCodec, ContainerFormat, RecordingEncodeConfig, VideoCodec, build_ffmpeg_output_args,
    build_ffmpeg_recording_args, build_ffmpeg_recording_args_with_format, is_hardware_encoder,
    resolve_encoder_chain, validate_container_codec,
};
pub use recovery::{
    RecordingFilePaths, RecoveryOutcome, allocate_unique_recording_paths,
    allocate_unique_recording_paths_with_stem, finalize_atomic_rename, recover_partial_recording,
};
pub use state::{QualityPreset, RecordingState, RecordingTelemetry};

const DEFAULT_MIN_FREE_BYTES: u64 = 100 * 1024 * 1024;

/// Configuration required to start a `RecordingSessionHandle`.
pub struct RecordingSessionConfig {
    pub ffmpeg_exe: PathBuf,
    pub settings: RecordingSettings,
    pub hardware_encoding: String,
    pub frame_queue_limit: usize,
    pub discovery: Option<DiscoveryReport>,
    pub source_width: u32,
    pub source_height: u32,
    /// Optional explicit encoder chain override (useful for testing HW->SW fallback).
    pub encoder_chain_override: Option<Vec<String>>,
    /// Minimum free disk space required before starting.
    pub min_free_bytes: u64,
    /// Audio output routing mode (`Combined`, `SeparateTracks`, `SystemOnly`, `MicOnly`, `None`).
    pub audio_mode: AudioOutputMode,
    /// Audio encoder codec (`Aac` for MP4, `Aac` or `Opus` for MKV).
    pub audio_codec: AudioCodec,
    /// Target audio sample rate in Hz (`48000` or `44100`).
    pub audio_sample_rate: u32,
    /// Optional SPSC ring buffer consumer for system loopback audio (falls back to silence if `None`).
    pub system_audio_rx: Option<HeapCons<f32>>,
    /// Optional SPSC ring buffer consumer for microphone audio (falls back to silence if `None`).
    pub mic_audio_rx: Option<HeapCons<f32>>,
    /// Prefer GPU D3D11 Video Processor BGRA->NV12 conversion when supported (`D-01`, `D-02`).
    pub prefer_gpu_nv12: bool,
}

impl RecordingSessionConfig {
    /// Creates a session configuration with default 100 MiB free-space threshold and `AudioOutputMode::None`.
    pub fn new(
        ffmpeg_exe: PathBuf,
        settings: RecordingSettings,
        hardware_encoding: String,
        frame_queue_limit: usize,
        discovery: Option<DiscoveryReport>,
        source_width: u32,
        source_height: u32,
    ) -> Self {
        Self {
            ffmpeg_exe,
            settings,
            hardware_encoding,
            frame_queue_limit,
            discovery,
            source_width,
            source_height,
            encoder_chain_override: None,
            min_free_bytes: DEFAULT_MIN_FREE_BYTES,
            audio_mode: AudioOutputMode::None,
            audio_codec: AudioCodec::Aac,
            audio_sample_rate: 48_000,
            system_audio_rx: None,
            mic_audio_rx: None,
            prefer_gpu_nv12: true,
        }
    }
}

/// Live status published by `RecordingSessionHandle` for `AppSnapshot` and tests.
#[derive(Debug, Clone, Default)]
pub struct RecordingSessionStatus {
    pub telemetry: RecordingTelemetry,
    pub recovery_file_path: Option<PathBuf>,
    pub can_retry_software: bool,
}

#[derive(Debug, Clone, Copy)]
enum SessionCommand {
    Pause,
    Resume,
    Stop,
}

/// Orchestrates the 9-state recording lifecycle, `QpcCfrPacer`, `NamedPipeVideoWriter`,
/// startup HW->SW fallback, atomic finalization, and crash recovery (`REC-01`..`REC-04`).
pub struct RecordingSessionHandle {
    frame_slot: Arc<RecordingFrameSlot>,
    status: Arc<Mutex<RecordingSessionStatus>>,
    paused_flag: Arc<AtomicBool>,
    ffmpeg_pid: Arc<AtomicU32>,
    pub active_pixel_format: PipePixelFormat,
    pipe_w: u32,
    pipe_h: u32,
    cmd_tx: mpsc::UnboundedSender<SessionCommand>,
    session_task: Option<JoinHandle<()>>,
}

/// Resolves `(pipe_w, pipe_h, out_w, out_h, PipePixelFormat)` from source dimensions and GPU NV12
/// capability (`D-01`, `D-02`). When NV12 is active, `pipe_w == out_w` and `pipe_h == out_h` so
/// `presets.rs` skips redundant CPU `-vf scale=...`.
pub fn resolve_pipe_geometry_and_format(
    source_width: u32,
    source_height: u32,
    resolution_setting: &str,
    use_gpu_nv12: bool,
) -> (u32, u32, u32, u32, PipePixelFormat) {
    let src_w = ensure_even_dimension(source_width);
    let src_h = ensure_even_dimension(source_height);
    let (out_w, out_h) = compute_target_dimensions(src_w, src_h, resolution_setting);
    if use_gpu_nv12 {
        (out_w, out_h, out_w, out_h, PipePixelFormat::Nv12)
    } else {
        (src_w, src_h, out_w, out_h, PipePixelFormat::Bgra)
    }
}

impl RecordingSessionHandle {
    /// Validate storage/settings, resolve encoder chain (with automatic startup HW->SW fallback),
    /// spawn `NamedPipeVideoWriter` + `ur-pacer` thread, and enter `RecordingState::Recording`.
    pub async fn start(config: RecordingSessionConfig) -> Result<Self, String> {
        Self::start_with_cancel(config, CancellationToken::new()).await
    }

    /// Cancellable variant of [`Self::start`] that aborts FFmpeg startup if `cancel_token` fires.
    pub async fn start_with_cancel(
        config: RecordingSessionConfig,
        cancel_token: CancellationToken,
    ) -> Result<Self, String> {
        let container = ContainerFormat::from_setting(&config.settings.format);
        let codec = VideoCodec::from_setting(&config.settings.video_codec);
        validate_container_codec(container, codec)?;

        let disk_status = validate_output_directory(
            &config.settings.output_directory,
            config.min_free_bytes,
        )
        .map_err(|err| err.to_string())?;
        if !disk_status.writable {
            return Err(disk_status.message);
        }
        if !disk_status.sufficient {
            return Err(disk_status.message);
        }

        let fps = validate_fps(config.settings.fps);
        let use_gpu_nv12 = config.prefer_gpu_nv12 && probe_nv12_video_processor_support();
        let (pipe_w, pipe_h, out_w, out_h, active_pixel_format) = resolve_pipe_geometry_and_format(
            config.source_width,
            config.source_height,
            &config.settings.resolution,
            use_gpu_nv12,
        );
        let quality_preset = QualityPreset::from_setting(&config.settings.quality_preset);

        let paths = allocate_unique_recording_paths(
            &config.settings.output_directory,
            container.extension(),
        )
        .map_err(|err| format!("Failed to allocate unique recording path: {err}"))?;

        let encoder_chain = match config.encoder_chain_override {
            Some(chain) if !chain.is_empty() => chain,
            _ => resolve_encoder_chain(
                config.discovery.as_ref(),
                codec,
                &config.hardware_encoding,
            ),
        };

        let mut selected_writer: Option<NamedPipeVideoWriter> = None;
        let mut active_encoder = String::new();
        let mut startup_notice: Option<String> = None;
        let mut last_startup_err = String::new();
        let mut remaining_encoders: Vec<String> = Vec::new();

        let audio_mode = config.audio_mode;
        let audio_codec = config.audio_codec;
        let audio_sample_rate = if config.audio_sample_rate == 44100 {
            44100
        } else {
            48000
        };
        let audio_specs = build_audio_pipe_specs(audio_mode, audio_sample_rate, 16);
        let mut system_audio_rx = config.system_audio_rx;
        let mut mic_audio_rx = config.mic_audio_rx;

        for (idx, encoder_id) in encoder_chain.iter().enumerate() {
            if cancel_token.is_cancelled() {
                last_startup_err = "Recording startup cancelled".to_owned();
                break;
            }
            let encode_cfg = RecordingEncodeConfig {
                encoder_id,
                container,
                codec,
                quality_preset,
                custom_crf: config.settings.custom_crf,
                custom_bitrate_kbps: config.settings.custom_bitrate_kbps,
                fps,
                pipe_w,
                pipe_h,
                out_w,
                out_h,
                audio_mode,
                audio_codec,
                output_path: &paths.part_path,
            };
            let output_args = build_ffmpeg_output_args(&encode_cfg)?;

            match NamedPipeVideoWriter::start_with_audio_format_cancel(
                &config.ffmpeg_exe,
                pipe_w,
                pipe_h,
                fps,
                config.frame_queue_limit,
                active_pixel_format,
                &audio_specs,
                output_args,
                cancel_token.clone(),
            )
            .await
            {
                Ok(writer) => {
                    if idx > 0 {
                        let failed_id = &encoder_chain[idx - 1];
                        let notice = format!(
                            "Hardware encoder '{failed_id}' failed at startup; fell back to '{encoder_id}'"
                        );
                        tracing::warn!(
                            failed_encoder = %failed_id,
                            fallback_encoder = %encoder_id,
                            reason = %last_startup_err,
                            "Startup encoder fallback activated"
                        );
                        startup_notice = Some(notice);
                    }
                    active_encoder = encoder_id.clone();
                    remaining_encoders = encoder_chain[idx + 1..].to_vec();
                    selected_writer = Some(writer);
                    break;
                }
                Err(err) => {
                    tracing::warn!(
                        encoder = %encoder_id,
                        error = %err,
                        "Encoder failed during startup"
                    );
                    last_startup_err = err;
                    if cancel_token.is_cancelled() {
                        break;
                    }
                }
            }
        }

        let writer = match selected_writer {
            Some(w) => w,
            None => {
                let _ = std::fs::remove_file(&paths.part_path);
                return Err(format!(
                    "All configured encoders failed to start: {last_startup_err}"
                ));
            }
        };

        let mut initial_state = RecordingState::Idle;
        let _ = initial_state.transition_to(RecordingState::Initializing);
        let _ = initial_state.transition_to(RecordingState::Recording);

        let ffmpeg_pid = Arc::new(AtomicU32::new(writer.ffmpeg_pid().unwrap_or(0)));
        let frame_slot = Arc::new(RecordingFrameSlot::new());
        let pipe_queue_slot = Arc::new(Mutex::new(writer.queue()));
        let system_audio_queue_slot = Arc::new(Mutex::new(writer.system_audio_queue()));
        let mic_audio_queue_slot = Arc::new(Mutex::new(writer.mic_audio_queue()));
        let paused_flag = Arc::new(AtomicBool::new(false));
        let pacer_stop = Arc::new(AtomicBool::new(false));
        let session_clock = QpcClock::new();
        let session_start_hns = session_clock.now_hns();

        let status = Arc::new(Mutex::new(RecordingSessionStatus {
            telemetry: RecordingTelemetry {
                state: initial_state,
                elapsed_ms: 0,
                encoded_fps: 0.0,
                dropped_frames: 0,
                bytes_written: 0,
                file_size_bytes: 0,
                width: out_w,
                height: out_h,
                active_encoder: Some(active_encoder.clone()),
                output_path: None,
                notice: startup_notice,
                error: None,
            },
            recovery_file_path: None,
            can_retry_software: false,
        }));

        let pacer_thread = match spawn_pacer_thread(
            fps,
            pipe_w,
            pipe_h,
            active_pixel_format,
            session_start_hns,
            Arc::clone(&frame_slot),
            Arc::clone(&pipe_queue_slot),
            Arc::clone(&paused_flag),
            Arc::clone(&pacer_stop),
            Arc::clone(&status),
        ) {
            Ok(handle) => handle,
            Err(err) => {
                drop(writer);
                let _ = std::fs::remove_file(&paths.part_path);
                return Err(err);
            }
        };

        let audio_pacer_thread = if audio_mode != AudioOutputMode::None {
            match spawn_audio_pacer_thread(
                audio_mode,
                audio_sample_rate,
                session_start_hns,
                system_audio_rx.take(),
                mic_audio_rx.take(),
                Arc::clone(&system_audio_queue_slot),
                Arc::clone(&mic_audio_queue_slot),
                Arc::clone(&paused_flag),
                Arc::clone(&pacer_stop),
            ) {
                Ok(handle) => Some(handle),
                Err(err) => {
                    pacer_stop.store(true, Ordering::Release);
                    let _ = pacer_thread.join();
                    drop(writer);
                    let _ = std::fs::remove_file(&paths.part_path);
                    return Err(err);
                }
            }
        } else {
            None
        };

        let fallback_ctx = FallbackRuntimeContext {
            settings: config.settings.clone(),
            container,
            codec,
            quality_preset,
            fps,
            pipe_w,
            pipe_h,
            out_w,
            out_h,
            pixel_format: active_pixel_format,
            audio_mode,
            audio_codec,
            audio_specs,
            frame_queue_limit: config.frame_queue_limit,
            remaining_encoders,
        };

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let session_task = tokio::spawn(run_session_loop(
            writer,
            config.ffmpeg_exe,
            config.settings.output_directory,
            active_encoder,
            paths,
            fallback_ctx,
            pipe_queue_slot,
            system_audio_queue_slot,
            mic_audio_queue_slot,
            paused_flag.clone(),
            pacer_stop,
            pacer_thread,
            audio_pacer_thread,
            ffmpeg_pid.clone(),
            status.clone(),
            cmd_rx,
            cancel_token,
        ));

        Ok(Self {
            frame_slot,
            status,
            paused_flag,
            ffmpeg_pid,
            active_pixel_format,
            pipe_w,
            pipe_h,
            cmd_tx,
            session_task: Some(session_task),
        })
    }

    /// Returns the active rawvideo pipe pixel format (`Nv12` or `Bgra`).
    pub fn pipe_pixel_format(&self) -> PipePixelFormat {
        self.active_pixel_format
    }

    /// Returns the GPU NV12 conversion target dimensions if NV12 pipe mode is active, or `None`
    /// when the session fell back to BGRA.
    pub fn gpu_convert_target(&self) -> Option<GpuConvertTarget> {
        match self.active_pixel_format {
            PipePixelFormat::Nv12 => Some(GpuConvertTarget::new(self.pipe_w, self.pipe_h)),
            PipePixelFormat::Bgra => None,
        }
    }

    /// Capacity-1 non-blocking frame slot for `CaptureManagerHandle` or test producers.
    pub fn frame_slot(&self) -> Arc<RecordingFrameSlot> {
        Arc::clone(&self.frame_slot)
    }

    /// Non-blocking snapshot of current recording telemetry and recovery metadata.
    pub fn status(&self) -> RecordingSessionStatus {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// OS process ID of the active `ffmpeg.exe` child (0 if already exited).
    pub fn ffmpeg_pid(&self) -> Option<u32> {
        let pid = self.ffmpeg_pid.load(Ordering::Acquire);
        if pid == 0 { None } else { Some(pid) }
    }

    /// Returns `true` once the session has reached `Completed` or `Failed`.
    pub fn is_finished(&self) -> bool {
        let state = self.status().telemetry.state;
        matches!(state, RecordingState::Completed | RecordingState::Failed)
    }

    /// Pause recording (freezes CFR pacer emission and begins accumulating QPC pause offset).
    pub fn pause(&self) -> Result<(), String> {
        {
            let mut guard = self
                .status
                .lock()
                .map_err(|_| "Recording status lock poisoned".to_owned())?;
            guard.telemetry.state.transition_to(RecordingState::Paused)?;
        }
        self.paused_flag.store(true, Ordering::Release);
        self.cmd_tx
            .send(SessionCommand::Pause)
            .map_err(|_| "Recording session is no longer active".to_owned())
    }

    /// Resume recording (accumulates paused QPC duration and resumes continuous timestamps).
    pub fn resume(&self) -> Result<(), String> {
        {
            let mut guard = self
                .status
                .lock()
                .map_err(|_| "Recording status lock poisoned".to_owned())?;
            guard
                .telemetry
                .state
                .transition_to(RecordingState::Recording)?;
        }
        self.paused_flag.store(false, Ordering::Release);
        self.cmd_tx
            .send(SessionCommand::Resume)
            .map_err(|_| "Recording session is no longer active".to_owned())
    }

    /// Request clean stop, close named pipe (EOF), finalize atomic rename, and return final status.
    pub async fn stop(&mut self) -> RecordingSessionStatus {
        let _ = self.cmd_tx.send(SessionCommand::Stop);
        if let Some(task) = self.session_task.take() {
            let _ = task.await;
        }
        self.status()
    }
}

struct FallbackRuntimeContext {
    settings: RecordingSettings,
    container: ContainerFormat,
    codec: VideoCodec,
    quality_preset: QualityPreset,
    fps: u32,
    pipe_w: u32,
    pipe_h: u32,
    out_w: u32,
    out_h: u32,
    pixel_format: PipePixelFormat,
    audio_mode: AudioOutputMode,
    audio_codec: AudioCodec,
    audio_specs: Vec<AudioPipeSpec>,
    frame_queue_limit: usize,
    remaining_encoders: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
fn spawn_pacer_thread(
    fps: u32,
    pipe_w: u32,
    pipe_h: u32,
    pixel_format: PipePixelFormat,
    session_start_hns: u64,
    frame_slot: Arc<RecordingFrameSlot>,
    pipe_queue_slot: Arc<Mutex<BoundedPipeQueue>>,
    paused_flag: Arc<AtomicBool>,
    pacer_stop: Arc<AtomicBool>,
    status: Arc<Mutex<RecordingSessionStatus>>,
) -> Result<StdJoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("ur-pacer".to_owned())
        .spawn(move || {
            let clock = QpcClock::new();
            let mut pacer = QpcCfrPacer::new(fps, session_start_hns);
            let mut scratch = Vec::new();
            let mut was_paused = false;

            while !pacer_stop.load(Ordering::Acquire) {
                let now_hns = clock.now_hns();
                let is_paused = paused_flag.load(Ordering::Acquire);
                if is_paused && !was_paused {
                    pacer.pause(now_hns);
                    was_paused = true;
                } else if !is_paused && was_paused {
                    pacer.resume(now_hns);
                    was_paused = false;
                }

                if let Some((frame, repeat_count)) =
                    pacer.poll_tick_catchup(now_hns, &frame_slot, fps as u64)
                {
                    let normalized = normalize_capture_frame(
                        &frame,
                        pipe_w,
                        pipe_h,
                        pixel_format,
                        &mut scratch,
                    );
                    if let Ok(queue_guard) = pipe_queue_slot.lock() {
                        for _ in 0..repeat_count {
                            queue_guard.push_drop_oldest(normalized.to_vec());
                        }
                    }
                }

                if let Ok(mut guard) = status.lock() {
                    guard.telemetry.elapsed_ms = pacer.active_elapsed_ms(now_hns);
                }

                let sleep_dur = pacer
                    .time_until_next_tick(clock.now_hns())
                    .min(Duration::from_millis(10));
                if !sleep_dur.is_zero() {
                    std::thread::sleep(sleep_dur);
                }
            }
        })
        .map_err(|err| format!("Failed to spawn ur-pacer thread: {err}"))
}

#[allow(clippy::too_many_arguments)]
fn spawn_audio_pacer_thread(
    audio_mode: AudioOutputMode,
    sample_rate: u32,
    session_start_hns: u64,
    system_rx: Option<HeapCons<f32>>,
    mic_rx: Option<HeapCons<f32>>,
    system_queue_slot: Arc<Mutex<Option<BoundedPipeQueue>>>,
    mic_queue_slot: Arc<Mutex<Option<BoundedPipeQueue>>>,
    paused_flag: Arc<AtomicBool>,
    pacer_stop: Arc<AtomicBool>,
) -> Result<StdJoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("ur-audio-pacer".to_owned())
        .spawn(move || {
            let clock = QpcClock::new();
            let mut sys_state = if audio_mode.uses_system() {
                let rx = system_rx.unwrap_or_else(|| HeapRb::<f32>::new(2).split().1);
                let pacer = QpcAudioPacer::new(sample_rate, session_start_hns, Arc::clone(&paused_flag));
                Some((pacer, rx, Vec::with_capacity(7680)))
            } else {
                None
            };
            let mut mic_state = if audio_mode.uses_mic() {
                let rx = mic_rx.unwrap_or_else(|| HeapRb::<f32>::new(2).split().1);
                let pacer = QpcAudioPacer::new(sample_rate, session_start_hns, Arc::clone(&paused_flag));
                Some((pacer, rx, Vec::with_capacity(7680)))
            } else {
                None
            };

            while !pacer_stop.load(Ordering::Acquire) {
                let now_hns = clock.now_hns();

                if let Some((pacer, rx, scratch)) = sys_state.as_mut() {
                    while pacer.poll_chunk_into(now_hns, rx, scratch) {
                        if let Ok(guard) = system_queue_slot.lock()
                            && let Some(q) = guard.as_ref()
                        {
                            q.push_drop_oldest(scratch.clone());
                        }
                    }
                }

                if let Some((pacer, rx, scratch)) = mic_state.as_mut() {
                    while pacer.poll_chunk_into(now_hns, rx, scratch) {
                        if let Ok(guard) = mic_queue_slot.lock()
                            && let Some(q) = guard.as_ref()
                        {
                            q.push_drop_oldest(scratch.clone());
                        }
                    }
                }

                std::thread::sleep(Duration::from_millis(5));
            }
        })
        .map_err(|err| format!("Failed to spawn ur-audio-pacer thread: {err}"))
}

#[allow(clippy::too_many_arguments)]
async fn run_session_loop(
    mut writer: NamedPipeVideoWriter,
    ffmpeg_exe: PathBuf,
    output_dir: PathBuf,
    mut active_encoder: String,
    paths: RecordingFilePaths,
    mut fallback_ctx: FallbackRuntimeContext,
    pipe_queue_slot: Arc<Mutex<BoundedPipeQueue>>,
    system_audio_queue_slot: Arc<Mutex<Option<BoundedPipeQueue>>>,
    mic_audio_queue_slot: Arc<Mutex<Option<BoundedPipeQueue>>>,
    paused_flag: Arc<AtomicBool>,
    pacer_stop: Arc<AtomicBool>,
    pacer_thread: StdJoinHandle<()>,
    audio_pacer_thread: Option<StdJoinHandle<()>>,
    ffmpeg_pid: Arc<AtomicU32>,
    status: Arc<Mutex<RecordingSessionStatus>>,
    mut cmd_rx: mpsc::UnboundedReceiver<SessionCommand>,
    cancel_token: CancellationToken,
) {
    let container = fallback_ctx.container;
    let mut poll_interval = tokio::time::interval(Duration::from_millis(50));
    let mut stop_requested = false;

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    Some(SessionCommand::Pause) => {
                        paused_flag.store(true, Ordering::Release);
                        transition_status_state(&status, RecordingState::Paused);
                    }
                    Some(SessionCommand::Resume) => {
                        paused_flag.store(false, Ordering::Release);
                        transition_status_state(&status, RecordingState::Recording);
                    }
                    Some(SessionCommand::Stop) | None => {
                        stop_requested = true;
                        break;
                    }
                }
            }
            _ = cancel_token.cancelled() => {
                stop_requested = true;
                break;
            }
            _ = poll_interval.tick() => {
                let progress = writer.progress_snapshot();
                let bytes = writer.bytes_written();
                let dropped = writer.dropped_frames();
                let part_size = std::fs::metadata(&paths.part_path)
                    .map(|m| m.len())
                    .unwrap_or(0);
                if let Ok(mut guard) = status.lock() {
                    guard.telemetry.encoded_fps = progress.encoded_fps;
                    guard.telemetry.bytes_written = bytes.max(progress.total_size_bytes);
                    guard.telemetry.file_size_bytes = part_size.max(progress.total_size_bytes);
                    guard.telemetry.dropped_frames = dropped;
                }

                if let Some(exit_code) = writer.try_poll_exit() {
                    ffmpeg_pid.store(0, Ordering::Release);
                    // If FFmpeg failed during encoder init (0 encoded output time) and we have a fallback encoder,
                    // automatically fall back to the next encoder in the chain (`D-02`).
                    if progress.out_time_us == 0 && !fallback_ctx.remaining_encoders.is_empty() {
                        let _ = writer.stop().await;
                        let _ = std::fs::remove_file(&paths.part_path);

                        let mut restarted = false;
                        while !fallback_ctx.remaining_encoders.is_empty() {
                            let next_encoder = fallback_ctx.remaining_encoders.remove(0);
                            let encode_cfg = RecordingEncodeConfig {
                                encoder_id: &next_encoder,
                                container: fallback_ctx.container,
                                codec: fallback_ctx.codec,
                                quality_preset: fallback_ctx.quality_preset,
                                custom_crf: fallback_ctx.settings.custom_crf,
                                custom_bitrate_kbps: fallback_ctx.settings.custom_bitrate_kbps,
                                fps: fallback_ctx.fps,
                                pipe_w: fallback_ctx.pipe_w,
                                pipe_h: fallback_ctx.pipe_h,
                                out_w: fallback_ctx.out_w,
                                out_h: fallback_ctx.out_h,
                                audio_mode: fallback_ctx.audio_mode,
                                audio_codec: fallback_ctx.audio_codec,
                                output_path: &paths.part_path,
                            };
                            if let Ok(output_args) = build_ffmpeg_output_args(&encode_cfg)
                                && let Ok(new_writer) = NamedPipeVideoWriter::start_with_audio_format_cancel(
                                    &ffmpeg_exe,
                                    fallback_ctx.pipe_w,
                                    fallback_ctx.pipe_h,
                                    fallback_ctx.fps,
                                    fallback_ctx.frame_queue_limit,
                                    fallback_ctx.pixel_format,
                                    &fallback_ctx.audio_specs,
                                    output_args,
                                    cancel_token.clone(),
                                )
                                .await
                            {
                                let notice = format!(
                                    "Hardware encoder '{active_encoder}' failed at startup; fell back to '{next_encoder}'"
                                );
                                tracing::warn!(
                                    failed_encoder = %active_encoder,
                                    fallback_encoder = %next_encoder,
                                    exit_code = ?exit_code,
                                    "Startup encoder fallback activated after first-frame init failure"
                                );
                                if let Ok(mut queue_guard) = pipe_queue_slot.lock() {
                                    *queue_guard = new_writer.queue();
                                }
                                if let Ok(mut sys_guard) = system_audio_queue_slot.lock() {
                                    *sys_guard = new_writer.system_audio_queue();
                                }
                                if let Ok(mut mic_guard) = mic_audio_queue_slot.lock() {
                                    *mic_guard = new_writer.mic_audio_queue();
                                }
                                ffmpeg_pid.store(new_writer.ffmpeg_pid().unwrap_or(0), Ordering::Release);
                                active_encoder = next_encoder.clone();
                                if let Ok(mut guard) = status.lock() {
                                    guard.telemetry.active_encoder = Some(next_encoder);
                                    guard.telemetry.notice = Some(notice);
                                }
                                writer = new_writer;
                                restarted = true;
                                break;
                            }
                        }

                        if restarted {
                            continue;
                        }
                    }

                    tracing::error!(
                        encoder = %active_encoder,
                        exit_code = ?exit_code,
                        partial = %paths.part_path.display(),
                        "ffmpeg.exe exited unexpectedly during active recording"
                    );
                    break;
                }
            }
        }
    }

    pacer_stop.store(true, Ordering::Release);
    let _ = tokio::task::spawn_blocking(move || {
        let _ = pacer_thread.join();
        if let Some(audio_thread) = audio_pacer_thread {
            let _ = audio_thread.join();
        }
    })
    .await;

    if stop_requested {
        transition_status_state(&status, RecordingState::Stopping);
        transition_status_state(&status, RecordingState::Finalizing);
    }

    let report = writer.stop().await;
    ffmpeg_pid.store(0, Ordering::Release);

    if stop_requested && report.frames_written == 0 && !report.success {
        let _ = std::fs::remove_file(&paths.part_path);
        if let Ok(mut guard) = status.lock() {
            let _ = guard.telemetry.state.transition_to(RecordingState::Completed);
            guard.telemetry.output_path = None;
            guard.telemetry.bytes_written = 0;
            guard.telemetry.file_size_bytes = 0;
            guard.telemetry.dropped_frames = report.dropped_frames;
            guard.telemetry.error = None;
            guard.telemetry.notice =
                Some("Recording stopped before any frame was captured; no file was saved.".to_owned());
            guard.recovery_file_path = None;
            guard.can_retry_software = false;
        }
        return;
    }

    if stop_requested && report.success && paths.part_path.exists() {
        match finalize_atomic_rename(&paths.part_path, &paths.final_path) {
            Ok(actual_path) => {
                let final_size = std::fs::metadata(&actual_path)
                    .map(|m| m.len())
                    .unwrap_or(report.bytes_written);
                if let Ok(mut guard) = status.lock() {
                    let _ = guard.telemetry.state.transition_to(RecordingState::Completed);
                    guard.telemetry.output_path = Some(actual_path);
                    guard.telemetry.bytes_written = final_size;
                    guard.telemetry.file_size_bytes = final_size;
                    guard.telemetry.dropped_frames = report.dropped_frames;
                }
                return;
            }
            Err(err) => {
                let msg = format!("Failed to finalize recording rename: {err}");
                tracing::error!(error = %msg, partial = %paths.part_path.display());
                if let Ok(mut guard) = status.lock() {
                    let _ = guard.telemetry.state.transition_to(RecordingState::Failed);
                    guard.telemetry.error = Some(msg);
                    guard.recovery_file_path = Some(paths.part_path);
                }
                return;
            }
        }
    }

    // Unexpected FFmpeg exit or failed stop -> Recovering (`REC-04`, D-04).
    transition_status_state(&status, RecordingState::Recovering);
    let was_hw = is_hardware_encoder(&active_encoder);
    let outcome = recover_partial_recording(
        &ffmpeg_exe,
        &paths.part_path,
        &output_dir,
        container.extension(),
    )
    .await;

    if let Ok(mut guard) = status.lock() {
        guard.telemetry.dropped_frames = report.dropped_frames;
        guard.can_retry_software = was_hw;
        match outcome {
            RecoveryOutcome::Recovered(recovered_path) => {
                let recovered_size = std::fs::metadata(&recovered_path)
                    .map(|m| m.len())
                    .unwrap_or(guard.telemetry.file_size_bytes);
                let _ = guard.telemetry.state.transition_to(RecordingState::Completed);
                guard.telemetry.output_path = Some(recovered_path.clone());
                guard.telemetry.file_size_bytes = recovered_size;
                guard.recovery_file_path = Some(recovered_path);
                guard.telemetry.notice = Some(if was_hw {
                    "Recording interrupted after hardware encoder failure; partial recording was recovered. You can retry with Software encoding.".to_owned()
                } else {
                    "Recording interrupted unexpectedly; partial recording was recovered.".to_owned()
                });
            }
            RecoveryOutcome::PreservedPartial(part_path, detail) => {
                let _ = guard.telemetry.state.transition_to(RecordingState::Failed);
                guard.recovery_file_path = Some(part_path);
                let stderr_ctx = if report.stderr_tail.is_empty() {
                    detail
                } else {
                    format!("{detail} | {}", report.stderr_tail.join(" | "))
                };
                guard.telemetry.error = Some(stderr_ctx);
            }
        }
    }
}

fn transition_status_state(status: &Arc<Mutex<RecordingSessionStatus>>, next: RecordingState) {
    if let Ok(mut guard) = status.lock() {
        let _ = guard.telemetry.state.transition_to(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_nv12_sets_pipe_dimensions_to_output_and_falls_back_to_bgra() {
        let (pipe_w, pipe_h, out_w, out_h, fmt) =
            resolve_pipe_geometry_and_format(1920, 1080, "1280x720", true);
        assert_eq!(fmt, PipePixelFormat::Nv12);
        assert_eq!((pipe_w, pipe_h), (1280, 720));
        assert_eq!((out_w, out_h), (1280, 720));

        let (fb_pipe_w, fb_pipe_h, fb_out_w, fb_out_h, fb_fmt) =
            resolve_pipe_geometry_and_format(1920, 1080, "1280x720", false);
        assert_eq!(fb_fmt, PipePixelFormat::Bgra);
        assert_eq!((fb_pipe_w, fb_pipe_h), (1920, 1080));
        assert_eq!((fb_out_w, fb_out_h), (1280, 720));
    }
}
