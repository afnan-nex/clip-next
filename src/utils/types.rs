use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::compression::{CompressionRequest, CompressionResult, MediaProbeSummary};
pub use crate::recorder::state::{QualityPreset, RecordingState, RecordingTelemetry};

/// Cross-thread safe window identifier wrapping a Win32 `HWND` (`isize` instead of `*mut c_void`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WindowId(pub isize);

/// Screen-space bounding rectangle in physical/logical coordinates without Win32 `RECT` types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SourceRect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// Extracted application icon pixel buffer in unmultiplied RGBA32 byte order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IconBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Honest static compatibility badge for a window source before live Phase 3 capture probing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WindowCompatibility {
    Ready,
    MinimizedExperimental,
    ElevatedUipi,
}

impl WindowCompatibility {
    /// Human-readable compatibility badge label.
    pub fn label(&self) -> &'static str {
        match self {
            WindowCompatibility::Ready => "Ready",
            WindowCompatibility::MinimizedExperimental => "Minimized (Experimental)",
            WindowCompatibility::ElevatedUipi => "Elevated (UIPI)",
        }
    }
}

/// POD metadata for an enumerated Win32/UWP application window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSourceInfo {
    pub id: WindowId,
    pub title: String,
    pub process_name: String,
    pub exe_path: Option<String>,
    pub pid: u32,
    pub bounds: SourceRect,
    pub is_minimized: bool,
    pub is_visible: bool,
    pub is_tool_or_hidden: bool,
    pub is_elevated: bool,
    pub compatibility: WindowCompatibility,
    pub icon: Option<IconBitmap>,
    pub icon_key: u64,
    pub z_order: usize,
}

/// Target identifier for a display capture source (`EntireDesktop` or a specific `HMONITOR` handle).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DisplayTarget {
    EntireDesktop,
    Monitor(isize),
}

/// POD metadata for an enumerated display or virtual desktop target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplaySourceInfo {
    pub target: DisplayTarget,
    pub name: String,
    pub device_name: String,
    pub bounds: SourceRect,
    pub dpi: u32,
    pub scale_percent: u32,
    pub is_primary: bool,
}

/// Currently selected capture source (either a window or a display).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelectedSource {
    Window(WindowSourceInfo),
    Display(DisplaySourceInfo),
}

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

/// Live capture health and readiness status across all 6 canonical states (CAP-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CaptureStatus {
    #[default]
    Available,
    Active,
    Limited,
    Frozen,
    Unsupported,
    Interrupted,
}

impl CaptureStatus {
    /// Human-readable status badge label.
    pub fn label(&self) -> &'static str {
        match self {
            CaptureStatus::Available => "Available",
            CaptureStatus::Active => "Active",
            CaptureStatus::Limited => "Limited",
            CaptureStatus::Frozen => "Frozen",
            CaptureStatus::Unsupported => "Unsupported",
            CaptureStatus::Interrupted => "Interrupted",
        }
    }
}

/// Active native capture backend currently driving the session (D-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ActiveBackend {
    #[default]
    None,
    Wgc,
    Dxgi,
    PrintWindow,
}

impl ActiveBackend {
    /// Human-readable backend label.
    pub fn label(&self) -> &'static str {
        match self {
            ActiveBackend::None => "None",
            ActiveBackend::Wgc => "WGC",
            ActiveBackend::Dxgi => "DXGI",
            ActiveBackend::PrintWindow => "PrintWindow",
        }
    }
}

/// Live capture telemetry exposed to Dashboard and Capture Sources (D-05).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct CaptureMetrics {
    pub capture_fps: f32,
    pub source_width: u32,
    pub source_height: u32,
    pub active_backend: ActiveBackend,
    pub last_fresh_frame_ms: Option<u64>,
    pub dropped_frames: u64,
    pub restore_suggested: bool,
}

/// Downscaled unmultiplied RGBA32 frame ready for single-slot `egui::TextureHandle::set`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// User-selectable audio output routing mode for recordings (`AUD-06`, `D-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioOutputMode {
    Combined,
    #[default]
    SeparateTracks,
    SystemOnly,
    MicOnly,
    None,
}

impl AudioOutputMode {
    /// All 5 supported audio output modes in UI display order.
    pub const ALL: [AudioOutputMode; 5] = [
        AudioOutputMode::Combined,
        AudioOutputMode::SeparateTracks,
        AudioOutputMode::SystemOnly,
        AudioOutputMode::MicOnly,
        AudioOutputMode::None,
    ];

    /// Human-readable label for UI selectors and telemetry.
    pub fn label(&self) -> &'static str {
        match self {
            AudioOutputMode::Combined => "Combined",
            AudioOutputMode::SeparateTracks => "Separate tracks",
            AudioOutputMode::SystemOnly => "System only",
            AudioOutputMode::MicOnly => "Mic only",
            AudioOutputMode::None => "None",
        }
    }

    /// Whether this mode captures/muxes system playback audio.
    pub fn uses_system(&self) -> bool {
        matches!(
            self,
            AudioOutputMode::Combined | AudioOutputMode::SeparateTracks | AudioOutputMode::SystemOnly
        )
    }

    /// Whether this mode captures/muxes microphone audio.
    pub fn uses_mic(&self) -> bool {
        matches!(
            self,
            AudioOutputMode::Combined | AudioOutputMode::SeparateTracks | AudioOutputMode::MicOnly
        )
    }
}

/// POD metadata for an enumerated Windows WASAPI playback or microphone endpoint (`AUD-01`, `AUD-02`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub friendly_name: String,
    pub is_default: bool,
    pub is_playback: bool,
}

/// Lock-free stereo peak and RMS level snapshot in normalized linear `[0.0, 1.0]` amplitude (`AUD-03`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct AudioMeterLevel {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
}

/// Live health state of an independent WASAPI audio capture stream (`AUD-04`, `AUD-05`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AudioStreamHealth {
    #[default]
    Disabled,
    Active,
    IdleSilence,
    DisconnectedRecovering,
    Error(String),
}

impl AudioStreamHealth {
    /// Human-readable status label for UI badges.
    pub fn label(&self) -> &'static str {
        match self {
            AudioStreamHealth::Disabled => "Disabled",
            AudioStreamHealth::Active => "Active",
            AudioStreamHealth::IdleSilence => "Idle (Silence)",
            AudioStreamHealth::DisconnectedRecovering => "Disconnected (Recovering)",
            AudioStreamHealth::Error(_) => "Error",
        }
    }
}

/// Combined audio metering and health telemetry published to `AppSnapshot` (`D-04`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AudioTelemetrySnapshot {
    pub system_health: AudioStreamHealth,
    pub mic_health: AudioStreamHealth,
    pub system_meter: AudioMeterLevel,
    pub mic_meter: AudioMeterLevel,
    pub warning: Option<String>,
}

/// Lifecycle state of the background media inspection / compression job (`CMP-01`..`CMP-04`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CompressionJobState {
    #[default]
    Idle,
    Probing,
    Running,
    Completed,
    Cancelled,
    Failed,
}

impl CompressionJobState {
    /// Human-readable status label for UI badges.
    pub fn label(&self) -> &'static str {
        match self {
            CompressionJobState::Idle => "Idle",
            CompressionJobState::Probing => "Probing...",
            CompressionJobState::Running => "Compressing...",
            CompressionJobState::Completed => "Completed",
            CompressionJobState::Cancelled => "Cancelled",
            CompressionJobState::Failed => "Failed",
        }
    }
}

/// Snapshot of active media probe, compression progress, and final verification (`CMP-01`..`CMP-04`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompressionSnapshot {
    pub selected_input: Option<PathBuf>,
    pub probe: Option<MediaProbeSummary>,
    pub probe_error: Option<String>,
    pub job_state: CompressionJobState,
    pub progress_fraction: f32,
    pub pass_label: String,
    pub last_result: Option<CompressionResult>,
    pub error_message: Option<String>,
    pub output_disk_status: Option<DiskCheckStatus>,
}

/// History entry paired with off-UI-thread `file_exists` status (`HIS-02`, `D-04`).
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntryStatus {
    pub entry: crate::storage::HistoryEntry,
    pub file_exists: bool,
}

/// Immutable state snapshot published from background coordinator to the UI thread.
#[derive(Debug, Clone, PartialEq)]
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
    pub windows: Vec<WindowSourceInfo>,
    pub displays: Vec<DisplaySourceInfo>,
    pub selected_source: Option<SelectedSource>,
    pub selected_window_missing: bool,
    pub enumeration_in_flight: bool,
    pub last_enumerated_at: Option<String>,
    pub capture_status: CaptureStatus,
    pub capture_metrics: CaptureMetrics,
    pub preview_enabled: bool,
    pub recording_state: RecordingState,
    pub recording_telemetry: RecordingTelemetry,
    pub recording_notice: Option<String>,
    pub recovery_file_path: Option<PathBuf>,
    pub can_retry_software: bool,
    pub playback_devices: Vec<AudioDeviceInfo>,
    pub mic_devices: Vec<AudioDeviceInfo>,
    pub audio_telemetry: AudioTelemetrySnapshot,
    pub compression: CompressionSnapshot,
    pub history_entries: Vec<HistoryEntryStatus>,
}

/// Commands dispatched from the UI thread to the background coordinator.
#[derive(Debug, Clone, PartialEq)]
pub enum UiCommand {
    ReprobeFfmpeg,
    ValidateOutputDir(PathBuf),
    SelectView(NavView),
    RefreshSources,
    RefreshAudioDevices,
    SelectSource(SelectedSource),
    SetPreviewEnabled(bool),
    RestoreMinimizedWindow(WindowId),
    StartRecording,
    PauseRecording,
    ResumeRecording,
    StopRecording,
    RetrySoftwareRecording,
    DismissRecordingNotice,
    InspectMedia(PathBuf),
    StartCompression(CompressionRequest),
    CancelCompression,
    ClearCompressionResult,
    RefreshHistory,
    OpenHistoryFile(PathBuf),
    OpenHistoryFolder(PathBuf),
    PlayHistoryFile(PathBuf),
    RenameHistoryEntry { id: String, new_name: String },
    DeleteHistoryEntry { id: String, delete_file: bool },
    RelinkHistoryEntry { id: String, new_path: PathBuf },
    OpenLogsFolder,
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
        assert_send_sync::<SourceRect>();
        assert_send_sync::<IconBitmap>();
        assert_send_sync::<WindowCompatibility>();
        assert_send_sync::<WindowSourceInfo>();
        assert_send_sync::<DisplayTarget>();
        assert_send_sync::<DisplaySourceInfo>();
        assert_send_sync::<SelectedSource>();
        assert_send_sync::<AppSnapshot>();
        assert_send_sync::<UiCommand>();
        assert_send_sync::<DiscoveryReport>();
        assert_send_sync::<DiskCheckStatus>();
        assert_send_sync::<CaptureStatus>();
        assert_send_sync::<ActiveBackend>();
        assert_send_sync::<CaptureMetrics>();
        assert_send_sync::<PreviewFrame>();
        assert_send_sync::<RecordingState>();
        assert_send_sync::<QualityPreset>();
        assert_send_sync::<RecordingTelemetry>();
        assert_send_sync::<AudioOutputMode>();
        assert_send_sync::<AudioDeviceInfo>();
        assert_send_sync::<AudioMeterLevel>();
        assert_send_sync::<AudioStreamHealth>();
        assert_send_sync::<AudioTelemetrySnapshot>();
        assert_send_sync::<CompressionJobState>();
        assert_send_sync::<CompressionSnapshot>();
    }

    #[test]
    fn capture_status_and_backend_labels() {
        assert_eq!(CaptureStatus::default(), CaptureStatus::Available);
        assert_eq!(CaptureStatus::Available.label(), "Available");
        assert_eq!(CaptureStatus::Active.label(), "Active");
        assert_eq!(CaptureStatus::Limited.label(), "Limited");
        assert_eq!(CaptureStatus::Frozen.label(), "Frozen");
        assert_eq!(CaptureStatus::Unsupported.label(), "Unsupported");
        assert_eq!(CaptureStatus::Interrupted.label(), "Interrupted");

        assert_eq!(ActiveBackend::default(), ActiveBackend::None);
        assert_eq!(ActiveBackend::None.label(), "None");
        assert_eq!(ActiveBackend::Wgc.label(), "WGC");
        assert_eq!(ActiveBackend::Dxgi.label(), "DXGI");
        assert_eq!(ActiveBackend::PrintWindow.label(), "PrintWindow");
    }
}
