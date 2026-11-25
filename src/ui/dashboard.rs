use eframe::egui;

use crate::storage::AppSettings;
use crate::ui::{UiAction, encoder_status_badge, format_bytes};
use crate::utils::{AppSnapshot, EncoderStatus, NavView};

/// Render the Phase 1 Dashboard operational overview from immutable `AppSnapshot` and `AppSettings`.
pub fn render(ui: &mut egui::Ui, snapshot: &AppSnapshot, settings: &AppSettings) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Dashboard");
        ui.label("Operational readiness for bundled FFmpeg discovery, storage mode, and output disk guard.");
        ui.add_space(8.0);

        if let Some(banner) = &snapshot.status_banner {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong("Status:");
                    ui.label(banner);
                });
            });
            ui.add_space(8.0);
        }

        // Quick Actions
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !snapshot.probe_in_flight,
                    egui::Button::new(if snapshot.probe_in_flight {
                        "Probing FFmpeg..."
                    } else {
                        "Re-probe FFmpeg"
                    }),
                )
                .clicked()
            {
                actions.push(UiAction::ReprobeFfmpeg);
            }

            if ui.button("Check Output Disk").clicked() {
                actions.push(UiAction::ValidateOutputDir(
                    settings.recording.output_directory.clone(),
                ));
            }

            if ui.button("Open Settings").clicked() {
                actions.push(UiAction::SelectView(NavView::Settings));
            }
        });

        ui.add_space(12.0);

        // FFmpeg & FFprobe Discovery Summary
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Bundled Media Engine (FFmpeg / FFprobe)");
            ui.separator();

            if snapshot.probe_in_flight && snapshot.discovery.is_none() {
                ui.label("Running startup 1-frame 256x256 encoder probes...");
            } else if let Some(report) = &snapshot.discovery {
                if let Some(fatal) = &report.fatal_error {
                    ui.colored_label(
                        egui::Color32::from_rgb(220, 70, 70),
                        format!("Discovery Error: {fatal}"),
                    );
                }

                ui.label(format!(
                    "FFmpeg: {}",
                    report
                        .ffmpeg_version
                        .as_deref()
                        .unwrap_or("Unavailable")
                ));
                ui.label(format!(
                    "FFprobe: {}",
                    report
                        .ffprobe_version
                        .as_deref()
                        .unwrap_or("Unavailable")
                ));
                ui.label(format!("Probed at (UTC): {}", report.probed_at_utc));

                let available_count = report
                    .encoders
                    .iter()
                    .filter(|e| e.status == EncoderStatus::Available)
                    .count();
                ui.label(format!(
                    "Verified encoders: {}/{}",
                    available_count,
                    report.encoders.len()
                ));

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for enc in &report.encoders {
                        egui::Frame::new()
                            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(6, 3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(&enc.id);
                                    encoder_status_badge(ui, &enc.status);
                                });
                            });
                    }
                });
            } else {
                ui.label("No discovery report available yet.");
            }
        });

        ui.add_space(10.0);

        // Storage Mode & Output Disk Guard
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Storage Mode & Output Disk Guard");
            ui.separator();

            ui.label(format!("Storage mode: {}", snapshot.storage_mode_label));
            ui.label(format!(
                "Active output folder: {}",
                settings.recording.output_directory.display()
            ));

            if let Some(disk) = &snapshot.disk_status {
                ui.horizontal(|ui| {
                    let (label, color) = if disk.writable && disk.sufficient {
                        ("Writable & Sufficient", egui::Color32::from_rgb(60, 179, 113))
                    } else if disk.writable {
                        ("Low Disk Space", egui::Color32::from_rgb(230, 160, 40))
                    } else {
                        ("Not Writable", egui::Color32::from_rgb(220, 70, 70))
                    };
                    ui.colored_label(color, format!("[{label}]"));
                    ui.label(format!(
                        "{} free of {} total",
                        format_bytes(disk.available_bytes),
                        format_bytes(disk.total_bytes)
                    ));
                });
                ui.small(&disk.message);
            } else {
                ui.label("Disk check pending...");
            }
        });

        ui.add_space(10.0);

        // Configured Recording Profile Summary
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Configured Recording Profile");
            ui.separator();

            ui.label(format!(
                "Container / Codec: {} / {}",
                settings.recording.format, settings.recording.video_codec
            ));
            ui.label(format!(
                "Target FPS / Resolution: {} FPS / {}",
                settings.recording.fps, settings.recording.resolution
            ));
            ui.label(format!(
                "Hardware encoding preference: {}",
                settings.advanced.hardware_encoding
            ));
        });
    });

    actions
}
