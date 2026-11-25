pub mod audio;
pub mod compression;
pub mod dashboard;
pub mod history;
pub mod recording;
pub mod settings;
pub mod sources;

use std::path::PathBuf;

use eframe::egui;

use crate::storage::AppSettings;
use crate::utils::{AppSnapshot, EncoderStatus, NavView, ThemeMode};

/// Presentation-layer intents emitted by `src/ui/*` views and translated by `src/app.rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAction {
    ReprobeFfmpeg,
    ValidateOutputDir(PathBuf),
    SaveSettings(Box<AppSettings>),
    SelectView(NavView),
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
            actions.extend(sources::render(ui, snapshot));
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
