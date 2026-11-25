use std::path::PathBuf;

use eframe::egui;

use crate::compression::{
    BitratePlan, CompressionMode, CompressionRequest, TargetAudioCodec, TargetContainer,
    TargetSizeUnit, TargetVideoCodec, calculate_bitrate_plan, resolve_video_encoder,
};
use crate::storage::AppSettings;
use crate::ui::{CompressionUiMode, CompressionUiState, UiAction, semantic_colors};
use crate::utils::{AppSnapshot, CompressionJobState};

const AUDIO_BITRATES: [u32; 5] = [96, 128, 192, 256, 320];

/// Render the interactive Compression view (`CMP-01`..`CMP-04`, D-06).
pub fn render(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
    ui_state: &mut CompressionUiState,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let (ok_color, warn_color, err_color, muted_color) = semantic_colors(ui);

    sync_initial_state(ui_state, settings);
    enforce_container_codecs(ui_state);

    let comp = &snapshot.compression;
    let is_busy = matches!(
        comp.job_state,
        CompressionJobState::Probing | CompressionJobState::Running
    );

    let effective_output_dir = resolve_output_dir(ui_state, settings, snapshot);

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Compression");
        ui.label(
            "Inspect a video with FFprobe, preview target bitrate/size estimates, and run 2-pass or multipass compression without touching the original file.",
        );
        ui.add_space(8.0);

        // 1. Source & Output Picker Card
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("1. Source Media & Output Destination");
            ui.separator();

            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!is_busy, egui::Button::new("Browse Video..."))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Video Files", &["mp4", "mkv", "webm", "mov", "avi"])
                        .pick_file()
                {
                    actions.push(UiAction::InspectMedia(path));
                }

                if ui
                    .add_enabled(!is_busy, egui::Button::new("Output Folder..."))
                    .clicked()
                    && let Some(dir) = rfd::FileDialog::new().pick_folder()
                {
                    ui_state.output_dir_override = Some(dir);
                }

                if ui_state.output_dir_override.is_some()
                    && ui
                        .add_enabled(!is_busy, egui::Button::new("Reset Output Folder"))
                        .clicked()
                {
                    ui_state.output_dir_override = None;
                }
            });

            ui.add_space(4.0);
            let input_label = comp
                .selected_input
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "No video selected".to_owned());
            ui.label(format!("Input file: {input_label}"));
            ui.label(format!("Output folder: {}", effective_output_dir.display()));
        });

        ui.add_space(8.0);

        // 2. FFprobe Metadata Summary Card
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("2. FFprobe Media Inspection");
            ui.separator();

            if comp.job_state == CompressionJobState::Probing {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Inspecting media with bundled FFprobe...");
                });
            } else if let Some(err) = &comp.probe_error {
                ui.colored_label(err_color, format!("Inspection error: {err}"));
            } else if let Some(probe) = &comp.probe {
                let filename = probe
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| probe.path.display().to_string());

                egui::Grid::new("compression_probe_grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("File:");
                        ui.strong(&filename);
                        ui.end_row();

                        ui.label("Duration:");
                        ui.label(format_duration_secs(probe.duration_secs));
                        ui.end_row();

                        ui.label("Resolution:");
                        ui.label(format!("{}x{}", probe.width, probe.height));
                        ui.end_row();

                        ui.label("Frame rate:");
                        ui.horizontal(|ui| {
                            ui.label(format!("{:.2} fps", probe.effective_fps));
                            if probe.is_vfr {
                                ui.colored_label(warn_color, "[VFR]");
                            }
                        });
                        ui.end_row();

                        ui.label("Video codec:");
                        ui.label(&probe.video_codec);
                        ui.end_row();

                        ui.label("Audio stream:");
                        if probe.has_audio {
                            let codec = probe.audio_codec.as_deref().unwrap_or("unknown");
                            let kbps = probe.source_audio_bitrate_bps / 1000;
                            if kbps > 0 {
                                ui.label(format!("{codec} (~{kbps} kbps)"));
                            } else {
                                ui.label(codec);
                            }
                        } else {
                            ui.colored_label(muted_color, "None (video-only)");
                        }
                        ui.end_row();

                        ui.label("Original size:");
                        ui.strong(format_bytes(probe.size_bytes));
                        ui.end_row();
                    });
            } else {
                ui.colored_label(
                    muted_color,
                    "Select a video file above to inspect duration, resolution, FPS, and codecs.",
                );
            }
        });

        ui.add_space(8.0);

        // 3. Compression Mode & Format Settings
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("3. Compression Mode & Format");
            ui.separator();

            ui.horizontal_wrapped(|ui| {
                for mode in CompressionUiMode::ALL {
                    ui.add_enabled_ui(!is_busy, |ui| {
                        ui.selectable_value(&mut ui_state.mode, mode, mode.label());
                    });
                }
            });

            ui.add_space(6.0);

            let has_audio = comp.probe.as_ref().map(|p| p.has_audio).unwrap_or(true);
            let mut margin_changed = false;

            egui::Grid::new("compression_options_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    match ui_state.mode {
                        CompressionUiMode::TargetSize => {
                            ui.label("Target size:");
                            ui.add_enabled_ui(!is_busy, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut ui_state.target_size_value)
                                            .range(0.1..=100_000.0)
                                            .speed(0.5),
                                    );
                                    egui::ComboBox::from_id_salt("comp_target_unit_combo")
                                        .selected_text(ui_state.target_size_unit.label())
                                        .width(64.0)
                                        .show_ui(ui, |ui| {
                                            for unit in [TargetSizeUnit::Mb, TargetSizeUnit::Gb] {
                                                ui.selectable_value(
                                                    &mut ui_state.target_size_unit,
                                                    unit,
                                                    unit.label(),
                                                );
                                            }
                                        });
                                });
                            });
                            ui.end_row();
                        }
                        CompressionUiMode::TargetQuality => {
                            ui.label("Target quality (CRF/CQ):");
                            ui.add_enabled_ui(!is_busy, |ui| {
                                ui.add(
                                    egui::Slider::new(&mut ui_state.target_crf, 12..=40)
                                        .text("CRF (lower = higher quality)"),
                                );
                            });
                            ui.end_row();
                        }
                        CompressionUiMode::ReduceByPercentage => {
                            ui.label("Reduce file size by:");
                            ui.add_enabled_ui(!is_busy, |ui| {
                                ui.add(
                                    egui::Slider::new(&mut ui_state.reduce_percent, 5.0..=90.0)
                                        .suffix("%"),
                                );
                            });
                            ui.end_row();
                        }
                        CompressionUiMode::CustomBitrate => {
                            ui.label("Video bitrate:");
                            ui.add_enabled_ui(!is_busy, |ui| {
                                ui.add(
                                    egui::DragValue::new(&mut ui_state.custom_video_bitrate_kbps)
                                        .range(150..=50_000)
                                        .speed(25.0)
                                        .suffix(" kbps"),
                                );
                            });
                            ui.end_row();
                        }
                    }

                    ui.label("Container:");
                    ui.add_enabled_ui(!is_busy, |ui| {
                        egui::ComboBox::from_id_salt("comp_container_combo")
                            .selected_text(ui_state.container.label())
                            .show_ui(ui, |ui| {
                                for container in [
                                    TargetContainer::Mp4,
                                    TargetContainer::Mkv,
                                    TargetContainer::WebM,
                                ] {
                                    ui.selectable_value(
                                        &mut ui_state.container,
                                        container,
                                        container.label(),
                                    );
                                }
                            });
                    });
                    ui.end_row();

                    enforce_container_codecs(ui_state);

                    ui.label("Video codec:");
                    ui.add_enabled_ui(!is_busy, |ui| {
                        egui::ComboBox::from_id_salt("comp_vcodec_combo")
                            .selected_text(ui_state.video_codec.label())
                            .show_ui(ui, |ui| {
                                for codec in compatible_video_codecs(ui_state.container) {
                                    ui.selectable_value(
                                        &mut ui_state.video_codec,
                                        *codec,
                                        codec.label(),
                                    );
                                }
                            });
                    });
                    ui.end_row();

                    ui.label("Audio codec:");
                    ui.add_enabled_ui(!is_busy && has_audio, |ui| {
                        egui::ComboBox::from_id_salt("comp_acodec_combo")
                            .selected_text(ui_state.audio_codec.label())
                            .show_ui(ui, |ui| {
                                for codec in compatible_audio_codecs(ui_state.container) {
                                    ui.selectable_value(
                                        &mut ui_state.audio_codec,
                                        *codec,
                                        codec.label(),
                                    );
                                }
                            });
                    });
                    ui.end_row();

                    ui.label("Audio bitrate:");
                    ui.add_enabled_ui(!is_busy && has_audio, |ui| {
                        egui::ComboBox::from_id_salt("comp_abitrate_combo")
                            .selected_text(format!("{} kbps", ui_state.audio_bitrate_kbps))
                            .show_ui(ui, |ui| {
                                for bitrate in AUDIO_BITRATES {
                                    ui.selectable_value(
                                        &mut ui_state.audio_bitrate_kbps,
                                        bitrate,
                                        format!("{bitrate} kbps"),
                                    );
                                }
                            });
                    });
                    ui.end_row();

                    ui.label("Safety margin:");
                    ui.add_enabled_ui(!is_busy, |ui| {
                        let resp = ui.add(
                            egui::Slider::new(
                                &mut settings.compression.safety_margin_percent,
                                0.0..=25.0,
                            )
                            .suffix("%"),
                        );
                        if resp.drag_stopped() || resp.lost_focus() || (resp.changed() && !resp.dragged())
                        {
                            margin_changed = true;
                        }
                    });
                    ui.end_row();

                    let prefer_hw = settings.advanced.hardware_encoding != "software";
                    let encoder_id = resolve_video_encoder(
                        ui_state.video_codec,
                        prefer_hw,
                        snapshot.discovery.as_ref(),
                    );
                    ui.label("Selected encoder:");
                    ui.colored_label(muted_color, encoder_id);
                    ui.end_row();
                });

            if margin_changed {
                actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
            }
        });

        ui.add_space(8.0);

        // 4. Live Bitrate & Size Estimate
        let built_request = comp
            .probe
            .as_ref()
            .map(|probe| build_request(ui_state, probe.path.clone(), effective_output_dir.clone()));

        let live_plan: Option<Result<BitratePlan, String>> = match (&comp.probe, &built_request) {
            (Some(probe), Some(req)) => Some(
                calculate_bitrate_plan(probe, req, settings.compression.safety_margin_percent)
                    .map_err(|e| e.to_string()),
            ),
            _ => None,
        };

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("4. Live Bitrate & Size Estimate");
            ui.separator();

            match &live_plan {
                Some(Ok(plan)) => {
                    egui::Grid::new("compression_plan_grid")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("Estimated output size:");
                            ui.strong(format_bytes(plan.estimated_output_bytes));
                            ui.end_row();

                            ui.label("Target video bitrate:");
                            if plan.crf.is_some() && plan.target_video_bitrate_kbps == 0 {
                                ui.label(format!("CRF {}", plan.crf.unwrap_or(23)));
                            } else {
                                ui.label(format!("{} kbps", plan.target_video_bitrate_kbps));
                            }
                            ui.end_row();

                            ui.label("Audio bitrate:");
                            ui.label(format!("{} kbps", plan.audio_bitrate_kbps));
                            ui.end_row();

                            ui.label("Container + safety overhead:");
                            ui.label(format_bytes(plan.overhead_bytes));
                            ui.end_row();

                            ui.label("Quality impact:");
                            let impact_color = if plan.is_feasible { ok_color } else { err_color };
                            ui.colored_label(impact_color, &plan.quality_impact_label);
                            ui.end_row();
                        });

                    for warning in &plan.warnings {
                        let color = if plan.is_feasible { warn_color } else { err_color };
                        ui.colored_label(color, format!("Warning: {warning}"));
                    }
                }
                Some(Err(err)) => {
                    ui.colored_label(err_color, format!("Cannot compute plan: {err}"));
                }
                None => {
                    ui.colored_label(
                        muted_color,
                        "Inspect a video file to preview target video bitrate, overhead, and feasibility.",
                    );
                }
            }

            if let Some(disk) = &comp.output_disk_status
                && (!disk.writable || !disk.sufficient)
            {
                ui.colored_label(err_color, format!("Disk check: {}", disk.message));
            }
        });

        ui.add_space(8.0);

        // 5. Execution, Progress & Verification
        let plan_feasible = matches!(&live_plan, Some(Ok(plan)) if plan.is_feasible);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("5. Compress & Verify");
            ui.separator();

            ui.horizontal(|ui| {
                let can_start = !is_busy && plan_feasible && built_request.is_some();
                if ui
                    .add_enabled(can_start, egui::Button::new("Start Compression"))
                    .clicked()
                    && let Some(req) = built_request.clone()
                {
                    actions.push(UiAction::StartCompression(req));
                }

                let can_cancel = comp.job_state == CompressionJobState::Running;
                if ui
                    .add_enabled(can_cancel, egui::Button::new("Cancel"))
                    .clicked()
                {
                    actions.push(UiAction::CancelCompression);
                }

                ui.colored_label(muted_color, format!("Status: {}", comp.job_state.label()));
            });

            if comp.job_state == CompressionJobState::Running {
                ui.add_space(6.0);
                ui.add(
                    egui::ProgressBar::new(comp.progress_fraction.clamp(0.0, 1.0))
                        .show_percentage()
                        .text(&comp.pass_label),
                );
            }

            if let Some(err) = &comp.error_message {
                ui.add_space(6.0);
                ui.colored_label(err_color, format!("Compression failed: {err}"));
                if ui.button("Dismiss Error").clicked() {
                    actions.push(UiAction::ClearCompressionResult);
                }
            }

            if let Some(result) = &comp.last_result {
                ui.add_space(6.0);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let header_color = if result.exceeded_target {
                        warn_color
                    } else {
                        ok_color
                    };
                    ui.colored_label(
                        header_color,
                        if result.exceeded_target {
                            "Compression Completed (Target Size Exceeded — Original Preserved)"
                        } else {
                            "Compression Completed & Verified"
                        },
                    );
                    ui.label(format!("Output file: {}", result.output_path.display()));
                    ui.label(format!(
                        "Size: {} -> {} ({:.1}% reduction)",
                        format_bytes(result.source_bytes),
                        format_bytes(result.actual_bytes),
                        result.reduction_percent
                    ));
                    ui.label(format!(
                        "Encoder: {} ({})",
                        result.encoder_id,
                        if result.used_hardware_encoder {
                            "Hardware"
                        } else {
                            "Software"
                        }
                    ));

                    if result.exceeded_target {
                        if let Some(target) = result.target_bytes {
                            ui.colored_label(
                                warn_color,
                                format!(
                                    "Actual size ({}) exceeded target ({}). The output was kept and the original was not modified.",
                                    format_bytes(result.actual_bytes),
                                    format_bytes(target),
                                ),
                            );
                        }
                        if let Some(tighter) = result.suggested_tighter_margin_percent
                            && let Some(req) = built_request.clone()
                            && ui
                                .button(format!("Re-encode with Tighter Margin ({tighter:.1}%)"))
                                .clicked()
                        {
                            settings.compression.safety_margin_percent = tighter;
                            actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
                            actions.push(UiAction::StartCompression(req));
                        }
                    }

                    if ui.button("Clear Result").clicked() {
                        actions.push(UiAction::ClearCompressionResult);
                    }
                });
            }
        });
    });

    actions
}

fn sync_initial_state(ui_state: &mut CompressionUiState, settings: &AppSettings) {
    if ui_state.initialized_from_settings {
        return;
    }
    ui_state.mode = match settings.compression.default_mode.as_str() {
        "quality" => CompressionUiMode::TargetQuality,
        "reduce_percent" => CompressionUiMode::ReduceByPercentage,
        "custom_bitrate" => CompressionUiMode::CustomBitrate,
        _ => CompressionUiMode::TargetSize,
    };
    ui_state.target_size_value = settings.compression.target_size.max(1) as f64;
    ui_state.target_size_unit = if settings
        .compression
        .target_unit
        .eq_ignore_ascii_case("GB")
    {
        TargetSizeUnit::Gb
    } else {
        TargetSizeUnit::Mb
    };
    ui_state.audio_bitrate_kbps = settings.compression.audio_bitrate;
    ui_state.initialized_from_settings = true;
}

fn resolve_output_dir(
    ui_state: &CompressionUiState,
    settings: &AppSettings,
    snapshot: &AppSnapshot,
) -> PathBuf {
    if let Some(dir) = &ui_state.output_dir_override {
        return dir.clone();
    }
    if !settings.recording.output_directory.as_os_str().is_empty() {
        return settings.recording.output_directory.clone();
    }
    snapshot.recordings_dir.clone()
}

fn compatible_video_codecs(container: TargetContainer) -> &'static [TargetVideoCodec] {
    match container {
        TargetContainer::Mp4 => &[TargetVideoCodec::H264, TargetVideoCodec::H265],
        TargetContainer::Mkv => &[
            TargetVideoCodec::H264,
            TargetVideoCodec::H265,
            TargetVideoCodec::Vp9,
            TargetVideoCodec::Av1,
        ],
        TargetContainer::WebM => &[TargetVideoCodec::Vp9, TargetVideoCodec::Av1],
    }
}

fn compatible_audio_codecs(container: TargetContainer) -> &'static [TargetAudioCodec] {
    match container {
        TargetContainer::Mp4 => &[TargetAudioCodec::Aac],
        TargetContainer::Mkv => &[TargetAudioCodec::Aac, TargetAudioCodec::Opus],
        TargetContainer::WebM => &[TargetAudioCodec::Opus],
    }
}

fn enforce_container_codecs(ui_state: &mut CompressionUiState) {
    let valid_v = compatible_video_codecs(ui_state.container);
    if !valid_v.contains(&ui_state.video_codec) {
        ui_state.video_codec = valid_v[0];
    }
    let valid_a = compatible_audio_codecs(ui_state.container);
    if !valid_a.contains(&ui_state.audio_codec) {
        ui_state.audio_codec = valid_a[0];
    }
}

fn build_request(
    ui_state: &CompressionUiState,
    input_path: PathBuf,
    output_dir: PathBuf,
) -> CompressionRequest {
    let mode = match ui_state.mode {
        CompressionUiMode::TargetSize => CompressionMode::TargetSize {
            target_bytes: ui_state
                .target_size_unit
                .to_bytes(ui_state.target_size_value)
                .max(1),
        },
        CompressionUiMode::TargetQuality => CompressionMode::TargetQuality {
            crf: ui_state.target_crf,
        },
        CompressionUiMode::ReduceByPercentage => CompressionMode::ReduceByPercentage {
            percent: ui_state.reduce_percent,
        },
        CompressionUiMode::CustomBitrate => CompressionMode::CustomBitrate {
            video_bitrate_kbps: ui_state.custom_video_bitrate_kbps,
        },
    };

    CompressionRequest {
        input_path,
        output_dir,
        mode,
        container: ui_state.container,
        video_codec: ui_state.video_codec,
        audio_codec: ui_state.audio_codec,
        audio_bitrate_kbps: ui_state.audio_bitrate_kbps,
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.2} GB", bytes as f64 / 1_000_000_000.0)
    } else if bytes >= 1_000_000 {
        format!("{:.2} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{bytes} B")
    }
}

fn format_duration_secs(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "00:00:00.0".to_owned();
    }
    let total_tenths = (secs * 10.0).round() as u64;
    let tenths = total_tenths % 10;
    let total_secs = total_tenths / 10;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let rem_secs = total_secs % 60;
    format!("{hours:02}:{mins:02}:{rem_secs:02}.{tenths}")
}
