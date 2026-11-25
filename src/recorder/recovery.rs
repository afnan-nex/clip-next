use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::Local;
use tokio::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RECOVERY_TIMEOUT: Duration = Duration::from_secs(30);

static NEXT_PART_SEQ: AtomicU64 = AtomicU64::new(1);

/// Non-overwriting temporary `.part.<ext>` and final output paths (`REC-04`, D-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingFilePaths {
    pub part_path: PathBuf,
    pub final_path: PathBuf,
}

/// Outcome of attempting crash recovery on a `.part.<ext>` recording (`REC-04`, D-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Recovered(PathBuf),
    PreservedPartial(PathBuf, String),
}

/// Allocate unique non-overwriting `Recording_YYYY-MM-DD_HH-MM-SS[_N].<ext>` and
/// sibling `.Recording_YYYY-MM-DD_HH-MM-SS.<pid>.part.<ext>` paths (`T-04-04`).
pub fn allocate_unique_recording_paths(
    output_dir: &Path,
    ext: &str,
) -> std::io::Result<RecordingFilePaths> {
    let stem = Local::now().format("Recording_%Y-%m-%d_%H-%M-%S").to_string();
    allocate_unique_recording_paths_with_stem(output_dir, &stem, ext)
}

/// Deterministic helper for allocating unique recording paths from a given filename stem.
pub fn allocate_unique_recording_paths_with_stem(
    output_dir: &Path,
    stem: &str,
    ext: &str,
) -> std::io::Result<RecordingFilePaths> {
    std::fs::create_dir_all(output_dir)?;
    let clean_ext = ext.trim_start_matches('.');
    let final_path = next_available_path(output_dir, stem, clean_ext);

    let pid = std::process::id();
    let seq = NEXT_PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let part_stem = format!(".{stem}.{pid}_{seq}.part");
    let part_path = next_available_path(output_dir, &part_stem, clean_ext);

    Ok(RecordingFilePaths {
        part_path,
        final_path,
    })
}

fn next_available_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let candidate = dir.join(format!("{stem}.{ext}"));
    if !candidate.exists() {
        return candidate;
    }

    let mut suffix = 2u32;
    loop {
        let numbered = dir.join(format!("{stem}_{suffix}.{ext}"));
        if !numbered.exists() {
            return numbered;
        }
        suffix = suffix.saturating_add(1);
    }
}

/// Atomically rename `part_path` to `final_path`, allocating a fresh `_N` suffix if
/// `final_path` was created concurrently so existing recordings are never overwritten (`T-04-04`).
pub fn finalize_atomic_rename(part_path: &Path, final_path: &Path) -> std::io::Result<PathBuf> {
    let parent = final_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let ext = final_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4");
    let stem = final_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Recording");

    let target = if final_path.exists() {
        next_available_path(parent, stem, ext)
    } else {
        final_path.to_path_buf()
    };

    std::fs::rename(part_path, &target)?;
    Ok(target)
}

/// Attempt MKV/fragmented-MP4 remux recovery (`ffmpeg -err_detect ignore_err -i <part> -c copy <out>`).
/// Always preserves `part_path` on disk if remuxing fails (`REC-04`, D-04).
pub async fn recover_partial_recording(
    ffmpeg_exe: &Path,
    part_path: &Path,
    output_dir: &Path,
    ext: &str,
) -> RecoveryOutcome {
    let meta = match std::fs::metadata(part_path) {
        Ok(m) => m,
        Err(err) => {
            let msg = format!("Partial file missing or unreadable: {err}");
            tracing::error!(partial = %part_path.display(), error = %msg, "Crash recovery aborted");
            return RecoveryOutcome::PreservedPartial(part_path.to_path_buf(), msg);
        }
    };

    if meta.len() == 0 {
        let msg = "Partial recording file is 0 bytes; nothing to recover".to_owned();
        tracing::warn!(partial = %part_path.display(), "{msg}");
        return RecoveryOutcome::PreservedPartial(part_path.to_path_buf(), msg);
    }

    if let Err(err) = std::fs::create_dir_all(output_dir) {
        let msg = format!("Failed to prepare output directory for recovery: {err}");
        tracing::error!(partial = %part_path.display(), error = %msg, "Crash recovery aborted");
        return RecoveryOutcome::PreservedPartial(part_path.to_path_buf(), msg);
    }

    let clean_ext = ext.trim_start_matches('.');
    let stem = Local::now()
        .format("Recording_%Y-%m-%d_%H-%M-%S_recovered")
        .to_string();
    let recovered_path = next_available_path(output_dir, &stem, clean_ext);

    let child = match Command::new(ffmpeg_exe)
        .args([
            "-hide_banner",
            "-y",
            "-err_detect",
            "ignore_err",
            "-i",
        ])
        .arg(part_path)
        .args(["-c", "copy"])
        .arg(&recovered_path)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            let msg = format!("Failed to spawn ffmpeg.exe for recovery: {err}");
            tracing::error!(partial = %part_path.display(), error = %msg, "Crash recovery spawn failed");
            return RecoveryOutcome::PreservedPartial(part_path.to_path_buf(), msg);
        }
    };

    match tokio::time::timeout(RECOVERY_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(output)) => {
            let stderr_text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let recovered_len = std::fs::metadata(&recovered_path)
                .map(|m| m.len())
                .unwrap_or(0);
            if output.status.success() && recovered_len > 0 {
                if let Err(err) = std::fs::remove_file(part_path) {
                    tracing::warn!(
                        partial = %part_path.display(),
                        error = %err,
                        "Recovered file succeeded, but failed to remove .part file"
                    );
                }
                tracing::warn!(
                    recovered = %recovered_path.display(),
                    bytes = recovered_len,
                    "Partial recording recovered via -c copy"
                );
                RecoveryOutcome::Recovered(recovered_path)
            } else {
                let _ = std::fs::remove_file(&recovered_path);
                let msg = if stderr_text.is_empty() {
                    format!(
                        "ffmpeg recovery exited with status {:?} (output {} bytes)",
                        output.status.code(),
                        recovered_len
                    )
                } else {
                    stderr_text
                };
                tracing::error!(
                    partial = %part_path.display(),
                    detail = %msg,
                    "Partial recording recovery failed; preserved partial file"
                );
                RecoveryOutcome::PreservedPartial(part_path.to_path_buf(), msg)
            }
        }
        Ok(Err(err)) => {
            let _ = std::fs::remove_file(&recovered_path);
            let msg = format!("Recovery ffmpeg wait failed: {err}");
            tracing::error!(partial = %part_path.display(), detail = %msg, "Crash recovery failed");
            RecoveryOutcome::PreservedPartial(part_path.to_path_buf(), msg)
        }
        Err(_) => {
            let _ = std::fs::remove_file(&recovered_path);
            let msg = "Recovery ffmpeg timed out after 30s".to_owned();
            tracing::error!(partial = %part_path.display(), detail = %msg, "Crash recovery timed out");
            RecoveryOutcome::PreservedPartial(part_path.to_path_buf(), msg)
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn unique_recording_paths_never_overwrite_existing_files() {
        let dir = TempDir::new().expect("tempdir");
        let stem = "Recording_2026-11-25_12-00-00";

        let p1 = allocate_unique_recording_paths_with_stem(dir.path(), stem, "mp4")
            .expect("first path allocation");
        assert!(p1.final_path.ends_with("Recording_2026-11-25_12-00-00.mp4"));
        assert!(p1.part_path.to_string_lossy().contains(".part.mp4"));
        assert_eq!(p1.part_path.parent(), p1.final_path.parent());

        std::fs::write(&p1.final_path, b"existing1").expect("write first");
        let p2 = allocate_unique_recording_paths_with_stem(dir.path(), stem, "mp4")
            .expect("second path allocation");
        assert!(p2.final_path.ends_with("Recording_2026-11-25_12-00-00_2.mp4"));

        std::fs::write(&p2.final_path, b"existing2").expect("write second");
        let p3 = allocate_unique_recording_paths_with_stem(dir.path(), stem, "mp4")
            .expect("third path allocation");
        assert!(p3.final_path.ends_with("Recording_2026-11-25_12-00-00_3.mp4"));
    }

    #[test]
    fn finalize_atomic_rename_avoids_overwriting_raced_destination() {
        let dir = TempDir::new().expect("tempdir");
        let part = dir.path().join(".Recording_test.part.mkv");
        let final_target = dir.path().join("Recording_test.mkv");

        std::fs::write(&part, b"new-recording-data").expect("write part");
        std::fs::write(&final_target, b"do-not-overwrite").expect("write existing");

        let actual = finalize_atomic_rename(&part, &final_target).expect("atomic rename");
        assert_ne!(actual, final_target);
        assert!(actual.ends_with("Recording_test_2.mkv"));
        assert_eq!(std::fs::read(&final_target).unwrap(), b"do-not-overwrite");
        assert_eq!(std::fs::read(&actual).unwrap(), b"new-recording-data");
        assert!(!part.exists());
    }

    #[tokio::test]
    async fn recover_partial_recording_preserves_corrupt_partial_on_failure() {
        let dir = TempDir::new().expect("tempdir");
        let part = dir.path().join(".corrupt.part.mkv");
        std::fs::write(&part, b"not-a-valid-matroska-stream").expect("write corrupt part");

        let paths = crate::storage::AppPaths::resolve().expect("resolve bundled ffmpeg");
        let outcome = recover_partial_recording(paths.ffmpeg_exe(), &part, dir.path(), "mkv").await;

        match outcome {
            RecoveryOutcome::PreservedPartial(preserved, detail) => {
                assert_eq!(preserved, part);
                assert!(preserved.is_file(), "partial file must remain on disk");
                assert!(!detail.is_empty());
            }
            RecoveryOutcome::Recovered(path) => {
                panic!("expected corrupt bytes to fail recovery, got Recovered({path:?})");
            }
        }
    }
}
