use eframe::egui;

use crate::storage::AppSettings;
use crate::ui::{UiAction, render_audio_meter_bar, semantic_colors};
use crate::utils::{AppSnapshot, AudioDeviceInfo, AudioOutputMode, AudioStreamHealth};

const SAMPLE_RATES: [u32; 2] = [44100, 48000];

fn selected_device_label(selected_id: &str, devices: &[AudioDeviceInfo]) -> String {
    if selected_id.trim().is_empty() || selected_id.eq_ignore_ascii_case("default") {
        if let Some(def) = devices.iter().find(|d| d.is_default) {
            return format!("System Default ({})", def.friendly_name);
        }
        return "System Default".to_owned();
    }
    if let Some(dev) = devices.iter().find(|d| d.id == selected_id) {
        if dev.is_default {
            return format!("{} [Default]", dev.friendly_name);
        }
        return dev.friendly_name.clone();
    }
    format!("Disconnected ({selected_id})")
}

fn render_device_combo(
    ui: &mut egui::Ui,
    id_salt: &str,
    selected_id: &mut String,
    devices: &[AudioDeviceInfo],
) -> bool {
    let prev = selected_id.clone();
    let label = selected_device_label(selected_id, devices);
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(label)
        .width(340.0)
        .show_ui(ui, |ui| {
            let default_label = if let Some(def) = devices.iter().find(|d| d.is_default) {
                format!("System Default ({})", def.friendly_name)
            } else {
                "System Default".to_owned()
            };
            ui.selectable_value(selected_id, "default".to_owned(), default_label);

            for dev in devices {
                let text = if dev.is_default {
                    format!("{} [Default]", dev.friendly_name)
                } else {
                    dev.friendly_name.clone()
                };
                ui.selectable_value(selected_id, dev.id.clone(), text);
            }
        });
    *selected_id != prev
}

/// Render the Audio Settings view with WASAPI endpoint selectors, mute/gain, 5 output modes,
/// live peak/RMS meters, and non-blocking device health status (`AUD-01`, `AUD-02`, `AUD-03`, `AUD-06`).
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
        ui.horizontal_wrapped(|ui| {
            ui.heading("Audio Settings");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh Devices").clicked() {
                    actions.push(UiAction::RefreshAudioDevices);
                }
            });
        });
        ui.label(
            "Configure independent WASAPI system loopback and microphone capture, live meters, and output track routing.",
        );
        ui.add_space(8.0);

        // Non-blocking Device Health / Recovery Warning Banner (AUD-04, D-02)
        let sys_err = matches!(
            snapshot.audio_telemetry.system_health,
            AudioStreamHealth::DisconnectedRecovering | AudioStreamHealth::Error(_)
        );
        let mic_err = matches!(
            snapshot.audio_telemetry.mic_health,
            AudioStreamHealth::DisconnectedRecovering | AudioStreamHealth::Error(_)
        );
        if snapshot.audio_telemetry.warning.is_some() || sys_err || mic_err {
            let accent = if matches!(
                snapshot.audio_telemetry.system_health,
                AudioStreamHealth::Error(_)
            ) || matches!(
                snapshot.audio_telemetry.mic_health,
                AudioStreamHealth::Error(_)
            ) {
                err_color
            } else {
                warn_color
            };

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(accent, "Audio Health Warning:");
                    if let Some(warning) = &snapshot.audio_telemetry.warning {
                        ui.label(warning);
                    } else {
                        ui.label("Audio endpoint disconnected or recovering; QPC-paced silence is active.");
                    }
                });
            });
            ui.add_space(8.0);
        }

        // Live Peak/RMS Meters (AUD-03)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Live Audio Levels (Peak / RMS)");
            ui.separator();

            ui.columns(2, |cols| {
                render_audio_meter_bar(
                    &mut cols[0],
                    "System Audio (Loopback)",
                    &snapshot.audio_telemetry.system_meter,
                    &snapshot.audio_telemetry.system_health,
                );
                render_audio_meter_bar(
                    &mut cols[1],
                    "Microphone Input",
                    &snapshot.audio_telemetry.mic_meter,
                    &snapshot.audio_telemetry.mic_health,
                );
            });
        });

        ui.add_space(8.0);

        // Capture Endpoints & Gain/Mute Controls
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("Capture Endpoints & Levels");
                if is_active {
                    ui.weak("(Device, sample rate, and mode locked while recording)");
                }
            });
            ui.separator();

            egui::Grid::new("audio_settings_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("System audio (loopback):");
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(!is_active, |ui| {
                            if ui
                                .checkbox(
                                    &mut settings.audio.system_audio_enabled,
                                    "Enable system audio",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                        if ui
                            .checkbox(&mut settings.audio.system_audio_muted, "Mute")
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Playback endpoint:");
                    ui.add_enabled_ui(!is_active && settings.audio.system_audio_enabled, |ui| {
                        if render_device_combo(
                            ui,
                            "system_audio_device_combo",
                            &mut settings.audio.system_audio_device,
                            &snapshot.playback_devices,
                        ) {
                            changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Microphone input:");
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(!is_active, |ui| {
                            if ui
                                .checkbox(
                                    &mut settings.audio.microphone_enabled,
                                    "Enable microphone",
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                        if ui
                            .checkbox(&mut settings.audio.microphone_muted, "Mute")
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Microphone endpoint:");
                    ui.add_enabled_ui(!is_active && settings.audio.microphone_enabled, |ui| {
                        if render_device_combo(
                            ui,
                            "microphone_device_combo",
                            &mut settings.audio.microphone_device,
                            &snapshot.mic_devices,
                        ) {
                            changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Microphone gain:");
                    ui.add_enabled_ui(settings.audio.microphone_enabled, |ui| {
                        let gain_resp = ui.add(
                            egui::Slider::new(
                                &mut settings.audio.microphone_gain_percent,
                                0..=200,
                            )
                            .suffix("%"),
                        );
                        if gain_resp.drag_stopped()
                            || (gain_resp.changed() && !gain_resp.dragged())
                        {
                            changed = true;
                        }
                    });
                    ui.end_row();

                    ui.label("Target sample rate:");
                    ui.add_enabled_ui(!is_active, |ui| {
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
                    });
                    ui.end_row();
                });
        });

        ui.add_space(8.0);

        // 5 Audio Output Modes (AUD-06, D-01)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong("Audio Output Mode");
                ui.weak(format!(
                    "(Effective: {})",
                    settings.audio.effective_output_mode().label()
                ));
            });
            ui.separator();

            ui.add_enabled_ui(!is_active, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for mode in AudioOutputMode::ALL {
                        let prev = settings.audio.audio_output_mode;
                        ui.radio_value(&mut settings.audio.audio_output_mode, mode, mode.label());
                        if settings.audio.audio_output_mode != prev {
                            settings.audio.separate_audio_tracks =
                                mode == AudioOutputMode::SeparateTracks;
                            changed = true;
                        }
                    }
                });
            });

            ui.add_space(4.0);
            let mode_desc = match settings.audio.effective_output_mode() {
                AudioOutputMode::Combined => {
                    "Mixes system audio and microphone into a single stereo track in FFmpeg."
                }
                AudioOutputMode::SeparateTracks => {
                    "Muxes system audio and microphone as two independent stereo tracks."
                }
                AudioOutputMode::SystemOnly => "Records system playback audio only.",
                AudioOutputMode::MicOnly => "Records microphone input only.",
                AudioOutputMode::None => "Records video only with no audio tracks.",
            };
            ui.weak(mode_desc);
        });

        if changed {
            settings.audio.clamp_validated();
            actions.push(UiAction::SaveSettings(Box::new(settings.clone())));
        }
    });

    actions
}
