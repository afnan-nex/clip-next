use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::ui::{
    PreviewPresenter, SourcesUiState, UiAction, render_live_preview_panel, semantic_colors,
    window_compatibility_badge,
};
use crate::utils::{AppSnapshot, SelectedSource, WindowSourceInfo};

/// Render the Capture Sources view (`D-01`..`D-05`) with compact live preview, Displays & Monitors cards, and the 6-column Application Windows table.
pub fn render(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    sources_ui: &mut SourcesUiState,
    preview_presenter: &PreviewPresenter,
) -> Vec<UiAction> {
    let mut actions = Vec::new();

    sources_ui.sync_icon_textures(ui.ctx(), &snapshot.windows);

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Capture Sources");
        ui.label("Select an entire desktop, individual monitor, or application window to capture.");
        ui.add_space(8.0);

        // Top control bar: search filter, tool/hidden toggle, auto-refresh toggle, manual refresh
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label("Filter:");
                ui.add(
                    egui::TextEdit::singleline(&mut sources_ui.filter_text)
                        .hint_text("Search window title or process...")
                        .desired_width(240.0),
                );

                ui.checkbox(
                    &mut sources_ui.show_tool_hidden,
                    "Show tool/hidden windows",
                );
                ui.checkbox(&mut sources_ui.auto_refresh_enabled, "Auto-refresh (2.5s)");

                let refresh_label = if snapshot.enumeration_in_flight {
                    "Refreshing..."
                } else {
                    "Refresh Sources"
                };
                if ui
                    .add_enabled(
                        !snapshot.enumeration_in_flight,
                        egui::Button::new(refresh_label),
                    )
                    .clicked()
                {
                    actions.push(UiAction::RefreshSources);
                }

                if let Some(ts) = &snapshot.last_enumerated_at {
                    ui.weak(format!("Last updated: {ts}"));
                } else if snapshot.enumeration_in_flight {
                    ui.weak("Enumerating sources...");
                }
            });
        });

        // Closed / Missing warning banner if selected window vanished on refresh (D-02)
        if snapshot.selected_window_missing
            && let Some(SelectedSource::Window(win)) = &snapshot.selected_source
        {
            ui.add_space(8.0);
            let (_, warn_color, err_color, _) = semantic_colors(ui);
            egui::Frame::group(ui.style())
                .stroke(egui::Stroke::new(1.5, err_color))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(err_color, "Closed / Missing");
                        ui.colored_label(
                            warn_color,
                            format!(
                                "Selected window \"{}\" (PID {}) is no longer open. Selection is preserved until you choose another source.",
                                win.title, win.pid
                            ),
                        );
                    });
                });
        }

        ui.add_space(10.0);

        // Compact Live Capture Preview & Status Panel (D-01, D-03, D-05)
        actions.extend(render_live_preview_panel(
            ui,
            snapshot,
            preview_presenter,
            true,
        ));

        ui.add_space(10.0);

        // Displays & Monitors card row directly above Application Windows (D-03)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Displays & Monitors");
            ui.separator();

            if snapshot.displays.is_empty() {
                ui.weak("No displays enumerated yet.");
            } else {
                let (ok_color, _, _, _) = semantic_colors(ui);
                ui.horizontal_wrapped(|ui| {
                    for display in &snapshot.displays {
                        let is_selected = matches!(
                            &snapshot.selected_source,
                            Some(SelectedSource::Display(sel)) if sel.target == display.target
                        );
                        let stroke = if is_selected {
                            egui::Stroke::new(2.0, ok_color)
                        } else {
                            ui.visuals().widgets.noninteractive.bg_stroke
                        };
                        let fill = if is_selected {
                            ui.visuals().selection.bg_fill.linear_multiply(0.35)
                        } else {
                            ui.visuals().widgets.inactive.bg_fill
                        };

                        let card = egui::Frame::new()
                            .stroke(stroke)
                            .fill(fill)
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(180.0);
                                ui.horizontal(|ui| {
                                    ui.strong(&display.name);
                                    if display.is_primary {
                                        ui.colored_label(ok_color, "[Primary]");
                                    }
                                });
                                ui.label(format!(
                                    "{}x{} · {}% DPI",
                                    display.bounds.width,
                                    display.bounds.height,
                                    display.scale_percent
                                ));
                                ui.weak(format!(
                                    "Pos ({}, {})",
                                    display.bounds.left, display.bounds.top
                                ));
                            });

                        let resp = card
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            actions.push(UiAction::SelectSource(SelectedSource::Display(
                                display.clone(),
                            )));
                        }
                    }
                });
            }
        });

        ui.add_space(10.0);

        // Application Windows 6-column TableBuilder (D-01, D-04, D-05)
        let filter_lower = sources_ui.filter_text.trim().to_ascii_lowercase();
        let filtered_windows: Vec<&WindowSourceInfo> = snapshot
            .windows
            .iter()
            .filter(|w| !w.is_tool_or_hidden || sources_ui.show_tool_hidden)
            .filter(|w| {
                if filter_lower.is_empty() {
                    true
                } else {
                    w.title.to_ascii_lowercase().contains(&filter_lower)
                        || w.process_name.to_ascii_lowercase().contains(&filter_lower)
                }
            })
            .collect();

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong("Application Windows");
                ui.weak(format!("({} shown)", filtered_windows.len()));
            });
            ui.separator();

            TableBuilder::new(ui)
                .id_salt("capture_sources_table")
                .striped(true)
                .resizable(true)
                .column(Column::initial(220.0).at_least(140.0))
                .column(Column::initial(130.0).at_least(80.0))
                .column(Column::initial(65.0).at_least(50.0))
                .column(Column::initial(100.0).at_least(80.0))
                .column(Column::initial(85.0).at_least(70.0))
                .column(Column::remainder().at_least(140.0))
                .header(22.0, |mut header| {
                    header.col(|ui| {
                        ui.strong("Title");
                    });
                    header.col(|ui| {
                        ui.strong("Process");
                    });
                    header.col(|ui| {
                        ui.strong("PID");
                    });
                    header.col(|ui| {
                        ui.strong("Dimensions");
                    });
                    header.col(|ui| {
                        ui.strong("State");
                    });
                    header.col(|ui| {
                        ui.strong("Compatibility");
                    });
                })
                .body(|mut body| {
                    if filtered_windows.is_empty() {
                        body.row(24.0, |mut row| {
                            row.col(|ui| {
                                ui.weak(if snapshot.enumeration_in_flight {
                                    "Enumerating application windows..."
                                } else {
                                    "No matching application windows"
                                });
                            });
                            row.col(|ui| {
                                ui.weak("—");
                            });
                            row.col(|ui| {
                                ui.weak("—");
                            });
                            row.col(|ui| {
                                ui.weak("—");
                            });
                            row.col(|ui| {
                                ui.weak("—");
                            });
                            row.col(|ui| {
                                ui.weak("—");
                            });
                        });
                    } else {
                        for win in &filtered_windows {
                            let is_selected = matches!(
                                &snapshot.selected_source,
                                Some(SelectedSource::Window(sel)) if sel.id == win.id
                            );
                            body.row(24.0, |mut row| {
                                row.col(|ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(tex) =
                                            sources_ui.icon_textures.get(&win.icon_key)
                                        {
                                            ui.add(
                                                egui::Image::new(tex)
                                                    .fit_to_exact_size(egui::vec2(16.0, 16.0)),
                                            );
                                        } else {
                                            ui.add_space(16.0);
                                        }
                                        let display_title = if win.title.trim().is_empty() {
                                            "(Untitled)"
                                        } else {
                                            &win.title
                                        };
                                        if ui.selectable_label(is_selected, display_title).clicked() {
                                            actions.push(UiAction::SelectSource(
                                                SelectedSource::Window((*win).clone()),
                                            ));
                                        }
                                    });
                                });
                                row.col(|ui| {
                                    ui.label(&win.process_name);
                                });
                                row.col(|ui| {
                                    ui.label(win.pid.to_string());
                                });
                                row.col(|ui| {
                                    ui.label(format!(
                                        "{}x{}",
                                        win.bounds.width, win.bounds.height
                                    ));
                                });
                                row.col(|ui| {
                                    ui.label(if win.is_minimized {
                                        "Minimized"
                                    } else {
                                        "Visible"
                                    });
                                });
                                row.col(|ui| {
                                    window_compatibility_badge(ui, win.compatibility);
                                });
                            });
                        }
                    }
                });
        });
    });

    actions
}
