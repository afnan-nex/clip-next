use eframe::egui;

use crate::storage::AppSettings;
use crate::ui::UiAction;
use crate::utils::AppSnapshot;

const SAMPLE_RATES: [u32; 2] = [44100, 48000];

/// Render the Audio Settings view displaying persisted `settings.audio` and Phase 5 WASAPI boundary.
pub fn render(
    ui: &mut egui::Ui,
    _snapshot: &AppSnapshot,
    settings: &mut AppSettings,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let mut changed = false;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Audio Settings");
        ui.label("Configure independent system loopback and microphone capture defaults.");
        ui.add_space(8.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Capture Channels & Persisted Defaults");
            ui.separator();

            egui::Grid::new("audio_settings_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("System audio (loopback):");
                    if ui
                        .checkbox(
                            &mut settings.audio.system_audio_enabled,
                            "Record desktop / system audio",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.end_row();

                    ui.label("System audio device:");
                    ui.monospace(&settings.audio.system_audio_device);
                    ui.end_row();

                    ui.label("Microphone input:");
                    if ui
                        .checkbox(
                            &mut settings.audio.microphone_enabled,
                            "Record microphone input",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.end_row();

                    ui.label("Microphone device:");
                    ui.monospace(&settings.audio.microphone_device);
                    ui.end_row();

                    ui.label("Track layout:");
                    if ui
                        .checkbox(
                            &mut settings.audio.separate_audio_tracks,
                            "Keep system audio and microphone on separate tracks",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.end_row();

                    ui.label("Target sample rate:");
                    let prev_rate = settings.audio.sample_rate;
                    egui::ComboBox::from_id_salt("audio_sample_rate_combo")
                        .selected_text(format!("{} Hz", settings.audio.sample_rate))
                        .show_ui(ui, |ui| {
                            for rate in SAMPLE_RATES {
                                ui.selectable_value(
                                    &mut settings.audio.sample_rate,
                                    rate,
                                    format!("{rate} Hz"),
                                );
                            }
                        });
                    if settings.audio.sample_rate != prev_rate {
                        changed = true;
                    }
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save Audio Settings").clicked() || changed {
                    actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
                }
            });
        });

        ui.add_space(10.0);

        // Honest Phase 5 WASAPI notice
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Phase 5 WASAPI Audio Engine Scope");
            ui.separator();
            ui.label(
                "Persisted audio preferences are saved atomically to config/settings.json. Live WASAPI endpoint enumeration, real-time dB peak meters, lock-free ring buffers, and rubato sample-rate normalization arrive in Phase 5 (AUD-01..AUD-06).",
            );
        });
    });

    actions
}
