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

        // 1. General (Theme, Language, Startup)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("General");
            ui.separator();

            let mut general_changed = false;
            let previous_theme = settings.general.theme;
            ui.horizontal(|ui| {
                ui.label("Theme:");
                ui.selectable_value(&mut settings.general.theme, ThemeMode::Dark, "Dark");
                ui.selectable_value(&mut settings.general.theme, ThemeMode::Light, "Light");
            });

            if settings.general.theme != previous_theme {
                apply_theme(ctx, settings.general.theme);
                general_changed = true;
            }

            ui.horizontal(|ui| {
                ui.label("Language:");
                let prev_lang = settings.general.language.clone();
                egui::ComboBox::from_id_salt("settings_language_combo")
                    .selected_text(match settings.general.language.as_str() {
                        "en" => "English (en)",
                        other => other,
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut settings.general.language,
                            "en".to_owned(),
                            "English (en)",
                        );
                    });
                if settings.general.language != prev_lang {
                    general_changed = true;
                }
            });

            if ui
                .checkbox(
                    &mut settings.general.start_minimized,
                    "Start minimized",
                )
                .changed()
            {
                general_changed = true;
            }

            if general_changed {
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
                let enter_pressed =
                    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let apply_clicked = ui.button("Apply").clicked();
                if apply_clicked
                    || ((response.lost_focus() || enter_pressed)
                        && settings.recording.output_directory != snapshot.recordings_dir)
                {
                    actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
                    actions.push(UiAction::ValidateOutputDir(
                        settings.recording.output_directory.clone(),
                    ));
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

        // 3. Compression Defaults
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Compression Defaults");
            ui.separator();

            let mut comp_changed = false;
            egui::Grid::new("settings_compression_defaults_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Default mode:");
                    let prev_mode = settings.compression.default_mode.clone();
                    let mode_label = match settings.compression.default_mode.as_str() {
                        "target_size" => "Target Size",
                        "target_quality" => "Target Quality (CRF)",
                        "reduce_percentage" => "Reduce by %",
                        "custom_bitrate" => "Custom Bitrate",
                        other => other,
                    };
                    egui::ComboBox::from_id_salt("settings_comp_mode_combo")
                        .selected_text(mode_label)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings.compression.default_mode,
                                "target_size".to_owned(),
                                "Target Size",
                            );
                            ui.selectable_value(
                                &mut settings.compression.default_mode,
                                "target_quality".to_owned(),
                                "Target Quality (CRF)",
                            );
                            ui.selectable_value(
                                &mut settings.compression.default_mode,
                                "reduce_percentage".to_owned(),
                                "Reduce by %",
                            );
                            ui.selectable_value(
                                &mut settings.compression.default_mode,
                                "custom_bitrate".to_owned(),
                                "Custom Bitrate",
                            );
                        });
                    if settings.compression.default_mode != prev_mode {
                        comp_changed = true;
                    }
                    ui.end_row();

                    ui.label("Default target size:");
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::DragValue::new(&mut settings.compression.target_size)
                                    .range(1..=100_000)
                                    .speed(5),
                            )
                            .changed()
                        {
                            comp_changed = true;
                        }
                        let prev_unit = settings.compression.target_unit.clone();
                        egui::ComboBox::from_id_salt("settings_comp_unit_combo")
                            .selected_text(settings.compression.target_unit.to_uppercase())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut settings.compression.target_unit,
                                    "MB".to_owned(),
                                    "MB",
                                );
                                ui.selectable_value(
                                    &mut settings.compression.target_unit,
                                    "GB".to_owned(),
                                    "GB",
                                );
                            });
                        if settings.compression.target_unit != prev_unit {
                            comp_changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Default audio bitrate:");
                    let prev_ab = settings.compression.audio_bitrate;
                    egui::ComboBox::from_id_salt("settings_comp_audio_bitrate_combo")
                        .selected_text(format!("{} kbps", settings.compression.audio_bitrate))
                        .show_ui(ui, |ui| {
                            for kbps in [96_u32, 128, 192, 256] {
                                ui.selectable_value(
                                    &mut settings.compression.audio_bitrate,
                                    kbps,
                                    format!("{kbps} kbps"),
                                );
                            }
                        });
                    if settings.compression.audio_bitrate != prev_ab {
                        comp_changed = true;
                    }
                    ui.end_row();

                    ui.label("Size safety margin:");
                    if ui
                        .add(
                            egui::DragValue::new(&mut settings.compression.safety_margin_percent)
                                .range(0.0..=25.0)
                                .speed(0.1)
                                .suffix("%"),
                        )
                        .changed()
                    {
                        comp_changed = true;
                    }
                    ui.end_row();
                });

            if comp_changed {
                actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
            }
        });

        ui.add_space(10.0);

        // 4. Advanced & Diagnostics
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Advanced & Diagnostics");
            ui.separator();

            let mut adv_changed = false;
            if ui
                .checkbox(
                    &mut settings.advanced.preview_enabled,
                    "Enable live capture preview",
                )
                .changed()
            {
                actions.push(UiAction::SetPreviewEnabled(
                    settings.advanced.preview_enabled,
                ));
                adv_changed = true;
            }

            ui.horizontal(|ui| {
                ui.label("Hardware encoding preference:");
                let prev_hw = settings.advanced.hardware_encoding.clone();
                let hw_label = match settings.advanced.hardware_encoding.as_str() {
                    "auto" => "Auto (Best Available)",
                    "nvenc" => "NVIDIA NVENC",
                    "qsv" => "Intel Quick Sync",
                    "amf" => "AMD AMF",
                    "software" => "Software Only (CPU)",
                    other => other,
                };
                egui::ComboBox::from_id_salt("settings_hw_encoding_combo")
                    .selected_text(hw_label)
                    .show_ui(ui, |ui| {
                        for (id, label) in [
                            ("auto", "Auto (Best Available)"),
                            ("nvenc", "NVIDIA NVENC"),
                            ("qsv", "Intel Quick Sync"),
                            ("amf", "AMD AMF"),
                            ("software", "Software Only (CPU)"),
                        ] {
                            ui.selectable_value(
                                &mut settings.advanced.hardware_encoding,
                                id.to_owned(),
                                label,
                            );
                        }
                    });
                if settings.advanced.hardware_encoding != prev_hw {
                    adv_changed = true;
                }
            });

            if adv_changed {
                actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
            }

            ui.add_space(4.0);
            if ui.button("Open Logs Folder").clicked() {
                actions.push(UiAction::OpenLogsFolder);
            }
        });

        ui.add_space(10.0);

        // 5. Keyboard Shortcuts Reference Card
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Keyboard Shortcuts");
            ui.separator();

            egui::Grid::new("settings_shortcuts_grid")
                .num_columns(2)
                .spacing([16.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.monospace("F9");
                    ui.label("Start / Stop recording");
                    ui.end_row();

                    ui.monospace("F10");
                    ui.label("Pause / Resume recording");
                    ui.end_row();

                    ui.monospace("Ctrl+1..7");
                    ui.label("Switch between navigation views");
                    ui.end_row();

                    ui.monospace("Ctrl+T");
                    ui.label("Toggle Dark / Light theme");
                    ui.end_row();

                    ui.monospace("Esc");
                    ui.label("Dismiss open modal or recording notice");
                    ui.end_row();
                });
        });

        ui.add_space(10.0);

        // 6. Resolved Application Paths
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
