use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

use universal_recorder::capture::backend::RawCaptureFrame;
use universal_recorder::recorder::{
    NamedPipeVideoWriter, QpcCfrPacer, RecordingFrameSlot, compute_target_dimensions,
    normalize_bgra_frame,
};
use universal_recorder::storage::AppPaths;
use universal_recorder::utils::ActiveBackend;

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
    let interval_hns = pacer.frame_interval_hns();
    let queue = writer.queue();
    let mut scratch = Vec::new();

    // Stream 15 synthetic BGRA frames (1 second at 15 FPS) through slot -> pacer -> pipe queue.
    for i in 0..15u64 {
        let now_hns = start_hns + i * interval_hns;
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
