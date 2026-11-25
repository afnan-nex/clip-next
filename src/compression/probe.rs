use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::compression::{CompressionError, MediaProbeSummary};

/// Win32 process creation flag suppressing console window flashes from GUI apps.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Maximum duration allowed for each `ffprobe.exe` invocation.
pub const FFPROBE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    format: Option<FfprobeFormat>,
    #[serde(default)]
    streams: Vec<FfprobeStream>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    #[serde(default)]
    format_name: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    bit_rate: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FfprobeDisposition {
    #[serde(default)]
    attached_pic: i32,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    #[serde(default)]
    codec_type: Option<String>,
    #[serde(default)]
    codec_name: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    r_frame_rate: Option<String>,
    #[serde(default)]
    avg_frame_rate: Option<String>,
    #[serde(default)]
    bit_rate: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    nb_frames: Option<String>,
    #[serde(default)]
    nb_read_packets: Option<String>,
    #[serde(default)]
    disposition: Option<FfprobeDisposition>,
    #[serde(default)]
    tags: Option<HashMap<String, String>>,
}

/// Validate a user-selected media input path before passing it to `ffprobe.exe` or `ffmpeg.exe` (`T-06-01`).
pub fn validate_media_input_path(path: &Path) -> Result<(), CompressionError> {
    if path.as_os_str().is_empty() {
        return Err(CompressionError::InvalidInputPath {
            path: path.to_path_buf(),
            reason: "path cannot be empty".to_owned(),
        });
    }

    let lossy = path.to_string_lossy();
    if lossy.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(CompressionError::InvalidInputPath {
            path: path.to_path_buf(),
            reason: "path contains NUL or ASCII control characters".to_owned(),
        });
    }

    if !path.is_file() {
        return Err(CompressionError::InvalidInputPath {
            path: path.to_path_buf(),
            reason: "path does not point to an existing file".to_owned(),
        });
    }

    Ok(())
}

/// Inspect a media file asynchronously using bundled `bin/ffprobe.exe` (`CMP-01`, D-01).
pub async fn probe_media(
    ffprobe_exe: &Path,
    input_path: &Path,
    cancel: &CancellationToken,
) -> Result<MediaProbeSummary, CompressionError> {
    validate_media_input_path(input_path)?;

    let raw_json = run_ffprobe_json(
        ffprobe_exe,
        &[
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ],
        input_path,
        cancel,
    )
    .await?;

    let file_size_fallback = std::fs::metadata(input_path).map(|m| m.len()).unwrap_or(0);
    match parse_ffprobe_json(&raw_json, input_path, file_size_fallback) {
        Ok(summary) => Ok(summary),
        Err(CompressionError::UnknownDuration { .. }) => {
            // Tier 5 fallback: count packets when all header durations are N/A or absent.
            let packet_json = run_ffprobe_json(
                ffprobe_exe,
                &[
                    "-v",
                    "quiet",
                    "-print_format",
                    "json",
                    "-count_packets",
                    "-show_entries",
                    "stream=codec_type,nb_read_packets,avg_frame_rate,r_frame_rate,disposition",
                ],
                input_path,
                cancel,
            )
            .await?;

            let packet_parsed: FfprobeOutput = serde_json::from_str(&packet_json).map_err(|e| {
                CompressionError::FfprobeFailed(format!(
                    "failed to parse ffprobe -count_packets JSON: {e}"
                ))
            })?;

            let packet_duration = packet_parsed
                .streams
                .iter()
                .find(|s| is_primary_video_stream(s))
                .and_then(|s| {
                    let packets = s
                        .nb_read_packets
                        .as_deref()
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .filter(|v| v.is_finite() && *v > 0.0)?;
                    let fps = s
                        .avg_frame_rate
                        .as_deref()
                        .and_then(parse_rational_fps)
                        .or_else(|| s.r_frame_rate.as_deref().and_then(parse_rational_fps))
                        .filter(|v| *v > 0.0)?;
                    let secs = packets / fps;
                    (secs.is_finite() && secs > 0.0).then_some(secs)
                })
                .ok_or_else(|| CompressionError::UnknownDuration {
                    path: input_path.to_path_buf(),
                })?;

            parse_ffprobe_json_with_duration_override(
                &raw_json,
                input_path,
                file_size_fallback,
                Some(packet_duration),
            )
        }
        Err(err) => Err(err),
    }
}

async fn run_ffprobe_json(
    ffprobe_exe: &Path,
    args: &[&str],
    input_path: &Path,
    cancel: &CancellationToken,
) -> Result<String, CompressionError> {
    if cancel.is_cancelled() {
        return Err(CompressionError::Cancelled);
    }

    let mut cmd = Command::new(ffprobe_exe);
    cmd.args(args)
        .arg("-i")
        .arg(input_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd.spawn().map_err(|e| {
        CompressionError::FfprobeFailed(format!(
            "failed to spawn '{}': {e}",
            ffprobe_exe.display()
        ))
    })?;

    let output = tokio::select! {
        _ = cancel.cancelled() => {
            return Err(CompressionError::Cancelled);
        }
        res = tokio::time::timeout(FFPROBE_TIMEOUT, child.wait_with_output()) => {
            match res {
                Ok(Ok(out)) => out,
                Ok(Err(e)) => {
                    return Err(CompressionError::FfprobeFailed(format!(
                        "ffprobe I/O error: {e}"
                    )));
                }
                Err(_) => {
                    return Err(CompressionError::FfprobeFailed(format!(
                        "ffprobe timed out after {}s",
                        FFPROBE_TIMEOUT.as_secs()
                    )));
                }
            }
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CompressionError::FfprobeFailed(format!(
            "ffprobe exited with {}: {}",
            output.status,
            stderr.trim()
        )));
    }

    String::from_utf8(output.stdout).map_err(|e| {
        CompressionError::FfprobeFailed(format!("ffprobe stdout was not valid UTF-8: {e}"))
    })
}

fn is_primary_video_stream(stream: &FfprobeStream) -> bool {
    stream.codec_type.as_deref() == Some("video")
        && stream.disposition.as_ref().is_none_or(|d| d.attached_pic != 1)
}

/// Parse ffprobe JSON output into a normalized `MediaProbeSummary`.
pub fn parse_ffprobe_json(
    raw_json: &str,
    input_path: &Path,
    file_size_fallback: u64,
) -> Result<MediaProbeSummary, CompressionError> {
    parse_ffprobe_json_with_duration_override(raw_json, input_path, file_size_fallback, None)
}

fn parse_ffprobe_json_with_duration_override(
    raw_json: &str,
    input_path: &Path,
    file_size_fallback: u64,
    duration_override: Option<f64>,
) -> Result<MediaProbeSummary, CompressionError> {
    let parsed: FfprobeOutput = serde_json::from_str(raw_json)
        .map_err(|e| CompressionError::FfprobeFailed(format!("invalid ffprobe JSON: {e}")))?;

    let video = parsed
        .streams
        .iter()
        .find(|s| is_primary_video_stream(s))
        .ok_or_else(|| CompressionError::NoVideoStream {
            path: input_path.to_path_buf(),
        })?;

    let audio = parsed
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("audio"));

    let format_ref = parsed.format.as_ref();

    let r_fps = video
        .r_frame_rate
        .as_deref()
        .and_then(parse_rational_fps)
        .unwrap_or(0.0);
    let avg_fps = video
        .avg_frame_rate
        .as_deref()
        .and_then(parse_rational_fps)
        .unwrap_or(0.0);

    let (effective_fps, is_vfr) = if avg_fps > 0.0 && r_fps > 0.0 {
        let divergence = (r_fps - avg_fps).abs() / avg_fps;
        (avg_fps, divergence > 0.02)
    } else if avg_fps > 0.0 {
        (avg_fps, false)
    } else if r_fps > 0.0 {
        (r_fps, false)
    } else {
        (0.0, false)
    };

    let duration_secs = duration_override
        .filter(|d| d.is_finite() && *d > 0.0)
        .or_else(|| resolve_duration_tiers_1_to_4(format_ref, video, effective_fps))
        .ok_or_else(|| CompressionError::UnknownDuration {
            path: input_path.to_path_buf(),
        })?;

    let size_bytes = format_ref
        .and_then(|f| f.size.as_deref())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&sz| sz > 0)
        .unwrap_or(file_size_fallback);

    let format_name = format_ref
        .and_then(|f| f.format_name.clone())
        .unwrap_or_else(|| "unknown".to_owned());

    let source_video_bitrate_bps = video
        .bit_rate
        .as_deref()
        .and_then(parse_positive_u64)
        .or_else(|| format_ref.and_then(|f| f.bit_rate.as_deref()).and_then(parse_positive_u64));

    let (has_audio, audio_codec, source_audio_bitrate_bps) = match audio {
        Some(a) => (
            true,
            a.codec_name.clone(),
            a.bit_rate
                .as_deref()
                .and_then(parse_positive_u64)
                .unwrap_or(0),
        ),
        None => (false, None, 0),
    };

    Ok(MediaProbeSummary {
        path: input_path.to_path_buf(),
        format_name,
        size_bytes,
        duration_secs,
        width: video.width.unwrap_or(0),
        height: video.height.unwrap_or(0),
        video_codec: video
            .codec_name
            .clone()
            .unwrap_or_else(|| "unknown".to_owned()),
        r_frame_rate: r_fps,
        avg_frame_rate: avg_fps,
        effective_fps,
        is_vfr,
        has_audio,
        audio_codec,
        source_audio_bitrate_bps,
        source_video_bitrate_bps,
    })
}

fn resolve_duration_tiers_1_to_4(
    format: Option<&FfprobeFormat>,
    video: &FfprobeStream,
    effective_fps: f64,
) -> Option<f64> {
    // Tier 1: format.duration
    if let Some(d) = format
        .and_then(|f| f.duration.as_deref())
        .and_then(parse_positive_f64)
    {
        return Some(d);
    }

    // Tier 2: primary video stream.duration
    if let Some(d) = video.duration.as_deref().and_then(parse_positive_f64) {
        return Some(d);
    }

    // Tier 3: stream.tags.DURATION / tags.duration (HH:MM:SS[.fffffffff])
    if let Some(tags) = video.tags.as_ref()
        && let Some(raw) = tags.get("DURATION").or_else(|| tags.get("duration"))
        && let Some(d) = parse_hms_duration(raw)
    {
        return Some(d);
    }

    // Tier 4: nb_frames / effective_fps
    if effective_fps > 0.0
        && let Some(frames) = video.nb_frames.as_deref().and_then(parse_positive_f64)
    {
        let secs = frames / effective_fps;
        if secs.is_finite() && secs > 0.0 {
            return Some(secs);
        }
    }

    None
}

fn parse_positive_f64(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("N/A") {
        return None;
    }
    let val = trimmed.parse::<f64>().ok()?;
    (val.is_finite() && val > 0.0).then_some(val)
}

fn parse_positive_u64(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("N/A") {
        return None;
    }
    let val = trimmed.parse::<u64>().ok()?;
    (val > 0).then_some(val)
}

fn parse_rational_fps(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("N/A") {
        return None;
    }
    if let Some((num_s, den_s)) = trimmed.split_once('/') {
        let num = num_s.trim().parse::<f64>().ok()?;
        let den = den_s.trim().parse::<f64>().ok()?;
        if !num.is_finite() || !den.is_finite() || den <= 0.0 || num <= 0.0 {
            return None;
        }
        let fps = num / den;
        (fps.is_finite() && fps > 0.0).then_some(fps)
    } else {
        parse_positive_f64(trimmed)
    }
}

fn parse_hms_duration(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("N/A") {
        return None;
    }
    let mut parts = trimmed.split(':');
    let hours = parts.next()?.trim().parse::<f64>().ok()?;
    let mins = parts.next()?.trim().parse::<f64>().ok()?;
    let secs = parts.next()?.trim().parse::<f64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let total = hours * 3600.0 + mins * 60.0 + secs;
    (total.is_finite() && total > 0.0).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_mkv_tags_duration_when_format_and_stream_duration_absent() {
        let json = r#"{
            "format": {
                "format_name": "matroska,webm",
                "duration": "N/A",
                "size": "123456"
            },
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "h264",
                    "width": 1280,
                    "height": 720,
                    "r_frame_rate": "30/1",
                    "avg_frame_rate": "30/1",
                    "tags": {
                        "DURATION": "00:00:02.500000000"
                    }
                }
            ]
        }"#;

        let summary = parse_ffprobe_json(json, Path::new("sample.mkv"), 0).unwrap();
        assert!((summary.duration_secs - 2.5).abs() < 1e-6);
        assert_eq!(summary.width, 1280);
        assert_eq!(summary.height, 720);
        assert!(!summary.is_vfr);
        assert!(!summary.has_audio);
        assert_eq!(summary.source_audio_bitrate_bps, 0);
    }

    #[test]
    fn falls_back_to_nb_frames_over_avg_fps_and_unknown_duration_triggers_tier_5() {
        let json_nb_frames = r#"{
            "format": { "format_name": "mp4", "duration": "N/A", "size": "50000" },
            "streams": [{
                "codec_type": "video",
                "codec_name": "h264",
                "width": 640,
                "height": 360,
                "r_frame_rate": "30/1",
                "avg_frame_rate": "30/1",
                "nb_frames": "90"
            }]
        }"#;

        let summary = parse_ffprobe_json(json_nb_frames, Path::new("frames.mp4"), 0).unwrap();
        assert!((summary.duration_secs - 3.0).abs() < 1e-6);

        let json_no_duration = r#"{
            "format": { "format_name": "matroska", "duration": "N/A" },
            "streams": [{
                "codec_type": "video",
                "codec_name": "vp9",
                "width": 640,
                "height": 360,
                "r_frame_rate": "0/0",
                "avg_frame_rate": "30/1"
            }]
        }"#;

        let err = parse_ffprobe_json(json_no_duration, Path::new("nodur.mkv"), 4096).unwrap_err();
        assert!(matches!(err, CompressionError::UnknownDuration { .. }));
    }

    #[test]
    fn detects_vfr_when_r_fps_and_avg_fps_diverge_over_2_percent() {
        let json = r#"{
            "format": { "format_name": "mp4", "duration": "10.0", "size": "200000" },
            "streams": [{
                "codec_type": "video",
                "codec_name": "h264",
                "width": 1920,
                "height": 1080,
                "r_frame_rate": "60/1",
                "avg_frame_rate": "47/1"
            }]
        }"#;

        let summary = parse_ffprobe_json(json, Path::new("vfr.mp4"), 0).unwrap();
        assert!(summary.is_vfr);
        assert!((summary.effective_fps - 47.0).abs() < 1e-6);
    }

    #[test]
    fn handles_missing_audio_cleanly() {
        let json = r#"{
            "format": { "format_name": "mp4", "duration": "5.0", "size": "100000" },
            "streams": [{
                "codec_type": "video",
                "codec_name": "h264",
                "width": 800,
                "height": 600,
                "r_frame_rate": "30/1",
                "avg_frame_rate": "30/1"
            }]
        }"#;

        let summary = parse_ffprobe_json(json, Path::new("silent.mp4"), 0).unwrap();
        assert!(!summary.has_audio);
        assert!(summary.audio_codec.is_none());
        assert_eq!(summary.source_audio_bitrate_bps, 0);
    }

    #[test]
    fn rejects_audio_only_with_attached_pic_cover_art() {
        let json = r#"{
            "format": { "format_name": "mp3", "duration": "180.0", "size": "4000000" },
            "streams": [
                {
                    "codec_type": "audio",
                    "codec_name": "mp3",
                    "bit_rate": "192000"
                },
                {
                    "codec_type": "video",
                    "codec_name": "mjpeg",
                    "width": 500,
                    "height": 500,
                    "disposition": { "attached_pic": 1 }
                }
            ]
        }"#;

        let err = parse_ffprobe_json(json, Path::new("song.mp3"), 0).unwrap_err();
        assert!(matches!(err, CompressionError::NoVideoStream { .. }));
    }

    #[test]
    fn validate_media_input_path_rejects_control_chars_and_missing_files() {
        let err_empty = validate_media_input_path(Path::new("")).unwrap_err();
        assert!(matches!(err_empty, CompressionError::InvalidInputPath { .. }));

        let err_ctrl = validate_media_input_path(Path::new("bad\npath.mp4")).unwrap_err();
        assert!(matches!(err_ctrl, CompressionError::InvalidInputPath { .. }));

        let err_missing =
            validate_media_input_path(&PathBuf::from("nonexistent_12345_video.mp4")).unwrap_err();
        assert!(matches!(err_missing, CompressionError::InvalidInputPath { .. }));
    }
}
