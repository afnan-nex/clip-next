pub mod paths;

pub use paths::{
    AppPaths, DEFAULT_MIN_FREE_BYTES, StorageMode, available_disk_bytes, local_app_data_dir,
    validate_output_directory,
};

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::utils::StorageError;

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
