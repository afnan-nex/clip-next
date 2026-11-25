use eframe::egui;

use crate::storage::AppSettings;
use crate::ui::UiAction;
use crate::utils::{AppSnapshot, EncoderStatus, NavView};

const CONTAINERS: [&str; 2] = ["mp4", "mkv"];
const VIDEO_CODECS: [(&str, &str, &str); 3] = [
    ("h264", "H.264", "h264"),
    ("h265", "H.265 / HEVC", "hevc"),
    ("av1", "AV1", "av1"),
];
const FPS_OPTIONS: [u32; 4] = [15, 24, 30, 60];
const RESOLUTION_OPTIONS: [(&str, &str); 3] = [
    ("original", "Original (Native Source)"),
    ("1920x1080", "1920x1080 (1080p)"),
    ("1280x720", "1280x720 (720p)"),
];

fn codec_readiness_label(snapshot: &AppSnapshot, codec_family: &str) -> String {
    if snapshot.probe_in_flight && snapshot.discovery.is_none() {
        return "Probing...".to_owned();
    }
    let Some(report) = &snapshot.discovery else {
        return "Not probed yet".to_owned();
    };

    let matching: Vec<_> = report
        .encoders
        .iter()
        .filter(|enc| enc.codec_family == codec_family)
        .collect();

    if matching.is_empty() {
        return "No probed encoders".to_owned();
    }

    let hw_ready = matching
        .iter()
        .filter(|enc| enc.is_hardware && enc.status == EncoderStatus::Available)
        .count();
    let sw_ready = matching
        .iter()
        .filter(|enc| !enc.is_hardware && enc.status == EncoderStatus::Available)
        .count();

    match (hw_ready, sw_ready) {
        (0, 0) => "Unavailable".to_owned(),
        (hw, 0) => format!("Ready ({hw} HW)"),
        (0, sw) => format!("Ready ({sw} SW)"),
        (hw, sw) => format!("Ready ({hw} HW, {sw} SW)"),
    }
}

/// Render the Recording Settings view bound to `settings.recording`.
pub fn render(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let mut changed = false;

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Recording Settings");
        ui.label("Configure default container, video codec, frame rate, resolution, and cursor capture.");
        ui.add_space(8.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Video Encoding & Output Format");
            ui.separator();

            egui::Grid::new("recording_settings_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    // Container format
                    ui.label("Container format:");
                    let prev_format = settings.recording.format.clone();
                    egui::ComboBox::from_id_salt("recording_format_combo")
                        .selected_text(settings.recording.format.to_uppercase())
                        .show_ui(ui, |ui| {
                            for container in CONTAINERS {
                                ui.selectable_value(
                                    &mut settings.recording.format,
                                    container.to_owned(),
                                    container.to_uppercase(),
                                );
                            }
                        });
                    if settings.recording.format != prev_format {
                        changed = true;
                    }
                    ui.end_row();

                    // Video codec annotated with probed capability readiness
                    ui.label("Video codec:");
                    let prev_codec = settings.recording.video_codec.clone();
                    let current_codec_label = VIDEO_CODECS
                        .iter()
                        .find(|(id, _, _)| *id == settings.recording.video_codec)
                        .map(|(_, label, family)| {
                            format!("{label} — {}", codec_readiness_label(snapshot, family))
                        })
                        .unwrap_or_else(|| settings.recording.video_codec.clone());

                    egui::ComboBox::from_id_salt("recording_codec_combo")
                        .selected_text(current_codec_label)
                        .show_ui(ui, |ui| {
                            for (id, label, family) in VIDEO_CODECS {
                                let readiness = codec_readiness_label(snapshot, family);
                                ui.selectable_value(
                                    &mut settings.recording.video_codec,
                                    id.to_owned(),
                                    format!("{label} ({readiness})"),
                                );
                            }
                        });
                    if settings.recording.video_codec != prev_codec {
                        changed = true;
                    }
                    ui.end_row();

                    // FPS selector
                    ui.label("Frame rate (FPS):");
                    let prev_fps = settings.recording.fps;
                    egui::ComboBox::from_id_salt("recording_fps_combo")
                        .selected_text(format!("{} FPS", settings.recording.fps))
                        .show_ui(ui, |ui| {
                            for fps in FPS_OPTIONS {
                                ui.selectable_value(
                                    &mut settings.recording.fps,
                                    fps,
                                    format!("{fps} FPS"),
                                );
                            }
                        });
                    if settings.recording.fps != prev_fps {
                        changed = true;
                    }
                    ui.end_row();

                    // Resolution selector
                    ui.label("Target resolution:");
                    let prev_res = settings.recording.resolution.clone();
                    let current_res_label = RESOLUTION_OPTIONS
                        .iter()
                        .find(|(id, _)| *id == settings.recording.resolution)
                        .map(|(_, label)| (*label).to_owned())
                        .unwrap_or_else(|| settings.recording.resolution.clone());

                    egui::ComboBox::from_id_salt("recording_resolution_combo")
                        .selected_text(current_res_label)
                        .show_ui(ui, |ui| {
                            for (id, label) in RESOLUTION_OPTIONS {
                                ui.selectable_value(
                                    &mut settings.recording.resolution,
                                    id.to_owned(),
                                    label,
                                );
                            }
                        });
                    if settings.recording.resolution != prev_res {
                        changed = true;
                    }
                    ui.end_row();

                    // Cursor visibility
                    ui.label("Cursor capture:");
                    if ui
                        .checkbox(
                            &mut settings.recording.cursor_visible,
                            "Include mouse cursor in recordings",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.end_row();
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Save Recording Settings").clicked() || changed {
                    actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
                }
            });
        });

        ui.add_space(10.0);

        // Read-only Output Directory Summary
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Output Destination (Read-Only Summary)");
            ui.separator();

            ui.label(format!(
                "Output directory: {}",
                settings.recording.output_directory.display()
            ));
            ui.label(format!("Storage mode: {}", snapshot.storage_mode_label));
            ui.add_space(4.0);
            if ui.button("Change Output Folder in Settings").clicked() {
                actions.push(UiAction::SelectView(NavView::Settings));
            }
        });

        ui.add_space(10.0);

        // Phase 4 pipeline boundary notice
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Phase 4 Recording Pipeline Readiness");
            ui.separator();
            ui.label(
                "These settings persist immediately to config/settings.json. Live FFmpeg named-pipe muxing, hardware encoder fallback selection, and Start/Pause/Stop controls arrive in Phase 4.",
            );
        });
    });

    actions
}
