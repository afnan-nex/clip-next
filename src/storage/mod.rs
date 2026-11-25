use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::utils::StorageError;

/// Active storage mode determined at startup (`D-05`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageMode {
    /// Executable directory is writable; store `config/`, `logs/`, `recordings/`, `temp/` alongside the binary.
    Portable,
    /// Executable directory is read-only (e.g. `Program Files`); fall back to `%LOCALAPPDATA%\UniversalRecorder`.
    LocalAppData,
}

impl StorageMode {
    /// Human-readable label for UI diagnostics and snapshots.
    pub fn label(&self) -> &'static str {
        match self {
            StorageMode::Portable => "Portable",
            StorageMode::LocalAppData => "LocalAppData",
        }
    }
}

/// Resolved application directory and bundled media binary paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    storage_mode: StorageMode,
    data_root: PathBuf,
    config_dir: PathBuf,
    logs_dir: PathBuf,
    recordings_dir: PathBuf,
    temp_dir: PathBuf,
    ffmpeg_exe: PathBuf,
    ffprobe_exe: PathBuf,
}

impl AppPaths {
    /// Resolve application paths relative to the current executable.
    ///
    /// In debug builds (`cargo run` / `cargo test`), if `<exe_dir>/bin/` does not contain
    /// `ffmpeg.exe` and `ffprobe.exe`, falls back to `<CARGO_MANIFEST_DIR>/bin/` so local
    /// development works without copying 150MB binaries into `target/debug/bin/`.
    /// System `PATH` is never searched.
    pub fn resolve() -> Result<Self, StorageError> {
        let exe_path = std::env::current_exe().map_err(|_| StorageError::ExeDirUnavailable)?;
        let exe_dir = exe_path.parent().ok_or(StorageError::ExeDirUnavailable)?;

        #[cfg(debug_assertions)]
        {
            match Self::resolve_with_exe_dir(exe_dir) {
                Ok(paths) => Ok(paths),
                Err(StorageError::FfmpegNotFound { .. } | StorageError::FfprobeNotFound { .. }) => {
                    let manifest_bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("bin");
                    let ffmpeg_exe = manifest_bin.join("ffmpeg.exe");
                    let ffprobe_exe = manifest_bin.join("ffprobe.exe");
                    if !ffmpeg_exe.is_file() {
                        return Err(StorageError::FfmpegNotFound {
                            expected: exe_dir.join("bin").join("ffmpeg.exe"),
                        });
                    }
                    if !ffprobe_exe.is_file() {
                        return Err(StorageError::FfprobeNotFound {
                            expected: exe_dir.join("bin").join("ffprobe.exe"),
                        });
                    }
                    Self::build_with_binaries(exe_dir, ffmpeg_exe, ffprobe_exe)
                }
                Err(err) => Err(err),
            }
        }

        #[cfg(not(debug_assertions))]
        {
            Self::resolve_with_exe_dir(exe_dir)
        }
    }

    /// Resolve application paths strictly against a given executable directory.
    ///
    /// Bundled `ffmpeg.exe` and `ffprobe.exe` must exist under `<exe_dir>/bin/`.
    /// Never falls back to system `PATH`.
    pub fn resolve_with_exe_dir(exe_dir: &Path) -> Result<Self, StorageError> {
        let bin_dir = exe_dir.join("bin");
        let ffmpeg_exe = bin_dir.join("ffmpeg.exe");
        if !ffmpeg_exe.is_file() {
            return Err(StorageError::FfmpegNotFound {
                expected: ffmpeg_exe,
            });
        }

        let ffprobe_exe = bin_dir.join("ffprobe.exe");
        if !ffprobe_exe.is_file() {
            return Err(StorageError::FfprobeNotFound {
                expected: ffprobe_exe,
            });
        }

        Self::build_with_binaries(exe_dir, ffmpeg_exe, ffprobe_exe)
    }

    fn build_with_binaries(
        exe_dir: &Path,
        ffmpeg_exe: PathBuf,
        ffprobe_exe: PathBuf,
    ) -> Result<Self, StorageError> {
        let (storage_mode, data_root) = if is_dir_writable(exe_dir) {
            (StorageMode::Portable, exe_dir.to_path_buf())
        } else {
            let local_app_data = std::env::var_os("LOCALAPPDATA")
                .filter(|v| !v.is_empty())
                .ok_or(StorageError::LocalAppDataUnavailable)?;
            (
                StorageMode::LocalAppData,
                PathBuf::from(local_app_data).join("UniversalRecorder"),
            )
        };

        let config_dir = data_root.join("config");
        let logs_dir = data_root.join("logs");
        let recordings_dir = data_root.join("recordings");
        let temp_dir = data_root.join("temp");

        for dir in [&data_root, &config_dir, &logs_dir, &recordings_dir, &temp_dir] {
            fs::create_dir_all(dir)?;
        }

        Ok(Self {
            storage_mode,
            data_root,
            config_dir,
            logs_dir,
            recordings_dir,
            temp_dir,
            ffmpeg_exe,
            ffprobe_exe,
        })
    }

    pub fn ffmpeg_exe(&self) -> &Path {
        &self.ffmpeg_exe
    }

    pub fn ffprobe_exe(&self) -> &Path {
        &self.ffprobe_exe
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn logs_dir(&self) -> &Path {
        &self.logs_dir
    }

    pub fn recordings_dir(&self) -> &Path {
        &self.recordings_dir
    }

    pub fn temp_dir(&self) -> &Path {
        &self.temp_dir
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn is_portable(&self) -> bool {
        self.storage_mode == StorageMode::Portable
    }

    pub fn storage_mode(&self) -> StorageMode {
        self.storage_mode
    }
}

/// Probe whether `dir` allows creating and deleting a file.
fn is_dir_writable(dir: &Path) -> bool {
    let probe_path = dir.join(format!(".ur_write_probe_{}.tmp", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe_path)
    {
        Ok(mut file) => {
            let _ = file.flush();
            drop(file);
            let _ = fs::remove_file(&probe_path);
            true
        }
        Err(_) => false,
    }
}

/// Ensure a default `config/settings.json` exists without overwriting an existing file.
pub fn ensure_default_settings(paths: &AppPaths) -> Result<PathBuf, StorageError> {
    fs::create_dir_all(paths.config_dir())?;
    let settings_path = paths.config_dir().join("settings.json");
    if settings_path.exists() {
        return Ok(settings_path);
    }

    let default_payload = serde_json::json!({
        "schema_version": 1,
        "theme": "dark",
        "recordings_dir": paths.recordings_dir(),
    });
    let serialized = serde_json::to_string_pretty(&default_payload).map_err(|err| {
        StorageError::ConfigWriteFailed {
            path: settings_path.clone(),
            source: std::io::Error::other(err),
        }
    })?;

    let tmp_path = paths
        .config_dir()
        .join(format!("settings.json.tmp.{}", std::process::id()));
    {
        let mut tmp_file =
            fs::File::create(&tmp_path).map_err(|source| StorageError::ConfigWriteFailed {
                path: settings_path.clone(),
                source,
            })?;
        tmp_file
            .write_all(serialized.as_bytes())
            .and_then(|_| tmp_file.sync_all())
            .map_err(|source| StorageError::ConfigWriteFailed {
                path: settings_path.clone(),
                source,
            })?;
    }

    fs::rename(&tmp_path, &settings_path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        StorageError::ConfigWriteFailed {
            path: settings_path.clone(),
            source,
        }
    })?;

    Ok(settings_path)
}

#[cfg(test)]
mod tracer_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn resolve_with_exe_dir_fails_without_bin_even_if_path_has_ffmpeg() {
        let temp_dir = TempDir::new().expect("tempdir");
        let result = AppPaths::resolve_with_exe_dir(temp_dir.path());
        assert!(
            matches!(result, Err(StorageError::FfmpegNotFound { .. })),
            "expected FfmpegNotFound without <exe_dir>/bin/, got {result:?}"
        );
    }

    #[test]
    fn resolve_with_exe_dir_succeeds_portable_when_bin_present() {
        let temp_dir = TempDir::new().expect("tempdir");
        let bin_dir = temp_dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin dir");
        fs::write(bin_dir.join("ffmpeg.exe"), b"stub").expect("write ffmpeg stub");
        fs::write(bin_dir.join("ffprobe.exe"), b"stub").expect("write ffprobe stub");

        let paths = AppPaths::resolve_with_exe_dir(temp_dir.path()).expect("resolve portable");
        assert_eq!(paths.storage_mode(), StorageMode::Portable);
        assert!(paths.is_portable());
        assert_eq!(paths.data_root(), temp_dir.path());
        assert!(paths.config_dir().is_dir());
        assert!(paths.logs_dir().is_dir());
        assert!(paths.recordings_dir().is_dir());
        assert!(paths.temp_dir().is_dir());
        assert_eq!(paths.ffmpeg_exe(), bin_dir.join("ffmpeg.exe"));
        assert_eq!(paths.ffprobe_exe(), bin_dir.join("ffprobe.exe"));
    }
}
