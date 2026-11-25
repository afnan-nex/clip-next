use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::storage::paths::AppPaths;
use crate::utils::StorageError;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
static NEXT_ENTRY_ID: AtomicU64 = AtomicU64::new(0);

/// Compression state linked to a recorded or standalone compressed media entry (`HIS-01`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum HistoryCompressionState {
    #[default]
    NotCompressed,
    Compressed {
        compressed_path: PathBuf,
        compressed_size_bytes: u64,
        compressed_at_utc: String,
        reduction_percent: f64,
    },
}

/// Independent recording metadata persisted in `history.json` (`D-05`, `HIS-01`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HistoryEntry {
    pub id: String,
    pub filename: String,
    pub file_path: PathBuf,
    pub recorded_at_utc: String,
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub file_size_bytes: u64,
    pub audio_mode: String,
    pub format: String,
    pub encoder: String,
    pub compression: HistoryCompressionState,
}

impl Default for HistoryEntry {
    fn default() -> Self {
        Self {
            id: next_entry_id("rec"),
            filename: String::new(),
            file_path: PathBuf::new(),
            recorded_at_utc: String::new(),
            duration_ms: 0,
            width: 0,
            height: 0,
            fps: 0.0,
            file_size_bytes: 0,
            audio_mode: String::new(),
            format: String::new(),
            encoder: String::new(),
            compression: HistoryCompressionState::NotCompressed,
        }
    }
}

/// SQLite-ready persistence boundary for recording & compression history (`D-05`).
pub trait HistoryStore: Send + Sync {
    fn load_all(&self) -> Result<Vec<HistoryEntry>, StorageError>;
    fn append(&self, entry: HistoryEntry) -> Result<(), StorageError>;
    fn mark_compressed(
        &self,
        source_path: &Path,
        compressed_path: PathBuf,
        compressed_size_bytes: u64,
        reduction_percent: f64,
    ) -> Result<(), StorageError>;
}

/// Atomic JSON-backed `HistoryStore` persisted at `AppPaths::history_json()`.
#[derive(Debug)]
pub struct JsonHistoryStore {
    path: PathBuf,
    write_lock: Mutex<()>,
}

impl JsonHistoryStore {
    /// Construct a `JsonHistoryStore` backed by an explicit file path.
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            write_lock: Mutex::new(()),
        }
    }

    /// Construct a `JsonHistoryStore` targeting `paths.history_json()`.
    pub fn from_paths(paths: &AppPaths) -> Self {
        Self::new(paths.history_json())
    }

    /// Return the configured `history.json` path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load_locked(&self) -> Result<Vec<HistoryEntry>, StorageError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }

        match fs::read_to_string(&self.path) {
            Ok(raw) => {
                if raw.trim().is_empty() {
                    return Ok(Vec::new());
                }
                match serde_json::from_str::<Vec<HistoryEntry>>(&raw) {
                    Ok(entries) => Ok(entries),
                    Err(parse_err) => {
                        backup_corrupt_history(
                            &self.path,
                            &format!("JSON parse error: {parse_err}"),
                        );
                        if let Err(save_err) = save_history_atomic(&self.path, &[]) {
                            tracing::error!(
                                path = %self.path.display(),
                                error = %save_err,
                                "failed to write recovered empty history.json"
                            );
                        }
                        Ok(Vec::new())
                    }
                }
            }
            Err(read_err) => {
                backup_corrupt_history(&self.path, &format!("read error: {read_err}"));
                if let Err(save_err) = save_history_atomic(&self.path, &[]) {
                    tracing::error!(
                        path = %self.path.display(),
                        error = %save_err,
                        "failed to write recovered empty history.json"
                    );
                }
                Ok(Vec::new())
            }
        }
    }
}

impl HistoryStore for JsonHistoryStore {
    fn load_all(&self) -> Result<Vec<HistoryEntry>, StorageError> {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.load_locked()
    }

    fn append(&self, entry: HistoryEntry) -> Result<(), StorageError> {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut entries = self.load_locked()?;
        entries.push(entry);
        save_history_atomic(&self.path, &entries)
    }

    fn mark_compressed(
        &self,
        source_path: &Path,
        compressed_path: PathBuf,
        compressed_size_bytes: u64,
        reduction_percent: f64,
    ) -> Result<(), StorageError> {
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut entries = self.load_locked()?;
        let compressed_at_utc = Utc::now().to_rfc3339();
        let compression_state = HistoryCompressionState::Compressed {
            compressed_path: compressed_path.clone(),
            compressed_size_bytes,
            compressed_at_utc: compressed_at_utc.clone(),
            reduction_percent,
        };

        if let Some(existing) = entries
            .iter_mut()
            .rev()
            .find(|entry| paths_match(&entry.file_path, source_path))
        {
            existing.compression = compression_state;
        } else {
            let filename = compressed_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let format = compressed_path
                .extension()
                .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();

            entries.push(HistoryEntry {
                id: next_entry_id("cmp"),
                filename,
                file_path: compressed_path,
                recorded_at_utc: compressed_at_utc,
                duration_ms: 0,
                width: 0,
                height: 0,
                fps: 0.0,
                file_size_bytes: compressed_size_bytes,
                audio_mode: String::new(),
                format,
                encoder: String::new(),
                compression: compression_state,
            });
        }

        save_history_atomic(&self.path, &entries)
    }
}

fn next_entry_id(prefix: &str) -> String {
    let seq = NEXT_ENTRY_ID.fetch_add(1, Ordering::Relaxed);
    let ts = Utc::now().timestamp_millis();
    format!("{prefix}_{ts}_{}_{seq}", std::process::id())
}

fn paths_match(lhs: &Path, rhs: &Path) -> bool {
    if lhs == rhs {
        return true;
    }
    #[cfg(windows)]
    {
        lhs.to_string_lossy()
            .eq_ignore_ascii_case(&rhs.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Atomically persist `entries` to `history_path` using a sibling `.tmp.<pid>.<seq>` file,
/// `sync_all()`, and `std::fs::rename` with 3 short backoff retries on `PermissionDenied`.
fn save_history_atomic(
    history_path: &Path,
    entries: &[HistoryEntry],
) -> Result<(), StorageError> {
    if let Some(parent) = history_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| StorageError::ConfigWriteFailed {
            path: history_path.to_path_buf(),
            source,
        })?;
    }

    let serialized =
        serde_json::to_string_pretty(entries).map_err(|err| StorageError::ConfigWriteFailed {
            path: history_path.to_path_buf(),
            source: std::io::Error::other(err),
        })?;

    let file_name = history_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("history.json");
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let tmp_path =
        history_path.with_file_name(format!("{file_name}.tmp.{}.{seq}", std::process::id()));

    {
        let mut tmp_file =
            fs::File::create(&tmp_path).map_err(|source| StorageError::ConfigWriteFailed {
                path: history_path.to_path_buf(),
                source,
            })?;
        tmp_file
            .write_all(serialized.as_bytes())
            .and_then(|_| tmp_file.sync_all())
            .map_err(|source| {
                drop(tmp_file);
                let _ = fs::remove_file(&tmp_path);
                StorageError::ConfigWriteFailed {
                    path: history_path.to_path_buf(),
                    source,
                }
            })?;
    }

    let backoff_ms = [10_u64, 30, 60];
    let mut last_err = None;
    for attempt in 0..=backoff_ms.len() {
        match fs::rename(&tmp_path, history_path) {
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
        path: history_path.to_path_buf(),
        source: last_err.unwrap_or_else(|| std::io::Error::other("atomic rename failed")),
    })
}

fn backup_corrupt_history(history_path: &Path, reason: &str) {
    let ts = Utc::now().format("%Y%m%d-%H%M%S");
    let backup_path = history_path.with_file_name(format!("history.corrupt.{ts}.json"));
    match fs::copy(history_path, &backup_path) {
        Ok(_) => {
            tracing::error!(
                path = %history_path.display(),
                backup = %backup_path.display(),
                reason = reason,
                "corrupted history.json backed up; resetting to empty store"
            );
        }
        Err(copy_err) => {
            tracing::error!(
                path = %history_path.display(),
                backup = %backup_path.display(),
                reason = reason,
                copy_error = %copy_err,
                "corrupted history.json could not be backed up; resetting to empty store"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn sample_entry(path: PathBuf) -> HistoryEntry {
        HistoryEntry {
            id: "rec_1".to_owned(),
            filename: "clip_01.mp4".to_owned(),
            file_path: path,
            recorded_at_utc: "2026-11-25T20:00:00Z".to_owned(),
            duration_ms: 12_500,
            width: 1920,
            height: 1080,
            fps: 60.0,
            file_size_bytes: 42_000_000,
            audio_mode: "separate_tracks".to_owned(),
            format: "mp4".to_owned(),
            encoder: "libx264".to_owned(),
            compression: HistoryCompressionState::NotCompressed,
        }
    }

    #[test]
    fn app_paths_history_json_resolves_under_config_dir() {
        let exe_temp = TempDir::new().expect("exe tempdir");
        let bin_dir = exe_temp.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin dir");
        fs::write(bin_dir.join("ffmpeg.exe"), b"stub").expect("write ffmpeg stub");
        fs::write(bin_dir.join("ffprobe.exe"), b"stub").expect("write ffprobe stub");

        let portable =
            AppPaths::resolve_with_fallback_root(exe_temp.path(), None).expect("portable");
        assert_eq!(
            portable.history_json(),
            portable.config_dir().join("history.json")
        );

        let fallback_temp = TempDir::new().expect("fallback tempdir");
        let local_app_data =
            AppPaths::resolve_with_fallback_root(exe_temp.path(), Some(fallback_temp.path()))
                .expect("fallback");
        assert_eq!(
            local_app_data.history_json(),
            local_app_data.config_dir().join("history.json")
        );
    }

    #[test]
    fn append_persists_atomically_and_reloads_identically() {
        let temp_dir = TempDir::new().expect("tempdir");
        let history_path = temp_dir.path().join("config").join("history.json");
        let store = JsonHistoryStore::new(history_path.clone());

        assert!(store.load_all().expect("empty load").is_empty());

        let entry = sample_entry(temp_dir.path().join("recordings").join("clip_01.mp4"));
        store.append(entry.clone()).expect("append entry");

        assert!(history_path.is_file());
        let left_tmp: Vec<_> = fs::read_dir(history_path.parent().expect("parent"))
            .expect("read_dir")
            .filter_map(|res| res.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(left_tmp.is_empty(), "no leftover .tmp files expected");

        let reloaded = store.load_all().expect("reload");
        assert_eq!(reloaded, vec![entry]);
    }

    #[test]
    fn mark_compressed_links_existing_or_inserts_standalone_without_mutating_original() {
        let temp_dir = TempDir::new().expect("tempdir");
        let history_path = temp_dir.path().join("config").join("history.json");
        let store = JsonHistoryStore::new(history_path);

        let original_path = temp_dir.path().join("recordings").join("clip_01.mp4");
        let original = sample_entry(original_path.clone());
        store.append(original.clone()).expect("append original");

        let compressed_path = temp_dir
            .path()
            .join("recordings")
            .join("clip_01_compressed.mp4");
        store
            .mark_compressed(&original_path, compressed_path.clone(), 10_500_000, 75.0)
            .expect("mark compressed existing");

        let external_source = temp_dir.path().join("external").join("raw.mkv");
        let external_compressed = temp_dir
            .path()
            .join("external")
            .join("raw_compressed.mp4");
        store
            .mark_compressed(&external_source, external_compressed.clone(), 8_000_000, 60.0)
            .expect("mark compressed standalone");

        let entries = store.load_all().expect("load_all");
        assert_eq!(entries.len(), 2);

        let linked = &entries[0];
        assert_eq!(linked.id, original.id);
        assert_eq!(linked.filename, original.filename);
        assert_eq!(linked.file_path, original.file_path);
        assert_eq!(linked.recorded_at_utc, original.recorded_at_utc);
        assert_eq!(linked.duration_ms, original.duration_ms);
        assert_eq!(linked.width, original.width);
        assert_eq!(linked.height, original.height);
        assert_eq!(linked.fps, original.fps);
        assert_eq!(linked.file_size_bytes, original.file_size_bytes);
        assert_eq!(linked.audio_mode, original.audio_mode);
        assert_eq!(linked.format, original.format);
        assert_eq!(linked.encoder, original.encoder);
        match &linked.compression {
            HistoryCompressionState::Compressed {
                compressed_path: path,
                compressed_size_bytes,
                reduction_percent,
                compressed_at_utc,
            } => {
                assert_eq!(path, &compressed_path);
                assert_eq!(*compressed_size_bytes, 10_500_000);
                assert!((*reduction_percent - 75.0).abs() < f64::EPSILON);
                assert!(!compressed_at_utc.is_empty());
            }
            HistoryCompressionState::NotCompressed => panic!("expected Compressed state"),
        }

        let standalone = &entries[1];
        assert_eq!(standalone.file_path, external_compressed);
        assert_eq!(standalone.filename, "raw_compressed.mp4");
        assert_eq!(standalone.file_size_bytes, 8_000_000);
        assert_eq!(standalone.format, "mp4");
        assert!(matches!(
            standalone.compression,
            HistoryCompressionState::Compressed {
                compressed_size_bytes: 8_000_000,
                ..
            }
        ));
    }

    #[test]
    fn corrupt_json_is_backed_up_and_recovers_empty_store() {
        let temp_dir = TempDir::new().expect("tempdir");
        let config_dir = temp_dir.path().join("config");
        fs::create_dir_all(&config_dir).expect("create config dir");
        let history_path = config_dir.join("history.json");
        fs::write(&history_path, "{ not valid json [").expect("write corrupt json");

        let store = JsonHistoryStore::new(history_path.clone());
        let loaded = store.load_all().expect("recover empty store");
        assert!(loaded.is_empty());

        let backups: Vec<_> = fs::read_dir(&config_dir)
            .expect("read config dir")
            .filter_map(|res| res.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("history.corrupt.") && name.ends_with(".json"))
            .collect();
        assert_eq!(backups.len(), 1, "expected 1 corrupt backup file");

        let recovered_raw = fs::read_to_string(&history_path).expect("read recovered history.json");
        assert_eq!(recovered_raw.trim(), "[]");
    }
}
