pub mod discovery;

pub use discovery::{
    CREATE_NO_WINDOW, PROBE_TIMEOUT, probe_binary_version, probe_startup, probe_startup_with_cancel,
};

use std::path::Path;

use crate::utils::EncoderStatus;

/// Compatibility bridge for Wave 3's `WalkingSkeletonApp` delegating to `discovery::probe_startup`.
///
/// Replaced by full `DiscoveryReport` snapshot consumption in Plan `01-06`.
pub async fn probe_startup_tracer(ffmpeg_exe: &Path, ffprobe_exe: &Path) -> (bool, String) {
    let report = probe_startup(ffmpeg_exe, ffprobe_exe).await;
    if let Some(fatal) = &report.fatal_error {
        return (false, fatal.clone());
    }

    let available_count = report
        .encoders
        .iter()
        .filter(|enc| enc.status == EncoderStatus::Available)
        .count();
    let total_count = report.encoders.len();
    let ver = report
        .ffmpeg_version
        .as_deref()
        .unwrap_or("ffmpeg (unknown version)");

    let x264_ok = report
        .encoders
        .iter()
        .any(|enc| enc.id == "libx264" && enc.status == EncoderStatus::Available);

    if x264_ok {
        (
            true,
            format!("FFmpeg ready ({ver}) — {available_count}/{total_count} encoders available"),
        )
    } else {
        (
            false,
            format!("FFmpeg ({ver}) missing libx264 — {available_count}/{total_count} encoders available"),
        )
    }
}
