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
