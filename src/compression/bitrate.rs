use std::path::Path;

use crate::compression::{
    BitratePlan, CompressionError, CompressionMode, CompressionRequest, MediaProbeSummary,
    TargetContainer,
};
use crate::storage;
use crate::utils::{DiskCheckStatus, StorageError};

/// Minimum usable video bitrate floor (150 kbps) before warning the user.
pub const MIN_USABLE_VIDEO_BITRATE_KBPS: u32 = 150;

/// Container-specific muxing overhead fraction (`CMP-02`, D-02).
pub fn container_overhead_fraction(container: TargetContainer) -> f64 {
    match container {
        TargetContainer::Mp4 => 0.008,
        TargetContainer::Mkv => 0.006,
        TargetContainer::WebM => 0.010,
    }
}

/// Compute a deterministic `BitratePlan` using `V = 8(S - O)/T - A` (`CMP-02`, D-02).
pub fn calculate_bitrate_plan(
    probe: &MediaProbeSummary,
    request: &CompressionRequest,
    safety_margin_percent: f32,
) -> Result<BitratePlan, CompressionError> {
    if !probe.duration_secs.is_finite() || probe.duration_secs <= 0.0 {
        return Err(CompressionError::UnknownDuration {
            path: probe.path.clone(),
        });
    }

    let clamped_margin_pct = if safety_margin_percent.is_finite() {
        f64::from(safety_margin_percent).clamp(0.0, 25.0)
    } else {
        2.0
    };
    let container_frac = container_overhead_fraction(request.container);
    let safety_frac = clamped_margin_pct / 100.0;
    let total_overhead_frac = (container_frac + safety_frac).clamp(0.0, 0.40);

    let effective_audio_kbps = if probe.has_audio {
        request.audio_bitrate_kbps.clamp(32, 512)
    } else {
        0
    };
    let audio_bps = f64::from(effective_audio_kbps) * 1000.0;
    let duration_secs = probe.duration_secs;

    let mut warnings = Vec::new();
    if probe.is_vfr {
        warnings.push(format!(
            "Variable frame rate detected (r_fps={:.2}, avg_fps={:.2}); using avg_fps for bitrate budgeting.",
            probe.r_frame_rate, probe.avg_frame_rate
        ));
    }

    match request.mode {
        CompressionMode::TargetSize { target_bytes } => {
            if target_bytes == 0 {
                return Err(CompressionError::InfeasibleBitrate(
                    "target size must be greater than 0 bytes".to_owned(),
                ));
            }
            if probe.size_bytes > 0 && target_bytes >= probe.size_bytes {
                warnings.push(
                    "Target size is already >= original file size; compression may not reduce size."
                        .to_owned(),
                );
            }
            plan_from_target_bytes(
                request.mode,
                target_bytes,
                total_overhead_frac,
                duration_secs,
                effective_audio_kbps,
                audio_bps,
                warnings,
            )
        }
        CompressionMode::ReduceByPercentage { percent } => {
            let clamped_pct = if percent.is_finite() {
                f64::from(percent).clamp(1.0, 95.0)
            } else {
                50.0
            };
            let target_bytes = ((probe.size_bytes as f64) * (1.0 - clamped_pct / 100.0))
                .max(1.0)
                .round() as u64;
            plan_from_target_bytes(
                CompressionMode::ReduceByPercentage {
                    percent: clamped_pct as f32,
                },
                target_bytes,
                total_overhead_frac,
                duration_secs,
                effective_audio_kbps,
                audio_bps,
                warnings,
            )
        }
        CompressionMode::CustomBitrate { video_bitrate_kbps } => {
            let clamped_v_kbps = video_bitrate_kbps.clamp(100, 100_000);
            let v_bps = f64::from(clamped_v_kbps) * 1000.0;
            let raw_payload_bytes = (v_bps + audio_bps) * duration_secs / 8.0;
            let denom = (1.0 - container_frac).max(0.5);
            let estimated_output_bytes = (raw_payload_bytes / denom).round().max(0.0) as u64;
            let overhead_bytes = estimated_output_bytes.saturating_sub(raw_payload_bytes.round() as u64);

            if clamped_v_kbps < MIN_USABLE_VIDEO_BITRATE_KBPS {
                warnings.push(format!(
                    "Custom video bitrate ({clamped_v_kbps} kbps) is below {MIN_USABLE_VIDEO_BITRATE_KBPS} kbps; expect visible compression artifacts."
                ));
            }

            Ok(BitratePlan {
                mode: CompressionMode::CustomBitrate {
                    video_bitrate_kbps: clamped_v_kbps,
                },
                target_bytes: None,
                target_video_bitrate_kbps: clamped_v_kbps,
                audio_bitrate_kbps: effective_audio_kbps,
                estimated_output_bytes,
                overhead_bytes,
                crf: None,
                quality_impact_label: quality_label_for_kbps(clamped_v_kbps),
                warnings,
                is_feasible: true,
            })
        }
        CompressionMode::TargetQuality { crf } => {
            let clamped_crf = crf.clamp(0, 51);
            let quality_label = match clamped_crf {
                0..=17 => "Near-lossless quality (larger file)".to_owned(),
                18..=23 => "High quality (balanced size)".to_owned(),
                24..=29 => "Medium quality (smaller file)".to_owned(),
                _ => "Aggressive compression (lower visual fidelity)".to_owned(),
            };

            Ok(BitratePlan {
                mode: CompressionMode::TargetQuality { crf: clamped_crf },
                target_bytes: None,
                target_video_bitrate_kbps: 0,
                audio_bitrate_kbps: effective_audio_kbps,
                estimated_output_bytes: 0,
                overhead_bytes: 0,
                crf: Some(clamped_crf),
                quality_impact_label: quality_label,
                warnings,
                is_feasible: true,
            })
        }
    }
}

fn plan_from_target_bytes(
    mode: CompressionMode,
    target_bytes: u64,
    total_overhead_frac: f64,
    duration_secs: f64,
    effective_audio_kbps: u32,
    audio_bps: f64,
    mut warnings: Vec<String>,
) -> Result<BitratePlan, CompressionError> {
    let target_f = target_bytes as f64;
    let overhead_bytes_f = target_f * total_overhead_frac;
    let overhead_bytes = overhead_bytes_f.round().max(0.0) as u64;
    let video_bps = (8.0 * (target_f - overhead_bytes_f) / duration_secs) - audio_bps;

    if !video_bps.is_finite() || video_bps <= 0.0 {
        warnings.push(
            "Target size is too small for this duration and audio bitrate (video bitrate <= 0 kbps). Increase target size, lower audio bitrate, or switch codec."
                .to_owned(),
        );
        return Ok(BitratePlan {
            mode,
            target_bytes: Some(target_bytes),
            target_video_bitrate_kbps: 0,
            audio_bitrate_kbps: effective_audio_kbps,
            estimated_output_bytes: target_bytes,
            overhead_bytes,
            crf: None,
            quality_impact_label: "Infeasible (increase target size or lower audio bitrate)"
                .to_owned(),
            warnings,
            is_feasible: false,
        });
    }

    let video_kbps = (video_bps / 1000.0).floor().max(1.0) as u32;
    if video_kbps < MIN_USABLE_VIDEO_BITRATE_KBPS {
        warnings.push(format!(
            "Target video bitrate ({video_kbps} kbps) is below {MIN_USABLE_VIDEO_BITRATE_KBPS} kbps; expect heavy compression artifacts."
        ));
    }

    let estimated_payload_bytes =
        ((f64::from(video_kbps) * 1000.0 + audio_bps) * duration_secs) / 8.0;
    let estimated_output_bytes = (estimated_payload_bytes + overhead_bytes_f)
        .round()
        .max(0.0) as u64;

    Ok(BitratePlan {
        mode,
        target_bytes: Some(target_bytes),
        target_video_bitrate_kbps: video_kbps,
        audio_bitrate_kbps: effective_audio_kbps,
        estimated_output_bytes: estimated_output_bytes.min(target_bytes),
        overhead_bytes,
        crf: None,
        quality_impact_label: quality_label_for_kbps(video_kbps),
        warnings,
        is_feasible: true,
    })
}

fn quality_label_for_kbps(video_kbps: u32) -> String {
    match video_kbps {
        0..=149 => "Very low bitrate (severe quality loss)".to_owned(),
        150..=799 => "Low bitrate (noticeable compression)".to_owned(),
        800..=2499 => "Balanced bitrate (good clarity)".to_owned(),
        _ => "High bitrate (sharp quality)".to_owned(),
    }
}

/// Validate output directory writability and free disk space via Win32 `GetDiskFreeSpaceExW` (`CMP-02`).
pub fn preflight_output_disk(
    output_dir: &Path,
    required_bytes: u64,
) -> Result<DiskCheckStatus, StorageError> {
    let with_headroom = required_bytes.saturating_add(64 * 1024 * 1024);
    storage::validate_output_directory(output_dir, with_headroom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compression::{TargetAudioCodec, TargetSizeUnit, TargetVideoCodec};
    use std::path::PathBuf;

    fn sample_probe(has_audio: bool, size_bytes: u64, duration_secs: f64) -> MediaProbeSummary {
        MediaProbeSummary {
            path: PathBuf::from("input.mp4"),
            format_name: "mp4".to_owned(),
            size_bytes,
            duration_secs,
            width: 1920,
            height: 1080,
            video_codec: "h264".to_owned(),
            r_frame_rate: 30.0,
            avg_frame_rate: 30.0,
            effective_fps: 30.0,
            is_vfr: false,
            has_audio,
            audio_codec: has_audio.then(|| "aac".to_owned()),
            source_audio_bitrate_bps: if has_audio { 128_000 } else { 0 },
            source_video_bitrate_bps: Some(8_000_000),
        }
    }

    fn base_request(mode: CompressionMode, container: TargetContainer) -> CompressionRequest {
        CompressionRequest {
            input_path: PathBuf::from("input.mp4"),
            output_dir: std::env::temp_dir(),
            mode,
            container,
            video_codec: TargetVideoCodec::H264,
            audio_codec: TargetAudioCodec::Aac,
            audio_bitrate_kbps: 128,
        }
    }

    #[test]
    fn target_size_computes_overhead_budgeted_bitrate_across_containers() {
        let probe = sample_probe(true, 500_000_000, 100.0);
        let target_bytes = TargetSizeUnit::Mb.to_bytes(50.0); // 50_000_000 bytes
        assert_eq!(target_bytes, 50_000_000);
        assert_eq!(TargetSizeUnit::Gb.to_bytes(1.0), 1_000_000_000);

        // MP4: 0.8% + 2.0% = 2.8% overhead -> O = 1_400_000, V = 8*(48_600_000)/100 - 128_000 = 3_760_000 bps = 3760 kbps
        let mp4_plan = calculate_bitrate_plan(
            &probe,
            &base_request(CompressionMode::TargetSize { target_bytes }, TargetContainer::Mp4),
            2.0,
        )
        .unwrap();
        assert!(mp4_plan.is_feasible);
        assert_eq!(mp4_plan.target_video_bitrate_kbps, 3760);
        assert_eq!(mp4_plan.overhead_bytes, 1_400_000);
        assert!(mp4_plan.estimated_output_bytes <= target_bytes);

        // MKV (0.6%) gives slightly higher video bitrate than WebM (1.0%)
        let mkv_plan = calculate_bitrate_plan(
            &probe,
            &base_request(CompressionMode::TargetSize { target_bytes }, TargetContainer::Mkv),
            2.0,
        )
        .unwrap();
        let webm_plan = calculate_bitrate_plan(
            &probe,
            &base_request(CompressionMode::TargetSize { target_bytes }, TargetContainer::WebM),
            2.0,
        )
        .unwrap();
        assert!(mkv_plan.target_video_bitrate_kbps > mp4_plan.target_video_bitrate_kbps);
        assert!(mp4_plan.target_video_bitrate_kbps > webm_plan.target_video_bitrate_kbps);
    }

    #[test]
    fn reduce_by_percentage_derives_target_bytes_and_forces_zero_audio_when_absent() {
        let probe = sample_probe(false, 100_000_000, 100.0);
        let req = base_request(
            CompressionMode::ReduceByPercentage { percent: 50.0 },
            TargetContainer::Mp4,
        );
        let plan = calculate_bitrate_plan(&probe, &req, 2.0).unwrap();
        assert!(plan.is_feasible);
        assert_eq!(plan.target_bytes, Some(50_000_000));
        assert_eq!(plan.audio_bitrate_kbps, 0);
        // O = 50_000_000 * 0.028 = 1_400_000, V = 8*(48_600_000)/100 = 3888 kbps
        assert_eq!(plan.target_video_bitrate_kbps, 3888);
    }

    #[test]
    fn custom_bitrate_estimates_output_size_with_container_overhead() {
        let probe = sample_probe(true, 200_000_000, 80.0);
        let req = base_request(
            CompressionMode::CustomBitrate {
                video_bitrate_kbps: 2000,
            },
            TargetContainer::Mp4,
        );
        let plan = calculate_bitrate_plan(&probe, &req, 2.0).unwrap();
        assert!(plan.is_feasible);
        assert_eq!(plan.target_bytes, None);
        assert_eq!(plan.target_video_bitrate_kbps, 2000);
        // Raw = (2_000_000 + 128_000) * 80 / 8 = 21_280_000; / (1 - 0.008) = 21_451_613
        assert!(plan.estimated_output_bytes >= 21_450_000 && plan.estimated_output_bytes <= 21_455_000);
    }

    #[test]
    fn target_quality_produces_valid_plan_with_qualitative_label() {
        let probe = sample_probe(true, 100_000_000, 60.0);
        let req = base_request(CompressionMode::TargetQuality { crf: 22 }, TargetContainer::Mkv);
        let plan = calculate_bitrate_plan(&probe, &req, 2.0).unwrap();
        assert!(plan.is_feasible);
        assert_eq!(plan.crf, Some(22));
        assert_eq!(plan.target_bytes, None);
        assert!(plan.quality_impact_label.contains("High quality"));
    }

    #[test]
    fn feasibility_warnings_and_disk_preflight_work() {
        // 1. Low bitrate warning (< 150 kbps) but still feasible
        let probe = sample_probe(true, 100_000_000, 100.0);
        let low_req = base_request(
            CompressionMode::TargetSize {
                target_bytes: 3_000_000,
            },
            TargetContainer::Mp4,
        );
        let low_plan = calculate_bitrate_plan(&probe, &low_req, 2.0).unwrap();
        assert!(low_plan.is_feasible);
        assert!(low_plan.target_video_bitrate_kbps < MIN_USABLE_VIDEO_BITRATE_KBPS);
        assert!(low_plan.warnings.iter().any(|w| w.contains("150 kbps")));

        // 2. Infeasible (V <= 0)
        let tiny_req = base_request(
            CompressionMode::TargetSize {
                target_bytes: 500_000,
            },
            TargetContainer::Mp4,
        );
        let tiny_plan = calculate_bitrate_plan(&probe, &tiny_req, 2.0).unwrap();
        assert!(!tiny_plan.is_feasible);
        assert_eq!(tiny_plan.target_video_bitrate_kbps, 0);

        // 3. Target >= source size warning
        let larger_req = base_request(
            CompressionMode::TargetSize {
                target_bytes: 150_000_000,
            },
            TargetContainer::Mp4,
        );
        let larger_plan = calculate_bitrate_plan(&probe, &larger_req, 2.0).unwrap();
        assert!(larger_plan.warnings.iter().any(|w| w.contains("already >= original")));

        // 4. Disk preflight via GetDiskFreeSpaceExW
        let temp_dir = std::env::temp_dir().join(format!("ur_disk_preflight_{}", std::process::id()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let disk_ok = preflight_output_disk(&temp_dir, 1_000_000).unwrap();
        assert!(disk_ok.writable);
        assert!(disk_ok.sufficient);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
