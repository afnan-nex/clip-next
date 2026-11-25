use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tokio_util::sync::CancellationToken;
use universal_recorder::compression::{
    CompressionMode, CompressionRequest, TargetAudioCodec, TargetContainer, TargetVideoCodec,
    calculate_bitrate_plan, probe_media,
};
use universal_recorder::storage::AppPaths;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn bundled_tools() -> (PathBuf, PathBuf) {
    let manifest_bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("bin");
    let ffmpeg = manifest_bin.join("ffmpeg.exe");
    let ffprobe = manifest_bin.join("ffprobe.exe");
    if ffmpeg.is_file() && ffprobe.is_file() {
        return (ffmpeg, ffprobe);
    }
    let paths = AppPaths::resolve().expect("resolve AppPaths for bundled binaries");
    (paths.ffmpeg_exe().to_path_buf(), paths.ffprobe_exe().to_path_buf())
}

fn generate_synthetic_media(ffmpeg: &Path, output: &Path, args: &[&str]) {
    let mut cmd = Command::new(ffmpeg);
    cmd.arg("-y")
        .args(args)
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out = cmd.output().expect("spawn bundled ffmpeg.exe for test fixture");
    assert!(
        out.status.success(),
        "ffmpeg fixture generation failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test]
async fn tracer_probe_and_bitrate_plan_end_to_end() {
    let (ffmpeg, ffprobe) = bundled_tools();
    let temp_dir = std::env::temp_dir().join(format!(
        "ur_cmp_tracer_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let sample_mp4 = temp_dir.join("sample.mp4");

    generate_synthetic_media(
        &ffmpeg,
        &sample_mp4,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=640x360:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
        ],
    );

    let cancel = CancellationToken::new();
    let probe = probe_media(&ffprobe, &sample_mp4, &cancel)
        .await
        .expect("probe_media should inspect synthetic MP4");

    assert_eq!(probe.width, 640);
    assert_eq!(probe.height, 360);
    assert!(probe.duration_secs >= 1.8 && probe.duration_secs <= 2.3);
    assert!(probe.has_audio);

    let req = CompressionRequest {
        input_path: sample_mp4.clone(),
        output_dir: temp_dir.clone(),
        mode: CompressionMode::TargetSize {
            target_bytes: 1_000_000,
        },
        container: TargetContainer::Mp4,
        video_codec: TargetVideoCodec::H264,
        audio_codec: TargetAudioCodec::Aac,
        audio_bitrate_kbps: 128,
    };

    let plan = calculate_bitrate_plan(&probe, &req, 2.0).expect("calculate_bitrate_plan");
    assert!(plan.is_feasible);
    assert!(plan.target_video_bitrate_kbps > 0);
    assert!(plan.estimated_output_bytes <= 1_000_000);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn probe_mkv_silent_and_audio_only_edge_cases() {
    use universal_recorder::compression::CompressionError;

    let (ffmpeg, ffprobe) = bundled_tools();
    let temp_dir = std::env::temp_dir().join(format!(
        "ur_cmp_probe_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cancel = CancellationToken::new();

    // 1. MKV with video + audio
    let sample_mkv = temp_dir.join("sample.mkv");
    generate_synthetic_media(
        &ffmpeg,
        &sample_mkv,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=640x360:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "libopus",
            "-b:a",
            "96k",
        ],
    );
    let mkv_probe = probe_media(&ffprobe, &sample_mkv, &cancel)
        .await
        .expect("probe MKV");
    assert_eq!(mkv_probe.width, 640);
    assert_eq!(mkv_probe.height, 360);
    assert!(mkv_probe.duration_secs >= 1.8 && mkv_probe.duration_secs <= 2.3);
    assert!(mkv_probe.has_audio);

    // 2. Silent video (no audio stream)
    let silent_mp4 = temp_dir.join("silent.mp4");
    generate_synthetic_media(
        &ffmpeg,
        &silent_mp4,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=30",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-an",
        ],
    );
    let silent_probe = probe_media(&ffprobe, &silent_mp4, &cancel)
        .await
        .expect("probe silent MP4");
    assert!(!silent_probe.has_audio);
    assert_eq!(silent_probe.source_audio_bitrate_bps, 0);

    // 3. Audio-only input rejected cleanly
    let audio_only = temp_dir.join("audio_only.m4a");
    generate_synthetic_media(
        &ffmpeg,
        &audio_only,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
        ],
    );
    let err = probe_media(&ffprobe, &audio_only, &cancel)
        .await
        .expect_err("audio-only input must be rejected");
    assert!(matches!(err, CompressionError::NoVideoStream { .. }));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[tokio::test]
async fn compress_two_pass_mp4_mkv_webm_and_verify_size() {
    use universal_recorder::compression::{
        CompressionJobConfig, start_compression_job,
    };

    let (ffmpeg, ffprobe) = bundled_tools();
    let root = std::env::temp_dir().join(format!(
        "ur_cmp_2pass_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let out_dir = root.join("out");
    let job_temp = root.join("temp");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::create_dir_all(&job_temp).unwrap();

    let source_mp4 = root.join("source.mp4");
    generate_synthetic_media(
        &ffmpeg,
        &source_mp4,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-b:v",
            "800k",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
        ],
    );

    let orig_meta = std::fs::metadata(&source_mp4).unwrap();
    let orig_len = orig_meta.len();
    let orig_mtime = orig_meta.modified().unwrap();

    let cancel = CancellationToken::new();
    let probe = probe_media(&ffprobe, &source_mp4, &cancel)
        .await
        .expect("probe source");

    // 1. MP4 (libx264 + aac) in TargetSize mode
    let mp4_req = CompressionRequest {
        input_path: source_mp4.clone(),
        output_dir: out_dir.clone(),
        mode: CompressionMode::TargetSize {
            target_bytes: 250_000,
        },
        container: TargetContainer::Mp4,
        video_codec: TargetVideoCodec::H264,
        audio_codec: TargetAudioCodec::Aac,
        audio_bitrate_kbps: 96,
    };
    let mp4_plan = calculate_bitrate_plan(&probe, &mp4_req, 2.0).unwrap();
    let mp4_res = start_compression_job(
        CompressionJobConfig {
            ffmpeg_path: ffmpeg.clone(),
            temp_dir: job_temp.clone(),
            request: mp4_req,
            probe: probe.clone(),
            bitrate_plan: mp4_plan,
            prefer_hardware: false,
            discovery: None,
            safety_margin_percent: 2.0,
        },
        CancellationToken::new(),
    )
    .wait()
    .await
    .expect("MP4 2-pass compression");
    assert!(mp4_res.actual_bytes > 0);
    assert!(mp4_res.reduction_percent.is_finite());
    assert_eq!(mp4_res.encoder_id, "libx264");
    assert!(!mp4_res.used_hardware_encoder);
    assert!(mp4_res.output_path.exists());

    // 2. MKV (libx265 + libopus) in ReduceByPercentage mode
    let mkv_req = CompressionRequest {
        input_path: source_mp4.clone(),
        output_dir: out_dir.clone(),
        mode: CompressionMode::ReduceByPercentage { percent: 40.0 },
        container: TargetContainer::Mkv,
        video_codec: TargetVideoCodec::H265,
        audio_codec: TargetAudioCodec::Opus,
        audio_bitrate_kbps: 64,
    };
    let mkv_plan = calculate_bitrate_plan(&probe, &mkv_req, 2.0).unwrap();
    let mkv_res = start_compression_job(
        CompressionJobConfig {
            ffmpeg_path: ffmpeg.clone(),
            temp_dir: job_temp.clone(),
            request: mkv_req,
            probe: probe.clone(),
            bitrate_plan: mkv_plan,
            prefer_hardware: false,
            discovery: None,
            safety_margin_percent: 2.0,
        },
        CancellationToken::new(),
    )
    .wait()
    .await
    .expect("MKV 2-pass libx265 compression");
    assert!(mkv_res.actual_bytes > 0);
    assert_eq!(mkv_res.encoder_id, "libx265");
    assert!(mkv_res.output_path.exists());

    // 3. WebM (libvpx-vp9 + libopus) in CustomBitrate mode
    let webm_req = CompressionRequest {
        input_path: source_mp4.clone(),
        output_dir: out_dir.clone(),
        mode: CompressionMode::CustomBitrate {
            video_bitrate_kbps: 250,
        },
        container: TargetContainer::WebM,
        video_codec: TargetVideoCodec::Vp9,
        audio_codec: TargetAudioCodec::Opus,
        audio_bitrate_kbps: 64,
    };
    let webm_plan = calculate_bitrate_plan(&probe, &webm_req, 2.0).unwrap();
    let webm_res = start_compression_job(
        CompressionJobConfig {
            ffmpeg_path: ffmpeg.clone(),
            temp_dir: job_temp.clone(),
            request: webm_req,
            probe: probe.clone(),
            bitrate_plan: webm_plan,
            prefer_hardware: false,
            discovery: None,
            safety_margin_percent: 2.0,
        },
        CancellationToken::new(),
    )
    .wait()
    .await
    .expect("WebM 2-pass libvpx-vp9 compression");
    assert!(webm_res.actual_bytes > 0);
    assert_eq!(webm_res.encoder_id, "libvpx-vp9");
    assert!(webm_res.output_path.exists());

    // Original source file must remain completely untouched
    let after_meta = std::fs::metadata(&source_mp4).unwrap();
    assert_eq!(after_meta.len(), orig_len);
    assert_eq!(after_meta.modified().unwrap(), orig_mtime);

    // No passlog directories may remain in job_temp
    let leftover_temp: Vec<_> = std::fs::read_dir(&job_temp).unwrap().collect();
    assert!(
        leftover_temp.is_empty(),
        "expected clean temp_dir, found {leftover_temp:?}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn compress_atomic_non_overwrite_and_exceeded_target_flag() {
    use universal_recorder::compression::{
        BitratePlan, CompressionJobConfig, start_compression_job,
    };

    let (ffmpeg, ffprobe) = bundled_tools();
    let root = std::env::temp_dir().join(format!(
        "ur_cmp_nonoverwrite_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let out_dir = root.join("out");
    let job_temp = root.join("temp");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::create_dir_all(&job_temp).unwrap();

    let source_mp4 = root.join("clip.mp4");
    generate_synthetic_media(
        &ffmpeg,
        &source_mp4,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
        ],
    );

    // Pre-create clip_compressed.mp4 to verify non-overwriting _2 suffix
    let existing = out_dir.join("clip_compressed.mp4");
    std::fs::write(&existing, b"existing-compressed-file").unwrap();

    let probe = probe_media(&ffprobe, &source_mp4, &CancellationToken::new())
        .await
        .expect("probe clip");

    let req = CompressionRequest {
        input_path: source_mp4.clone(),
        output_dir: out_dir.clone(),
        mode: CompressionMode::TargetSize {
            target_bytes: 12_000,
        },
        container: TargetContainer::Mp4,
        video_codec: TargetVideoCodec::H264,
        audio_codec: TargetAudioCodec::Aac,
        audio_bitrate_kbps: 64,
    };
    let plan = BitratePlan {
        mode: req.mode,
        target_bytes: Some(12_000),
        target_video_bitrate_kbps: 100,
        audio_bitrate_kbps: 64,
        estimated_output_bytes: 40_000,
        overhead_bytes: 1_000,
        crf: None,
        quality_impact_label: "Very aggressive".to_string(),
        warnings: vec![],
        is_feasible: true,
    };

    let res = start_compression_job(
        CompressionJobConfig {
            ffmpeg_path: ffmpeg,
            temp_dir: job_temp,
            request: req,
            probe,
            bitrate_plan: plan,
            prefer_hardware: false,
            discovery: None,
            safety_margin_percent: 2.0,
        },
        CancellationToken::new(),
    )
    .wait()
    .await
    .expect("compression should succeed even when exceeding tiny target");

    assert_eq!(res.output_path, out_dir.join("clip_compressed_2.mp4"));
    assert!(res.output_path.exists());
    assert_eq!(
        std::fs::read(&existing).unwrap(),
        b"existing-compressed-file"
    );
    assert!(res.exceeded_target);
    assert!(res.suggested_tighter_margin_percent.is_some());

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn compress_cancel_cleans_part_and_passlogs() {
    use universal_recorder::compression::{
        CompressionError, CompressionJobConfig, start_compression_job,
    };

    let (ffmpeg, ffprobe) = bundled_tools();
    let root = std::env::temp_dir().join(format!(
        "ur_cmp_cancel_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let out_dir = root.join("out");
    let job_temp = root.join("temp");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::create_dir_all(&job_temp).unwrap();

    let source_mp4 = root.join("cancel_src.mp4");
    generate_synthetic_media(
        &ffmpeg,
        &source_mp4,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=5:size=640x360:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=5",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "96k",
        ],
    );

    let probe = probe_media(&ffprobe, &source_mp4, &CancellationToken::new())
        .await
        .expect("probe cancel_src");

    let req = CompressionRequest {
        input_path: source_mp4,
        output_dir: out_dir.clone(),
        mode: CompressionMode::TargetSize {
            target_bytes: 400_000,
        },
        container: TargetContainer::Mkv,
        video_codec: TargetVideoCodec::H265,
        audio_codec: TargetAudioCodec::Opus,
        audio_bitrate_kbps: 64,
    };
    let plan = calculate_bitrate_plan(&probe, &req, 2.0).unwrap();

    let handle = start_compression_job(
        CompressionJobConfig {
            ffmpeg_path: ffmpeg,
            temp_dir: job_temp.clone(),
            request: req,
            probe,
            bitrate_plan: plan,
            prefer_hardware: false,
            discovery: None,
            safety_margin_percent: 2.0,
        },
        CancellationToken::new(),
    );

    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    handle.cancel();

    let res = handle.wait().await;
    assert!(
        matches!(res, Err(CompressionError::Cancelled)),
        "expected Cancelled, got {res:?}"
    );

    let leftover_out: Vec<_> = std::fs::read_dir(&out_dir).unwrap().collect();
    assert!(
        leftover_out.is_empty(),
        "expected no .part or final output after cancel, found {leftover_out:?}"
    );
    let leftover_temp: Vec<_> = std::fs::read_dir(&job_temp).unwrap().collect();
    assert!(
        leftover_temp.is_empty(),
        "expected no compress_* passlog dir after cancel, found {leftover_temp:?}"
    );

    let _ = std::fs::remove_dir_all(&root);
}
