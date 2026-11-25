use eframe::egui;

use crate::ui::UiAction;
use crate::utils::AppSnapshot;

/// Render the Recording History view displaying resolved paths and Phase 6/7 scope.
pub fn render(ui: &mut egui::Ui, snapshot: &AppSnapshot) -> Vec<UiAction> {
    let actions = Vec::new();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.heading("Recording History");
        ui.label("Browse recorded clips, inspect metadata, and launch post-recording actions.");
        ui.add_space(8.0);

        // Resolved storage directories from AppSnapshot
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Resolved Storage Directories");
            ui.separator();

            egui::Grid::new("history_paths_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("Storage mode:");
                    ui.label(&snapshot.storage_mode_label);
                    ui.end_row();

                    ui.strong("Recordings directory:");
                    ui.label(snapshot.recordings_dir.display().to_string());
                    ui.end_row();

                    ui.strong("Temp directory:");
                    ui.label(snapshot.temp_dir.display().to_string());
                    ui.end_row();
                });
        });

        ui.add_space(10.0);

        // Honest Phase 6/7 capability card
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.strong("Phase 6 & Phase 7 Recording History Scope");
            ui.separator();
            ui.label(
                "Persistent history.json metadata indexing and file actions (Open, Open Folder, Play, Compress, Rename, Delete) arrive in Phases 6–7 (HIS-01, HIS-02).",
            );
        });
    });

    actions
}
