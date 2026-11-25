use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::ui::{SourcesUiState, UiAction};
use crate::utils::AppSnapshot;

/// Render the Capture Sources view layout (`D-04`) with Phase 2 enumeration readiness.
pub fn render(
    ui: &mut egui::Ui,
    _snapshot: &AppSnapshot,
    _sources_ui: &mut SourcesUiState,
) -> Vec<UiAction> {
    let actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Capture Sources");
        ui.label("Inspect available application windows, displays, and minimized-capture compatibility.");
        ui.add_space(8.0);

        // Search & refresh control header (Phase 2)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let mut filter_placeholder = String::new();
                ui.label("Filter:");
                ui.add_enabled(
                    false,
                    egui::TextEdit::singleline(&mut filter_placeholder)
                        .hint_text("Search windows or processes (Phase 2)...")
                        .desired_width(260.0),
                );
                ui.add_enabled(false, egui::Button::new("Refresh Sources"));
            });
        });

        ui.add_space(10.0);

        // Source table columns (`Title`, `Process`, `PID`, `Dimensions`, `State`, `Compatibility`)
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Discovered Windows & Displays");
            ui.separator();

            TableBuilder::new(ui)
                .id_salt("capture_sources_table")
                .striped(true)
                .resizable(true)
                .column(Column::initial(180.0).at_least(120.0))
                .column(Column::initial(120.0).at_least(80.0))
                .column(Column::initial(65.0).at_least(50.0))
                .column(Column::initial(100.0).at_least(80.0))
                .column(Column::initial(90.0).at_least(70.0))
                .column(Column::remainder().at_least(130.0))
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
                    body.row(24.0, |mut row| {
                        row.col(|ui| {
                            ui.weak("No live sources enumerated in Phase 1");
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
                            ui.weak("Pending");
                        });
                        row.col(|ui| {
                            ui.weak("Phase 2 (SRC-01..03)");
                        });
                    });
                });
        });

        ui.add_space(10.0);

        // Honest Phase 2/3 capability card
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Phase 2 & Phase 3 Scope");
            ui.separator();
            ui.label(
                "Live Win32/DWM window & monitor enumeration (EnumWindows, DWMWA_CLOAKED filtering, process icons, and display bounds) arrives in Phase 2 (SRC-01..SRC-03).",
            );
            ui.add_space(4.0);
            ui.label(
                "WGC / DXGI Desktop Duplication / PrintWindow capture and honest minimized-window pixel freshness detection arrive in Phase 3.",
            );
        });
    });

    actions
}
