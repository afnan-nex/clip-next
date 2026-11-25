use std::ffi::OsString;
use std::path::Path;

use crate::utils::{DiscoveryReport, EncoderStatus};

use super::{
    BitratePlan, CompressionError, CompressionMode, CompressionRequest, MediaProbeSummary,
    TargetAudioCodec, TargetContainer, TargetVideoCodec,
};

/// Discrete FFmpeg command arguments for either a 2-pass software encode or a single-pass
/// hardware/CRF encode (`CMP-03`, D-03).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompressionPasses {
    TwoPass {
        pass1_args: Vec<OsString>,
        pass2_args: Vec<OsString>,
    },
    SinglePass {
        args: Vec<OsString>,
    },
}

/// Return the canonical software encoder ID for a target video codec.
pub fn software_fallback_encoder(codec: TargetVideoCodec) -> &'static str {
    match codec {
        TargetVideoCodec::H264 => "libx264",
        TargetVideoCodec::H265 => "libx265",
        TargetVideoCodec::Vp9 => "libvpx-vp9",
        TargetVideoCodec::Av1 => "libaom-av1",
    }
}

/// Return `true` if `encoder_id` is a hardware-accelerated encoder (`nvenc`, `qsv`, `amf`).
pub fn is_hardware_encoder(encoder_id: &str) -> bool {
    encoder_id.ends_with("_nvenc") || encoder_id.ends_with("_qsv") || encoder_id.ends_with("_amf")
}

/// Validate that `video_codec` and `audio_codec` are valid for `container` (`CMP-03`, D-03).
pub fn validate_container_codecs(
    container: TargetContainer,
    video_codec: TargetVideoCodec,
    audio_codec: TargetAudioCodec,
) -> Result<(), CompressionError> {
    let valid_video = match container {
        TargetContainer::Mp4 => matches!(video_codec, TargetVideoCodec::H264 | TargetVideoCodec::H265),
        TargetContainer::Mkv => matches!(
            video_codec,
            TargetVideoCodec::H264
                | TargetVideoCodec::H265
                | TargetVideoCodec::Vp9
                | TargetVideoCodec::Av1
        ),
        TargetContainer::WebM => matches!(video_codec, TargetVideoCodec::Vp9 | TargetVideoCodec::Av1),
    };

    if !valid_video {
        return Err(CompressionError::FfmpegFailed(format!(
            "video codec {} is not supported in {} container",
            video_codec.label(),
            container.label()
        )));
    }

    let valid_audio = match container {
        TargetContainer::Mp4 => matches!(audio_codec, TargetAudioCodec::Aac),
        TargetContainer::Mkv => matches!(audio_codec, TargetAudioCodec::Aac | TargetAudioCodec::Opus),
        TargetContainer::WebM => matches!(audio_codec, TargetAudioCodec::Opus),
    };

    if !valid_audio {
        return Err(CompressionError::FfmpegFailed(format!(
            "audio codec {} is not supported in {} container",
            audio_codec.label(),
            container.label()
        )));
    }

    Ok(())
}

/// Resolve the best available FFmpeg encoder ID from `DiscoveryReport`, preferring hardware
/// encoders when `prefer_hardware` is true and falling back to the software encoder.
pub fn resolve_video_encoder(
    codec: TargetVideoCodec,
    prefer_hardware: bool,
    discovery: Option<&DiscoveryReport>,
) -> String {
    if prefer_hardware && let Some(report) = discovery {
        let hw_candidates: &[&str] = match codec {
            TargetVideoCodec::H264 => &["h264_nvenc", "h264_qsv", "h264_amf"],
            TargetVideoCodec::H265 => &["hevc_nvenc", "hevc_qsv", "hevc_amf"],
            TargetVideoCodec::Av1 => &["av1_nvenc", "av1_qsv", "av1_amf"],
            TargetVideoCodec::Vp9 => &[],
        };

        for candidate in hw_candidates {
            if report
                .encoders
                .iter()
                .any(|enc| enc.id == *candidate && enc.status == EncoderStatus::Available)
            {
                return (*candidate).to_string();
            }
        }
    }

    software_fallback_encoder(codec).to_string()
}

fn push_common_prefix(args: &mut Vec<OsString>, input_path: &Path) {
    for flag in [
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-progress",
        "pipe:1",
        "-nostats",
        "-i",
    ] {
        args.push(OsString::from(flag));
    }
    args.push(input_path.as_os_str().to_os_string());
}

fn push_audio_args(
    args: &mut Vec<OsString>,
    probe: &MediaProbeSummary,
    audio_codec: TargetAudioCodec,
    audio_bitrate_kbps: u32,
) {
    if !probe.has_audio {
        args.push(OsString::from("-an"));
        return;
    }

    let codec_id = match audio_codec {
        TargetAudioCodec::Aac => "aac",
        TargetAudioCodec::Opus => "libopus",
    };
    args.push(OsString::from("-c:a"));
    args.push(OsString::from(codec_id));
    args.push(OsString::from("-b:a"));
    args.push(OsString::from(format!("{}k", audio_bitrate_kbps.max(32))));
}

fn ffmpeg_muxer_name(container: TargetContainer) -> &'static str {
    match container {
        TargetContainer::Mp4 => "mp4",
        TargetContainer::Mkv => "matroska",
        TargetContainer::WebM => "webm",
    }
}

fn push_container_tail(
    args: &mut Vec<OsString>,
    container: TargetContainer,
    video_codec: TargetVideoCodec,
    output_path: &Path,
) {
    if container == TargetContainer::Mp4 {
        if video_codec == TargetVideoCodec::H265 {
            args.push(OsString::from("-tag:v"));
            args.push(OsString::from("hvc1"));
        }
        args.push(OsString::from("-movflags"));
        args.push(OsString::from("+faststart"));
    }

    args.push(OsString::from("-f"));
    args.push(OsString::from(ffmpeg_muxer_name(container)));
    args.push(output_path.as_os_str().to_os_string());
}

fn push_even_scale_filter_if_odd(args: &mut Vec<OsString>, probe: &MediaProbeSummary) {
    if !probe.width.is_multiple_of(2) || !probe.height.is_multiple_of(2) {
        args.push(OsString::from("-vf"));
        args.push(OsString::from("scale=trunc(iw/2)*2:trunc(ih/2)*2"));
    }
}

/// Build discrete FFmpeg 9.0.2 arguments for all 4 compression modes across MP4, MKV, and WebM
/// (`CMP-03`, D-03).
///
/// Software rate-controlled modes always use standard `-pass 1`/`-pass 2` with `-passlogfile`
/// (avoiding `-x265-params` Windows drive-letter colon collisions).
pub fn build_compression_passes(
    request: &CompressionRequest,
    probe: &MediaProbeSummary,
    bitrate_plan: &BitratePlan,
    passlog_prefix: &Path,
    part_output_path: &Path,
    encoder_id: &str,
) -> Result<CompressionPasses, CompressionError> {
    validate_container_codecs(request.container, request.video_codec, request.audio_codec)?;

    if let CompressionMode::TargetQuality { crf } = request.mode {
        let mut args = Vec::new();
        push_common_prefix(&mut args, &request.input_path);
        push_target_quality_video_args(&mut args, encoder_id, crf);
        push_even_scale_filter_if_odd(&mut args, probe);
        push_audio_args(&mut args, probe, request.audio_codec, request.audio_bitrate_kbps);
        push_container_tail(&mut args, request.container, request.video_codec, part_output_path);
        return Ok(CompressionPasses::SinglePass { args });
    }

    let v_kbps = bitrate_plan.target_video_bitrate_kbps.max(1);

    if is_hardware_encoder(encoder_id) {
        let mut args = Vec::new();
        push_common_prefix(&mut args, &request.input_path);
        push_hardware_multipass_video_args(&mut args, encoder_id, v_kbps);
        push_even_scale_filter_if_odd(&mut args, probe);
        push_audio_args(&mut args, probe, request.audio_codec, request.audio_bitrate_kbps);
        push_container_tail(&mut args, request.container, request.video_codec, part_output_path);
        return Ok(CompressionPasses::SinglePass { args });
    }

    // Software 2-pass
    let mut pass1_args = Vec::new();
    push_common_prefix(&mut pass1_args, &request.input_path);
    push_software_video_args(&mut pass1_args, encoder_id, v_kbps, false);
    push_even_scale_filter_if_odd(&mut pass1_args, probe);
    pass1_args.push(OsString::from("-pass"));
    pass1_args.push(OsString::from("1"));
    pass1_args.push(OsString::from("-passlogfile"));
    pass1_args.push(passlog_prefix.as_os_str().to_os_string());
    pass1_args.push(OsString::from("-an"));
    pass1_args.push(OsString::from("-f"));
    pass1_args.push(OsString::from("null"));
    pass1_args.push(OsString::from("NUL"));

    let mut pass2_args = Vec::new();
    push_common_prefix(&mut pass2_args, &request.input_path);
    push_software_video_args(&mut pass2_args, encoder_id, v_kbps, true);
    push_even_scale_filter_if_odd(&mut pass2_args, probe);
    pass2_args.push(OsString::from("-pass"));
    pass2_args.push(OsString::from("2"));
    pass2_args.push(OsString::from("-passlogfile"));
    pass2_args.push(passlog_prefix.as_os_str().to_os_string());
    push_audio_args(&mut pass2_args, probe, request.audio_codec, request.audio_bitrate_kbps);
    push_container_tail(&mut pass2_args, request.container, request.video_codec, part_output_path);

    Ok(CompressionPasses::TwoPass {
        pass1_args,
        pass2_args,
    })
}

fn push_software_video_args(
    args: &mut Vec<OsString>,
    encoder_id: &str,
    v_kbps: u32,
    include_rate_limits: bool,
) {
    let maxrate = ((v_kbps as f64) * 1.5).round().max(1.0) as u32;
    let bufsize = v_kbps.saturating_mul(2).max(2);

    args.push(OsString::from("-c:v"));
    args.push(OsString::from(encoder_id));
    args.push(OsString::from("-b:v"));
    args.push(OsString::from(format!("{v_kbps}k")));

    if include_rate_limits {
        args.push(OsString::from("-maxrate"));
        args.push(OsString::from(format!("{maxrate}k")));
        args.push(OsString::from("-bufsize"));
        args.push(OsString::from(format!("{bufsize}k")));
    }

    match encoder_id {
        "libx264" | "libx265" => {
            args.push(OsString::from("-preset"));
            args.push(OsString::from("medium"));
            args.push(OsString::from("-pix_fmt"));
            args.push(OsString::from("yuv420p"));
        }
        "libvpx-vp9" => {
            args.push(OsString::from("-deadline"));
            args.push(OsString::from("good"));
            args.push(OsString::from("-cpu-used"));
            args.push(OsString::from("2"));
            args.push(OsString::from("-row-mt"));
            args.push(OsString::from("1"));
            if include_rate_limits {
                args.push(OsString::from("-auto-alt-ref"));
                args.push(OsString::from("1"));
            }
        }
        "libaom-av1" => {
            args.push(OsString::from("-cpu-used"));
            args.push(OsString::from("6"));
            args.push(OsString::from("-row-mt"));
            args.push(OsString::from("1"));
        }
        _ => {
            args.push(OsString::from("-pix_fmt"));
            args.push(OsString::from("yuv420p"));
        }
    }
}

fn push_hardware_multipass_video_args(args: &mut Vec<OsString>, encoder_id: &str, v_kbps: u32) {
    let maxrate = ((v_kbps as f64) * 1.25).round().max(1.0) as u32;
    let bufsize = v_kbps.saturating_mul(2).max(2);

    args.push(OsString::from("-c:v"));
    args.push(OsString::from(encoder_id));

    if encoder_id.ends_with("_nvenc") {
        args.push(OsString::from("-rc"));
        args.push(OsString::from("vbr"));
        args.push(OsString::from("-multipass"));
        args.push(OsString::from("fullres"));
    } else if encoder_id.ends_with("_qsv") {
        args.push(OsString::from("-look_ahead"));
        args.push(OsString::from("1"));
    } else if encoder_id.ends_with("_amf") {
        args.push(OsString::from("-rc"));
        args.push(OsString::from("vbr_peak"));
    }

    args.push(OsString::from("-b:v"));
    args.push(OsString::from(format!("{v_kbps}k")));
    args.push(OsString::from("-maxrate"));
    args.push(OsString::from(format!("{maxrate}k")));
    args.push(OsString::from("-bufsize"));
    args.push(OsString::from(format!("{bufsize}k")));
    args.push(OsString::from("-pix_fmt"));
    args.push(OsString::from(if encoder_id.ends_with("_qsv") {
        "nv12"
    } else {
        "yuv420p"
    }));
}

fn push_target_quality_video_args(args: &mut Vec<OsString>, encoder_id: &str, crf: u8) {
    args.push(OsString::from("-c:v"));
    args.push(OsString::from(encoder_id));

    if encoder_id.ends_with("_nvenc") {
        args.push(OsString::from("-rc"));
        args.push(OsString::from("vbr"));
        args.push(OsString::from("-cq"));
        args.push(OsString::from(crf.to_string()));
        args.push(OsString::from("-b:v"));
        args.push(OsString::from("0"));
        args.push(OsString::from("-pix_fmt"));
        args.push(OsString::from("yuv420p"));
    } else if encoder_id.ends_with("_qsv") {
        args.push(OsString::from("-global_quality"));
        args.push(OsString::from(crf.to_string()));
        args.push(OsString::from("-pix_fmt"));
        args.push(OsString::from("nv12"));
    } else if encoder_id.ends_with("_amf") {
        args.push(OsString::from("-rc"));
        args.push(OsString::from("cqp"));
        args.push(OsString::from("-qp_i"));
        args.push(OsString::from(crf.to_string()));
        args.push(OsString::from("-qp_p"));
        args.push(OsString::from(crf.to_string()));
        args.push(OsString::from("-pix_fmt"));
        args.push(OsString::from("yuv420p"));
    } else {
        args.push(OsString::from("-crf"));
        args.push(OsString::from(crf.to_string()));
        match encoder_id {
            "libx264" | "libx265" => {
                args.push(OsString::from("-preset"));
                args.push(OsString::from("medium"));
                args.push(OsString::from("-pix_fmt"));
                args.push(OsString::from("yuv420p"));
            }
            "libvpx-vp9" => {
                args.push(OsString::from("-b:v"));
                args.push(OsString::from("0"));
                args.push(OsString::from("-deadline"));
                args.push(OsString::from("good"));
                args.push(OsString::from("-cpu-used"));
                args.push(OsString::from("2"));
                args.push(OsString::from("-row-mt"));
                args.push(OsString::from("1"));
            }
            "libaom-av1" => {
                args.push(OsString::from("-b:v"));
                args.push(OsString::from("0"));
                args.push(OsString::from("-cpu-used"));
                args.push(OsString::from("6"));
                args.push(OsString::from("-row-mt"));
                args.push(OsString::from("1"));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::utils::EncoderCapability;

    use super::*;

    fn sample_probe(has_audio: bool) -> MediaProbeSummary {
        MediaProbeSummary {
            path: PathBuf::from(r"C:\Videos\source.mp4"),
            format_name: "mp4".to_string(),
            size_bytes: 20_000_000,
            duration_secs: 60.0,
            width: 1920,
            height: 1080,
            video_codec: "h264".to_string(),
            r_frame_rate: 30.0,
            avg_frame_rate: 30.0,
            effective_fps: 30.0,
            is_vfr: false,
            has_audio,
            audio_codec: has_audio.then(|| "aac".to_string()),
            source_audio_bitrate_bps: if has_audio { 128_000 } else { 0 },
            source_video_bitrate_bps: Some(2_500_000),
        }
    }

    fn sample_plan(mode: CompressionMode, v_kbps: u32) -> BitratePlan {
        BitratePlan {
            mode,
            target_bytes: Some(10_000_000),
            target_video_bitrate_kbps: v_kbps,
            audio_bitrate_kbps: 128,
            estimated_output_bytes: 9_800_000,
            overhead_bytes: 280_000,
            crf: None,
            quality_impact_label: "Balanced".to_string(),
            warnings: vec![],
            is_feasible: true,
        }
    }

    fn args_to_strings(args: &[OsString]) -> Vec<String> {
        args.iter().map(|s| s.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn software_two_pass_avoids_x265_params_colon_bug() {
        let probe = sample_probe(true);
        let passlog = PathBuf::from(r"C:\Temp\compress_1\passlog");
        let part = PathBuf::from(r"C:\Videos\.source.part.mp4");

        for (codec, container, audio, enc) in [
            (TargetVideoCodec::H264, TargetContainer::Mp4, TargetAudioCodec::Aac, "libx264"),
            (TargetVideoCodec::H265, TargetContainer::Mp4, TargetAudioCodec::Aac, "libx265"),
            (TargetVideoCodec::Vp9, TargetContainer::WebM, TargetAudioCodec::Opus, "libvpx-vp9"),
            (TargetVideoCodec::Av1, TargetContainer::Mkv, TargetAudioCodec::Opus, "libaom-av1"),
        ] {
            let req = CompressionRequest {
                input_path: probe.path.clone(),
                output_dir: PathBuf::from(r"C:\Videos"),
                mode: CompressionMode::TargetSize {
                    target_bytes: 10_000_000,
                },
                container,
                video_codec: codec,
                audio_codec: audio,
                audio_bitrate_kbps: 128,
            };
            let plan = sample_plan(req.mode, 1200);
            let passes = build_compression_passes(&req, &probe, &plan, &passlog, &part, enc)
                .expect("build two-pass");

            let CompressionPasses::TwoPass {
                pass1_args,
                pass2_args,
            } = passes
            else {
                panic!("expected TwoPass for {enc}");
            };

            let p1 = args_to_strings(&pass1_args);
            let p2 = args_to_strings(&pass2_args);

            assert!(!p1.iter().any(|a| a.contains("x265-params")));
            assert!(!p2.iter().any(|a| a.contains("x265-params")));
            assert!(p1.windows(2).any(|w| w == ["-pass", "1"]));
            assert!(p1.windows(2).any(|w| w == ["-passlogfile", r"C:\Temp\compress_1\passlog"]));
            assert!(p1.windows(2).any(|w| w == ["-f", "null"]));
            assert_eq!(p1.last().map(String::as_str), Some("NUL"));
            assert!(p1.iter().any(|a| a == "-an"));

            assert!(p2.windows(2).any(|w| w == ["-pass", "2"]));
            assert!(p2.windows(2).any(|w| w == ["-passlogfile", r"C:\Temp\compress_1\passlog"]));
        }
    }

    #[test]
    fn hardware_multipass_and_fallback_resolution() {
        let report = DiscoveryReport {
            ffmpeg_path: PathBuf::from("bin/ffmpeg.exe"),
            ffprobe_path: PathBuf::from("bin/ffprobe.exe"),
            ffmpeg_version: Some("9.0.2".to_string()),
            ffprobe_version: Some("9.0.2".to_string()),
            encoders: vec![
                EncoderCapability {
                    id: "h264_nvenc".to_string(),
                    display_name: "NVENC".to_string(),
                    is_hardware: true,
                    codec_family: "h264".to_string(),
                    status: EncoderStatus::Available,
                    diagnostic: None,
                },
                EncoderCapability {
                    id: "hevc_qsv".to_string(),
                    display_name: "QSV".to_string(),
                    is_hardware: true,
                    codec_family: "hevc".to_string(),
                    status: EncoderStatus::Available,
                    diagnostic: None,
                },
                EncoderCapability {
                    id: "av1_amf".to_string(),
                    display_name: "AMF".to_string(),
                    is_hardware: true,
                    codec_family: "av1".to_string(),
                    status: EncoderStatus::Available,
                    diagnostic: None,
                },
            ],
            probed_at_utc: "2026-11-26T00:00:00Z".to_string(),
            fatal_error: None,
        };

        assert_eq!(
            resolve_video_encoder(TargetVideoCodec::H264, true, Some(&report)),
            "h264_nvenc"
        );
        assert_eq!(
            resolve_video_encoder(TargetVideoCodec::H264, false, Some(&report)),
            "libx264"
        );
        assert_eq!(
            resolve_video_encoder(TargetVideoCodec::H265, true, Some(&report)),
            "hevc_qsv"
        );
        assert_eq!(
            resolve_video_encoder(TargetVideoCodec::Av1, true, Some(&report)),
            "av1_amf"
        );
        assert_eq!(software_fallback_encoder(TargetVideoCodec::H265), "libx265");

        let probe = sample_probe(true);
        let passlog = PathBuf::from(r"C:\Temp\passlog");
        let part = PathBuf::from(r"C:\Videos\.out.part.mp4");
        let req = CompressionRequest {
            input_path: probe.path.clone(),
            output_dir: PathBuf::from(r"C:\Videos"),
            mode: CompressionMode::CustomBitrate {
                video_bitrate_kbps: 2000,
            },
            container: TargetContainer::Mp4,
            video_codec: TargetVideoCodec::H264,
            audio_codec: TargetAudioCodec::Aac,
            audio_bitrate_kbps: 128,
        };
        let plan = sample_plan(req.mode, 2000);

        for (enc, expected_flag) in [
            ("h264_nvenc", "-multipass"),
            ("hevc_qsv", "-look_ahead"),
            ("h264_amf", "vbr_peak"),
        ] {
            let mut req_copy = req.clone();
            if enc.starts_with("hevc") {
                req_copy.video_codec = TargetVideoCodec::H265;
            }
            let passes =
                build_compression_passes(&req_copy, &probe, &plan, &passlog, &part, enc).unwrap();
            let CompressionPasses::SinglePass { args } = passes else {
                panic!("expected SinglePass for HW {enc}");
            };
            let s = args_to_strings(&args);
            assert!(s.iter().any(|a| a == expected_flag), "{enc} missing {expected_flag}");
            assert!(s.iter().any(|a| a == "-maxrate"));
            assert!(s.iter().any(|a| a == "-bufsize"));
        }
    }

    #[test]
    fn container_audio_compatibility_and_no_audio_handling() {
        assert!(validate_container_codecs(
            TargetContainer::Mp4,
            TargetVideoCodec::Vp9,
            TargetAudioCodec::Aac
        )
        .is_err());
        assert!(validate_container_codecs(
            TargetContainer::Mp4,
            TargetVideoCodec::H264,
            TargetAudioCodec::Opus
        )
        .is_err());
        assert!(validate_container_codecs(
            TargetContainer::WebM,
            TargetVideoCodec::H264,
            TargetAudioCodec::Opus
        )
        .is_err());
        assert!(validate_container_codecs(
            TargetContainer::WebM,
            TargetVideoCodec::Vp9,
            TargetAudioCodec::Aac
        )
        .is_err());
        assert!(validate_container_codecs(
            TargetContainer::Mkv,
            TargetVideoCodec::Av1,
            TargetAudioCodec::Opus
        )
        .is_ok());

        let no_audio_probe = sample_probe(false);
        let req = CompressionRequest {
            input_path: no_audio_probe.path.clone(),
            output_dir: PathBuf::from(r"C:\Videos"),
            mode: CompressionMode::ReduceByPercentage { percent: 50.0 },
            container: TargetContainer::Mp4,
            video_codec: TargetVideoCodec::H264,
            audio_codec: TargetAudioCodec::Aac,
            audio_bitrate_kbps: 128,
        };
        let plan = sample_plan(req.mode, 1000);
        let passes = build_compression_passes(
            &req,
            &no_audio_probe,
            &plan,
            Path::new(r"C:\Temp\passlog"),
            Path::new(r"C:\Videos\.out.part.mp4"),
            "libx264",
        )
        .unwrap();
        let CompressionPasses::TwoPass { pass2_args, .. } = passes else {
            panic!("expected TwoPass");
        };
        let p2 = args_to_strings(&pass2_args);
        assert!(p2.iter().any(|a| a == "-an"));
        assert!(!p2.iter().any(|a| a == "-c:a"));
        assert!(p2.windows(2).any(|w| w == ["-movflags", "+faststart"]));
    }

    #[test]
    fn target_quality_emits_single_pass_crf_or_hw_cq() {
        let probe = sample_probe(true);
        let req = CompressionRequest {
            input_path: probe.path.clone(),
            output_dir: PathBuf::from(r"C:\Videos"),
            mode: CompressionMode::TargetQuality { crf: 23 },
            container: TargetContainer::Mp4,
            video_codec: TargetVideoCodec::H264,
            audio_codec: TargetAudioCodec::Aac,
            audio_bitrate_kbps: 128,
        };
        let plan = sample_plan(req.mode, 0);

        let sw = build_compression_passes(
            &req,
            &probe,
            &plan,
            Path::new("passlog"),
            Path::new("out.part.mp4"),
            "libx264",
        )
        .unwrap();
        let CompressionPasses::SinglePass { args: sw_args } = sw else {
            panic!("expected SinglePass for TargetQuality");
        };
        assert!(args_to_strings(&sw_args).windows(2).any(|w| w == ["-crf", "23"]));

        let hw = build_compression_passes(
            &req,
            &probe,
            &plan,
            Path::new("passlog"),
            Path::new("out.part.mp4"),
            "h264_nvenc",
        )
        .unwrap();
        let CompressionPasses::SinglePass { args: hw_args } = hw else {
            panic!("expected SinglePass for HW TargetQuality");
        };
        assert!(args_to_strings(&hw_args).windows(2).any(|w| w == ["-cq", "23"]));
    }

    #[test]
    fn odd_dimensions_emit_even_scaling_filter() {
        let mut odd_probe = sample_probe(true);
        odd_probe.width = 1281;
        odd_probe.height = 720;

        let req = CompressionRequest {
            input_path: odd_probe.path.clone(),
            output_dir: PathBuf::from(r"C:\Videos"),
            mode: CompressionMode::TargetSize {
                target_bytes: 25 * 1024 * 1024,
            },
            container: TargetContainer::Mp4,
            video_codec: TargetVideoCodec::H264,
            audio_codec: TargetAudioCodec::Aac,
            audio_bitrate_kbps: 128,
        };
        let plan = sample_plan(req.mode, 1500);

        let passes = build_compression_passes(
            &req,
            &odd_probe,
            &plan,
            Path::new("passlog"),
            Path::new("out.part.mp4"),
            "libx264",
        )
        .unwrap();
        let CompressionPasses::TwoPass {
            pass1_args,
            pass2_args,
        } = passes
        else {
            panic!("expected TwoPass");
        };
        let expected = ["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"];
        assert!(args_to_strings(&pass1_args).windows(2).any(|w| w == expected));
        assert!(args_to_strings(&pass2_args).windows(2).any(|w| w == expected));

        // Even dimensions should not emit the scale filter
        let even_probe = sample_probe(true);
        let even_passes = build_compression_passes(
            &req,
            &even_probe,
            &plan,
            Path::new("passlog"),
            Path::new("out.part.mp4"),
            "libx264",
        )
        .unwrap();
        let CompressionPasses::TwoPass {
            pass1_args: even_p1,
            pass2_args: even_p2,
        } = even_passes
        else {
            panic!("expected TwoPass");
        };
        assert!(!args_to_strings(&even_p1).iter().any(|a| a == "-vf"));
        assert!(!args_to_strings(&even_p2).iter().any(|a| a == "-vf"));
    }
}
