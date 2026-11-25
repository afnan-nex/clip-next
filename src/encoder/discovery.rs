use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::utils::{DiscoveryError, DiscoveryReport, EncoderCapability, EncoderStatus};

/// Win32 process creation flag suppressing console window flashes from GUI apps.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Maximum duration allowed for each bundled FFmpeg/FFprobe subprocess invocation.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Media kind for an encoder probe candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeMediaKind {
    Video,
    Audio,
}

/// Static descriptor for a v1 video or audio encoder probed at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeCandidate {
    pub id: &'static str,
    pub display_name: &'static str,
    pub is_hardware: bool,
    pub codec_family: &'static str,
    pub kind: ProbeMediaKind,
}

/// All 15 v1 video and audio encoder candidates (`D-01`).
pub const PROBE_CANDIDATES: [ProbeCandidate; 15] = [
    // Software video
    ProbeCandidate {
        id: "libx264",
        display_name: "H.264 (x264 Software)",
        is_hardware: false,
        codec_family: "h264",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "libx265",
        display_name: "HEVC (x265 Software)",
        is_hardware: false,
        codec_family: "hevc",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "libvpx-vp9",
        display_name: "VP9 (libvpx-vp9 Software)",
        is_hardware: false,
        codec_family: "vp9",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "libaom-av1",
        display_name: "AV1 (libaom-av1 Software)",
        is_hardware: false,
        codec_family: "av1",
        kind: ProbeMediaKind::Video,
    },
    // NVIDIA NVENC
    ProbeCandidate {
        id: "h264_nvenc",
        display_name: "H.264 (NVIDIA NVENC)",
        is_hardware: true,
        codec_family: "h264",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "hevc_nvenc",
        display_name: "HEVC (NVIDIA NVENC)",
        is_hardware: true,
        codec_family: "hevc",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "av1_nvenc",
        display_name: "AV1 (NVIDIA NVENC)",
        is_hardware: true,
        codec_family: "av1",
        kind: ProbeMediaKind::Video,
    },
    // Intel Quick Sync
    ProbeCandidate {
        id: "h264_qsv",
        display_name: "H.264 (Intel Quick Sync)",
        is_hardware: true,
        codec_family: "h264",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "hevc_qsv",
        display_name: "HEVC (Intel Quick Sync)",
        is_hardware: true,
        codec_family: "hevc",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "av1_qsv",
        display_name: "AV1 (Intel Quick Sync)",
        is_hardware: true,
        codec_family: "av1",
        kind: ProbeMediaKind::Video,
    },
    // AMD AMF
    ProbeCandidate {
        id: "h264_amf",
        display_name: "H.264 (AMD AMF)",
        is_hardware: true,
        codec_family: "h264",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "hevc_amf",
        display_name: "HEVC (AMD AMF)",
        is_hardware: true,
        codec_family: "hevc",
        kind: ProbeMediaKind::Video,
    },
    ProbeCandidate {
        id: "av1_amf",
        display_name: "AV1 (AMD AMF)",
        is_hardware: true,
        codec_family: "av1",
        kind: ProbeMediaKind::Video,
    },
    // Audio
    ProbeCandidate {
        id: "aac",
        display_name: "AAC (FFmpeg Native)",
        is_hardware: false,
        codec_family: "aac",
        kind: ProbeMediaKind::Audio,
    },
    ProbeCandidate {
        id: "libopus",
        display_name: "Opus (libopus)",
        is_hardware: false,
        codec_family: "opus",
        kind: ProbeMediaKind::Audio,
    },
];

/// Build discrete FFmpeg arguments for a 1-frame `256x256` null video encoder probe.
///
/// Uses `256x256` to satisfy QSV/NVENC/AMF minimum hardware block dimensions.
pub fn build_video_probe_args(encoder: &str) -> [&str; 14] {
    [
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:d=0.1",
        "-frames:v",
        "1",
        "-c:v",
        encoder,
        "-f",
        "null",
        "-",
    ]
}

/// Build discrete FFmpeg arguments for a short null audio encoder probe.
pub fn build_audio_probe_args(encoder: &str) -> [&str; 12] {
    [
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "anullsrc=r=48000:cl=stereo:d=0.1",
        "-c:a",
        encoder,
        "-f",
        "null",
        "-",
    ]
}

/// Extract the trimmed first line from `ffmpeg -version` or `ffprobe -version` stdout.
pub fn parse_version_line(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("unknown version")
        .to_string()
}

/// Format subprocess stderr into a concise single-line diagnostic string.
pub fn format_stderr_diagnostic(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let compact = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");

    if compact.is_empty() {
        return "exited with non-zero status (no stderr)".to_string();
    }

    const MAX_LEN: usize = 240;
    if compact.chars().count() > MAX_LEN {
        let truncated: String = compact.chars().take(MAX_LEN - 3).collect();
        format!("{truncated}...")
    } else {
        compact
    }
}

/// Execute a bundled binary directly (no shell, no `PATH` lookup) with `CREATE_NO_WINDOW` and timeout.
pub async fn run_binary_command(
    exe_path: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<std::process::Output, DiscoveryError> {
    let binary_name = exe_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("binary")
        .to_string();

    if !exe_path.is_file() {
        return Err(DiscoveryError::BinaryMissing {
            name: binary_name,
            expected: exe_path.to_path_buf(),
        });
    }

    let mut cmd = Command::new(exe_path);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW);

    let output = tokio::time::timeout(timeout, cmd.output())
        .await
        .map_err(|_| DiscoveryError::Timeout {
            binary: binary_name.clone(),
            encoder: args.join(" "),
        })?
        .map_err(|source| DiscoveryError::SpawnFailed {
            binary: binary_name,
            source,
        })?;

    Ok(output)
}

/// Execute `<exe_path> -version` and return the trimmed first line.
pub async fn probe_binary_version(
    exe_path: &Path,
    timeout: Duration,
) -> Result<String, DiscoveryError> {
    let output = run_binary_command(exe_path, &["-version"], timeout).await?;
    let binary_name = exe_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("binary")
        .to_string();

    if !output.status.success() {
        return Err(DiscoveryError::NonZeroExit {
            binary: binary_name,
            code: output.status.code(),
            stderr: format_stderr_diagnostic(&output.stderr),
        });
    }

    Ok(parse_version_line(&output.stdout))
}

async fn probe_single_candidate(
    ffmpeg_exe: &Path,
    candidate: ProbeCandidate,
) -> EncoderCapability {
    let result = match candidate.kind {
        ProbeMediaKind::Video => {
            let args = build_video_probe_args(candidate.id);
            run_binary_command(ffmpeg_exe, &args, PROBE_TIMEOUT).await
        }
        ProbeMediaKind::Audio => {
            let args = build_audio_probe_args(candidate.id);
            run_binary_command(ffmpeg_exe, &args, PROBE_TIMEOUT).await
        }
    };

    let (status, diagnostic) = match result {
        Ok(output) if output.status.success() => (EncoderStatus::Available, None),
        Ok(output) => (
            EncoderStatus::Unavailable,
            Some(format_stderr_diagnostic(&output.stderr)),
        ),
        Err(DiscoveryError::Timeout { .. }) => (
            EncoderStatus::TimedOut,
            Some(format!(
                "probe timed out after {}s",
                PROBE_TIMEOUT.as_secs()
            )),
        ),
        Err(err) => (EncoderStatus::Unavailable, Some(err.to_string())),
    };

    EncoderCapability {
        id: candidate.id.to_string(),
        display_name: candidate.display_name.to_string(),
        is_hardware: candidate.is_hardware,
        codec_family: candidate.codec_family.to_string(),
        status,
        diagnostic,
    }
}

/// Verify bundled `ffmpeg.exe` and `ffprobe.exe` and concurrently probe all 15 v1 encoders.
///
/// Never consults system `PATH`. Reports honest runtime availability based on 1-frame null encodes.
pub async fn probe_startup(ffmpeg_exe: &Path, ffprobe_exe: &Path) -> DiscoveryReport {
    let cancel = CancellationToken::new();
    probe_startup_with_cancel(ffmpeg_exe, ffprobe_exe, &cancel)
        .await
        .expect("uncancelled probe_startup_with_cancel must return Some")
}

/// Cancellable variant of [`probe_startup`] that aborts in-flight subprocesses via `kill_on_drop(true)`.
pub async fn probe_startup_with_cancel(
    ffmpeg_exe: &Path,
    ffprobe_exe: &Path,
    cancel: &CancellationToken,
) -> Option<DiscoveryReport> {
    if cancel.is_cancelled() {
        return None;
    }

    let probed_at_utc = chrono::Utc::now().to_rfc3339();

    if !ffmpeg_exe.is_file() {
        return Some(DiscoveryReport {
            ffmpeg_path: ffmpeg_exe.to_path_buf(),
            ffprobe_path: ffprobe_exe.to_path_buf(),
            ffmpeg_version: None,
            ffprobe_version: None,
            encoders: Vec::new(),
            probed_at_utc,
            fatal_error: Some(format!(
                "Bundled ffmpeg.exe missing at {}",
                ffmpeg_exe.display()
            )),
        });
    }

    if !ffprobe_exe.is_file() {
        return Some(DiscoveryReport {
            ffmpeg_path: ffmpeg_exe.to_path_buf(),
            ffprobe_path: ffprobe_exe.to_path_buf(),
            ffmpeg_version: None,
            ffprobe_version: None,
            encoders: Vec::new(),
            probed_at_utc,
            fatal_error: Some(format!(
                "Bundled ffprobe.exe missing at {}",
                ffprobe_exe.display()
            )),
        });
    }

    let ffmpeg_exe_owned = ffmpeg_exe.to_path_buf();
    let ffprobe_exe_owned = ffprobe_exe.to_path_buf();
    let (ffmpeg_ver_res, ffprobe_ver_res) = tokio::select! {
        biased;
        _ = cancel.cancelled() => return None,
        res = async {
            tokio::join!(
                probe_binary_version(&ffmpeg_exe_owned, PROBE_TIMEOUT),
                probe_binary_version(&ffprobe_exe_owned, PROBE_TIMEOUT),
            )
        } => res,
    };

    let (ffmpeg_version, ffmpeg_err) = match ffmpeg_ver_res {
        Ok(ver) => (Some(ver), None),
        Err(err) => (None, Some(format!("ffmpeg -version failed: {err}"))),
    };

    let (ffprobe_version, ffprobe_err) = match ffprobe_ver_res {
        Ok(ver) => (Some(ver), None),
        Err(err) => (None, Some(format!("ffprobe -version failed: {err}"))),
    };

    if ffmpeg_err.is_some() {
        let fatal_error = match (ffmpeg_err, ffprobe_err) {
            (Some(fe), Some(pe)) => Some(format!("{fe}; {pe}")),
            (Some(fe), None) => Some(fe),
            _ => None,
        };
        return Some(DiscoveryReport {
            ffmpeg_path: ffmpeg_exe.to_path_buf(),
            ffprobe_path: ffprobe_exe.to_path_buf(),
            ffmpeg_version,
            ffprobe_version,
            encoders: Vec::new(),
            probed_at_utc,
            fatal_error,
        });
    }

    let mut join_set = JoinSet::new();
    for (idx, candidate) in PROBE_CANDIDATES.iter().copied().enumerate() {
        let ffmpeg_path = ffmpeg_exe.to_path_buf();
        join_set.spawn(async move {
            let cap = probe_single_candidate(&ffmpeg_path, candidate).await;
            (idx, cap)
        });
    }

    let mut ordered: Vec<Option<EncoderCapability>> = vec![None; PROBE_CANDIDATES.len()];
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                join_set.abort_all();
                return None;
            }
            res = join_set.join_next() => res,
        };
        match next {
            Some(Ok((idx, cap))) => ordered[idx] = Some(cap),
            Some(Err(_)) => {}
            None => break,
        }
    }

    let encoders = PROBE_CANDIDATES
        .iter()
        .enumerate()
        .map(|(idx, candidate)| {
            ordered[idx].take().unwrap_or_else(|| EncoderCapability {
                id: candidate.id.to_string(),
                display_name: candidate.display_name.to_string(),
                is_hardware: candidate.is_hardware,
                codec_family: candidate.codec_family.to_string(),
                status: EncoderStatus::Unavailable,
                diagnostic: Some("probe task failed to complete".to_string()),
            })
        })
        .collect();

    Some(DiscoveryReport {
        ffmpeg_path: ffmpeg_exe.to_path_buf(),
        ffprobe_path: ffprobe_exe.to_path_buf(),
        ffmpeg_version,
        ffprobe_version,
        encoders,
        probed_at_utc,
        fatal_error: ffprobe_err,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_version_first_line() {
        let sample = b"\n  ffmpeg version 9.0.2-essentials_build-www.gyan.dev Copyright (c) 2000-2026  \r\nbuilt with gcc 15.2.0\r\n";
        assert_eq!(
            parse_version_line(sample),
            "ffmpeg version 9.0.2-essentials_build-www.gyan.dev Copyright (c) 2000-2026"
        );
        assert_eq!(parse_version_line(b""), "unknown version");
    }

    #[test]
    fn formats_concise_stderr_diagnostic() {
        let multi = b"  [h264_nvenc @ 0x1] Cannot load nvcuda.dll\r\n\r\n  Error initializing output stream  \n";
        assert_eq!(
            format_stderr_diagnostic(multi),
            "[h264_nvenc @ 0x1] Cannot load nvcuda.dll | Error initializing output stream"
        );
        assert_eq!(
            format_stderr_diagnostic(b"   \n  "),
            "exited with non-zero status (no stderr)"
        );

        let long = vec![b'x'; 300];
        let formatted = format_stderr_diagnostic(&long);
        assert_eq!(formatted.chars().count(), 240);
        assert!(formatted.ends_with("..."));
    }

    #[test]
    fn video_probe_args_enforce_256x256_and_single_frame() {
        let args = build_video_probe_args("h264_qsv");
        assert_eq!(args.len(), 14);
        assert!(args.contains(&"color=c=black:s=256x256:d=0.1"));
        assert!(args.windows(2).any(|w| w == ["-frames:v", "1"]));
        assert!(args.windows(2).any(|w| w == ["-c:v", "h264_qsv"]));
        assert!(args.windows(2).any(|w| w == ["-f", "null"]));

        let audio_args = build_audio_probe_args("libopus");
        assert_eq!(audio_args.len(), 12);
        assert!(audio_args.windows(2).any(|w| w == ["-c:a", "libopus"]));
    }

    #[tokio::test]
    async fn probe_startup_with_cancel_returns_none_when_cancelled() {
        let cancel = CancellationToken::new();
        cancel.cancel();

        let report = probe_startup_with_cancel(
            Path::new("nonexistent/ffmpeg.exe"),
            Path::new("nonexistent/ffprobe.exe"),
            &cancel,
        )
        .await;
        assert!(report.is_none());
    }
}
