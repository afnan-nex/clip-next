use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_PROBE_ID: AtomicU64 = AtomicU64::new(0);

use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};
use windows::core::HSTRING;

use crate::utils::{DiskCheckStatus, StorageError};

/// Default minimum free disk space required before starting a recording or compression (512 MiB).
pub const DEFAULT_MIN_FREE_BYTES: u64 = 512 * 1024 * 1024;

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
    /// `ffmpeg.exe` and `ffprobe.exe` and `<exe_dir>` is inside a Cargo `target/` build tree,
    /// falls back to `<CARGO_MANIFEST_DIR>/bin/`. System `PATH` is never searched.
    pub fn resolve() -> Result<Self, StorageError> {
        let exe_path = std::env::current_exe().map_err(|_| StorageError::ExeDirUnavailable)?;
        let exe_dir = exe_path.parent().ok_or(StorageError::ExeDirUnavailable)?;
        Self::resolve_with_fallback_root(exe_dir, None)
    }

    /// Resolve application paths strictly against a given executable directory.
    ///
    /// Bundled `ffmpeg.exe` and `ffprobe.exe` must exist under `<exe_dir>/bin/`
    /// (or `<CARGO_MANIFEST_DIR>/bin/` only in debug builds when `exe_dir` is a `target/` dir).
    /// Never falls back to system `PATH`.
    pub fn resolve_with_exe_dir(exe_dir: &Path) -> Result<Self, StorageError> {
        Self::resolve_with_fallback_root(exe_dir, None)
    }

    /// Resolve application paths with an optional simulated fallback root for deterministic testing.
    ///
    /// When `fallback_root` is `Some(root)`, forces `StorageMode::LocalAppData` rooted at
    /// `root.join("UniversalRecorder")` without requiring elevated ACL edits on Windows.
    pub fn resolve_with_fallback_root(
        exe_dir: &Path,
        fallback_root: Option<&Path>,
    ) -> Result<Self, StorageError> {
        let (_bin_dir, ffmpeg_exe, ffprobe_exe) = resolve_bundled_binaries(exe_dir)?;

        let (storage_mode, data_root) = match fallback_root {
            Some(override_root) => (
                StorageMode::LocalAppData,
                override_root.join("UniversalRecorder"),
            ),
            None => {
                if probe_dir_writable(exe_dir) {
                    (StorageMode::Portable, exe_dir.to_path_buf())
                } else {
                    let local_app_data =
                        local_app_data_dir().ok_or(StorageError::LocalAppDataUnavailable)?;
                    (
                        StorageMode::LocalAppData,
                        local_app_data.join("UniversalRecorder"),
                    )
                }
            }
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

    pub fn history_json(&self) -> PathBuf {
        self.config_dir.join("history.json")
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

/// Resolve `%LOCALAPPDATA%` using Win32 `SHGetKnownFolderPath(&FOLDERID_LocalAppData)`,
/// freeing the allocated `PWSTR` via `CoTaskMemFree` and falling back to the `LOCALAPPDATA` env var.
pub fn local_app_data_dir() -> Option<PathBuf> {
    // SAFETY: SHGetKnownFolderPath allocates a PWSTR via CoTaskMemAlloc which we free with CoTaskMemFree.
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KNOWN_FOLDER_FLAG(0), None) {
            let resolved = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0.cast()));
            if let Some(path_str) = resolved
                && !path_str.is_empty()
            {
                return Some(PathBuf::from(path_str));
            }
        }
    }

    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Resolve bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` strictly relative to `exe_dir`.
///
/// System `PATH` is never searched. In debug builds (`#[cfg(debug_assertions)]`), if `exe_dir`
/// resides inside a Cargo `target/` tree (`debug`, `release`, or `deps`) and `<exe_dir>/bin/ffmpeg.exe`
/// is absent, falls back to `<CARGO_MANIFEST_DIR>/bin/`.
pub fn resolve_bundled_binaries(exe_dir: &Path) -> Result<(PathBuf, PathBuf, PathBuf), StorageError> {
    let bin_dir = exe_dir.join("bin");
    let ffmpeg_exe = bin_dir.join("ffmpeg.exe");
    let ffprobe_exe = bin_dir.join("ffprobe.exe");

    if ffmpeg_exe.is_file() {
        if !ffprobe_exe.is_file() {
            return Err(StorageError::FfprobeNotFound {
                expected: ffprobe_exe,
            });
        }
        return Ok((bin_dir, ffmpeg_exe, ffprobe_exe));
    }

    #[cfg(debug_assertions)]
    if is_cargo_target_dir(exe_dir) {
        let manifest_bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("bin");
        let dev_ffmpeg = manifest_bin.join("ffmpeg.exe");
        let dev_ffprobe = manifest_bin.join("ffprobe.exe");
        if dev_ffmpeg.is_file() {
            if !dev_ffprobe.is_file() {
                return Err(StorageError::FfprobeNotFound {
                    expected: dev_ffprobe,
                });
            }
            return Ok((manifest_bin, dev_ffmpeg, dev_ffprobe));
        }
    }

    Err(StorageError::FfmpegNotFound {
        expected: ffmpeg_exe,
    })
}

#[cfg(debug_assertions)]
fn is_cargo_target_dir(exe_dir: &Path) -> bool {
    let has_target_component = exe_dir
        .components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case("target"));
    let leaf_is_build_profile = exe_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            n.eq_ignore_ascii_case("debug")
                || n.eq_ignore_ascii_case("release")
                || n.eq_ignore_ascii_case("deps")
                || n.eq_ignore_ascii_case("out")
        });
    has_target_component && leaf_is_build_profile
}

/// Probe whether `dir` allows creating and deleting a file via `create_new(true)`.
pub fn probe_dir_writable(dir: &Path) -> bool {
    let seq = NEXT_PROBE_ID.fetch_add(1, Ordering::Relaxed);
    let probe_path = dir.join(format!(".write_probe.{}.{seq}", std::process::id()));
    match fs::OpenOptions::new()
        .create_new(true)
        .write(true)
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

/// Query `(available_bytes_to_caller, total_bytes)` for `dir` via Win32 `GetDiskFreeSpaceExW`.
pub fn available_disk_bytes(dir: &Path) -> Result<(u64, u64), StorageError> {
    let wide = HSTRING::from(dir.as_os_str());
    let mut free_to_caller: u64 = 0;
    let mut total_bytes: u64 = 0;

    // SAFETY: `wide` is a null-terminated UTF-16 HSTRING; output pointers are valid stack locals.
    unsafe {
        GetDiskFreeSpaceExW(
            &wide,
            Some(&mut free_to_caller),
            Some(&mut total_bytes),
            None,
        )
        .map_err(|err| {
            StorageError::Io(std::io::Error::other(format!(
                "GetDiskFreeSpaceExW failed for '{}': {err}",
                dir.display()
            )))
        })?;
    }

    Ok((free_to_caller, total_bytes))
}

/// Validate an output directory: reject invalid characters, ensure existence, prove writability
/// with a `create_new` temp probe file, and inspect free disk space via `GetDiskFreeSpaceExW`.
pub fn validate_output_directory(
    dir: &Path,
    min_required_bytes: u64,
) -> Result<DiskCheckStatus, StorageError> {
    if dir.as_os_str().is_empty() {
        return Err(StorageError::InvalidPath {
            path: dir.to_path_buf(),
            reason: "output directory path cannot be empty".to_owned(),
        });
    }

    let lossy = dir.to_string_lossy();
    if lossy.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(StorageError::InvalidPath {
            path: dir.to_path_buf(),
            reason: "path contains NUL or ASCII control characters".to_owned(),
        });
    }

    fs::create_dir_all(dir).map_err(|source| StorageError::DirectoryNotWritable {
        path: dir.to_path_buf(),
        source,
    })?;

    let seq = NEXT_PROBE_ID.fetch_add(1, Ordering::Relaxed);
    let probe_path = dir.join(format!(".ur_output_probe.{}.{seq}", std::process::id()));
    let mut probe_file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&probe_path)
        .map_err(|source| StorageError::DirectoryNotWritable {
            path: dir.to_path_buf(),
            source,
        })?;
    let _ = probe_file.flush();
    drop(probe_file);
    let _ = fs::remove_file(&probe_path);

    let (available_bytes, total_bytes) = available_disk_bytes(dir)?;
    let sufficient = available_bytes >= min_required_bytes;
    let message = if sufficient {
        format!(
            "Writable ({:.2} GiB free)",
            available_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        )
    } else {
        format!(
            "Insufficient disk space: {} bytes free, {} bytes required",
            available_bytes, min_required_bytes
        )
    };

    Ok(DiskCheckStatus {
        path: dir.to_path_buf(),
        writable: true,
        available_bytes,
        total_bytes,
        sufficient,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn create_stub_bin(root: &Path) -> PathBuf {
        let bin_dir = root.join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin dir");
        fs::write(bin_dir.join("ffmpeg.exe"), b"stub").expect("write ffmpeg stub");
        fs::write(bin_dir.join("ffprobe.exe"), b"stub").expect("write ffprobe stub");
        bin_dir
    }

    #[test]
    fn strict_bin_resolution() {
        let temp_dir = TempDir::new().expect("tempdir");
        let missing = AppPaths::resolve_with_exe_dir(temp_dir.path());
        assert!(
            matches!(missing, Err(StorageError::FfmpegNotFound { .. })),
            "expected FfmpegNotFound without <exe_dir>/bin/, got {missing:?}"
        );

        let bin_dir = create_stub_bin(temp_dir.path());
        let resolved = AppPaths::resolve_with_exe_dir(temp_dir.path()).expect("resolve with bin");
        assert_eq!(resolved.ffmpeg_exe(), bin_dir.join("ffmpeg.exe"));
        assert_eq!(resolved.ffprobe_exe(), bin_dir.join("ffprobe.exe"));
    }

    #[test]
    fn portable_vs_readonly_fallback() {
        let exe_temp = TempDir::new().expect("exe tempdir");
        create_stub_bin(exe_temp.path());

        let portable =
            AppPaths::resolve_with_fallback_root(exe_temp.path(), None).expect("portable");
        assert_eq!(portable.storage_mode(), StorageMode::Portable);
        assert!(portable.is_portable());
        assert_eq!(portable.data_root(), exe_temp.path());
        assert!(portable.config_dir().is_dir());
        assert!(portable.logs_dir().is_dir());
        assert!(portable.recordings_dir().is_dir());
        assert!(portable.temp_dir().is_dir());

        let fallback_temp = TempDir::new().expect("fallback tempdir");
        let local_app_data =
            AppPaths::resolve_with_fallback_root(exe_temp.path(), Some(fallback_temp.path()))
                .expect("simulated fallback");
        assert_eq!(local_app_data.storage_mode(), StorageMode::LocalAppData);
        assert!(!local_app_data.is_portable());
        assert_eq!(
            local_app_data.data_root(),
            fallback_temp.path().join("UniversalRecorder")
        );
        assert!(local_app_data.config_dir().is_dir());
        assert!(local_app_data.logs_dir().is_dir());
        assert!(local_app_data.recordings_dir().is_dir());
        assert!(local_app_data.temp_dir().is_dir());
    }

    #[test]
    fn output_writability_and_disk_guard() {
        let temp_dir = TempDir::new().expect("tempdir");

        let ok_status =
            validate_output_directory(temp_dir.path(), 1024).expect("1024 bytes should succeed");
        assert!(ok_status.writable);
        assert!(ok_status.sufficient);
        assert!(ok_status.available_bytes >= 1024);
        assert!(ok_status.total_bytes >= ok_status.available_bytes);

        let low_status = validate_output_directory(temp_dir.path(), u64::MAX)
            .expect("u64::MAX returns insufficient status");
        assert!(low_status.writable);
        assert!(!low_status.sufficient);

        let nul_path = PathBuf::from("C:\\invalid\0path");
        let invalid = validate_output_directory(&nul_path, 1024);
        assert!(
            matches!(invalid, Err(StorageError::InvalidPath { .. })),
            "expected InvalidPath for NUL byte path, got {invalid:?}"
        );
    }
}
