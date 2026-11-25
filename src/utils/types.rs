use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Cross-thread safe window identifier wrapping a Win32 `HWND` (`isize` instead of `*mut c_void`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowId(pub isize);

/// Primary navigation views in the left sidebar (D-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NavView {
    #[default]
    Dashboard,
    CaptureSources,
    AudioSettings,
    RecordingSettings,
    Compression,
    RecordingHistory,
    Settings,
}

impl NavView {
    /// All 7 navigation views in sidebar display order.
    pub const ALL: [NavView; 7] = [
        NavView::Dashboard,
        NavView::CaptureSources,
        NavView::AudioSettings,
        NavView::RecordingSettings,
        NavView::Compression,
        NavView::RecordingHistory,
        NavView::Settings,
    ];

    /// Human-readable label for sidebar navigation buttons and view headers.
    pub fn label(&self) -> &'static str {
        match self {
            NavView::Dashboard => "Dashboard",
            NavView::CaptureSources => "Capture Sources",
            NavView::AudioSettings => "Audio Settings",
            NavView::RecordingSettings => "Recording Settings",
            NavView::Compression => "Compression",
            NavView::RecordingHistory => "Recording History",
            NavView::Settings => "Settings",
        }
    }
}

/// UI color theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Runtime availability status of a probed FFmpeg encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EncoderStatus {
    Available,
    Unavailable,
    TimedOut,
    Pending,
}

/// Capability record for a single video or audio encoder probed via 1-frame null encode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncoderCapability {
    pub id: String,
    pub display_name: String,
    pub is_hardware: bool,
    pub codec_family: String,
    pub status: EncoderStatus,
    pub diagnostic: Option<String>,
}

/// Startup or on-demand FFmpeg/FFprobe discovery and encoder probe report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryReport {
    pub ffmpeg_path: PathBuf,
    pub ffprobe_path: PathBuf,
    pub ffmpeg_version: Option<String>,
    pub ffprobe_version: Option<String>,
    pub encoders: Vec<EncoderCapability>,
    pub probed_at_utc: String,
    pub fatal_error: Option<String>,
}

/// Result of validating an output directory's writability and available disk space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskCheckStatus {
    pub path: PathBuf,
    pub writable: bool,
    pub available_bytes: u64,
    pub total_bytes: u64,
    pub sufficient: bool,
    pub message: String,
}

/// Immutable state snapshot published from background coordinator to the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSnapshot {
    pub current_view: NavView,
    pub storage_mode_label: String,
    pub data_root: PathBuf,
    pub config_path: PathBuf,
    pub logs_dir: PathBuf,
    pub recordings_dir: PathBuf,
    pub temp_dir: PathBuf,
    pub ffmpeg_path: PathBuf,
    pub ffprobe_path: PathBuf,
    pub disk_status: Option<DiskCheckStatus>,
    pub discovery: Option<DiscoveryReport>,
    pub probe_in_flight: bool,
    pub status_banner: Option<String>,
}

/// Commands dispatched from the UI thread to the background coordinator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiCommand {
    ReprobeFfmpeg,
    ValidateOutputDir(PathBuf),
    SelectView(NavView),
    Shutdown,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn nav_views_count_seven() {
        assert_eq!(NavView::ALL.len(), 7);
        for view in NavView::ALL {
            assert!(!view.label().is_empty());
        }
    }

    #[test]
    fn send_sync_dto_bounds() {
        assert_send_sync::<WindowId>();
        assert_send_sync::<AppSnapshot>();
        assert_send_sync::<UiCommand>();
        assert_send_sync::<DiscoveryReport>();
        assert_send_sync::<DiskCheckStatus>();
    }
}
