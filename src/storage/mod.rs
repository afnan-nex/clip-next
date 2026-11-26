pub mod config;
pub mod history;
pub mod paths;
pub mod shell;

pub use config::{
    AdvancedSettings, AppSettings, AudioSettings, CompressionSettings, GeneralSettings,
    RecordingSettings, load_or_default, load_or_default_at, save_atomic,
};
pub use history::{HistoryCompressionState, HistoryEntry, HistoryStore, JsonHistoryStore};
pub use paths::{
    AppPaths, DEFAULT_MIN_FREE_BYTES, StorageMode, available_disk_bytes, local_app_data_dir,
    validate_output_directory,
};
pub use shell::{
    ALLOWED_MEDIA_EXTENSIONS, shell_open_path, shell_reveal_in_explorer, validate_media_extension,
    validate_safe_filename,
};

use std::path::PathBuf;

use crate::utils::StorageError;

/// Ensure a valid `config/settings.json` exists, loading or recovering defaults via `load_or_default`.
pub fn ensure_default_settings(paths: &AppPaths) -> Result<PathBuf, StorageError> {
    let _settings = load_or_default(paths);
    Ok(paths.config_dir().join("settings.json"))
}
