use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

/// Win32 process creation flag suppressing console window flashes from GUI apps.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Timeout for each startup tracer subprocess invocation.
const TRACER_TIMEOUT: Duration = Duration::from_secs(5);

/// Execute the startup tracer probe against bundled `ffmpeg.exe` and `ffprobe.exe`.
///
/// Verifies both executables exist on disk (no `PATH` lookup), runs `-version` on both,
/// and executes a 1-frame `256x256` null `libx264` encode with `CREATE_NO_WINDOW`.
pub async fn probe_startup_tracer(ffmpeg_exe: &Path, ffprobe_exe: &Path) -> (bool, String) {
    if !ffmpeg_exe.is_file() {
        return (
            false,
            format!("Bundled ffmpeg.exe missing at {}", ffmpeg_exe.display()),
        );
    }
    if !ffprobe_exe.is_file() {
        return (
            false,
            format!("Bundled ffprobe.exe missing at {}", ffprobe_exe.display()),
        );
    }

    let ffmpeg_ver = match run_hidden_command(ffmpeg_exe, &["-version"]).await {
        Ok(stdout) => stdout
            .lines()
            .next()
            .unwrap_or("ffmpeg (unknown version)")
            .trim()
            .to_string(),
        Err(err) => return (false, format!("ffmpeg -version failed: {err}")),
    };

    if let Err(err) = run_hidden_command(ffprobe_exe, &["-version"]).await {
        return (false, format!("ffprobe -version failed: {err}"));
    }

    let probe_args = [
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
        "libx264",
        "-f",
        "null",
        "-",
    ];

    match run_hidden_command(ffmpeg_exe, &probe_args).await {
        Ok(_) => (
            true,
            format!("FFmpeg ready ({ffmpeg_ver}) — 1-frame 256x256 libx264 probe passed"),
        ),
        Err(err) => (
            false,
            format!("1-frame 256x256 libx264 probe failed: {err}"),
        ),
    }
}

async fn run_hidden_command(exe: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true);

    let output = tokio::time::timeout(TRACER_TIMEOUT, cmd.output())
        .await
        .map_err(|_| format!("timed out after {}s", TRACER_TIMEOUT.as_secs()))?
        .map_err(|err| format!("spawn error: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "exit code {:?}: {}",
            output.status.code(),
            if stderr.is_empty() {
                "no stderr"
            } else {
                &stderr
            }
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
