use std::path::PathBuf;

use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::storage::AppSettings;
use crate::ui::{UiAction, apply_theme, encoder_status_badge, format_bytes};
use crate::utils::{AppSnapshot, ThemeMode};

/// Render the Settings view: theme switcher, STA `rfd` output folder picker,
/// live disk validation, resolved `AppPaths` readout, and `egui_extras::TableBuilder` encoder matrix.
pub fn render(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Settings");
        ui.label("Appearance, output storage validation, resolved application paths, and encoder diagnostics.");
        ui.add_space(8.0);

        // 1. Appearance / Theme
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Appearance");
            ui.separator();

            let previous_theme = settings.general.theme;
            ui.horizontal(|ui| {
                ui.label("Theme:");
                ui.selectable_value(&mut settings.general.theme, ThemeMode::Dark, "Dark");
                ui.selectable_value(&mut settings.general.theme, ThemeMode::Light, "Light");
            });

            if settings.general.theme != previous_theme {
                apply_theme(ctx, settings.general.theme);
                actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
            }
        });

        ui.add_space(10.0);

        // 2. Output Directory & Disk Guard (STA native rfd dialog)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Output Directory & Disk Space Guard");
            ui.separator();

            let mut dir_text = settings
                .recording
                .output_directory
                .to_string_lossy()
                .into_owned();

            ui.horizontal(|ui| {
                ui.label("Output folder:");
                let response = ui.add(
                    egui::TextEdit::singleline(&mut dir_text)
                        .desired_width(360.0),
                );
                if response.changed() {
                    settings.recording.output_directory = PathBuf::from(&dir_text);
                }

                // rfd::FileDialog MUST run on the COM STA UI thread (never on the MTA worker).
                if ui.button("Browse...").clicked()
                    && let Some(picked) = rfd::FileDialog::new()
                        .set_directory(&settings.recording.output_directory)
                        .pick_folder()
                {
                    settings.recording.output_directory = picked.clone();
                    actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
                    actions.push(UiAction::ValidateOutputDir(picked));
                }

                if ui.button("Validate Disk Space").clicked() {
                    actions.push(UiAction::ValidateOutputDir(
                        settings.recording.output_directory.clone(),
                    ));
                    actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
                }
            });

            if let Some(disk) = &snapshot.disk_status {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (ok_color, warn_color, err_color, _) = super::semantic_colors(ui);
                    let (badge, color) = if disk.writable && disk.sufficient {
                        ("OK", ok_color)
                    } else if disk.writable {
                        ("LOW SPACE", warn_color)
                    } else {
                        ("ERROR", err_color)
                    };
                    ui.colored_label(color, format!("[{badge}]"));
                    ui.label(format!(
                        "{} — {} free / {} total",
                        disk.path.display(),
                        format_bytes(disk.available_bytes),
                        format_bytes(disk.total_bytes),
                    ));
                });
                ui.small(&disk.message);
            }
        });

        ui.add_space(10.0);

        // 3. Resolved Application Paths
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Resolved Storage & Binary Paths");
            ui.separator();

            egui::Grid::new("resolved_paths_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("Storage mode:");
                    ui.label(&snapshot.storage_mode_label);
                    ui.end_row();

                    ui.strong("Data root:");
                    ui.label(snapshot.data_root.display().to_string());
                    ui.end_row();

                    ui.strong("Config file:");
                    ui.label(snapshot.config_path.display().to_string());
                    ui.end_row();

                    ui.strong("Logs dir:");
                    ui.label(snapshot.logs_dir.display().to_string());
                    ui.end_row();

                    ui.strong("Recordings dir:");
                    ui.label(snapshot.recordings_dir.display().to_string());
                    ui.end_row();

                    ui.strong("Temp dir:");
                    ui.label(snapshot.temp_dir.display().to_string());
                    ui.end_row();

                    ui.strong("Bundled FFmpeg:");
                    ui.label(snapshot.ffmpeg_path.display().to_string());
                    ui.end_row();

                    ui.strong("Bundled FFprobe:");
                    ui.label(snapshot.ffprobe_path.display().to_string());
                    ui.end_row();
                });
        });

        ui.add_space(10.0);

        // 4. Probed Encoder Capability Table
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("FFmpeg Encoder Capabilities");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !snapshot.probe_in_flight,
                            egui::Button::new("Re-probe Encoders"),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::ReprobeFfmpeg);
                    }
                });
            });
            ui.separator();

            if let Some(report) = &snapshot.discovery {
                ui.label(format!(
                    "FFmpeg: {} | FFprobe: {}",
                    report.ffmpeg_version.as_deref().unwrap_or("Unavailable"),
                    report.ffprobe_version.as_deref().unwrap_or("Unavailable"),
                ));
                ui.add_space(6.0);

                TableBuilder::new(ui)
                    .id_salt("encoder_capabilities_table")
                    .striped(true)
                    .resizable(true)
                    .column(Column::initial(170.0).at_least(120.0))
                    .column(Column::initial(110.0).at_least(80.0))
                    .column(Column::initial(80.0).at_least(70.0))
                    .column(Column::initial(95.0).at_least(80.0))
                    .column(Column::remainder().at_least(150.0))
                    .header(22.0, |mut header| {
                        header.col(|ui| {
                            ui.strong("Display Name");
                        });
                        header.col(|ui| {
                            ui.strong("ID");
                        });
                        header.col(|ui| {
                            ui.strong("Type");
                        });
                        header.col(|ui| {
                            ui.strong("Status");
                        });
                        header.col(|ui| {
                            ui.strong("Diagnostics");
                        });
                    })
                    .body(|mut body| {
                        for enc in &report.encoders {
                            body.row(22.0, |mut row| {
                                row.col(|ui| {
                                    ui.label(&enc.display_name);
                                });
                                row.col(|ui| {
                                    ui.monospace(&enc.id);
                                });
                                row.col(|ui| {
                                    ui.label(if enc.is_hardware {
                                        "Hardware"
                                    } else {
                                        "Software"
                                    });
                                });
                                row.col(|ui| {
                                    encoder_status_badge(ui, &enc.status);
                                });
                                row.col(|ui| {
                                    ui.label(enc.diagnostic.as_deref().unwrap_or("—"));
                                });
                            });
                        }
                    });
            } else if snapshot.probe_in_flight {
                ui.label("Encoder discovery is in flight...");
            } else {
                ui.label("No encoder discovery results available.");
            }
        });
    });

    actions
}
