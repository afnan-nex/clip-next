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

use crate::storage::AppSettings;
use crate::utils::{
    AppSnapshot, EncoderStatus, NavView, SelectedSource, ThemeMode, WindowCompatibility,
    WindowSourceInfo,
};

const MAX_ICON_CACHE_ENTRIES: usize = 256;

/// Presentation-layer intents emitted by `src/ui/*` views and translated by `src/app.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    ReprobeFfmpeg,
    ValidateOutputDir(PathBuf),
    SaveSettings(Box<AppSettings>),
    SelectView(NavView),
    RefreshSources,
    SelectSource(SelectedSource),
    SetPreviewEnabled(bool),
    RestoreMinimizedWindow(crate::utils::WindowId),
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

/// Dispatch the active navigation view and return any emitted `UiAction`s.
pub fn render_active_view(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    current_view: NavView,
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
    sources_ui: &mut SourcesUiState,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::CentralPanel::default().show(ui, |ui| match current_view {
        NavView::Dashboard => {
            actions.extend(dashboard::render(ui, snapshot, settings));
        }
        NavView::Settings => {
            actions.extend(settings::render(ui, ctx, snapshot, settings));
        }
        NavView::CaptureSources => {
            actions.extend(sources::render(ui, snapshot, sources_ui));
        }
        NavView::AudioSettings => {
            actions.extend(audio::render(ui, snapshot, settings));
        }
        NavView::RecordingSettings => {
            actions.extend(recording::render(ui, snapshot, settings));
        }
        NavView::Compression => {
            actions.extend(compression::render(ui, snapshot, settings));
        }
        NavView::RecordingHistory => {
            actions.extend(history::render(ui, snapshot));
        }
    });

    actions
}
