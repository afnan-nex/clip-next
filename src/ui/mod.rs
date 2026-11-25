pub mod dashboard;
pub mod settings;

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
        ThemeMode::Dark => ctx.set_theme(egui::Theme::Dark),
        ThemeMode::Light => ctx.set_theme(egui::Theme::Light),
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
    let (text, color) = match status {
        EncoderStatus::Available => ("Available", egui::Color32::from_rgb(60, 179, 113)),
        EncoderStatus::Unavailable => ("Unavailable", egui::Color32::from_rgb(205, 92, 92)),
        EncoderStatus::TimedOut => ("TimedOut", egui::Color32::from_rgb(230, 160, 40)),
        EncoderStatus::Pending => ("Pending", egui::Color32::from_rgb(130, 150, 180)),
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
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::CentralPanel::default().show(ui, |ui| match snapshot.current_view {
        NavView::Dashboard => {
            actions.extend(dashboard::render(ui, snapshot, settings));
        }
        NavView::Settings => {
            actions.extend(settings::render(ui, ctx, snapshot, settings));
        }
        NavView::CaptureSources => {
            ui.heading("Capture Sources");
            ui.separator();
            ui.label("Window & display enumeration, WGC/DXGI/PrintWindow capture, and minimized-window freshness detection are scheduled for Phases 2–3.");
        }
        NavView::AudioSettings => {
            ui.heading("Audio Settings");
            ui.separator();
            ui.label("Independent WASAPI system loopback and microphone configuration is scheduled for Phase 5.");
        }
        NavView::RecordingSettings => {
            ui.heading("Recording Settings");
            ui.separator();
            ui.label("Video container, codec, FPS, and resolution presets are scheduled for Phase 4.");
        }
        NavView::Compression => {
            ui.heading("Compression");
            ui.separator();
            ui.label("Target-file-size two-pass FFmpeg compression is scheduled for Phase 6.");
        }
        NavView::RecordingHistory => {
            ui.heading("Recording History");
            ui.separator();
            ui.label("Recording metadata history and shell actions are scheduled for Phases 6–7.");
        }
    });

    actions
}
