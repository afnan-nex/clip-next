pub mod bitrate;
pub mod job;
pub mod presets;
pub mod probe;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use bitrate::{calculate_bitrate_plan, container_overhead_fraction, preflight_output_disk};
pub use job::{
    CompressionJobConfig, CompressionJobHandle, CompressionProgress, start_compression_job,
    verify_compression_size,
};
pub use presets::{
    CompressionPasses, build_compression_passes, is_hardware_encoder, resolve_video_encoder,
    software_fallback_encoder, validate_container_codecs,
};
pub use probe::{probe_media, validate_media_input_path};

/// Errors produced by media inspection, bitrate planning, and compression execution.
#[derive(Debug, Error)]
pub enum CompressionError {
    #[error("invalid media input path '{}': {reason}", path.display())]
    InvalidInputPath { path: PathBuf, reason: String },

    #[error("selected file '{}' contains no video stream (audio-only inputs cannot be video-compressed)", path.display())]
    NoVideoStream { path: PathBuf },

    #[error("unable to determine media duration for '{}'", path.display())]
    UnknownDuration { path: PathBuf },

    #[error("ffprobe failed: {0}")]
    FfprobeFailed(String),

    #[error("ffmpeg failed: {0}")]
    FfmpegFailed(String),

    #[error("compression operation was cancelled")]
    Cancelled,

    #[error("infeasible target bitrate: {0}")]
    InfeasibleBitrate(String),

    #[error("compression I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Target size unit (decimal base-10 per OS file-size conventions and PRD §6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetSizeUnit {
    Mb,
    Gb,
}

impl TargetSizeUnit {
    /// Bytes per unit (`10^6` for MB, `10^9` for GB).
    pub fn multiplier_bytes(self) -> f64 {
        match self {
            Self::Mb => 1_000_000.0,
            Self::Gb => 1_000_000_000.0,
        }
    }

    /// Convert a decimal quantity into whole bytes, saturating at `u64::MAX`.
    pub fn to_bytes(self, amount: f64) -> u64 {
        if !amount.is_finite() || amount <= 0.0 {
            return 0;
        }
        let bytes = amount * self.multiplier_bytes();
        if bytes >= u64::MAX as f64 {
            u64::MAX
        } else {
            bytes.round() as u64
        }
    }

    /// Human-readable unit label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Mb => "MB",
            Self::Gb => "GB",
        }
    }
}

/// Supported compression modes (`CMP-03`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CompressionMode {
    TargetSize { target_bytes: u64 },
    TargetQuality { crf: u8 },
    ReduceByPercentage { percent: f32 },
    CustomBitrate { video_bitrate_kbps: u32 },
}

/// Supported output containers (`CMP-03`, D-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetContainer {
    Mp4,
    Mkv,
    WebM,
}

impl TargetContainer {
    /// File extension without leading dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::WebM => "webm",
        }
    }

    /// Human-readable container label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::WebM => "WebM",
        }
    }
}

/// Supported target video codecs (`CMP-03`, D-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetVideoCodec {
    H264,
    H265,
    Vp9,
    Av1,
}

impl TargetVideoCodec {
    /// Human-readable codec label.
    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265 / HEVC",
            Self::Vp9 => "VP9",
            Self::Av1 => "AV1",
        }
    }
}

/// Supported target audio codecs (`CMP-03`, D-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TargetAudioCodec {
    Aac,
    Opus,
}

impl TargetAudioCodec {
    /// Human-readable codec label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Aac => "AAC",
            Self::Opus => "Opus",
        }
    }
}

/// Normalized media metadata extracted via `bin/ffprobe.exe` (`CMP-01`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaProbeSummary {
    pub path: PathBuf,
    pub format_name: String,
    pub size_bytes: u64,
    pub duration_secs: f64,
    pub width: u32,
    pub height: u32,
    pub video_codec: String,
    pub r_frame_rate: f64,
    pub avg_frame_rate: f64,
    pub effective_fps: f64,
    pub is_vfr: bool,
    pub has_audio: bool,
    pub audio_codec: Option<String>,
    pub source_audio_bitrate_bps: u64,
    pub source_video_bitrate_bps: Option<u64>,
}

/// Input parameters for a compression bitrate plan and execution job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressionRequest {
    pub input_path: PathBuf,
    pub output_dir: PathBuf,
    pub mode: CompressionMode,
    pub container: TargetContainer,
    pub video_codec: TargetVideoCodec,
    pub audio_codec: TargetAudioCodec,
    pub audio_bitrate_kbps: u32,
}

/// Deterministic bitrate, overhead, and feasibility plan (`CMP-02`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BitratePlan {
    pub mode: CompressionMode,
    pub target_bytes: Option<u64>,
    pub target_video_bitrate_kbps: u32,
    pub audio_bitrate_kbps: u32,
    pub estimated_output_bytes: u64,
    pub overhead_bytes: u64,
    pub crf: Option<u8>,
    pub quality_impact_label: String,
    pub warnings: Vec<String>,
    pub is_feasible: bool,
}

/// Final verified result of a completed compression job (`CMP-04`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressionResult {
    pub input_path: PathBuf,
    pub output_path: PathBuf,
    pub source_bytes: u64,
    pub actual_bytes: u64,
    pub target_bytes: Option<u64>,
    pub reduction_percent: f64,
    pub exceeded_target: bool,
    pub suggested_tighter_margin_percent: Option<f32>,
    pub used_hardware_encoder: bool,
    pub encoder_id: String,
}
