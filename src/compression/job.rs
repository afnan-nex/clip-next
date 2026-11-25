use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::recorder::recovery::{finalize_atomic_rename, next_available_path};
use crate::utils::DiscoveryReport;

use super::presets::{
    CompressionPasses, build_compression_passes, is_hardware_encoder, resolve_video_encoder,
    software_fallback_encoder,
};
use super::{BitratePlan, CompressionError, CompressionRequest, CompressionResult, MediaProbeSummary};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static NEXT_COMPRESS_SEQ: AtomicU64 = AtomicU64::new(1);

/// Live progress snapshot for an active compression job (`CMP-03`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompressionProgress {
    pub fraction: f32,
    pub current_pass: u8,
    pub total_passes: u8,
    pub stage_label: String,
    pub encoder_id: String,
    pub is_hardware: bool,
}

/// Configuration required to start an asynchronous compression job.
#[derive(Debug, Clone)]
pub struct CompressionJobConfig {
    pub ffmpeg_path: PathBuf,
    pub temp_dir: PathBuf,
    pub request: CompressionRequest,
    pub probe: MediaProbeSummary,
    pub bitrate_plan: BitratePlan,
    pub prefer_hardware: bool,
    pub discovery: Option<DiscoveryReport>,
    pub safety_margin_percent: f32,
}

/// Handle to a running asynchronous compression job (`CMP-03`, `CMP-04`).
pub struct CompressionJobHandle {
    progress: Arc<RwLock<CompressionProgress>>,
    cancel_token: CancellationToken,
    join_handle: JoinHandle<Result<CompressionResult, CompressionError>>,
}

impl CompressionJobHandle {
    /// Read the latest progress snapshot.
    pub fn progress(&self) -> CompressionProgress {
        match self.progress.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Shareable progress handle for polling from the coordinator.
    pub fn progress_handle(&self) -> Arc<RwLock<CompressionProgress>> {
        Arc::clone(&self.progress)
    }

    /// Request cancellation of the running FFmpeg job and clean up temp artifacts.
    pub fn cancel(&self) {
        self.cancel_token.cancel();
    }

    /// Return `true` if the background compression task has finished.
    pub fn is_finished(&self) -> bool {
        self.join_handle.is_finished()
    }

    /// Await the final verified compression result.
    pub async fn wait(self) -> Result<CompressionResult, CompressionError> {
        self.join_handle
            .await
            .map_err(|err| CompressionError::FfmpegFailed(format!("compression task panicked: {err}")))?
    }
}

struct JobCleanupGuard {
    job_temp_dir: PathBuf,
    part_path: PathBuf,
    finalized: bool,
}

impl Drop for JobCleanupGuard {
    fn drop(&mut self) {
        if !self.finalized && self.part_path.exists() {
            let _ = std::fs::remove_file(&self.part_path);
        }
        if self.job_temp_dir.exists() {
            let _ = std::fs::remove_dir_all(&self.job_temp_dir);
        }
    }
}

/// Start an asynchronous compression job using bundled `bin/ffmpeg.exe` (`CMP-03`, `CMP-04`).
pub fn start_compression_job(
    config: CompressionJobConfig,
    cancel_token: CancellationToken,
) -> CompressionJobHandle {
    let initial_encoder = resolve_video_encoder(
        config.request.video_codec,
        config.prefer_hardware,
        config.discovery.as_ref(),
    );
    let initial_is_hw = is_hardware_encoder(&initial_encoder);

    let progress = Arc::new(RwLock::new(CompressionProgress {
        fraction: 0.0,
        current_pass: 1,
        total_passes: if initial_is_hw { 1 } else { 2 },
        stage_label: "Preparing compression...".to_string(),
        encoder_id: initial_encoder.clone(),
        is_hardware: initial_is_hw,
    }));

    let progress_clone = Arc::clone(&progress);
    let cancel_clone = cancel_token.clone();

    let join_handle = tokio::spawn(async move {
        run_compression_job(config, initial_encoder, progress_clone, cancel_clone).await
    });

    CompressionJobHandle {
        progress,
        cancel_token,
        join_handle,
    }
}

async fn run_compression_job(
    config: CompressionJobConfig,
    initial_encoder: String,
    progress: Arc<RwLock<CompressionProgress>>,
    cancel_token: CancellationToken,
) -> Result<CompressionResult, CompressionError> {
    if cancel_token.is_cancelled() {
        return Err(CompressionError::Cancelled);
    }

    std::fs::create_dir_all(&config.request.output_dir)?;

    let ext = config.request.container.extension();
    let input_stem = config
        .request
        .input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("recording");
    let final_stem = format!("{input_stem}_compressed");
    let final_path = next_available_path(&config.request.output_dir, &final_stem, ext)?;

    let pid = std::process::id();
    let seq = NEXT_COMPRESS_SEQ.fetch_add(1, Ordering::Relaxed);
    let part_stem = format!(".{final_stem}.{pid}_{seq}.part");
    let part_path = next_available_path(&config.request.output_dir, &part_stem, ext)?;

    let job_temp_dir = config.temp_dir.join(format!("compress_{pid}_{seq}"));
    std::fs::create_dir_all(&job_temp_dir)?;
    let passlog_prefix = job_temp_dir.join("passlog");

    let mut guard = JobCleanupGuard {
        job_temp_dir: job_temp_dir.clone(),
        part_path: part_path.clone(),
        finalized: false,
    };

    let mut active_encoder = initial_encoder;
    let mut used_hardware_encoder = is_hardware_encoder(&active_encoder);

    let attempt_result = execute_encoder_attempt(
        &config,
        &passlog_prefix,
        &part_path,
        &active_encoder,
        &progress,
        &cancel_token,
    )
    .await;

    if let Err(err) = attempt_result {
        if matches!(err, CompressionError::Cancelled) || !used_hardware_encoder {
            return Err(err);
        }

        // Hardware encoder failed: remove any partial output and fall back to software 2-pass.
        if part_path.exists() {
            let _ = std::fs::remove_file(&part_path);
        }
        let sw_encoder = software_fallback_encoder(config.request.video_codec).to_string();
        tracing::warn!(
            hw_encoder = %active_encoder,
            sw_encoder = %sw_encoder,
            error = %err,
            "Hardware compression failed; falling back to software 2-pass"
        );
        active_encoder = sw_encoder;
        used_hardware_encoder = false;

        execute_encoder_attempt(
            &config,
            &passlog_prefix,
            &part_path,
            &active_encoder,
            &progress,
            &cancel_token,
        )
        .await?;
    }

    if cancel_token.is_cancelled() {
        return Err(CompressionError::Cancelled);
    }

    let actual_output_path = finalize_atomic_rename(&part_path, &final_path)?;
    guard.finalized = true;

    // Clean up passlog directory immediately after rename.
    if job_temp_dir.exists() {
        let _ = std::fs::remove_dir_all(&job_temp_dir);
    }

    let actual_bytes = std::fs::metadata(&actual_output_path)?.len();
    let result = verify_compression_size(
        config.request.input_path,
        actual_output_path,
        config.probe.size_bytes,
        actual_bytes,
        config.bitrate_plan.target_bytes,
        config.safety_margin_percent,
        used_hardware_encoder,
        active_encoder,
    );

    Ok(result)
}

async fn execute_encoder_attempt(
    config: &CompressionJobConfig,
    passlog_prefix: &Path,
    part_path: &Path,
    encoder_id: &str,
    progress: &Arc<RwLock<CompressionProgress>>,
    cancel_token: &CancellationToken,
) -> Result<(), CompressionError> {
    let passes = build_compression_passes(
        &config.request,
        &config.probe,
        &config.bitrate_plan,
        passlog_prefix,
        part_path,
        encoder_id,
    )?;

    let is_hw = is_hardware_encoder(encoder_id);
    let duration_us = (config.probe.duration_secs * 1_000_000.0).max(1.0);

    match passes {
        CompressionPasses::SinglePass { args } => {
            update_progress(progress, 0.0, 1, 1, "Compressing...", encoder_id, is_hw);
            run_ffmpeg_pass(
                &config.ffmpeg_path,
                &args,
                duration_us,
                1,
                1,
                encoder_id,
                is_hw,
                progress,
                cancel_token,
            )
            .await
        }
        CompressionPasses::TwoPass {
            pass1_args,
            pass2_args,
        } => {
            update_progress(
                progress,
                0.0,
                1,
                2,
                "Pass 1 of 2 (analyzing)...",
                encoder_id,
                is_hw,
            );
            run_ffmpeg_pass(
                &config.ffmpeg_path,
                &pass1_args,
                duration_us,
                1,
                2,
                encoder_id,
                is_hw,
                progress,
                cancel_token,
            )
            .await?;

            if cancel_token.is_cancelled() {
                return Err(CompressionError::Cancelled);
            }

            update_progress(
                progress,
                0.5,
                2,
                2,
                "Pass 2 of 2 (encoding)...",
                encoder_id,
                is_hw,
            );
            run_ffmpeg_pass(
                &config.ffmpeg_path,
                &pass2_args,
                duration_us,
                2,
                2,
                encoder_id,
                is_hw,
                progress,
                cancel_token,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_ffmpeg_pass(
    ffmpeg_path: &Path,
    args: &[OsString],
    duration_us: f64,
    current_pass: u8,
    total_passes: u8,
    encoder_id: &str,
    is_hw: bool,
    progress: &Arc<RwLock<CompressionProgress>>,
    cancel_token: &CancellationToken,
) -> Result<(), CompressionError> {
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|err| {
        CompressionError::FfmpegFailed(format!(
            "failed to spawn '{}': {err}",
            ffmpeg_path.display()
        ))
    })?;

    let stdout = child.stdout.take().ok_or_else(|| {
        CompressionError::FfmpegFailed("ffmpeg stdout pipe unavailable".to_string())
    })?;
    let mut stderr = child.stderr.take().ok_or_else(|| {
        CompressionError::FfmpegFailed("ffmpeg stderr pipe unavailable".to_string())
    })?;

    // Drain stderr concurrently so FFmpeg never blocks on a full pipe buffer.
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = stderr.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut lines = BufReader::new(stdout).lines();
    let stage_label = if total_passes == 2 {
        if current_pass == 1 {
            "Pass 1 of 2 (analyzing)...".to_string()
        } else {
            "Pass 2 of 2 (encoding)...".to_string()
        }
    } else {
        "Compressing...".to_string()
    };

    loop {
        tokio::select! {
            _ = cancel_token.cancelled() => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                stderr_task.abort();
                return Err(CompressionError::Cancelled);
            }
            line_res = lines.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        if let Some(raw_us) = line.strip_prefix("out_time_us=")
                            && let Ok(out_us) = raw_us.trim().parse::<i64>()
                        {
                            let pass_frac = ((out_us.max(0) as f64) / duration_us).clamp(0.0, 1.0) as f32;
                            let overall = map_pass_fraction(pass_frac, current_pass, total_passes);
                            update_progress(progress, overall, current_pass, total_passes, &stage_label, encoder_id, is_hw);
                        } else if line.trim() == "progress=end" {
                            let overall = map_pass_fraction(1.0, current_pass, total_passes);
                            update_progress(progress, overall, current_pass, total_passes, &stage_label, encoder_id, is_hw);
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        stderr_task.abort();
                        return Err(CompressionError::Io(err));
                    }
                }
            }
        }
    }

    let status = tokio::select! {
        _ = cancel_token.cancelled() => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            stderr_task.abort();
            return Err(CompressionError::Cancelled);
        }
        wait_res = child.wait() => wait_res?,
    };

    let stderr_text = stderr_task.await.unwrap_or_default();
    if !status.success() {
        return Err(CompressionError::FfmpegFailed(format!(
            "ffmpeg exited with status {status}: {}",
            stderr_text.trim()
        )));
    }

    Ok(())
}

fn map_pass_fraction(pass_frac: f32, current_pass: u8, total_passes: u8) -> f32 {
    let clamped = pass_frac.clamp(0.0, 1.0);
    if total_passes == 2 {
        if current_pass == 1 {
            clamped * 0.5
        } else {
            0.5 + clamped * 0.5
        }
    } else {
        clamped
    }
}

fn update_progress(
    progress: &Arc<RwLock<CompressionProgress>>,
    fraction: f32,
    current_pass: u8,
    total_passes: u8,
    stage_label: &str,
    encoder_id: &str,
    is_hardware: bool,
) {
    let mut guard = match progress.write() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    guard.fraction = fraction.clamp(0.0, 1.0);
    guard.current_pass = current_pass;
    guard.total_passes = total_passes;
    guard.stage_label = stage_label.to_string();
    guard.encoder_id = encoder_id.to_string();
    guard.is_hardware = is_hardware;
}

/// Verify final output size against target bytes and compute reduction + tighter retry margin (`CMP-04`, D-04).
#[allow(clippy::too_many_arguments)]
pub fn verify_compression_size(
    input_path: PathBuf,
    output_path: PathBuf,
    source_bytes: u64,
    actual_bytes: u64,
    target_bytes: Option<u64>,
    current_margin_percent: f32,
    used_hardware_encoder: bool,
    encoder_id: String,
) -> CompressionResult {
    let reduction_percent = if source_bytes > 0 {
        (1.0 - (actual_bytes as f64 / source_bytes as f64)) * 100.0
    } else {
        0.0
    };

    let (exceeded_target, suggested_tighter_margin_percent) = match target_bytes {
        Some(target) if target > 0 && actual_bytes > target => {
            let overshoot_percent = ((actual_bytes - target) as f64 / target as f64) * 100.0;
            let current = if current_margin_percent.is_finite() {
                current_margin_percent.max(0.0) as f64
            } else {
                2.0
            };
            let suggested = (current + overshoot_percent + 2.0).clamp(2.0, 25.0) as f32;
            (true, Some(suggested))
        }
        _ => (false, None),
    };

    CompressionResult {
        input_path,
        output_path,
        source_bytes,
        actual_bytes,
        target_bytes,
        reduction_percent,
        exceeded_target,
        suggested_tighter_margin_percent,
        used_hardware_encoder,
        encoder_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_fraction_maps_two_pass_and_single_pass() {
        assert!((map_pass_fraction(0.0, 1, 2) - 0.0).abs() < 1e-6);
        assert!((map_pass_fraction(1.0, 1, 2) - 0.5).abs() < 1e-6);
        assert!((map_pass_fraction(0.5, 2, 2) - 0.75).abs() < 1e-6);
        assert!((map_pass_fraction(1.0, 2, 2) - 1.0).abs() < 1e-6);
        assert!((map_pass_fraction(0.4, 1, 1) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn size_verification_flags_overshoot_and_suggests_tighter_margin() {
        let within = verify_compression_size(
            PathBuf::from("in.mp4"),
            PathBuf::from("in_compressed.mp4"),
            10_000_000,
            4_500_000,
            Some(5_000_000),
            2.0,
            false,
            "libx264".to_string(),
        );
        assert!(!within.exceeded_target);
        assert!(within.suggested_tighter_margin_percent.is_none());
        assert!((within.reduction_percent - 55.0).abs() < 1e-6);

        let exceeded = verify_compression_size(
            PathBuf::from("in.mp4"),
            PathBuf::from("in_compressed.mp4"),
            10_000_000,
            5_500_000,
            Some(5_000_000),
            2.0,
            false,
            "libx264".to_string(),
        );
        assert!(exceeded.exceeded_target);
        let suggested = exceeded.suggested_tighter_margin_percent.expect("suggested margin");
        // 2.0 + 10.0 + 2.0 = 14.0
        assert!((suggested - 14.0).abs() < 1e-4);
    }
}
