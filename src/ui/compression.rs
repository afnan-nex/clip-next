use eframe::egui;

use crate::storage::AppSettings;
use crate::ui::UiAction;
use crate::utils::AppSnapshot;

const COMPRESSION_MODES: [(&str, &str); 2] = [
    ("target_size", "Target File Size (Two-Pass)"),
    ("quality", "Constant Quality (CRF)"),
];
const TARGET_UNITS: [&str; 2] = ["MB", "GB"];
const AUDIO_BITRATES: [u32; 5] = [96, 128, 192, 256, 320];

/// Render the Compression view bound to `settings.compression` with Phase 6 engine boundary.
pub fn render(
    ui: &mut egui::Ui,
    _snapshot: &AppSnapshot,
    settings: &mut AppSettings,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let mut changed = false;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Compression");
        ui.label("Configure default target-file-size and audio bitrate presets for post-recording compression.");
        ui.add_space(8.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Persisted Compression Defaults");
            ui.separator();

            egui::Grid::new("compression_settings_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Default mode:");
                    let prev_mode = settings.compression.default_mode.clone();
                    let current_mode_label = COMPRESSION_MODES
                        .iter()
                        .find(|(id, _)| *id == settings.compression.default_mode)
                        .map(|(_, label)| (*label).to_owned())
                        .unwrap_or_else(|| settings.compression.default_mode.clone());

                    egui::ComboBox::from_id_salt("compression_mode_combo")
                        .selected_text(current_mode_label)
                        .show_ui(ui, |ui| {
                            for (id, label) in COMPRESSION_MODES {
                                ui.selectable_value(
                                    &mut settings.compression.default_mode,
                                    id.to_owned(),
                                    label,
                                );
                            }
                        });
                    if settings.compression.default_mode != prev_mode {
                        changed = true;
                    }
                    ui.end_row();

                    ui.label("Target file size:");
                    ui.horizontal(|ui| {
                        let size_resp = ui.add(
                            egui::DragValue::new(&mut settings.compression.target_size)
                                .range(1..=100_000)
                                .speed(1.0),
                        );
                        if size_resp.drag_stopped()
                            || size_resp.lost_focus()
                            || (size_resp.changed() && !size_resp.dragged())
                        {
                            changed = true;
                        }

                        let prev_unit = settings.compression.target_unit.clone();
                        egui::ComboBox::from_id_salt("compression_unit_combo")
                            .selected_text(&settings.compression.target_unit)
                            .width(64.0)
                            .show_ui(ui, |ui| {
                                for unit in TARGET_UNITS {
                                    ui.selectable_value(
                                        &mut settings.compression.target_unit,
                                        unit.to_owned(),
                                        unit,
                                    );
                                }
                            });
                        if settings.compression.target_unit != prev_unit {
                            changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Audio bitrate:");
                    let prev_bitrate = settings.compression.audio_bitrate;
                    egui::ComboBox::from_id_salt("compression_audio_bitrate_combo")
                        .selected_text(format!("{} kbps", settings.compression.audio_bitrate))
                        .show_ui(ui, |ui| {
                            for bitrate in AUDIO_BITRATES {
                                ui.selectable_value(
                                    &mut settings.compression.audio_bitrate,
                                    bitrate,
                                    format!("{bitrate} kbps"),
                                );
                            }
                        });
                    if settings.compression.audio_bitrate != prev_bitrate {
                        changed = true;
                    }
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save Compression Defaults").clicked() || changed {
                    actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
                }
            });
        });

        ui.add_space(10.0);

        // Honest Phase 6 capability card
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Phase 6 Compression Engine Scope");
            ui.separator();
            ui.label(
                "Compression defaults persist atomically to config/settings.json. FFprobe media duration/bitrate inspection, target-size two-pass bitrate calculation, and live FFmpeg progress execution arrive in Phase 6 (CMP-01..CMP-04).",
            );
        });
    });

    actions
}
