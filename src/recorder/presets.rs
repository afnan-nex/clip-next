use std::path::Path;

use crate::capture::backend::PipePixelFormat;
use crate::recorder::pacer::{ensure_even_dimension, validate_fps};
use crate::recorder::state::QualityPreset;
use crate::utils::{AudioOutputMode, DiscoveryReport, EncoderStatus};

/// Supported output container formats (`REC-03`, D-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ContainerFormat {
    #[default]
    Mp4,
    Mkv,
}

impl ContainerFormat {
    /// File extension without leading dot.
    pub fn extension(&self) -> &'static str {
        match self {
            ContainerFormat::Mp4 => "mp4",
            ContainerFormat::Mkv => "mkv",
        }
    }

    /// FFmpeg `-f` muxer name.
    pub fn muxer_name(&self) -> &'static str {
        match self {
            ContainerFormat::Mp4 => "mp4",
            ContainerFormat::Mkv => "matroska",
        }
    }

    /// Returns `true` if the container supports `codec` in Phase 4 (`REC-03`).
    pub fn supports_codec(&self, codec: VideoCodec) -> bool {
        match self {
            ContainerFormat::Mp4 => matches!(codec, VideoCodec::H264 | VideoCodec::H265),
            ContainerFormat::Mkv => {
                matches!(codec, VideoCodec::H264 | VideoCodec::H265 | VideoCodec::Av1)
            }
        }
    }

    /// Parse container setting string, defaulting to `Mp4`.
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "mkv" | "matroska" => ContainerFormat::Mkv,
            _ => ContainerFormat::Mp4,
        }
    }
}

/// Supported video codecs for live recording (`REC-03`, D-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VideoCodec {
    #[default]
    H264,
    H265,
    Av1,
}

impl VideoCodec {
    /// Canonical `DiscoveryReport` `codec_family` string.
    pub fn codec_family(&self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264",
            VideoCodec::H265 => "hevc",
            VideoCodec::Av1 => "av1",
        }
    }

    /// Software fallback encoder ID for this codec.
    pub fn software_encoder_id(&self) -> &'static str {
        match self {
            VideoCodec::H264 => "libx264",
            VideoCodec::H265 => "libx265",
            VideoCodec::Av1 => "libaom-av1",
        }
    }

    /// Parse codec setting string, defaulting to `H264`.
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "h265" | "hevc" | "x265" => VideoCodec::H265,
            "av1" => VideoCodec::Av1,
            _ => VideoCodec::H264,
        }
    }
}

/// Supported audio codecs for live recording (`AUD-06`, `D-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AudioCodec {
    #[default]
    Aac,
    Opus,
}

impl AudioCodec {
    /// FFmpeg audio encoder identifier (`aac` or `libopus`).
    pub fn ffmpeg_encoder_id(&self) -> &'static str {
        match self {
            AudioCodec::Aac => "aac",
            AudioCodec::Opus => "libopus",
        }
    }

    /// Resolve an audio codec compatible with `container` (`Mp4` always uses `Aac`).
    pub fn resolved_for_container(&self, container: ContainerFormat) -> Self {
        match container {
            ContainerFormat::Mp4 => AudioCodec::Aac,
            ContainerFormat::Mkv => *self,
        }
    }

    /// Parse audio codec setting string, defaulting to `Aac`.
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "opus" | "libopus" => AudioCodec::Opus,
            _ => AudioCodec::Aac,
        }
    }
}

/// Validate that `(container, codec)` is a supported combination (`REC-03`).
pub fn validate_container_codec(
    container: ContainerFormat,
    codec: VideoCodec,
) -> Result<(), String> {
    if container.supports_codec(codec) {
        Ok(())
    } else {
        Err(format!(
            "Container '{}' does not support '{}' video codec; switch container to MKV or codec to H.264/H.265",
            container.extension().to_uppercase(),
            codec.codec_family().to_uppercase()
        ))
    }
}

/// Returns `true` if `encoder_id` is a hardware encoder (`*_nvenc`, `*_qsv`, `*_amf`).
pub fn is_hardware_encoder(encoder_id: &str) -> bool {
    encoder_id.ends_with("_nvenc")
        || encoder_id.ends_with("_qsv")
        || encoder_id.ends_with("_amf")
}

/// Resolve an ordered encoder fallback chain (`[preferred_hw..., software_fallback]`)
/// from `DiscoveryReport` and `settings.advanced.hardware_encoding` (`REC-03`, D-02).
pub fn resolve_encoder_chain(
    discovery: Option<&DiscoveryReport>,
    codec: VideoCodec,
    hw_pref: &str,
) -> Vec<String> {
    let sw_id = codec.software_encoder_id().to_owned();
    let pref = hw_pref.trim().to_ascii_lowercase();

    if pref == "software" {
        return vec![sw_id];
    }

    let Some(report) = discovery else {
        return vec![sw_id];
    };

    let family = codec.codec_family();
    let available_hw: Vec<&str> = report
        .encoders
        .iter()
        .filter(|enc| {
            enc.is_hardware
                && enc.status == EncoderStatus::Available
                && enc.codec_family.eq_ignore_ascii_case(family)
        })
        .map(|enc| enc.id.as_str())
        .collect();

    let mut chain = Vec::new();
    match pref.as_str() {
        "nvenc" => {
            if let Some(id) = available_hw.iter().find(|id| id.ends_with("_nvenc")) {
                chain.push((*id).to_owned());
            }
        }
        "qsv" => {
            if let Some(id) = available_hw.iter().find(|id| id.ends_with("_qsv")) {
                chain.push((*id).to_owned());
            }
        }
        "amf" => {
            if let Some(id) = available_hw.iter().find(|id| id.ends_with("_amf")) {
                chain.push((*id).to_owned());
            }
        }
        _ => {
            // "auto" or unrecognized: deterministic priority NVENC -> QSV -> AMF.
            for suffix in ["_nvenc", "_qsv", "_amf"] {
                if let Some(id) = available_hw.iter().find(|id| id.ends_with(suffix))
                    && !chain.iter().any(|existing| existing == *id)
                {
                    chain.push((*id).to_owned());
                }
            }
        }
    }

    if !chain.iter().any(|existing| existing == &sw_id) {
        chain.push(sw_id);
    }

    chain
}

/// Configuration for building discrete FFmpeg recording arguments (`T-04-05`, `T-05-06`).
#[derive(Debug, Clone)]
pub struct RecordingEncodeConfig<'a> {
    pub encoder_id: &'a str,
    pub container: ContainerFormat,
    pub codec: VideoCodec,
    pub quality_preset: QualityPreset,
    pub custom_crf: u32,
    pub custom_bitrate_kbps: Option<u32>,
    pub fps: u32,
    pub pipe_w: u32,
    pub pipe_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    pub audio_mode: AudioOutputMode,
    pub audio_codec: AudioCodec,
    pub output_path: &'a Path,
}

/// Build the output-side FFmpeg argument vector (used by `NamedPipeVideoWriter::start`,
/// which supplies the raw BGRA pipe input, optional audio pipes, and BT.709 color tags).
pub fn build_ffmpeg_output_args(cfg: &RecordingEncodeConfig<'_>) -> Result<Vec<String>, String> {
    validate_container_codec(cfg.container, cfg.codec)?;

    let fps = validate_fps(cfg.fps);
    let pipe_w = ensure_even_dimension(cfg.pipe_w);
    let pipe_h = ensure_even_dimension(cfg.pipe_h);
    let out_w = ensure_even_dimension(cfg.out_w);
    let out_h = ensure_even_dimension(cfg.out_h);

    let mut args = Vec::new();

    match cfg.audio_mode {
        AudioOutputMode::Combined => {
            args.push("-filter_complex".to_owned());
            args.push(
                "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=0:normalize=0[aout]"
                    .to_owned(),
            );
            args.push("-map".to_owned());
            args.push("0:v".to_owned());
            args.push("-map".to_owned());
            args.push("[aout]".to_owned());
        }
        AudioOutputMode::SeparateTracks => {
            args.extend([
                "-map".to_owned(),
                "0:v".to_owned(),
                "-map".to_owned(),
                "1:a".to_owned(),
                "-map".to_owned(),
                "2:a".to_owned(),
            ]);
        }
        AudioOutputMode::SystemOnly | AudioOutputMode::MicOnly => {
            args.extend([
                "-map".to_owned(),
                "0:v".to_owned(),
                "-map".to_owned(),
                "1:a".to_owned(),
            ]);
        }
        AudioOutputMode::None => {
            args.extend(["-map".to_owned(), "0:v".to_owned()]);
        }
    }

    if out_w != pipe_w || out_h != pipe_h {
        args.push("-vf".to_owned());
        args.push(format!("scale={out_w}:{out_h}:flags=lanczos"));
    }

    args.push("-c:v".to_owned());
    args.push(cfg.encoder_id.to_owned());

    append_quality_preset_args(
        &mut args,
        cfg.encoder_id,
        cfg.quality_preset,
        cfg.custom_crf,
        cfg.custom_bitrate_kbps,
    );

    args.push("-pix_fmt".to_owned());
    args.push("yuv420p".to_owned());
    args.push("-g".to_owned());
    args.push((fps * 2).to_string());

    if cfg.audio_mode != AudioOutputMode::None {
        let audio_encoder = cfg.audio_codec.resolved_for_container(cfg.container);
        args.extend([
            "-c:a".to_owned(),
            audio_encoder.ffmpeg_encoder_id().to_owned(),
            "-b:a".to_owned(),
            "192k".to_owned(),
        ]);
    }

    match cfg.container {
        ContainerFormat::Mp4 => {
            args.push("-f".to_owned());
            args.push("mp4".to_owned());
            args.push("-movflags".to_owned());
            args.push("+frag_keyframe+empty_moov+default_base_moof".to_owned());
        }
        ContainerFormat::Mkv => {
            args.push("-f".to_owned());
            args.push("matroska".to_owned());
        }
    }

    args.push(cfg.output_path.to_string_lossy().into_owned());
    Ok(args)
}

/// Build the full discrete FFmpeg recording argument list including raw named-pipe
/// input (`Bgra` or `Nv12`), BT.709 color metadata, quality preset flags, and crash-safe muxer flags.
pub fn build_ffmpeg_recording_args_with_format(
    pipe_name: &str,
    cfg: &RecordingEncodeConfig<'_>,
    pixel_format: PipePixelFormat,
) -> Result<Vec<String>, String> {
    let fps = validate_fps(cfg.fps);
    let pipe_w = ensure_even_dimension(cfg.pipe_w);
    let pipe_h = ensure_even_dimension(cfg.pipe_h);

    let mut args = vec![
        "-hide_banner".to_owned(),
        "-y".to_owned(),
        "-progress".to_owned(),
        "pipe:1".to_owned(),
        "-nostats".to_owned(),
        "-f".to_owned(),
        "rawvideo".to_owned(),
        "-pix_fmt".to_owned(),
        pixel_format.ffmpeg_pix_fmt().to_owned(),
        "-s".to_owned(),
        format!("{pipe_w}x{pipe_h}"),
        "-r".to_owned(),
        fps.to_string(),
        "-i".to_owned(),
        pipe_name.to_owned(),
        "-colorspace".to_owned(),
        "bt709".to_owned(),
        "-color_primaries".to_owned(),
        "bt709".to_owned(),
        "-color_trc".to_owned(),
        "bt709".to_owned(),
        "-color_range".to_owned(),
        "tv".to_owned(),
    ];

    let output_args = build_ffmpeg_output_args(cfg)?;
    args.extend(output_args);
    Ok(args)
}

/// Build the full discrete FFmpeg recording argument list including raw BGRA named-pipe
/// input, BT.709 color metadata, quality preset flags, and crash-safe muxer flags.
pub fn build_ffmpeg_recording_args(
    pipe_name: &str,
    cfg: &RecordingEncodeConfig<'_>,
) -> Result<Vec<String>, String> {
    build_ffmpeg_recording_args_with_format(pipe_name, cfg, PipePixelFormat::Bgra)
}

fn append_quality_preset_args(
    args: &mut Vec<String>,
    encoder_id: &str,
    preset: QualityPreset,
    custom_crf: u32,
    custom_bitrate_kbps: Option<u32>,
) {
    let crf_clamped = custom_crf.clamp(1, 51);
    let bitrate_clamped = custom_bitrate_kbps.map(|kbps| kbps.clamp(100, 500_000));

    if encoder_id.ends_with("_nvenc") {
        let (nv_preset, cq) = match preset {
            QualityPreset::VeryLow => ("p2", 32),
            QualityPreset::Low => ("p3", 28),
            QualityPreset::Balanced => ("p4", 24),
            QualityPreset::High => ("p5", 20),
            QualityPreset::VeryHigh => ("p6", 16),
            QualityPreset::Custom => ("p4", crf_clamped),
        };
        args.extend(["-preset".to_owned(), nv_preset.to_owned()]);
        if preset == QualityPreset::Custom
            && let Some(kbps) = bitrate_clamped
        {
            append_bitrate_flags(args, kbps);
        } else {
            args.extend([
                "-rc".to_owned(),
                "vbr".to_owned(),
                "-cq".to_owned(),
                cq.to_string(),
            ]);
        }
        return;
    }

    if encoder_id.ends_with("_qsv") {
        let (qsv_preset, gq) = match preset {
            QualityPreset::VeryLow => ("veryfast", 32),
            QualityPreset::Low => ("faster", 28),
            QualityPreset::Balanced => ("fast", 24),
            QualityPreset::High => ("medium", 20),
            QualityPreset::VeryHigh => ("slow", 16),
            QualityPreset::Custom => ("fast", crf_clamped),
        };
        args.extend(["-preset".to_owned(), qsv_preset.to_owned()]);
        if preset == QualityPreset::Custom
            && let Some(kbps) = bitrate_clamped
        {
            append_bitrate_flags(args, kbps);
        } else {
            args.extend(["-global_quality".to_owned(), gq.to_string()]);
        }
        return;
    }

    if encoder_id.ends_with("_amf") {
        let is_av1 = encoder_id == "av1_amf";
        let (amf_preset, qvbr) = match preset {
            QualityPreset::VeryLow => (if is_av1 { "quality" } else { "speed" }, 32),
            QualityPreset::Low => (if is_av1 { "quality" } else { "speed" }, 28),
            QualityPreset::Balanced => (if is_av1 { "quality" } else { "balanced" }, 24),
            QualityPreset::High => ("quality", 20),
            QualityPreset::VeryHigh => ("high_quality", 16),
            QualityPreset::Custom => (if is_av1 { "quality" } else { "balanced" }, crf_clamped),
        };
        args.extend(["-preset".to_owned(), amf_preset.to_owned()]);
        if preset == QualityPreset::Custom
            && let Some(kbps) = bitrate_clamped
        {
            append_bitrate_flags(args, kbps);
        } else {
            args.extend([
                "-rc".to_owned(),
                "qvbr".to_owned(),
                "-qvbr_quality_level".to_owned(),
                qvbr.to_string(),
            ]);
        }
        return;
    }

    if encoder_id == "libaom-av1" {
        let (cpu_used, crf) = match preset {
            QualityPreset::VeryLow => (8, 42),
            QualityPreset::Low => (7, 36),
            QualityPreset::Balanced => (6, 30),
            QualityPreset::High => (5, 24),
            QualityPreset::VeryHigh => (4, 20),
            QualityPreset::Custom => (6, crf_clamped),
        };
        args.extend([
            "-usage".to_owned(),
            "realtime".to_owned(),
            "-cpu-used".to_owned(),
            cpu_used.to_string(),
        ]);
        if preset == QualityPreset::Custom
            && let Some(kbps) = bitrate_clamped
        {
            append_bitrate_flags(args, kbps);
        } else {
            args.extend(["-crf".to_owned(), crf.to_string()]);
        }
        return;
    }

    if encoder_id == "libx265" {
        let (sw_preset, crf) = match preset {
            QualityPreset::VeryLow => ("veryfast", 32),
            QualityPreset::Low => ("veryfast", 28),
            QualityPreset::Balanced => ("veryfast", 24),
            QualityPreset::High => ("fast", 20),
            QualityPreset::VeryHigh => ("medium", 17),
            QualityPreset::Custom => ("veryfast", crf_clamped),
        };
        args.extend(["-preset".to_owned(), sw_preset.to_owned()]);
        if preset == QualityPreset::Custom
            && let Some(kbps) = bitrate_clamped
        {
            append_bitrate_flags(args, kbps);
        } else {
            args.extend(["-crf".to_owned(), crf.to_string()]);
        }
        return;
    }

    // Default software H.264 (`libx264`).
    let (sw_preset, crf) = match preset {
        QualityPreset::VeryLow => ("veryfast", 30),
        QualityPreset::Low => ("veryfast", 26),
        QualityPreset::Balanced => ("veryfast", 23),
        QualityPreset::High => ("fast", 19),
        QualityPreset::VeryHigh => ("medium", 16),
        QualityPreset::Custom => ("veryfast", crf_clamped),
    };
    args.extend(["-preset".to_owned(), sw_preset.to_owned()]);
    if preset == QualityPreset::Custom
        && let Some(kbps) = bitrate_clamped
    {
        append_bitrate_flags(args, kbps);
    } else {
        args.extend(["-crf".to_owned(), crf.to_string()]);
    }
}

fn append_bitrate_flags(args: &mut Vec<String>, kbps: u32) {
    let maxrate = kbps.saturating_mul(3) / 2;
    let bufsize = kbps.saturating_mul(2);
    args.extend([
        "-b:v".to_owned(),
        format!("{kbps}k"),
        "-maxrate".to_owned(),
        format!("{maxrate}k"),
        "-bufsize".to_owned(),
        format!("{bufsize}k"),
    ]);
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::utils::EncoderCapability;

    fn mock_discovery(available_ids: &[&str]) -> DiscoveryReport {
        let all_hw = [
            ("h264_nvenc", "h264"),
            ("hevc_nvenc", "hevc"),
            ("av1_nvenc", "av1"),
            ("h264_qsv", "h264"),
            ("hevc_qsv", "hevc"),
            ("av1_qsv", "av1"),
            ("h264_amf", "h264"),
            ("hevc_amf", "hevc"),
            ("av1_amf", "av1"),
        ];
        let encoders = all_hw
            .into_iter()
            .map(|(id, family)| EncoderCapability {
                id: id.to_owned(),
                display_name: id.to_owned(),
                is_hardware: true,
                codec_family: family.to_owned(),
                status: if available_ids.contains(&id) {
                    EncoderStatus::Available
                } else {
                    EncoderStatus::Unavailable
                },
                diagnostic: None,
            })
            .collect();

        DiscoveryReport {
            ffmpeg_path: PathBuf::from("ffmpeg.exe"),
            ffprobe_path: PathBuf::from("ffprobe.exe"),
            ffmpeg_version: None,
            ffprobe_version: None,
            encoders,
            probed_at_utc: String::new(),
            fatal_error: None,
        }
    }

    #[test]
    fn resolve_encoder_chain_orders_hw_and_always_appends_sw_fallback() {
        let report = mock_discovery(&["h264_qsv", "h264_nvenc", "hevc_amf", "av1_amf"]);

        assert_eq!(
            resolve_encoder_chain(Some(&report), VideoCodec::H264, "auto"),
            vec!["h264_nvenc", "h264_qsv", "libx264"]
        );
        assert_eq!(
            resolve_encoder_chain(Some(&report), VideoCodec::H264, "qsv"),
            vec!["h264_qsv", "libx264"]
        );
        assert_eq!(
            resolve_encoder_chain(Some(&report), VideoCodec::H264, "software"),
            vec!["libx264"]
        );
        assert_eq!(
            resolve_encoder_chain(Some(&report), VideoCodec::H265, "amf"),
            vec!["hevc_amf", "libx265"]
        );
        assert_eq!(
            resolve_encoder_chain(Some(&report), VideoCodec::Av1, "auto"),
            vec!["av1_amf", "libaom-av1"]
        );
        assert_eq!(
            resolve_encoder_chain(None, VideoCodec::H265, "auto"),
            vec!["libx265"]
        );
    }

    #[test]
    fn mp4_rejects_av1_while_mkv_supports_all_and_av1_amf_avoids_balanced() {
        let out = PathBuf::from("recording.part.mp4");
        let invalid = RecordingEncodeConfig {
            encoder_id: "libaom-av1",
            container: ContainerFormat::Mp4,
            codec: VideoCodec::Av1,
            quality_preset: QualityPreset::Balanced,
            custom_crf: 23,
            custom_bitrate_kbps: None,
            fps: 30,
            pipe_w: 1280,
            pipe_h: 720,
            out_w: 1280,
            out_h: 720,
            audio_mode: AudioOutputMode::None,
            audio_codec: AudioCodec::Aac,
            output_path: &out,
        };
        assert!(build_ffmpeg_recording_args(r"\\.\pipe\ur_test", &invalid).is_err());

        for preset in QualityPreset::ALL {
            let mkv_out = PathBuf::from("recording.part.mkv");
            let valid_av1_amf = RecordingEncodeConfig {
                encoder_id: "av1_amf",
                container: ContainerFormat::Mkv,
                codec: VideoCodec::Av1,
                quality_preset: preset,
                custom_crf: 25,
                custom_bitrate_kbps: None,
                fps: 60,
                pipe_w: 1280,
                pipe_h: 720,
                out_w: 1280,
                out_h: 720,
                audio_mode: AudioOutputMode::None,
                audio_codec: AudioCodec::Aac,
                output_path: &mkv_out,
            };
            let args = build_ffmpeg_recording_args(r"\\.\pipe\ur_test", &valid_av1_amf)
                .expect("MKV + av1_amf must succeed");
            let preset_idx = args
                .iter()
                .position(|a| a == "-preset")
                .expect("-preset present");
            let preset_val = &args[preset_idx + 1];
            assert!(
                preset_val == "quality" || preset_val == "high_quality",
                "av1_amf must use quality or high_quality, got {preset_val}"
            );
        }
    }

    #[test]
    fn all_six_presets_include_bt709_gop_and_crash_safe_muxer_flags() {
        let out_mp4 = PathBuf::from("out.part.mp4");
        for preset in QualityPreset::ALL {
            let cfg = RecordingEncodeConfig {
                encoder_id: "libx264",
                container: ContainerFormat::Mp4,
                codec: VideoCodec::H264,
                quality_preset: preset,
                custom_crf: 99, // clamped to 51
                custom_bitrate_kbps: None,
                fps: 30,
                pipe_w: 1920,
                pipe_h: 1080,
                out_w: 1280,
                out_h: 720,
                audio_mode: AudioOutputMode::None,
                audio_codec: AudioCodec::Aac,
                output_path: &out_mp4,
            };
            let args = build_ffmpeg_recording_args(r"\\.\pipe\ur_test", &cfg)
                .expect("MP4 libx264 args");

            assert!(args.windows(2).any(|w| w == ["-colorspace", "bt709"]));
            assert!(args.windows(2).any(|w| w == ["-color_primaries", "bt709"]));
            assert!(args.windows(2).any(|w| w == ["-color_trc", "bt709"]));
            assert!(args.windows(2).any(|w| w == ["-color_range", "tv"]));
            assert!(args.windows(2).any(|w| w == ["-g", "60"]));
            assert!(args.windows(2).any(|w| w == ["-vf", "scale=1280:720:flags=lanczos"]));
            assert!(args.windows(2).any(|w| w == ["-progress", "pipe:1"]));
            assert!(args.contains(&"-nostats".to_owned()));
            assert!(
                args.windows(2)
                    .any(|w| w == ["-movflags", "+frag_keyframe+empty_moov+default_base_moof"])
            );
            if preset == QualityPreset::Custom {
                assert!(args.windows(2).any(|w| w == ["-crf", "51"]));
            }
        }
    }

    #[test]
    fn all_five_audio_output_modes_emit_expected_mappings_and_filters() {
        let out_mkv = PathBuf::from("out.part.mkv");
        let make_cfg = |audio_mode: AudioOutputMode, audio_codec: AudioCodec| RecordingEncodeConfig {
            encoder_id: "libx264",
            container: ContainerFormat::Mkv,
            codec: VideoCodec::H264,
            quality_preset: QualityPreset::Balanced,
            custom_crf: 23,
            custom_bitrate_kbps: None,
            fps: 30,
            pipe_w: 1280,
            pipe_h: 720,
            out_w: 1280,
            out_h: 720,
            audio_mode,
            audio_codec,
            output_path: &out_mkv,
        };

        let combined = build_ffmpeg_output_args(&make_cfg(AudioOutputMode::Combined, AudioCodec::Aac))
            .expect("Combined args");
        assert!(combined.windows(2).any(|w| {
            w == [
                "-filter_complex",
                "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=0:normalize=0[aout]",
            ]
        }));
        assert!(combined.windows(2).any(|w| w == ["-map", "0:v"]));
        assert!(combined.windows(2).any(|w| w == ["-map", "[aout]"]));
        assert!(combined.windows(2).any(|w| w == ["-c:a", "aac"]));

        let separate =
            build_ffmpeg_output_args(&make_cfg(AudioOutputMode::SeparateTracks, AudioCodec::Opus))
                .expect("SeparateTracks args");
        assert!(!separate.contains(&"-filter_complex".to_owned()));
        assert!(separate.windows(2).any(|w| w == ["-map", "0:v"]));
        assert!(separate.windows(2).any(|w| w == ["-map", "1:a"]));
        assert!(separate.windows(2).any(|w| w == ["-map", "2:a"]));
        assert!(separate.windows(2).any(|w| w == ["-c:a", "libopus"]));

        for mode in [AudioOutputMode::SystemOnly, AudioOutputMode::MicOnly] {
            let single = build_ffmpeg_output_args(&make_cfg(mode, AudioCodec::Aac))
                .expect("single stream args");
            assert!(!single.contains(&"-filter_complex".to_owned()));
            assert!(single.windows(2).any(|w| w == ["-map", "0:v"]));
            assert!(single.windows(2).any(|w| w == ["-map", "1:a"]));
            assert!(!single.windows(2).any(|w| w == ["-map", "2:a"]));
        }

        let none = build_ffmpeg_output_args(&make_cfg(AudioOutputMode::None, AudioCodec::Opus))
            .expect("None args");
        assert!(none.windows(2).any(|w| w == ["-map", "0:v"]));
        assert!(!none.contains(&"-c:a".to_owned()));
        assert!(!none.contains(&"-filter_complex".to_owned()));
    }

    #[test]
    fn mp4_forces_aac_while_mkv_allows_aac_or_libopus() {
        let out_mp4 = PathBuf::from("out.part.mp4");
        let mp4_cfg = RecordingEncodeConfig {
            encoder_id: "libx264",
            container: ContainerFormat::Mp4,
            codec: VideoCodec::H264,
            quality_preset: QualityPreset::Balanced,
            custom_crf: 23,
            custom_bitrate_kbps: None,
            fps: 30,
            pipe_w: 1280,
            pipe_h: 720,
            out_w: 1280,
            out_h: 720,
            audio_mode: AudioOutputMode::Combined,
            audio_codec: AudioCodec::Opus,
            output_path: &out_mp4,
        };
        let mp4_args = build_ffmpeg_output_args(&mp4_cfg).expect("MP4 forces AAC");
        assert!(mp4_args.windows(2).any(|w| w == ["-c:a", "aac"]));
        assert!(!mp4_args.contains(&"libopus".to_owned()));
    }

    #[test]
    fn recording_args_respect_pipe_pixel_format() {
        let out_mp4 = PathBuf::from("out.part.mp4");
        let cfg = RecordingEncodeConfig {
            encoder_id: "libx264",
            container: ContainerFormat::Mp4,
            codec: VideoCodec::H264,
            quality_preset: QualityPreset::Balanced,
            custom_crf: 23,
            custom_bitrate_kbps: None,
            fps: 60,
            pipe_w: 1280,
            pipe_h: 720,
            out_w: 1280,
            out_h: 720,
            audio_mode: AudioOutputMode::None,
            audio_codec: AudioCodec::Aac,
            output_path: &out_mp4,
        };

        let nv12_args = build_ffmpeg_recording_args_with_format(
            r"\\.\pipe\ur_video_test",
            &cfg,
            PipePixelFormat::Nv12,
        )
        .expect("nv12 args");
        assert!(nv12_args.windows(2).any(|w| w == ["-pix_fmt", "nv12"]));
        assert!(!nv12_args.contains(&"-vf".to_owned()));

        let bgra_args = build_ffmpeg_recording_args_with_format(
            r"\\.\pipe\ur_video_test",
            &cfg,
            PipePixelFormat::Bgra,
        )
        .expect("bgra args");
        assert!(bgra_args.windows(2).any(|w| w == ["-pix_fmt", "bgra"]));
    }
}
