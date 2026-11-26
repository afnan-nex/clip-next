use eframe::egui;

use crate::storage::AppSettings;
use crate::ui::{
    UiAction, can_start_recording, format_bytes, format_elapsed_ms, recording_state_badge,
    render_compact_audio_summary, render_recording_notice_banner, semantic_colors,
};
use crate::utils::{AppSnapshot, EncoderStatus, NavView, QualityPreset, RecordingState};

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
const HW_PREFERENCES: [(&str, &str); 5] = [
    ("auto", "Auto (Best Available)"),
    ("nvenc", "NVIDIA NVENC"),
    ("qsv", "Intel Quick Sync"),
    ("amf", "AMD AMF"),
    ("software", "Software Only (CPU)"),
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

fn preset_setting_key(preset: QualityPreset) -> &'static str {
    match preset {
        QualityPreset::VeryLow => "very_low",
        QualityPreset::Low => "low",
        QualityPreset::Balanced => "balanced",
        QualityPreset::High => "high",
        QualityPreset::VeryHigh => "very_high",
        QualityPreset::Custom => "custom",
    }
}

fn parse_custom_wxh(text: &str) -> Option<(u32, u32)> {
    let (w_str, h_str) = text.trim().split_once(['x', 'X'])?;
    let w = w_str.trim().parse::<u32>().ok()?;
    let h = h_str.trim().parse::<u32>().ok()?;
    if w >= 2 && h >= 2 {
        Some((w & !1, h & !1))
    } else {
        None
    }
}

/// Render the Recording view with Session Controls, Telemetry, Recovery Banner, and Config (`D-01`, `D-02`, `D-05`, `CAP-06`).
pub fn render(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let mut changed = false;
    let is_active = snapshot.recording_state.is_active();
    let (_, warn_color, err_color, _) = semantic_colors(ui);

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Recording");
        ui.label("Start, pause, or stop video recording and configure container, codec, quality preset, FPS, and resolution.");
        ui.add_space(8.0);

        // Session Control Bar
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong("Session Control");
                recording_state_badge(ui, snapshot.recording_state);
                ui.separator();
                ui.monospace(format_elapsed_ms(snapshot.recording_telemetry.elapsed_ms));
            });
            ui.separator();

            ui.horizontal_wrapped(|ui| {
                let start_enabled = can_start_recording(snapshot);
                if ui
                    .add_enabled(start_enabled, egui::Button::new("Start Recording"))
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
            });

            ui.add_space(6.0);
            let tel = &snapshot.recording_telemetry;
            let res_label = if tel.width > 0 && tel.height > 0 {
                format!("{}x{}", tel.width, tel.height)
            } else {
                "—".to_owned()
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Encoded FPS: {:.1}", tel.encoded_fps));
                ui.label("·");
                ui.label(format!("Dropped Frames: {}", tel.dropped_frames));
                ui.label("·");
                ui.label(format!("Resolution: {res_label}"));
                ui.label("·");
                ui.label(format!(
                    "Encoder: {}",
                    tel.active_encoder.as_deref().unwrap_or("—")
                ));
                ui.label("·");
                ui.label(format!("File Size: {}", format_bytes(tel.file_size_bytes)));
            });

            let destination = tel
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

        // Compact Audio Mode & Live Peak/RMS Meters (D-04)
        actions.extend(render_compact_audio_summary(ui, snapshot, settings));
        ui.add_space(8.0);

        // Source & Disk-Space Pre-Check Warnings
        if snapshot.selected_source.is_none() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(warn_color, "No capture source selected.");
                    if ui.button("Select Source").clicked() {
                        actions.push(UiAction::SelectView(NavView::CaptureSources));
                    }
                });
            });
            ui.add_space(8.0);
        }

        if let Some(disk) = &snapshot.disk_status
            && (!disk.writable || !disk.sufficient)
        {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let color = if !disk.writable { err_color } else { warn_color };
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(color, "Disk Pre-Check Warning:");
                    ui.label(&disk.message);
                    if ui.button("Re-check Disk").clicked() {
                        actions.push(UiAction::ValidateOutputDir(
                            settings.recording.output_directory.clone(),
                        ));
                    }
                });
            });
            ui.add_space(8.0);
        }

        // Crash-Recovery / Fallback Notice Banner
        let notice_actions = render_recording_notice_banner(ui, snapshot);
        if !notice_actions.is_empty() {
            actions.extend(notice_actions);
            ui.add_space(8.0);
        }

        // Configuration Selectors (locked while active)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("Video Encoding & Output Format");
                if is_active {
                    ui.weak("(Locked while recording is active)");
                }
            });
            ui.separator();

            ui.add_enabled_ui(!is_active, |ui| {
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
                            if settings.recording.format.eq_ignore_ascii_case("mp4")
                                && settings.recording.video_codec.eq_ignore_ascii_case("av1")
                            {
                                settings.recording.video_codec = "h264".to_owned();
                            }
                            changed = true;
                        }
                        ui.end_row();

                        // Video codec annotated with probed capability readiness
                        ui.label("Video codec:");
                        let prev_codec = settings.recording.video_codec.clone();
                        let is_mkv = settings.recording.format.eq_ignore_ascii_case("mkv");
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
                                    if id == "av1" && !is_mkv {
                                        continue;
                                    }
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

                        // Quality Preset (6 tiers)
                        ui.label("Quality preset:");
                        let current_preset =
                            QualityPreset::from_setting(&settings.recording.quality_preset);
                        let mut selected_preset = current_preset;
                        egui::ComboBox::from_id_salt("recording_quality_preset_combo")
                            .selected_text(current_preset.label())
                            .show_ui(ui, |ui| {
                                for preset in QualityPreset::ALL {
                                    ui.selectable_value(
                                        &mut selected_preset,
                                        preset,
                                        preset.label(),
                                    );
                                }
                            });
                        if selected_preset != current_preset {
                            settings.recording.quality_preset =
                                preset_setting_key(selected_preset).to_owned();
                            changed = true;
                        }
                        ui.end_row();

                        if selected_preset == QualityPreset::Custom {
                            ui.label("Custom CRF (1-51):");
                            let mut crf = settings.recording.custom_crf.clamp(1, 51);
                            if ui
                                .add(egui::Slider::new(&mut crf, 1..=51).text("CRF"))
                                .changed()
                            {
                                settings.recording.custom_crf = crf;
                                changed = true;
                            }
                            ui.end_row();

                            ui.label("Custom bitrate (kbps):");
                            ui.horizontal(|ui| {
                                let mut use_bitrate =
                                    settings.recording.custom_bitrate_kbps.is_some();
                                if ui
                                    .checkbox(&mut use_bitrate, "Use target bitrate")
                                    .changed()
                                {
                                    settings.recording.custom_bitrate_kbps =
                                        if use_bitrate { Some(8000) } else { None };
                                    changed = true;
                                }
                                if let Some(kbps) = &mut settings.recording.custom_bitrate_kbps
                                    && ui
                                        .add(
                                            egui::DragValue::new(kbps)
                                                .range(500..=100_000)
                                                .speed(100)
                                                .suffix(" kbps"),
                                        )
                                        .changed()
                                {
                                    changed = true;
                                }
                            });
                            ui.end_row();
                        }

                        // Hardware encoder preference
                        ui.label("Hardware encoder:");
                        let prev_hw = settings.advanced.hardware_encoding.clone();
                        let current_hw_label = HW_PREFERENCES
                            .iter()
                            .find(|(id, _)| *id == settings.advanced.hardware_encoding)
                            .map(|(_, label)| (*label).to_owned())
                            .unwrap_or_else(|| settings.advanced.hardware_encoding.clone());
                        egui::ComboBox::from_id_salt("recording_hw_encoder_combo")
                            .selected_text(current_hw_label)
                            .show_ui(ui, |ui| {
                                for (id, label) in HW_PREFERENCES {
                                    ui.selectable_value(
                                        &mut settings.advanced.hardware_encoding,
                                        id.to_owned(),
                                        label,
                                    );
                                }
                            });
                        if settings.advanced.hardware_encoding != prev_hw {
                            changed = true;
                        }
                        ui.end_row();

                        // FPS selector (15 / 24 / 30 / 60 / Custom)
                        ui.label("Frame rate (FPS):");
                        ui.horizontal(|ui| {
                            let is_preset_fps = FPS_OPTIONS.contains(&settings.recording.fps);
                            let selected_fps_label = if is_preset_fps {
                                format!("{} FPS", settings.recording.fps)
                            } else {
                                format!("Custom ({} FPS)", settings.recording.fps)
                            };
                            let prev_fps = settings.recording.fps;
                            egui::ComboBox::from_id_salt("recording_fps_combo")
                                .selected_text(selected_fps_label)
                                .show_ui(ui, |ui| {
                                    for fps in FPS_OPTIONS {
                                        ui.selectable_value(
                                            &mut settings.recording.fps,
                                            fps,
                                            format!("{fps} FPS"),
                                        );
                                    }
                                    if ui
                                        .selectable_label(!is_preset_fps, "Custom (1-120)")
                                        .clicked()
                                        && is_preset_fps
                                    {
                                        settings.recording.fps = 45;
                                    }
                                });
                            if settings.recording.fps != prev_fps {
                                changed = true;
                            }

                            let mut custom_fps = settings.recording.fps.clamp(1, 120);
                            if ui
                                .add(
                                    egui::DragValue::new(&mut custom_fps)
                                        .range(1..=120)
                                        .suffix(" fps"),
                                )
                                .changed()
                            {
                                settings.recording.fps = custom_fps;
                                changed = true;
                            }
                        });
                        ui.end_row();

                        // Resolution selector (Original / 1080p / 720p / Custom WxH)
                        ui.label("Target resolution:");
                        ui.vertical(|ui| {
                            let prev_res = settings.recording.resolution.clone();
                            let buf_id = ui.make_persistent_id("recording_custom_res_buf");
                            let custom_mode_id =
                                ui.make_persistent_id("recording_custom_res_mode");
                            let is_preset_res = RESOLUTION_OPTIONS
                                .iter()
                                .any(|(id, _)| *id == settings.recording.resolution);
                            let mut custom_mode = ui
                                .data(|d| d.get_temp::<bool>(custom_mode_id))
                                .unwrap_or(!is_preset_res);
                            let current_res_label = if custom_mode {
                                format!("Custom ({})", settings.recording.resolution)
                            } else {
                                RESOLUTION_OPTIONS
                                    .iter()
                                    .find(|(id, _)| *id == settings.recording.resolution)
                                    .map(|(_, label)| (*label).to_owned())
                                    .unwrap_or_else(|| {
                                        format!("Custom ({})", settings.recording.resolution)
                                    })
                            };

                            egui::ComboBox::from_id_salt("recording_resolution_combo")
                                .selected_text(current_res_label)
                                .show_ui(ui, |ui| {
                                    for (id, label) in RESOLUTION_OPTIONS {
                                        if ui
                                            .selectable_label(
                                                !custom_mode && settings.recording.resolution == *id,
                                                label,
                                            )
                                            .clicked()
                                        {
                                            settings.recording.resolution = id.to_owned();
                                            custom_mode = false;
                                            ui.data_mut(|d| {
                                                d.insert_temp(custom_mode_id, false);
                                                d.remove::<String>(buf_id);
                                            });
                                        }
                                    }
                                    if ui.selectable_label(custom_mode, "Custom (WxH)").clicked() {
                                        custom_mode = true;
                                        if is_preset_res {
                                            settings.recording.resolution = "1600x900".to_owned();
                                        }
                                        let seed = settings.recording.resolution.clone();
                                        ui.data_mut(|d| {
                                            d.insert_temp(custom_mode_id, true);
                                            d.insert_temp(buf_id, seed);
                                        });
                                    }
                                });
                            if settings.recording.resolution != prev_res {
                                changed = true;
                            }

                            if custom_mode {
                                let mut buf = ui.data_mut(|d| {
                                    d.get_temp::<String>(buf_id).unwrap_or_else(|| {
                                        settings.recording.resolution.clone()
                                    })
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Custom WxH:");
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut buf)
                                            .desired_width(110.0)
                                            .hint_text("1600x900"),
                                    );
                                    if resp.changed() {
                                        ui.data_mut(|d| d.insert_temp(buf_id, buf.clone()));
                                    }
                                    let commit_requested = resp.lost_focus()
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if (resp.changed() || commit_requested)
                                        && let Some((w, h)) = parse_custom_wxh(&buf)
                                    {
                                        let normalized = format!("{w}x{h}");
                                        if (commit_requested
                                            || !RESOLUTION_OPTIONS
                                                .iter()
                                                .any(|(id, _)| *id == normalized))
                                            && settings.recording.resolution != normalized
                                        {
                                            settings.recording.resolution = normalized;
                                            changed = true;
                                        }
                                    }
                                    if parse_custom_wxh(&buf).is_none() {
                                        ui.colored_label(warn_color, "Enter WxH (e.g. 1600x900)");
                                    }
                                });
                            }
                        });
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
    });

    actions
}
