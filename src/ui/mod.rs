pub mod audio;
pub mod compression;
pub mod dashboard;
pub mod history;
pub mod recording;
pub mod settings;
pub mod sources;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use eframe::egui;

use crate::capture::{PreviewSlot, describe_status};
use crate::compression::{
    CompressionRequest, TargetAudioCodec, TargetContainer, TargetSizeUnit, TargetVideoCodec,
};
use crate::storage::AppSettings;
use crate::utils::{
    AppSnapshot, AudioMeterLevel, AudioStreamHealth, CaptureStatus, EncoderStatus, NavView,
    RecordingState, SelectedSource, ThemeMode, WindowCompatibility, WindowSourceInfo,
};

const MAX_ICON_CACHE_ENTRIES: usize = 256;

/// Presentation-layer intents emitted by `src/ui/*` views and translated by `src/app.rs`.
#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    ReprobeFfmpeg,
    ValidateOutputDir(PathBuf),
    SaveSettings(Box<AppSettings>),
    SelectView(NavView),
    RefreshSources,
    RefreshAudioDevices,
    SelectSource(SelectedSource),
    SetPreviewEnabled(bool),
    RestoreMinimizedWindow(crate::utils::WindowId),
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
    CompressHistoryEntry(PathBuf),
    RenameHistoryEntry { id: String, new_name: String },
    DeleteHistoryEntry { id: String, delete_file: bool },
    RelinkHistoryEntry { id: String, new_path: PathBuf },
    OpenLogsFolder,
}

/// Filter options for the Recording History table (`HIS-02`, `D-03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryFilter {
    #[default]
    All,
    Compressed,
    NotCompressed,
    Missing,
}

impl HistoryFilter {
    pub const ALL: [HistoryFilter; 4] = [
        HistoryFilter::All,
        HistoryFilter::Compressed,
        HistoryFilter::NotCompressed,
        HistoryFilter::Missing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HistoryFilter::All => "All",
            HistoryFilter::Compressed => "Compressed",
            HistoryFilter::NotCompressed => "Not Compressed",
            HistoryFilter::Missing => "Missing",
        }
    }
}

/// Persistent UI-thread state for Recording History filtering and modals (`HIS-02`, `D-03`, `D-04`).
#[derive(Debug, Clone, Default)]
pub struct HistoryUiState {
    pub search_query: String,
    pub filter: HistoryFilter,
    /// `(entry_id, draft_filename)` when the Rename modal is open.
    pub rename_target: Option<(String, String)>,
    /// `(entry_id, filename, file_exists)` when the Delete confirmation modal is open.
    pub delete_target: Option<(String, String, bool)>,
}

/// UI-selected compression mode (`CMP-03`, D-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionUiMode {
    TargetSize,
    TargetQuality,
    ReduceByPercentage,
    CustomBitrate,
}

impl CompressionUiMode {
    pub const ALL: [CompressionUiMode; 4] = [
        CompressionUiMode::TargetSize,
        CompressionUiMode::TargetQuality,
        CompressionUiMode::ReduceByPercentage,
        CompressionUiMode::CustomBitrate,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CompressionUiMode::TargetSize => "Target Size",
            CompressionUiMode::TargetQuality => "Target Quality (CRF)",
            CompressionUiMode::ReduceByPercentage => "Reduce by %",
            CompressionUiMode::CustomBitrate => "Custom Bitrate",
        }
    }
}

/// Persistent UI-thread state for the Compression view (`CMP-01`..`CMP-04`, D-06).
pub struct CompressionUiState {
    pub mode: CompressionUiMode,
    pub target_size_value: f64,
    pub target_size_unit: TargetSizeUnit,
    pub target_crf: u8,
    pub reduce_percent: f32,
    pub custom_video_bitrate_kbps: u32,
    pub container: TargetContainer,
    pub video_codec: TargetVideoCodec,
    pub audio_codec: TargetAudioCodec,
    pub audio_bitrate_kbps: u32,
    pub output_dir_override: Option<PathBuf>,
    pub initialized_from_settings: bool,
}

impl Default for CompressionUiState {
    fn default() -> Self {
        Self {
            mode: CompressionUiMode::TargetSize,
            target_size_value: 300.0,
            target_size_unit: TargetSizeUnit::Mb,
            target_crf: 23,
            reduce_percent: 50.0,
            custom_video_bitrate_kbps: 2500,
            container: TargetContainer::Mp4,
            video_codec: TargetVideoCodec::H264,
            audio_codec: TargetAudioCodec::Aac,
            audio_bitrate_kbps: 128,
            output_dir_override: None,
            initialized_from_settings: false,
        }
    }
}

/// UI-thread state for Capture Sources filtering, auto-refresh, and bounded icon texture caching.
pub struct SourcesUiState {
    pub filter_text: String,
    pub show_tool_hidden: bool,
    pub auto_refresh_enabled: bool,
    pub icon_textures: HashMap<u64, egui::TextureHandle>,
}

impl Default for SourcesUiState {
    fn default() -> Self {
        Self {
            filter_text: String::new(),
            show_tool_hidden: false,
            auto_refresh_enabled: true,
            icon_textures: HashMap::new(),
        }
    }
}

impl SourcesUiState {
    /// Evict icon textures absent from the current snapshot and upload new icons up to the 256-entry cap.
    pub fn sync_icon_textures(&mut self, ctx: &egui::Context, windows: &[WindowSourceInfo]) {
        self.prune_and_upload_icons(ctx, windows);
    }

    /// Prune stale icon keys and upload missing `IconBitmap`s into bounded `egui::TextureHandle`s,
    /// prioritizing visible (`!is_tool_or_hidden`) windows first so >256 hidden/tool windows cannot
    /// starve visible application icons.
    pub fn prune_and_upload_icons(&mut self, ctx: &egui::Context, windows: &[WindowSourceInfo]) {
        let active_keys: HashSet<u64> = windows.iter().map(|w| w.icon_key).collect();
        self.icon_textures.retain(|k, _| active_keys.contains(k));

        let prioritized = windows
            .iter()
            .filter(|w| !w.is_tool_or_hidden)
            .chain(windows.iter().filter(|w| w.is_tool_or_hidden));

        for win in prioritized {
            if self.icon_textures.contains_key(&win.icon_key) {
                continue;
            }
            if self.icon_textures.len() >= MAX_ICON_CACHE_ENTRIES {
                break;
            }
            if let Some(icon) = &win.icon {
                let expected_len = (icon.width as usize)
                    .saturating_mul(icon.height as usize)
                    .saturating_mul(4);
                if icon.width == 0 || icon.height == 0 || icon.rgba.len() != expected_len {
                    continue;
                }
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                );
                let handle = ctx.load_texture(
                    format!("win_icon_{}", win.icon_key),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.icon_textures.insert(win.icon_key, handle);
            }
        }
    }
}

/// Apply the configured `ThemeMode` to the `egui::Context`.
pub fn apply_theme(ctx: &egui::Context, theme: ThemeMode) {
    match theme {
        ThemeMode::Dark => {
            ctx.set_theme(egui::Theme::Dark);
            ctx.set_visuals(egui::Visuals::dark());
        }
        ThemeMode::Light => {
            let mut visuals = egui::Visuals::light();
            let text_primary = egui::Color32::from_rgb(24, 28, 34);
            let text_secondary = egui::Color32::from_rgb(75, 85, 99);
            let text_active = egui::Color32::from_rgb(17, 24, 39);
            visuals.override_text_color = Some(text_primary);
            visuals.weak_text_color = Some(text_secondary);
            visuals.widgets.noninteractive.fg_stroke.color = text_primary;
            visuals.widgets.inactive.fg_stroke.color = egui::Color32::from_rgb(31, 41, 55);
            visuals.widgets.hovered.fg_stroke.color = text_active;
            visuals.widgets.active.fg_stroke.color = text_active;
            ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
            ctx.set_theme(egui::Theme::Light);
            ctx.set_visuals(visuals);
        }
    }
}

/// Theme-aware `(ok, warn, error, muted)` colors with high contrast in both Dark and Light modes.
pub fn semantic_colors(ui: &egui::Ui) -> (egui::Color32, egui::Color32, egui::Color32, egui::Color32) {
    if ui.visuals().dark_mode {
        (
            egui::Color32::from_rgb(60, 179, 113),
            egui::Color32::from_rgb(230, 160, 40),
            egui::Color32::from_rgb(220, 70, 70),
            egui::Color32::from_rgb(150, 165, 185),
        )
    } else {
        (
            egui::Color32::from_rgb(21, 128, 61),
            egui::Color32::from_rgb(180, 83, 9),
            egui::Color32::from_rgb(185, 28, 28),
            egui::Color32::from_rgb(71, 85, 105),
        )
    }
}

/// Render the 7-view left navigation sidebar (`D-04`).
pub fn render_sidebar(ui: &mut egui::Ui, current: &mut NavView) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::Panel::left("nav_sidebar")
        .resizable(false)
        .exact_size(190.0)
        .show(ui, |ui| {
            ui.add_space(10.0);
            ui.heading("Universal Recorder");
            ui.separator();
            ui.add_space(4.0);

            for view in NavView::ALL {
                let selected = *current == view;
                let button = egui::Button::new(view.label())
                    .selected(selected)
                    .min_size(egui::vec2(ui.available_width(), 30.0));
                if ui.add(button).clicked() && !selected {
                    *current = view;
                    actions.push(UiAction::SelectView(view));
                }
            }
        });

    actions
}

/// Render a compact colored status badge for a probed FFmpeg encoder.
pub fn encoder_status_badge(ui: &mut egui::Ui, status: &EncoderStatus) {
    let (ok, warn, err, muted) = semantic_colors(ui);
    let (text, color) = match status {
        EncoderStatus::Available => ("Available", ok),
        EncoderStatus::Unavailable => ("Unavailable", err),
        EncoderStatus::TimedOut => ("TimedOut", warn),
        EncoderStatus::Pending => ("Pending", muted),
    };
    ui.colored_label(color, text);
}

/// Single-slot GPU texture presenter reusing one `egui::TextureHandle` via `TextureHandle::set` (`D-05`).
#[derive(Default)]
pub struct PreviewPresenter {
    texture: Option<egui::TextureHandle>,
}

impl PreviewPresenter {
    /// Synchronizes the reused `egui::TextureHandle` from the capacity-1 `PreviewSlot` without blocking.
    pub fn sync_from_slot(&mut self, ctx: &egui::Context, slot: &PreviewSlot) {
        if !slot.is_enabled() {
            self.texture = None;
            return;
        }

        let Some(frame) = slot.take_if_dirty() else {
            return;
        };

        let expected_len = (frame.width as usize)
            .saturating_mul(frame.height as usize)
            .saturating_mul(4);
        if frame.width == 0 || frame.height == 0 || frame.rgba.len() != expected_len {
            return;
        }

        let target_size = [frame.width as usize, frame.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(target_size, &frame.rgba);

        if let Some(tex) = &mut self.texture
            && tex.size() == target_size
        {
            tex.set(image, egui::TextureOptions::LINEAR);
        } else {
            self.texture = Some(ctx.load_texture(
                "live_preview",
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
    }

    /// Returns the active preview texture handle, if any frame has been uploaded.
    pub fn texture(&self) -> Option<&egui::TextureHandle> {
        self.texture.as_ref()
    }
}

/// Format elapsed milliseconds into `HH:MM:SS`.
pub fn format_elapsed_ms(elapsed_ms: u64) -> String {
    let total_secs = elapsed_ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hours:02}:{mins:02}:{secs:02}")
}

/// Returns `true` when recording can be started from the current `AppSnapshot`.
pub fn can_start_recording(snapshot: &AppSnapshot) -> bool {
    let disk_ok = snapshot
        .disk_status
        .as_ref()
        .is_none_or(|d| d.writable && d.sufficient);
    !snapshot.recording_state.is_active() && snapshot.selected_source.is_some() && disk_ok
}

/// Render a compact colored status badge for all 9 `RecordingState` lifecycle states (`D-05`).
pub fn recording_state_badge(ui: &mut egui::Ui, state: RecordingState) {
    let (ok, warn, err, muted) = semantic_colors(ui);
    let rec_color = if ui.visuals().dark_mode {
        egui::Color32::from_rgb(235, 75, 75)
    } else {
        egui::Color32::from_rgb(185, 28, 28)
    };
    let color = match state {
        RecordingState::Idle => muted,
        RecordingState::Initializing
        | RecordingState::Paused
        | RecordingState::Stopping
        | RecordingState::Finalizing
        | RecordingState::Recovering => warn,
        RecordingState::Recording => rec_color,
        RecordingState::Completed => ok,
        RecordingState::Failed => err,
    };
    ui.colored_label(color, format!("[{}]", state.label()));
}

/// Render crash-recovery / fallback notice banner with optional software-encoder retry and dismiss actions.
pub fn render_recording_notice_banner(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    if snapshot.recording_notice.is_none()
        && snapshot.recovery_file_path.is_none()
        && !snapshot.can_retry_software
    {
        return actions;
    }

    let (_, warn, err, _) = semantic_colors(ui);
    let accent = if snapshot.recording_state == RecordingState::Failed {
        err
    } else {
        warn
    };

    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(accent, "Recording Notice:");
            if let Some(notice) = &snapshot.recording_notice {
                ui.label(notice);
            }
        });

        if let Some(recovery_path) = &snapshot.recovery_file_path {
            ui.small(format!(
                "Preserved / recovered file: {}",
                recovery_path.display()
            ));
        }

        ui.horizontal_wrapped(|ui| {
            if snapshot.can_retry_software
                && !snapshot.recording_state.is_active()
                && ui.button("Retry with Software Encoder").clicked()
            {
                actions.push(UiAction::RetrySoftwareRecording);
            }
            if ui.button("Dismiss").clicked() {
                actions.push(UiAction::DismissRecordingNotice);
            }
        });
    });

    actions
}

/// Render a compact colored status badge for all 6 canonical `CaptureStatus` states (`CAP-04`, `D-03`, `D-05`).
pub fn capture_status_badge(ui: &mut egui::Ui, status: CaptureStatus) {
    let (ok, warn, err, muted) = semantic_colors(ui);
    let (frozen_color, interrupted_color) = if ui.visuals().dark_mode {
        (
            egui::Color32::from_rgb(235, 110, 45),
            egui::Color32::from_rgb(210, 80, 140),
        )
    } else {
        (
            egui::Color32::from_rgb(194, 65, 12),
            egui::Color32::from_rgb(157, 23, 77),
        )
    };

    let color = match status {
        CaptureStatus::Available => muted,
        CaptureStatus::Active => ok,
        CaptureStatus::Limited => warn,
        CaptureStatus::Frozen => frozen_color,
        CaptureStatus::Unsupported => err,
        CaptureStatus::Interrupted => interrupted_color,
    };

    ui.colored_label(color, format!("[{}]", status.label()));
}

/// Render the shared live preview panel (`D-01`, `D-03`, `D-05`) for Dashboard (`compact = false`)
/// and Capture Sources (`compact = true`).
pub fn render_live_preview_panel(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    preview_presenter: &PreviewPresenter,
    compact: bool,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(ui.available_width());

        ui.horizontal(|ui| {
            ui.strong(if compact {
                "Live Preview"
            } else {
                "Live Capture Preview"
            });
            capture_status_badge(ui, snapshot.capture_status);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let toggle_label = if snapshot.preview_enabled {
                    "Disable Preview"
                } else {
                    "Enable Preview"
                };
                if ui.button(toggle_label).clicked() {
                    actions.push(UiAction::SetPreviewEnabled(!snapshot.preview_enabled));
                }

                if snapshot.capture_status == CaptureStatus::Frozen
                    && snapshot.capture_metrics.restore_suggested
                    && let Some(SelectedSource::Window(win)) = &snapshot.selected_source
                    && ui.button("Restore Window").clicked()
                {
                    actions.push(UiAction::RestoreMinimizedWindow(win.id));
                }
            });
        });

        ui.separator();

        let metrics = &snapshot.capture_metrics;
        let dimensions = if metrics.source_width > 0 && metrics.source_height > 0 {
            format!("{}x{}", metrics.source_width, metrics.source_height)
        } else {
            "—".to_string()
        };
        let last_fresh = match metrics.last_fresh_frame_ms {
            Some(ms) if ms >= 1000 => format!("{:.1}s ago", ms as f64 / 1000.0),
            Some(ms) => format!("{ms}ms ago"),
            None => "—".to_string(),
        };

        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Capture FPS: {:.1}", metrics.capture_fps));
            ui.label("·");
            ui.label(format!("Source Dimensions: {dimensions}"));
            ui.label("·");
            ui.label(format!("Active Backend: {}", metrics.active_backend.label()));
            ui.label("·");
            ui.label(format!("Last Fresh Frame: {last_fresh}"));
        });

        let desc = describe_status(
            snapshot.capture_status,
            metrics.active_backend,
            metrics.restore_suggested,
        );
        ui.small(desc.guidance);
        ui.add_space(6.0);

        if !snapshot.preview_enabled {
            ui.weak("Preview disabled. Click Enable Preview to resume live frames.");
        } else if snapshot.selected_source.is_none() {
            ui.weak("Select a window or display source to start live preview.");
        } else if let Some(tex) = preview_presenter.texture() {
            let max_w = ui
                .available_width()
                .min(if compact { 360.0 } else { 640.0 })
                .max(160.0);
            let max_h = if compact { 180.0 } else { 320.0 };
            ui.add(
                egui::Image::new(tex)
                    .max_size(egui::vec2(max_w, max_h))
                    .maintain_aspect_ratio(true),
            );
        } else {
            ui.weak("Waiting for first captured frame...");
        }
    });

    actions
}

/// Render a compact colored compatibility badge for an enumerated window source.
pub fn window_compatibility_badge(ui: &mut egui::Ui, compat: WindowCompatibility) {
    let (ok, warn, err, _) = semantic_colors(ui);
    let color = match compat {
        WindowCompatibility::Ready => ok,
        WindowCompatibility::MinimizedExperimental => warn,
        WindowCompatibility::ElevatedUipi => err,
    };
    ui.colored_label(color, compat.label());
}

/// Format a byte count into human-readable `GB` or `MB`.
pub fn format_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GB", b / GIB)
    } else {
        format!("{:.1} MB", b / MIB)
    }
}

/// Convert linear amplitude `[0.0, 1.0]` to normalized `[0.0, 1.0]` meter fill over `[-60 dB, 0 dB]`.
fn linear_to_meter_fraction(linear: f32) -> (f32, f32) {
    if !linear.is_finite() {
        return (0.0, -60.0);
    }
    let clamped = linear.clamp(0.0, 1.0);
    if clamped <= 1e-6 {
        return (0.0, -60.0);
    }
    let db = (20.0 * clamped.log10()).clamp(-60.0, 0.0);
    ((db + 60.0) / 60.0, db)
}

/// Render a compact colored badge for an `AudioStreamHealth` state (`AUD-04`, `D-04`).
pub fn audio_health_badge(ui: &mut egui::Ui, health: &AudioStreamHealth) {
    let (ok, warn, err, muted) = semantic_colors(ui);
    let color = match health {
        AudioStreamHealth::Disabled => muted,
        AudioStreamHealth::Active => ok,
        AudioStreamHealth::IdleSilence => muted,
        AudioStreamHealth::DisconnectedRecovering => warn,
        AudioStreamHealth::Error(_) => err,
    };
    ui.colored_label(color, format!("[{}]", health.label()));
}

/// Render a stereo live Peak/RMS audio meter bar with health status (`AUD-03`, `D-04`).
pub fn render_audio_meter_bar(
    ui: &mut egui::Ui,
    label: &str,
    meter: &AudioMeterLevel,
    health: &AudioStreamHealth,
) {
    let (ok, warn, err, _) = semantic_colors(ui);
    let peak_max = meter.peak_l.max(meter.peak_r);
    let (_, peak_db) = linear_to_meter_fraction(peak_max);

    ui.horizontal(|ui| {
        ui.strong(label);
        audio_health_badge(ui, health);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let db_text = if peak_max <= 1e-4 {
                "-∞ dB".to_string()
            } else {
                format!("{peak_db:.1} dB")
            };
            ui.monospace(db_text);
        });
    });

    let bar_height = 14.0;
    let desired_size = egui::vec2(ui.available_width().max(120.0), bar_height);
    let (rect, _resp) = ui.allocate_exact_size(desired_size, egui::Sense::hover());

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let bg_color = if ui.visuals().dark_mode {
            egui::Color32::from_rgb(30, 34, 42)
        } else {
            egui::Color32::from_rgb(226, 232, 240)
        };
        painter.rect_filled(rect, 3.0, bg_color);

        let half_h = (rect.height() - 2.0) * 0.5;
        let channels = [
            (
                egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), half_h)),
                meter.rms_l,
                meter.peak_l,
            ),
            (
                egui::Rect::from_min_size(
                    egui::pos2(rect.min.x, rect.min.y + half_h + 2.0),
                    egui::vec2(rect.width(), half_h),
                ),
                meter.rms_r,
                meter.peak_r,
            ),
        ];

        for (ch_rect, rms, peak) in channels {
            let (rms_frac, _) = linear_to_meter_fraction(rms);
            let (peak_frac, peak_ch_db) = linear_to_meter_fraction(peak);

            let bar_color = if peak_ch_db > -3.0 {
                err
            } else if peak_ch_db > -12.0 {
                warn
            } else {
                ok
            };

            if rms_frac > 0.0 {
                let rms_rect = egui::Rect::from_min_size(
                    ch_rect.min,
                    egui::vec2(ch_rect.width() * rms_frac, ch_rect.height()),
                );
                painter.rect_filled(rms_rect, 2.0, bar_color);
            }

            if peak_frac > 0.0 {
                let peak_x = ch_rect.min.x + ch_rect.width() * peak_frac;
                let peak_rect = egui::Rect::from_min_size(
                    egui::pos2((peak_x - 2.0).max(ch_rect.min.x), ch_rect.min.y),
                    egui::vec2(2.0, ch_rect.height()),
                );
                painter.rect_filled(peak_rect, 1.0, bar_color.linear_multiply(1.35));
            }
        }
    }
}

/// Render a compact audio mode, mute/warning indicator, and live peak/RMS meter summary (`D-04`).
pub fn render_compact_audio_summary(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    settings: &AppSettings,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let (_, warn_color, _, _) = semantic_colors(ui);

    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.strong("Audio:");
            let effective_mode = settings.audio.effective_output_mode();
            ui.label(format!(
                "Mode: {} · {} Hz",
                effective_mode.label(),
                settings.audio.sample_rate
            ));
            if settings.audio.system_audio_muted {
                ui.colored_label(warn_color, "[System Muted]");
            }
            if settings.audio.microphone_muted {
                ui.colored_label(warn_color, "[Mic Muted]");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Audio Settings").clicked() {
                    actions.push(UiAction::SelectView(NavView::AudioSettings));
                }
            });
        });

        if let Some(warning) = &snapshot.audio_telemetry.warning {
            ui.colored_label(warn_color, format!("Warning: {warning}"));
        }

        ui.separator();
        ui.columns(2, |cols| {
            render_audio_meter_bar(
                &mut cols[0],
                "System Audio",
                &snapshot.audio_telemetry.system_meter,
                &snapshot.audio_telemetry.system_health,
            );
            render_audio_meter_bar(
                &mut cols[1],
                "Microphone",
                &snapshot.audio_telemetry.mic_meter,
                &snapshot.audio_telemetry.mic_health,
            );
        });
    });

    actions
}

/// Dispatch the active navigation view and return any emitted `UiAction`s.
#[allow(clippy::too_many_arguments)]
pub fn render_active_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    current_view: NavView,
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
    sources_ui: &mut SourcesUiState,
    compression_ui: &mut CompressionUiState,
    history_ui: &mut HistoryUiState,
    preview_presenter: &PreviewPresenter,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::CentralPanel::default().show(ui, |ui| match current_view {
        NavView::Dashboard => {
            actions.extend(dashboard::render(ui, snapshot, settings, preview_presenter));
        }
        NavView::Settings => {
            actions.extend(settings::render(ui, ctx, snapshot, settings));
        }
        NavView::CaptureSources => {
            actions.extend(sources::render(ui, snapshot, sources_ui, preview_presenter));
        }
        NavView::AudioSettings => {
            actions.extend(audio::render(ui, snapshot, settings));
        }
        NavView::RecordingSettings => {
            actions.extend(recording::render(ui, snapshot, settings));
        }
        NavView::Compression => {
            actions.extend(compression::render(ui, snapshot, settings, compression_ui));
        }
        NavView::RecordingHistory => {
            let _ = history_ui;
            actions.extend(history::render(ui, snapshot));
        }
    });

    actions
}
