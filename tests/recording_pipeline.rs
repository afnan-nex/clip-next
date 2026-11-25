use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::Duration;

use ringbuf::HeapRb;
use ringbuf::traits::{Producer, Split};
use serde_json::Value;
use tempfile::TempDir;

use universal_recorder::capture::backend::RawCaptureFrame;
use universal_recorder::recorder::{
    AudioCodec, NamedPipeVideoWriter, QpcCfrPacer, RecordingFrameSlot, RecordingSessionConfig,
    RecordingSessionHandle, RecordingState, compute_target_dimensions, normalize_bgra_frame,
};
use universal_recorder::storage::{AppPaths, RecordingSettings};
use universal_recorder::utils::{ActiveBackend, AudioOutputMode, QpcClock};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn synthetic_bgra_frame(width: u32, height: u32, blue_seed: u8, qpc_hns: u64) -> RawCaptureFrame {
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    for px in bgra.as_chunks_mut::<4>().0 {
        px[0] = blue_seed;
        px[1] = 140;
        px[2] = 210;
        px[3] = 255;
    }
    RawCaptureFrame {
        width,
        height,
        bgra,
        qpc_hns,
        backend: ActiveBackend::Wgc,
    }
}

fn ffprobe_json(ffprobe_exe: &std::path::Path, media_path: &std::path::Path) -> Value {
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
        "ffprobe failed for {}",
        media_path.display()
    );
    serde_json::from_slice(&probe.stdout).expect("valid ffprobe json")
}

#[tokio::test]
async fn bundled_ffmpeg_named_pipe_bgra_records_playable_mp4() {
    let paths = AppPaths::resolve().expect("AppPaths::resolve must locate bundled ffmpeg/ffprobe");
    assert!(
        paths.ffmpeg_exe().is_file(),
        "bundled ffmpeg.exe missing at {}",
        paths.ffmpeg_exe().display()
    );
    assert!(
        paths.ffprobe_exe().is_file(),
        "bundled ffprobe.exe missing at {}",
        paths.ffprobe_exe().display()
    );

    let temp_dir = TempDir::new().expect("tempdir");
    let output_mp4 = temp_dir.path().join("tracer_output.mp4");

    let src_w = 320u32;
    let src_h = 240u32;
    let fps = 15u32;
    let (pipe_w, pipe_h) = compute_target_dimensions(src_w, src_h, "original");

    let output_args = vec![
        "-c:v".to_owned(),
        "libx264".to_owned(),
        "-preset".to_owned(),
        "veryfast".to_owned(),
        "-crf".to_owned(),
        "23".to_owned(),
        "-pix_fmt".to_owned(),
        "yuv420p".to_owned(),
        "-g".to_owned(),
        (fps * 2).to_string(),
        "-f".to_owned(),
        "mp4".to_owned(),
        "-movflags".to_owned(),
        "+frag_keyframe+empty_moov+default_base_moof".to_owned(),
        output_mp4.to_string_lossy().into_owned(),
    ];

    let mut writer = NamedPipeVideoWriter::start(
        paths.ffmpeg_exe(),
        pipe_w,
        pipe_h,
        fps,
        5,
        output_args,
    )
    .await
    .expect("NamedPipeVideoWriter::start should succeed");

    assert!(writer.pipe_name().starts_with(r"\\.\pipe\ur_video_"));

    let slot = RecordingFrameSlot::new();
    let start_hns = 1_000_000u64;
    let mut pacer = QpcCfrPacer::new(fps, start_hns);
    let queue = writer.queue();
    let mut scratch = Vec::new();

    // Stream 15 synthetic BGRA frames (1 second at 15 FPS) through slot -> pacer -> pipe queue.
    for i in 0..15u64 {
        let now_hns = start_hns + (i * 10_000_000) / 15;
        if i % 3 == 0 {
            let mut bgra = vec![0u8; (src_w * src_h * 4) as usize];
            for px in bgra.as_chunks_mut::<4>().0 {
                px[0] = ((i * 17) % 255) as u8; // B
                px[1] = 120; // G
                px[2] = 200; // R
                px[3] = 255; // A
            }
            slot.push_latest(RawCaptureFrame {
                width: src_w,
                height: src_h,
                bgra,
                qpc_hns: now_hns,
                backend: ActiveBackend::Wgc,
            });
        }

        let paced = pacer
            .poll_tick(now_hns, &slot)
            .expect("pacer tick must emit fresh or duplicated frame");
        let normalized = normalize_bgra_frame(&paced, pipe_w, pipe_h, &mut scratch);
        assert!(queue.push_drop_oldest(normalized.to_vec()));
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }

    let report = writer.stop().await;
    assert!(
        report.success,
        "ffmpeg exited with {:?}, timed_out={}, stderr={:?}",
        report.exit_code, report.timed_out, report.stderr_tail
    );
    assert_eq!(report.exit_code, Some(0));
    assert_eq!(report.frames_written + report.dropped_frames, 15);
    assert!(report.frames_written > 0);
    assert!(report.bytes_written > 0);
    assert!(output_mp4.is_file());
    let file_len = std::fs::metadata(&output_mp4)
        .expect("output mp4 metadata")
        .len();
    assert!(file_len > 0, "output mp4 must be non-empty");

    // Verify playable stream metadata via bundled ffprobe.exe.
    let probe = Command::new(paths.ffprobe_exe())
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(&output_mp4)
        .output()
        .expect("ffprobe execution");
    assert!(probe.status.success(), "ffprobe failed");

    let json: Value = serde_json::from_slice(&probe.stdout).expect("valid ffprobe json");
    let streams = json["streams"].as_array().expect("streams array");
    assert!(!streams.is_empty(), "expected at least one video stream");
    assert_eq!(streams[0]["codec_type"], "video");
    assert_eq!(streams[0]["width"], pipe_w);
    assert_eq!(streams[0]["height"], pipe_h);
    assert_eq!(streams[0]["color_space"], "bt709");
}

#[tokio::test]
async fn mkv_session_supports_pause_resume_and_clean_atomic_finalization() {
    let paths = AppPaths::resolve().expect("resolve bundled ffmpeg/ffprobe");
    let temp_dir = TempDir::new().expect("tempdir");

    let settings = RecordingSettings {
        format: "mkv".to_owned(),
        video_codec: "h264".to_owned(),
        fps: 15,
        quality_preset: "balanced".to_owned(),
        output_directory: temp_dir.path().to_path_buf(),
        ..Default::default()
    };

    let mut cfg = RecordingSessionConfig::new(
        paths.ffmpeg_exe().to_path_buf(),
        settings,
        "software".to_owned(),
        5,
        None,
        320,
        240,
    );
    cfg.min_free_bytes = 1024;

    let mut handle = RecordingSessionHandle::start(cfg)
        .await
        .expect("MKV RecordingSessionHandle::start must succeed");
    assert_eq!(handle.status().telemetry.state, RecordingState::Recording);

    let slot = handle.frame_slot();
    let clock = QpcClock::new();

    // Record ~350ms active
    for i in 0..6u8 {
        slot.push_latest(synthetic_bgra_frame(320, 240, i.wrapping_mul(30), clock.now_hns()));
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    // Pause for ~400ms; active elapsed_ms must not advance during pause
    handle.pause().expect("pause");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(handle.status().telemetry.state, RecordingState::Paused);
    let elapsed_at_pause = handle.status().telemetry.elapsed_ms;
    tokio::time::sleep(Duration::from_millis(350)).await;
    let elapsed_near_resume = handle.status().telemetry.elapsed_ms;
    assert!(
        elapsed_near_resume.saturating_sub(elapsed_at_pause) < 100,
        "elapsed_ms must freeze while paused (before={elapsed_at_pause}, after={elapsed_near_resume})"
    );

    // Resume for ~350ms
    handle.resume().expect("resume");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(handle.status().telemetry.state, RecordingState::Recording);
    for i in 6..12u8 {
        slot.push_latest(synthetic_bgra_frame(320, 240, i.wrapping_mul(30), clock.now_hns()));
        tokio::time::sleep(Duration::from_millis(60)).await;
    }

    let final_status = handle.stop().await;
    assert_eq!(final_status.telemetry.state, RecordingState::Completed);
    let output_path = final_status
        .telemetry
        .output_path
        .expect("output_path must be populated");
    assert!(output_path.is_file());
    assert_eq!(output_path.extension().and_then(|e| e.to_str()), Some("mkv"));

    // Ensure no leftover .part.mkv files remain after clean completion
    let has_part = std::fs::read_dir(temp_dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().contains(".part."));
    assert!(!has_part, "clean stop must atomically rename .part.mkv");

    let json = ffprobe_json(paths.ffprobe_exe(), &output_path);
    let streams = json["streams"].as_array().expect("streams array");
    assert_eq!(streams[0]["codec_type"], "video");
    assert_eq!(streams[0]["codec_name"], "h264");
}

#[tokio::test]
async fn startup_hw_encoder_failure_falls_back_to_software_libx264() {
    let paths = AppPaths::resolve().expect("resolve bundled ffmpeg/ffprobe");
    let temp_dir = TempDir::new().expect("tempdir");

    let settings = RecordingSettings {
        format: "mp4".to_owned(),
        video_codec: "h264".to_owned(),
        fps: 15,
        output_directory: temp_dir.path().to_path_buf(),
        ..Default::default()
    };

    let mut cfg = RecordingSessionConfig::new(
        paths.ffmpeg_exe().to_path_buf(),
        settings,
        "auto".to_owned(),
        5,
        None,
        320,
        240,
    );
    cfg.min_free_bytes = 1024;
    cfg.encoder_chain_override = Some(vec!["bogus_nvenc".to_owned(), "libx264".to_owned()]);

    let mut handle = RecordingSessionHandle::start(cfg)
        .await
        .expect("startup fallback to libx264 must succeed");

    let slot = handle.frame_slot();
    let clock = QpcClock::new();
    for i in 0..10u8 {
        slot.push_latest(synthetic_bgra_frame(320, 240, i * 25, clock.now_hns()));
        tokio::time::sleep(Duration::from_millis(65)).await;
    }

    let status = handle.status();
    assert_eq!(status.telemetry.state, RecordingState::Recording);
    assert_eq!(status.telemetry.active_encoder.as_deref(), Some("libx264"));
    let notice = status
        .telemetry
        .notice
        .expect("fallback notice must be populated");
    assert!(
        notice.contains("bogus_nvenc") && notice.contains("libx264"),
        "unexpected notice: {notice}"
    );

    let final_status = handle.stop().await;
    assert_eq!(final_status.telemetry.state, RecordingState::Completed);
    let output_path = final_status.telemetry.output_path.expect("output_path");
    assert!(output_path.is_file());
    let json = ffprobe_json(paths.ffprobe_exe(), &output_path);
    assert_eq!(json["streams"][0]["codec_name"], "h264");
}

#[tokio::test]
async fn unexpected_ffmpeg_kill_preserves_and_recovers_playable_mkv() {
    let paths = AppPaths::resolve().expect("resolve bundled ffmpeg/ffprobe");
    let temp_dir = TempDir::new().expect("tempdir");

    let settings = RecordingSettings {
        format: "mkv".to_owned(),
        video_codec: "h264".to_owned(),
        fps: 15,
        output_directory: temp_dir.path().to_path_buf(),
        ..Default::default()
    };

    let mut cfg = RecordingSessionConfig::new(
        paths.ffmpeg_exe().to_path_buf(),
        settings,
        "software".to_owned(),
        5,
        None,
        320,
        240,
    );
    cfg.min_free_bytes = 1024;

    let mut handle = RecordingSessionHandle::start(cfg)
        .await
        .expect("MKV RecordingSessionHandle::start must succeed");
    let slot = handle.frame_slot();
    let clock = QpcClock::new();

    // Stream enough frames (~2.2s, > 1 GOP of 30 frames) so FFmpeg flushes MKV clusters to disk.
    for i in 0..34u8 {
        slot.push_latest(synthetic_bgra_frame(320, 240, i.wrapping_mul(7), clock.now_hns()));
        tokio::time::sleep(Duration::from_millis(65)).await;
    }

    let pid = handle.ffmpeg_pid().expect("ffmpeg child PID must be active");
    let kill_status = Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("taskkill execution");
    assert!(
        kill_status.status.success(),
        "taskkill failed: {}",
        String::from_utf8_lossy(&kill_status.stderr)
    );

    // Wait for session loop to detect unexpected exit, run Recovering, and finish.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while !handle.is_finished() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(handle.is_finished(), "session must finish after FFmpeg kill");

    let final_status = handle.stop().await;
    let recovered = final_status
        .recovery_file_path
        .expect("recovery_file_path must point to recovered or preserved MKV");
    assert!(recovered.is_file(), "recovered/preserved MKV must exist on disk");

    if final_status.telemetry.state == RecordingState::Completed {
        let json = ffprobe_json(paths.ffprobe_exe(), &recovered);
        let streams = json["streams"].as_array().expect("streams array");
        assert!(!streams.is_empty(), "recovered MKV must have a valid video stream");
        assert_eq!(streams[0]["codec_type"], "video");
    } else {
        assert_eq!(final_status.telemetry.state, RecordingState::Failed);
        assert!(final_status.telemetry.error.is_some());
    }
}

fn synthetic_stereo_tone(sample_rate: u32, freq_hz: f32, duration_ms: u32) -> Vec<f32> {
    let frames = (sample_rate as usize * duration_ms as usize) / 1000;
    let mut out = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / sample_rate as f32;
        let sample = 0.25 * (2.0 * std::f32::consts::PI * freq_hz * t).sin();
        out.push(sample);
        out.push(sample);
    }
    out
}

#[tokio::test]
async fn all_five_audio_output_modes_mux_expected_streams_with_bundled_ffmpeg() {
    let paths = AppPaths::resolve().expect("resolve bundled ffmpeg/ffprobe");
    let cases = [
        (AudioOutputMode::Combined, "mp4", AudioCodec::Aac, 1usize, Some("aac")),
        (
            AudioOutputMode::SeparateTracks,
            "mkv",
            AudioCodec::Opus,
            2usize,
            Some("opus"),
        ),
        (AudioOutputMode::SystemOnly, "mp4", AudioCodec::Aac, 1usize, Some("aac")),
        (AudioOutputMode::MicOnly, "mkv", AudioCodec::Aac, 1usize, Some("aac")),
        (AudioOutputMode::None, "mp4", AudioCodec::Aac, 0usize, None),
    ];

    for (mode, format, audio_codec, expected_audio_streams, expected_audio_codec) in cases {
        let temp_dir = TempDir::new().expect("tempdir");
        let settings = RecordingSettings {
            format: format.to_owned(),
            video_codec: "h264".to_owned(),
            fps: 15,
            quality_preset: "very_low".to_owned(),
            output_directory: temp_dir.path().to_path_buf(),
            ..Default::default()
        };

        let mut cfg = RecordingSessionConfig::new(
            paths.ffmpeg_exe().to_path_buf(),
            settings,
            "software".to_owned(),
            5,
            None,
            320,
            240,
        );
        cfg.min_free_bytes = 1024;
        cfg.audio_mode = mode;
        cfg.audio_codec = audio_codec;
        cfg.audio_sample_rate = 48_000;

        let mut sys_prod = if mode.uses_system() {
            let (prod, cons) = HeapRb::<f32>::new(48_000 * 2).split();
            cfg.system_audio_rx = Some(cons);
            Some(prod)
        } else {
            None
        };
        let mut mic_prod = if mode.uses_mic() {
            let (prod, cons) = HeapRb::<f32>::new(48_000 * 2).split();
            cfg.mic_audio_rx = Some(cons);
            Some(prod)
        } else {
            None
        };

        if let Some(prod) = sys_prod.as_mut() {
            let tone = synthetic_stereo_tone(48_000, 440.0, 400);
            let _ = prod.push_slice(&tone);
        }
        if let Some(prod) = mic_prod.as_mut() {
            let tone = synthetic_stereo_tone(48_000, 880.0, 400);
            let _ = prod.push_slice(&tone);
        }

        let mut handle = RecordingSessionHandle::start(cfg)
            .await
            .unwrap_or_else(|e| panic!("RecordingSessionHandle::start failed for {mode:?}: {e}"));
        let slot = handle.frame_slot();
        let clock = QpcClock::new();

        for i in 0..8u8 {
            slot.push_latest(synthetic_bgra_frame(320, 240, i.wrapping_mul(30), clock.now_hns()));
            tokio::time::sleep(Duration::from_millis(55)).await;
        }

        let final_status = handle.stop().await;
        assert_eq!(
            final_status.telemetry.state,
            RecordingState::Completed,
            "mode={mode:?}, error={:?}",
            final_status.telemetry.error
        );
        let output_path = final_status
            .telemetry
            .output_path
            .expect("output_path must exist");
        assert!(output_path.is_file());

        let json = ffprobe_json(paths.ffprobe_exe(), &output_path);
        let streams = json["streams"].as_array().expect("streams array");
        let video_streams: Vec<&Value> = streams
            .iter()
            .filter(|s| s["codec_type"] == "video")
            .collect();
        let audio_streams: Vec<&Value> = streams
            .iter()
            .filter(|s| s["codec_type"] == "audio")
            .collect();

        assert_eq!(video_streams.len(), 1, "expected 1 video stream for {mode:?}");
        assert_eq!(
            audio_streams.len(),
            expected_audio_streams,
            "unexpected audio stream count for {mode:?}: {streams:?}"
        );
        if let Some(codec_name) = expected_audio_codec {
            for audio in audio_streams {
                assert_eq!(
                    audio["codec_name"], codec_name,
                    "unexpected audio codec for {mode:?}"
                );
            }
        }
    }
}
