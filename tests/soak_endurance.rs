use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use ringbuf::HeapRb;
use ringbuf::traits::{Producer, Split};
use serde_json::Value;
use tempfile::TempDir;
use windows::Win32::System::Threading::GetCurrentProcess;

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn K32GetProcessMemoryInfo(
        process: *mut core::ffi::c_void,
        ppsmemcounters: *mut ProcessMemoryCountersEx,
        cb: u32,
    ) -> i32;
}

use universal_recorder::capture::backend::{PipePixelFormat, RawCaptureFrame};
use universal_recorder::recorder::{
    AudioCodec, BoundedPipeQueue, RecordingSessionConfig, RecordingSessionHandle, RecordingState,
    RecoveryOutcome, recover_partial_recording,
};
use universal_recorder::storage::RecordingSettings;
use universal_recorder::utils::{ActiveBackend, AudioOutputMode, QpcClock};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_POST_WARMUP_PRIVATE_DELTA_BYTES: usize = 32 * 1024 * 1024;
const MAX_AV_DRIFT_SECS: f64 = 0.050;
const SOAK_WIDTH: u32 = 640;
const SOAK_HEIGHT: u32 = 360;
const SOAK_AUDIO_RATE: u32 = 48_000;

#[derive(Debug, Clone)]
struct SoakReport {
    working_set_warmup: usize,
    working_set_end: usize,
    private_warmup: usize,
    private_end: usize,
    private_delta_bytes: usize,
    video_duration_secs: f64,
    audio_duration_secs: f64,
    av_drift_secs: f64,
    pixel_format: PipePixelFormat,
}

fn current_process_memory_bytes() -> (usize, usize) {
    let mut pmc = ProcessMemoryCountersEx {
        cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
        ..Default::default()
    };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess().0, &mut pmc, pmc.cb) };
    assert_ne!(ok, 0, "K32GetProcessMemoryInfo failed");
    (pmc.working_set_size, pmc.private_usage)
}

fn locate_bundled_ffmpeg() -> Option<(PathBuf, PathBuf)> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ffmpeg_exe = manifest_dir.join("bin").join("ffmpeg.exe");
    let ffprobe_exe = manifest_dir.join("bin").join("ffprobe.exe");
    if ffmpeg_exe.is_file() && ffprobe_exe.is_file() {
        Some((ffmpeg_exe, ffprobe_exe))
    } else {
        None
    }
}

fn ffprobe_streams_json(ffprobe_exe: &Path, media_path: &Path) -> Value {
    let probe = Command::new(ffprobe_exe)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(media_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("ffprobe execution");
    assert!(
        probe.status.success(),
        "ffprobe failed for {}: {}",
        media_path.display(),
        String::from_utf8_lossy(&probe.stderr)
    );
    serde_json::from_slice(&probe.stdout).expect("valid ffprobe json")
}

fn parse_stream_duration_secs(stream: &Value) -> f64 {
    if let Some(s) = stream["duration"].as_str()
        && let Ok(v) = s.parse::<f64>()
    {
        return v;
    }
    if let Some(v) = stream["duration"].as_f64() {
        return v;
    }
    panic!("missing numeric duration in ffprobe stream: {stream}");
}

fn build_synthetic_frame_template(
    width: u32,
    height: u32,
    format: PipePixelFormat,
) -> Vec<u8> {
    let byte_len = format
        .frame_byte_len(width, height)
        .expect("valid even dimensions for soak frame");
    let mut buf = vec![0u8; byte_len];
    match format {
        PipePixelFormat::Nv12 => {
            let y_len = (width * height) as usize;
            buf[..y_len].fill(96);
            buf[y_len..].fill(128);
        }
        PipePixelFormat::Bgra => {
            for px in buf.as_chunks_mut::<4>().0 {
                px[0] = 64;
                px[1] = 128;
                px[2] = 192;
                px[3] = 255;
            }
        }
    }
    buf
}

fn make_synthetic_frame(
    template: &[u8],
    width: u32,
    height: u32,
    format: PipePixelFormat,
    seed: u8,
    qpc_hns: u64,
) -> RawCaptureFrame {
    let mut buf = template.to_vec();
    let stride = match format {
        PipePixelFormat::Nv12 => width as usize,
        PipePixelFormat::Bgra => (width * 4) as usize,
    };
    let bar_bytes = stride.min(buf.len());
    for (idx, b) in buf[..bar_bytes].iter_mut().enumerate() {
        *b = seed.wrapping_add((idx & 0x3f) as u8);
    }
    match format {
        PipePixelFormat::Nv12 => {
            RawCaptureFrame::new_nv12(width, height, buf, qpc_hns, ActiveBackend::Wgc)
        }
        PipePixelFormat::Bgra => {
            RawCaptureFrame::new_bgra(width, height, buf, qpc_hns, ActiveBackend::Wgc)
        }
    }
}

fn push_stereo_tone_frames(
    prod: &mut ringbuf::HeapProd<f32>,
    sample_rate: u32,
    freq_hz: f32,
    frame_count: usize,
    phase_offset: &mut usize,
) {
    let mut samples = Vec::with_capacity(frame_count * 2);
    for i in 0..frame_count {
        let t = (*phase_offset + i) as f32 / sample_rate as f32;
        let s = 0.20 * (2.0 * std::f32::consts::PI * freq_hz * t).sin();
        samples.push(s);
        samples.push(s);
    }
    *phase_offset = phase_offset.wrapping_add(frame_count);
    let _ = prod.push_slice(&samples);
}

async fn run_soak_session(duration_secs: u64, fps: u32) -> Option<SoakReport> {
    let Some((ffmpeg_exe, ffprobe_exe)) = locate_bundled_ffmpeg() else {
        eprintln!("Skipping soak test: bundled bin/ffmpeg.exe or bin/ffprobe.exe not found");
        return None;
    };

    let temp_dir = TempDir::new().expect("tempdir");
    let settings = RecordingSettings {
        format: "mp4".to_owned(),
        video_codec: "h264".to_owned(),
        fps,
        resolution: "original".to_owned(),
        quality_preset: "very_low".to_owned(),
        output_directory: temp_dir.path().to_path_buf(),
        ..Default::default()
    };

    let mut cfg = RecordingSessionConfig::new(
        ffmpeg_exe,
        settings,
        "software".to_owned(),
        8,
        None,
        SOAK_WIDTH,
        SOAK_HEIGHT,
    );
    cfg.min_free_bytes = 1024;
    cfg.audio_mode = AudioOutputMode::Combined;
    cfg.audio_codec = AudioCodec::Aac;
    cfg.audio_sample_rate = SOAK_AUDIO_RATE;
    cfg.prefer_gpu_nv12 = true;

    let (mut sys_prod, sys_cons) = HeapRb::<f32>::new((SOAK_AUDIO_RATE as usize) * 4).split();
    let (mut mic_prod, mic_cons) = HeapRb::<f32>::new((SOAK_AUDIO_RATE as usize) * 4).split();
    cfg.system_audio_rx = Some(sys_cons);
    cfg.mic_audio_rx = Some(mic_cons);

    let mut handle = RecordingSessionHandle::start(cfg)
        .await
        .expect("RecordingSessionHandle::start must succeed in soak");
    let pixel_format = handle.pipe_pixel_format();
    let slot = handle.frame_slot();
    let clock = QpcClock::new();

    let template = build_synthetic_frame_template(SOAK_WIDTH, SOAK_HEIGHT, pixel_format);
    let total_duration = Duration::from_secs(duration_secs);
    let starve_after = Duration::from_secs_f64(duration_secs as f64 * 0.5);
    let warmup_at = Duration::from_secs(1);
    let tick_interval = Duration::from_secs_f64(1.0 / (fps.max(1) as f64));
    let audio_frames_per_tick = (SOAK_AUDIO_RATE as usize / fps.max(1) as usize).max(1);

    let mut sys_phase = 0usize;
    let mut mic_phase = 0usize;
    let mut frame_idx = 0u64;
    let mut warmup_mem: Option<(usize, usize)> = None;

    let start = Instant::now();
    let mut next_tick = start;

    while start.elapsed() < total_duration {
        let elapsed = start.elapsed();
        let seed = (frame_idx % 251) as u8;
        slot.push_latest(make_synthetic_frame(
            &template,
            SOAK_WIDTH,
            SOAK_HEIGHT,
            pixel_format,
            seed,
            clock.now_hns(),
        ));
        frame_idx += 1;

        // First half: feed both system and mic audio; second half: intentionally starve
        // system audio so QpcAudioPacer synthesizes silence without A/V drift.
        if elapsed < starve_after {
            push_stereo_tone_frames(
                &mut sys_prod,
                SOAK_AUDIO_RATE,
                440.0,
                audio_frames_per_tick,
                &mut sys_phase,
            );
        }
        push_stereo_tone_frames(
            &mut mic_prod,
            SOAK_AUDIO_RATE,
            880.0,
            audio_frames_per_tick,
            &mut mic_phase,
        );

        if warmup_mem.is_none() && elapsed >= warmup_at {
            warmup_mem = Some(current_process_memory_bytes());
        }

        next_tick += tick_interval;
        let now = Instant::now();
        if next_tick > now {
            tokio::time::sleep(next_tick - now).await;
        }
    }

    let (ws_end, priv_end) = current_process_memory_bytes();
    let (ws_warmup, priv_warmup) = warmup_mem.unwrap_or((ws_end, priv_end));
    let private_delta = priv_end.saturating_sub(priv_warmup);

    assert!(
        private_delta <= MAX_POST_WARMUP_PRIVATE_DELTA_BYTES,
        "Post-warmup PrivateUsage grew by {private_delta} bytes (limit {MAX_POST_WARMUP_PRIVATE_DELTA_BYTES})"
    );

    let final_status = handle.stop().await;
    assert_eq!(
        final_status.telemetry.state,
        RecordingState::Completed,
        "Soak session did not complete cleanly: error={:?}",
        final_status.telemetry.error
    );
    let output_path = final_status
        .telemetry
        .output_path
        .expect("soak output_path must exist");
    assert!(output_path.is_file(), "soak output file must exist on disk");

    let json = ffprobe_streams_json(&ffprobe_exe, &output_path);
    let streams = json["streams"].as_array().expect("ffprobe streams array");
    let video_stream = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .expect("video stream in finalized mp4");
    let audio_stream = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .expect("audio stream in finalized mp4");

    let video_duration_secs = parse_stream_duration_secs(video_stream);
    let audio_duration_secs = parse_stream_duration_secs(audio_stream);
    let av_drift_secs = (video_duration_secs - audio_duration_secs).abs();

    assert!(
        av_drift_secs < MAX_AV_DRIFT_SECS,
        "QPC A/V drift too large: video={video_duration_secs:.4}s, audio={audio_duration_secs:.4}s, drift={av_drift_secs:.4}s"
    );

    Some(SoakReport {
        working_set_warmup: ws_warmup,
        working_set_end: ws_end,
        private_warmup: priv_warmup,
        private_end: priv_end,
        private_delta_bytes: private_delta,
        video_duration_secs,
        audio_duration_secs,
        av_drift_secs,
        pixel_format,
    })
}

fn verify_bounded_drop_oldest_queue() {
    let queue = BoundedPipeQueue::new(4);
    for i in 0..100u8 {
        assert!(queue.push_drop_oldest(vec![i; 64]));
    }
    assert_eq!(
        queue.dropped_frames(),
        96,
        "BoundedPipeQueue(4) must drop exactly 96 oldest frames after 100 pushes"
    );
    queue.close();
    assert!(
        !queue.push_drop_oldest(vec![0; 64]),
        "Closed BoundedPipeQueue must reject subsequent pushes"
    );
}

async fn verify_mkv_crash_recovery(ffmpeg_exe: &Path, ffprobe_exe: &Path) {
    let temp_dir = TempDir::new().expect("tempdir for crash recovery");
    let part_mkv = temp_dir.path().join(".crashed_soak.part.mkv");

    // Generate a short valid MKV partial file via bundled ffmpeg.exe, then run recover_partial_recording.
    let gen_status = Command::new(ffmpeg_exe)
        .args([
            "-hide_banner",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=30:duration=1",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-f",
            "matroska",
        ])
        .arg(&part_mkv)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("ffmpeg partial mkv generation");
    assert!(
        gen_status.status.success(),
        "failed to create .part.mkv fixture: {}",
        String::from_utf8_lossy(&gen_status.stderr)
    );
    assert!(part_mkv.is_file());

    let outcome = recover_partial_recording(ffmpeg_exe, &part_mkv, temp_dir.path(), "mkv").await;
    match outcome {
        RecoveryOutcome::Recovered(recovered_path) => {
            assert!(
                recovered_path.is_file(),
                "recovered MKV must exist on disk: {}",
                recovered_path.display()
            );
            let json = ffprobe_streams_json(ffprobe_exe, &recovered_path);
            let streams = json["streams"].as_array().expect("recovered streams array");
            assert!(
                streams.iter().any(|s| s["codec_type"] == "video"),
                "recovered MKV must contain a playable video stream"
            );
        }
        RecoveryOutcome::PreservedPartial(path, reason) => {
            panic!(
                "Expected RecoveryOutcome::Recovered for {}, got PreservedPartial({}): {}",
                part_mkv.display(),
                path.display(),
                reason
            );
        }
    }
}

#[test]
fn soak_fast_multi_stream_bounded_memory_and_av_sync() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio multi_thread runtime");

    rt.block_on(async {
        verify_bounded_drop_oldest_queue();

        if let Some((ffmpeg_exe, ffprobe_exe)) = locate_bundled_ffmpeg() {
            verify_mkv_crash_recovery(&ffmpeg_exe, &ffprobe_exe).await;
        }

        if let Some(report) = run_soak_session(5, 60).await {
            println!(
                "SOAK_FAST_REPORT format={:?} ws_warmup={} ws_end={} priv_warmup={} priv_end={} priv_delta={} video_s={:.4} audio_s={:.4} av_drift_ms={:.2}",
                report.pixel_format,
                report.working_set_warmup,
                report.working_set_end,
                report.private_warmup,
                report.private_end,
                report.private_delta_bytes,
                report.video_duration_secs,
                report.audio_duration_secs,
                report.av_drift_secs * 1000.0
            );
        }
    });
}

#[test]
#[ignore = "30+ minute endurance soak; run with --ignored"]
fn soak_30_min_endurance() {
    let duration_secs = std::env::var("UR_SOAK_DURATION_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&v| v >= 2)
        .unwrap_or(1800);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio multi_thread runtime");

    rt.block_on(async {
        if let Some(report) = run_soak_session(duration_secs, 60).await {
            println!(
                "SOAK_30M_REPORT duration_s={} format={:?} ws_warmup={} ws_end={} priv_warmup={} priv_end={} priv_delta={} video_s={:.4} audio_s={:.4} av_drift_ms={:.2}",
                duration_secs,
                report.pixel_format,
                report.working_set_warmup,
                report.working_set_end,
                report.private_warmup,
                report.private_end,
                report.private_delta_bytes,
                report.video_duration_secs,
                report.audio_duration_secs,
                report.av_drift_secs * 1000.0
            );
        }
    });
}
