use eframe::egui;

use crate::storage::AppSettings;
use crate::ui::{
    PreviewPresenter, UiAction, can_start_recording, encoder_status_badge, format_bytes,
    format_elapsed_ms, recording_state_badge, render_compact_audio_summary,
    render_live_preview_panel, render_recording_notice_banner, semantic_colors,
    window_compatibility_badge,
};
use crate::utils::{AppSnapshot, EncoderStatus, NavView, RecordingState, SelectedSource};

/// Render the Dashboard operational overview from immutable `AppSnapshot` and `AppSettings`.
pub fn render(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    settings: &AppSettings,
    preview_presenter: &PreviewPresenter,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Dashboard");
        ui.label("Operational readiness for bundled FFmpeg discovery, storage mode, and output disk guard.");
        ui.add_space(8.0);

        // Compact Recording Control Bar (D-05)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong("Recording:");
                recording_state_badge(ui, snapshot.recording_state);
                ui.monospace(format_elapsed_ms(snapshot.recording_telemetry.elapsed_ms));

                let start_enabled = can_start_recording(snapshot);
                if ui
                    .add_enabled(start_enabled, egui::Button::new("Start"))
                    .clicked()
                {
                    actions.push(UiAction::StartRecording);
                }

                if snapshot.recording_state == RecordingState::Paused {
                    if ui.button("Resume").clicked() {
                        actions.push(UiAction::ResumeRecording);
                    }
                } else {
                    let pause_enabled = snapshot.recording_state == RecordingState::Recording;
                    if ui
                        .add_enabled(pause_enabled, egui::Button::new("Pause"))
                        .clicked()
                    {
                        actions.push(UiAction::PauseRecording);
                    }
                }

                let stop_enabled = matches!(
                    snapshot.recording_state,
                    RecordingState::Recording | RecordingState::Paused
                );
                if ui
                    .add_enabled(stop_enabled, egui::Button::new("Stop"))
                    .clicked()
                {
                    actions.push(UiAction::StopRecording);
                }

                if snapshot.recording_state.is_active() {
                    let tel = &snapshot.recording_telemetry;
                    ui.label("·");
                    ui.label(format!(
                        "{:.1} FPS (Dropped: {}, {})",
                        tel.encoded_fps,
                        tel.dropped_frames,
                        tel.active_encoder.as_deref().unwrap_or("—")
                    ));
                    if tel.width > 0 && tel.height > 0 {
                        ui.label("·");
                        ui.label(format!("{}x{}", tel.width, tel.height));
                    }
                    ui.label("·");
                    ui.label(format!("File: {}", format_bytes(tel.file_size_bytes)));
                }
            });

            ui.add_space(4.0);
            let destination = snapshot
                .recording_telemetry
                .output_path
                .as_deref()
                .unwrap_or(&settings.recording.output_directory);
            let disk_free = snapshot
                .disk_status
                .as_ref()
                .map(|d| format!("{} free", format_bytes(d.available_bytes)))
                .unwrap_or_else(|| "Disk check pending".to_owned());
            ui.small(format!(
                "Format: {} / {} · Destination: {} · Available: {}",
                settings.recording.format.to_uppercase(),
                settings.recording.video_codec.to_uppercase(),
                destination.display(),
                disk_free
            ));
        });
        ui.add_space(8.0);

        let notice_actions = render_recording_notice_banner(ui, snapshot);
        if !notice_actions.is_empty() {
            actions.extend(notice_actions);
            ui.add_space(8.0);
        }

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

        // Active Capture Source Summary
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("Active Capture Source");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button_label = if snapshot.selected_source.is_some() {
                        "Change Capture Source"
                    } else {
                        "Select Capture Source"
                    };
                    if ui.button(button_label).clicked() {
                        actions.push(UiAction::SelectView(NavView::CaptureSources));
                    }
                });
            });
            ui.separator();

            match &snapshot.selected_source {
                Some(SelectedSource::Window(win)) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&win.title);
                        ui.weak(format!("({} · PID {})", win.process_name, win.pid));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "Dimensions: {}x{}",
                            win.bounds.width, win.bounds.height
                        ));
                        ui.label("·");
                        if snapshot.selected_window_missing {
                            let (_, _, err_color, _) = semantic_colors(ui);
                            ui.colored_label(
                                err_color,
                                "Closed / Missing (window no longer open)",
                            );
                        } else {
                            window_compatibility_badge(ui, win.compatibility);
                        }
                    });
                }
                Some(SelectedSource::Display(disp)) => {
                    let (ok_color, _, _, _) = semantic_colors(ui);
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&disp.name);
                        if disp.is_primary {
                            ui.colored_label(ok_color, "[Primary]");
                        }
                    });
                    ui.label(format!(
                        "Dimensions: {}x{} · Pos ({}, {}) · {}% DPI",
                        disp.bounds.width,
                        disp.bounds.height,
                        disp.bounds.left,
                        disp.bounds.top,
                        disp.scale_percent
                    ));
                }
                None => {
                    ui.weak("No capture source selected");
                }
            }
        });

        ui.add_space(10.0);

        // Live Capture Preview, 6-State Status Badge, Metrics & Controls (D-01, D-03, D-05)
        actions.extend(render_live_preview_panel(
            ui,
            snapshot,
            preview_presenter,
            false,
        ));

        ui.add_space(10.0);

        // Compact Audio Mode & Live Peak/RMS Meters (D-04)
        actions.extend(render_compact_audio_summary(ui, snapshot, settings));
        ui.add_space(10.0);

        // FFmpeg & FFprobe Discovery Summary
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Bundled Media Engine (FFmpeg / FFprobe)");
            ui.separator();

            if snapshot.probe_in_flight && snapshot.discovery.is_none() {
                ui.label("Running startup 1-frame 256x256 encoder probes...");
            } else if let Some(report) = &snapshot.discovery {
                if let Some(fatal) = &report.fatal_error {
                    let (_, _, err_color, _) = super::semantic_colors(ui);
                    ui.colored_label(err_color, format!("Discovery Error: {fatal}"));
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
                    let (ok_color, warn_color, err_color, _) = super::semantic_colors(ui);
                    let (label, color) = if disk.writable && disk.sufficient {
                        ("Writable & Sufficient", ok_color)
                    } else if disk.writable {
                        ("Low Disk Space", warn_color)
                    } else {
                        ("Not Writable", err_color)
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
