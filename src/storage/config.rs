use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::storage::paths::AppPaths;
use crate::utils::{AudioOutputMode, StorageError, ThemeMode};

/// General UI and startup behavior settings (`prd.txt` §13).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GeneralSettings {
    pub theme: ThemeMode,
    pub language: String,
    pub start_minimized: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            language: "en".to_owned(),
            start_minimized: false,
        }
    }
}

/// Video recording format, codec, frame rate, and output folder settings (`prd.txt` §13).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RecordingSettings {
    pub format: String,
    pub video_codec: String,
    pub fps: u32,
    pub resolution: String,
    pub output_directory: PathBuf,
    pub cursor_visible: bool,
    pub quality_preset: String,
    pub custom_crf: u32,
    pub custom_bitrate_kbps: Option<u32>,
}

impl Default for RecordingSettings {
    fn default() -> Self {
        Self {
            format: "mp4".to_owned(),
            video_codec: "h264".to_owned(),
            fps: 30,
            resolution: "original".to_owned(),
            output_directory: PathBuf::new(),
            cursor_visible: true,
            quality_preset: "balanced".to_owned(),
            custom_crf: 23,
            custom_bitrate_kbps: None,
        }
    }
}

/// Independent WASAPI system audio and microphone settings (`prd.txt` §13).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AudioSettings {
    pub system_audio_enabled: bool,
    pub microphone_enabled: bool,
    pub microphone_device: String,
    pub system_audio_device: String,
    pub separate_audio_tracks: bool,
    pub sample_rate: u32,
    pub audio_output_mode: AudioOutputMode,
    pub system_audio_muted: bool,
    pub microphone_muted: bool,
    pub microphone_gain_percent: u32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            system_audio_enabled: true,
            microphone_enabled: true,
            microphone_device: "default".to_owned(),
            system_audio_device: "default".to_owned(),
            separate_audio_tracks: true,
            sample_rate: 48000,
            audio_output_mode: AudioOutputMode::SeparateTracks,
            system_audio_muted: false,
            microphone_muted: false,
            microphone_gain_percent: 100,
        }
    }
}

impl AudioSettings {
    /// Validate and clamp untrusted config values (`T-05-01`).
    pub fn clamp_validated(&mut self) {
        self.microphone_gain_percent = self.microphone_gain_percent.min(200);
        if self.sample_rate != 44100 && self.sample_rate != 48000 {
            self.sample_rate = 48000;
        }
        if self.system_audio_device.trim().is_empty() {
            self.system_audio_device = "default".to_owned();
        }
        if self.microphone_device.trim().is_empty() {
            self.microphone_device = "default".to_owned();
        }
    }

    /// Resolve effective output mode taking both `audio_output_mode` and enable flags into account.
    pub fn effective_output_mode(&self) -> AudioOutputMode {
        let want_sys = self.system_audio_enabled && self.audio_output_mode.uses_system();
        let want_mic = self.microphone_enabled && self.audio_output_mode.uses_mic();
        match (want_sys, want_mic) {
            (true, true) => match self.audio_output_mode {
                AudioOutputMode::Combined => AudioOutputMode::Combined,
                _ => AudioOutputMode::SeparateTracks,
            },
            (true, false) => AudioOutputMode::SystemOnly,
            (false, true) => AudioOutputMode::MicOnly,
            (false, false) => AudioOutputMode::None,
        }
    }
}

fn default_safety_margin_percent() -> f32 {
    2.0
}

/// Target-size compression defaults (`prd.txt` §13).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CompressionSettings {
    pub default_mode: String,
    pub target_size: u64,
    pub target_unit: String,
    pub audio_bitrate: u32,
    #[serde(default = "default_safety_margin_percent")]
    pub safety_margin_percent: f32,
}

impl Default for CompressionSettings {
    fn default() -> Self {
        Self {
            default_mode: "target_size".to_owned(),
            target_size: 300,
            target_unit: "MB".to_owned(),
            audio_bitrate: 128,
            safety_margin_percent: default_safety_margin_percent(),
        }
    }
}

/// Hardware encoding, live preview, and bounded queue settings (`prd.txt` §13).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AdvancedSettings {
    pub hardware_encoding: String,
    pub preview_enabled: bool,
    pub frame_queue_limit: usize,
}

impl Default for AdvancedSettings {
    fn default() -> Self {
        Self {
            hardware_encoding: "auto".to_owned(),
            preview_enabled: true,
            frame_queue_limit: 5,
        }
    }
}

/// Root 5-section application configuration persisted to `config/settings.json` (`prd.txt` §13).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct AppSettings {
    pub general: GeneralSettings,
    pub recording: RecordingSettings,
    pub audio: AudioSettings,
    pub compression: CompressionSettings,
    pub advanced: AdvancedSettings,
}

impl AppSettings {
    /// Construct default settings with `recording.output_directory` pointing to `paths.recordings_dir()`.
    pub fn with_default_paths(paths: &AppPaths) -> Self {
        let mut settings = Self::default();
        settings.recording.output_directory = paths.recordings_dir().to_path_buf();
        settings
    }
}

/// Atomically persist `settings` to `settings_path` using a sibling `.tmp.<pid>` file,
/// `sync_all()`, and `std::fs::rename` with 3 short backoff retries on `PermissionDenied`.
pub fn save_atomic(settings_path: &Path, settings: &AppSettings) -> Result<(), StorageError> {
    if let Some(parent) = settings_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| StorageError::ConfigWriteFailed {
            path: settings_path.to_path_buf(),
            source,
        })?;
    }

    let serialized =
        serde_json::to_string_pretty(settings).map_err(|err| StorageError::ConfigWriteFailed {
            path: settings_path.to_path_buf(),
            source: std::io::Error::other(err),
        })?;

    let file_name = settings_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let tmp_path =
        settings_path.with_file_name(format!("{file_name}.tmp.{}.{seq}", std::process::id()));

    {
        let mut tmp_file =
            fs::File::create(&tmp_path).map_err(|source| StorageError::ConfigWriteFailed {
                path: settings_path.to_path_buf(),
                source,
            })?;
        tmp_file
            .write_all(serialized.as_bytes())
            .and_then(|_| tmp_file.sync_all())
            .map_err(|source| {
                drop(tmp_file);
                let _ = fs::remove_file(&tmp_path);
                StorageError::ConfigWriteFailed {
                    path: settings_path.to_path_buf(),
                    source,
                }
            })?;
    }

    let backoff_ms = [10_u64, 30, 60];
    let mut last_err = None;
    for attempt in 0..=backoff_ms.len() {
        match fs::rename(&tmp_path, settings_path) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == ErrorKind::PermissionDenied && attempt < backoff_ms.len() => {
                last_err = Some(err);
                thread::sleep(Duration::from_millis(backoff_ms[attempt]));
            }
            Err(err) => {
                last_err = Some(err);
                break;
            }
        }
    }

    let _ = fs::remove_file(&tmp_path);
    Err(StorageError::ConfigWriteFailed {
        path: settings_path.to_path_buf(),
        source: last_err.unwrap_or_else(|| std::io::Error::other("atomic rename failed")),
    })
}

/// Load `config/settings.json` from `paths.config_dir()`, creating defaults if missing
/// and backing up corrupted JSON to `settings.corrupt.<YYYYMMDD-HHMMSS>.json` before recovery.
pub fn load_or_default(paths: &AppPaths) -> AppSettings {
    let settings_path = paths.config_dir().join("settings.json");
    load_or_default_at(&settings_path, paths.recordings_dir())
}

/// Load settings from an explicit `settings_path` with `default_output_dir` fallback.
pub fn load_or_default_at(settings_path: &Path, default_output_dir: &Path) -> AppSettings {
    let mut defaults = AppSettings::default();
    defaults.recording.output_directory = default_output_dir.to_path_buf();

    if !settings_path.exists() {
        if let Err(err) = save_atomic(settings_path, &defaults) {
            tracing::warn!(
                path = %settings_path.display(),
                error = %err,
                "failed to persist initial default settings.json"
            );
        }
        return defaults;
    }

    match fs::read_to_string(settings_path) {
        Ok(raw) => match serde_json::from_str::<AppSettings>(&raw) {
            Ok(mut parsed) => {
                if parsed.recording.output_directory.as_os_str().is_empty() {
                    parsed.recording.output_directory = default_output_dir.to_path_buf();
                }
                parsed.audio.clamp_validated();
                parsed
            }
            Err(parse_err) => {
                backup_corrupt_settings(settings_path, &format!("JSON parse error: {parse_err}"));
                if let Err(save_err) = save_atomic(settings_path, &defaults) {
                    tracing::error!(
                        path = %settings_path.display(),
                        error = %save_err,
                        "failed to write recovered default settings.json"
                    );
                }
                defaults
            }
        },
        Err(read_err) => {
            backup_corrupt_settings(settings_path, &format!("read error: {read_err}"));
            if let Err(save_err) = save_atomic(settings_path, &defaults) {
                tracing::error!(
                    path = %settings_path.display(),
                    error = %save_err,
                    "failed to write recovered default settings.json"
                );
            }
            defaults
        }
    }
}

fn backup_corrupt_settings(settings_path: &Path, reason: &str) {
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    let backup_path = settings_path.with_file_name(format!("settings.corrupt.{ts}.json"));
    match fs::copy(settings_path, &backup_path) {
        Ok(_) => {
            tracing::error!(
                path = %settings_path.display(),
                backup = %backup_path.display(),
                reason = reason,
                "corrupted settings.json backed up; restoring defaults"
            );
        }
        Err(copy_err) => {
            tracing::error!(
                path = %settings_path.display(),
                backup = %backup_path.display(),
                reason = reason,
                copy_error = %copy_err,
                "corrupted settings.json could not be backed up; restoring defaults"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn atomic_roundtrip() {
        let temp_dir = TempDir::new().expect("tempdir");
        let settings_path = temp_dir.path().join("config").join("settings.json");

        let mut original = AppSettings::default();
        original.general.theme = ThemeMode::Light;
        original.general.start_minimized = true;
        original.recording.fps = 60;
        original.recording.output_directory = temp_dir.path().join("recordings");
        original.audio.sample_rate = 44100;
        original.compression.target_size = 50;
        original.advanced.frame_queue_limit = 8;

        save_atomic(&settings_path, &original).expect("save_atomic succeeds");
        assert!(settings_path.is_file());

        let loaded = load_or_default_at(&settings_path, &temp_dir.path().join("fallback_rec"));
        assert_eq!(loaded, original);

        let entries: Vec<_> = fs::read_dir(settings_path.parent().expect("parent"))
            .expect("read_dir")
            .filter_map(Result::ok)
            .collect();
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                !name.contains(".tmp"),
                "unexpected leftover temp file: {name}"
            );
        }
    }

    #[test]
    fn partial_json_defaults() {
        let temp_dir = TempDir::new().expect("tempdir");
        let settings_path = temp_dir.path().join("settings.json");
        let default_rec = temp_dir.path().join("recordings");

        let partial = r#"{
            "general": { "theme": "light" },
            "recording": { "fps": 60 }
        }"#;
        fs::write(&settings_path, partial).expect("write partial json");

        let loaded = load_or_default_at(&settings_path, &default_rec);
        assert_eq!(loaded.general.theme, ThemeMode::Light);
        assert_eq!(loaded.general.language, "en");
        assert!(!loaded.general.start_minimized);
        assert_eq!(loaded.recording.fps, 60);
        assert_eq!(loaded.recording.format, "mp4");
        assert_eq!(loaded.recording.quality_preset, "balanced");
        assert_eq!(loaded.recording.custom_crf, 23);
        assert_eq!(loaded.recording.custom_bitrate_kbps, None);
        assert_eq!(loaded.recording.output_directory, default_rec);
        assert_eq!(loaded.audio.microphone_device, "default");
        assert_eq!(loaded.audio.system_audio_device, "default");
        assert_eq!(loaded.audio.sample_rate, 48000);
        assert_eq!(loaded.compression.target_size, 300);
        assert_eq!(loaded.advanced.hardware_encoding, "auto");
        assert_eq!(loaded.advanced.frame_queue_limit, 5);
    }

    #[test]
    fn corrupt_backup_recovery() {
        let temp_dir = TempDir::new().expect("tempdir");
        let settings_path = temp_dir.path().join("settings.json");
        let default_rec = temp_dir.path().join("recordings");

        fs::write(&settings_path, b"{ not valid json !!!").expect("write corrupt json");

        let recovered = load_or_default_at(&settings_path, &default_rec);
        assert_eq!(recovered.general.theme, ThemeMode::Dark);
        assert_eq!(recovered.recording.output_directory, default_rec);
        assert_eq!(recovered.audio.microphone_device, "default");

        let backups: Vec<_> = fs::read_dir(temp_dir.path())
            .expect("read_dir")
            .filter_map(Result::ok)
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.starts_with("settings.corrupt.") && name.ends_with(".json")
            })
            .collect();
        assert_eq!(
            backups.len(),
            1,
            "expected exactly 1 corrupt backup file, found {}",
            backups.len()
        );
        let backup_contents = fs::read_to_string(backups[0].path()).expect("read backup");
        assert_eq!(backup_contents, "{ not valid json !!!");

        let rewritten = fs::read_to_string(&settings_path).expect("read rewritten settings");
        let reparsed: AppSettings = serde_json::from_str(&rewritten).expect("valid recovered json");
        assert_eq!(reparsed, recovered);
    }

    #[test]
    fn audio_settings_clamping_and_effective_mode() {
        let mut audio = AudioSettings {
            microphone_gain_percent: 350,
            sample_rate: 96000,
            system_audio_device: "   ".to_owned(),
            microphone_device: "".to_owned(),
            ..Default::default()
        };
        audio.clamp_validated();
        assert_eq!(audio.microphone_gain_percent, 200);
        assert_eq!(audio.sample_rate, 48000);
        assert_eq!(audio.system_audio_device, "default");
        assert_eq!(audio.microphone_device, "default");

        audio.audio_output_mode = AudioOutputMode::Combined;
        assert_eq!(audio.effective_output_mode(), AudioOutputMode::Combined);

        audio.microphone_enabled = false;
        assert_eq!(audio.effective_output_mode(), AudioOutputMode::SystemOnly);

        audio.system_audio_enabled = false;
        assert_eq!(audio.effective_output_mode(), AudioOutputMode::None);
    }
}
