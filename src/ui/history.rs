use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::storage::HistoryCompressionState;
use crate::ui::{
    HistoryFilter, HistoryUiState, UiAction, format_bytes, format_elapsed_ms, semantic_colors,
};
use crate::utils::{AppSnapshot, HistoryEntryStatus};

const MAX_RENAME_LEN: usize = 200;

fn matches_history_filter(item: &HistoryEntryStatus, filter: HistoryFilter, query: &str) -> bool {
    let filter_ok = match filter {
        HistoryFilter::All => true,
        HistoryFilter::Compressed => {
            matches!(item.entry.compression, HistoryCompressionState::Compressed { .. })
        }
        HistoryFilter::NotCompressed => {
            matches!(item.entry.compression, HistoryCompressionState::NotCompressed)
        }
        HistoryFilter::Missing => !item.file_exists,
    };

    if !filter_ok {
        return false;
    }

    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }

    item.entry.filename.to_ascii_lowercase().contains(&q)
        || item.entry.format.to_ascii_lowercase().contains(&q)
        || item.entry.encoder.to_ascii_lowercase().contains(&q)
}

/// Render the Recording History view with search, filters, `TableBuilder`, 6 actions,
/// Rename/Delete modals, and missing-file recovery (`HIS-02`, `D-02`, `D-03`, `D-04`, `D-05`).
pub fn render(
    ui: &mut egui::Ui,
    snapshot: &AppSnapshot,
    history_ui: &mut HistoryUiState,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let (ok_color, _, err_color, muted_color) = semantic_colors(ui);

    ui.heading("Recording History");
    ui.label("Browse recorded clips, search or filter entries, and run post-recording actions.");
    ui.add_space(8.0);

    // Search, Filter & Refresh toolbar
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if ui.button("Refresh").clicked() {
                actions.push(UiAction::RefreshHistory);
            }

            ui.separator();
            ui.label("Search:");
            ui.add(
                egui::TextEdit::singleline(&mut history_ui.search_query)
                    .desired_width(220.0)
                    .hint_text("Filename, format, encoder..."),
            );
            if !history_ui.search_query.is_empty() && ui.button("Clear").clicked() {
                history_ui.search_query.clear();
            }

            ui.separator();
            ui.label("Filter:");
            for filter in HistoryFilter::ALL {
                let selected = history_ui.filter == filter;
                if ui.selectable_label(selected, filter.label()).clicked() {
                    history_ui.filter = filter;
                }
            }
        });
    });

    ui.add_space(6.0);

    let filtered: Vec<&HistoryEntryStatus> = snapshot
        .history_entries
        .iter()
        .filter(|item| matches_history_filter(item, history_ui.filter, &history_ui.search_query))
        .collect();

    ui.horizontal(|ui| {
        ui.weak(format!(
            "Showing {} of {} recordings",
            filtered.len(),
            snapshot.history_entries.len()
        ));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.weak(format!(
                "Recordings dir: {}",
                snapshot.recordings_dir.display()
            ));
        });
    });
    ui.add_space(6.0);

    let mut rename_just_opened = false;
    if filtered.is_empty() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if snapshot.history_entries.is_empty() {
                ui.label("No recordings in history yet. Completed recordings and compressed outputs appear here automatically.");
            } else {
                ui.label("No recordings match the current search or filter.");
            }
        });
    } else {
        let mut open_rename: Option<(String, String)> = None;
        let mut open_delete: Option<(String, String, bool)> = None;

        TableBuilder::new(ui)
            .id_salt("recording_history_table")
            .striped(true)
            .resizable(true)
            .column(Column::initial(220.0).at_least(150.0))
            .column(Column::initial(145.0).at_least(110.0))
            .column(Column::initial(75.0).at_least(65.0))
            .column(Column::initial(125.0).at_least(100.0))
            .column(Column::initial(80.0).at_least(65.0))
            .column(Column::initial(140.0).at_least(110.0))
            .column(Column::remainder().at_least(310.0))
            .header(24.0, |mut header| {
                header.col(|ui| {
                    ui.strong("File");
                });
                header.col(|ui| {
                    ui.strong("Recorded");
                });
                header.col(|ui| {
                    ui.strong("Duration");
                });
                header.col(|ui| {
                    ui.strong("Resolution / FPS");
                });
                header.col(|ui| {
                    ui.strong("Size");
                });
                header.col(|ui| {
                    ui.strong("Status");
                });
                header.col(|ui| {
                    ui.strong("Actions");
                });
            })
            .body(|mut body| {
                for item in &filtered {
                    let entry = &item.entry;
                    body.row(30.0, |mut row| {
                        // File + Missing on disk badge
                        row.col(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&entry.filename)
                                    .on_hover_text(entry.file_path.display().to_string());
                                if !item.file_exists {
                                    ui.colored_label(err_color, "[Missing on disk]");
                                }
                            });
                        });

                        // Recorded timestamp
                        row.col(|ui| {
                            ui.label(&entry.recorded_at_utc);
                        });

                        // Duration
                        row.col(|ui| {
                            ui.monospace(format_elapsed_ms(entry.duration_ms));
                        });

                        // Resolution / FPS
                        row.col(|ui| {
                            ui.label(format!(
                                "{}x{} @ {:.0} fps",
                                entry.width, entry.height, entry.fps
                            ));
                        });

                        // File size
                        row.col(|ui| {
                            ui.label(format_bytes(entry.file_size_bytes));
                        });

                        // Compression status
                        row.col(|ui| match &entry.compression {
                            HistoryCompressionState::Compressed {
                                compressed_path,
                                compressed_size_bytes,
                                reduction_percent,
                                ..
                            } => {
                                ui.colored_label(
                                    ok_color,
                                    format!("Compressed (-{reduction_percent:.1}%)"),
                                )
                                .on_hover_text(format!(
                                    "{} ({})",
                                    compressed_path.display(),
                                    format_bytes(*compressed_size_bytes)
                                ));
                            }
                            HistoryCompressionState::NotCompressed => {
                                ui.colored_label(muted_color, "Not Compressed");
                            }
                        });

                        // Actions
                        row.col(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                if item.file_exists {
                                    if ui.button("Open").clicked() {
                                        actions.push(UiAction::OpenHistoryFile(
                                            entry.file_path.clone(),
                                        ));
                                    }
                                    if ui.button("Folder").clicked() {
                                        actions.push(UiAction::OpenHistoryFolder(
                                            entry.file_path.clone(),
                                        ));
                                    }
                                    if ui.button("Play").clicked() {
                                        actions.push(UiAction::PlayHistoryFile(
                                            entry.file_path.clone(),
                                        ));
                                    }
                                    if ui.button("Compress").clicked() {
                                        actions.push(UiAction::CompressHistoryEntry(
                                            entry.file_path.clone(),
                                        ));
                                    }
                                    if ui.button("Rename").clicked() {
                                        open_rename =
                                            Some((entry.id.clone(), entry.filename.clone()));
                                    }
                                    if ui.button("Delete").clicked() {
                                        open_delete = Some((
                                            entry.id.clone(),
                                            entry.filename.clone(),
                                            true,
                                        ));
                                    }
                                } else {
                                    let _ = ui.add_enabled(false, egui::Button::new("Open"));
                                    let _ = ui.add_enabled(false, egui::Button::new("Play"));
                                    let _ = ui.add_enabled(false, egui::Button::new("Compress"));
                                    let _ = ui.add_enabled(false, egui::Button::new("Rename"));

                                    // rfd::FileDialog MUST run on the COM STA UI thread.
                                    if ui.button("Locate...").clicked()
                                        && let Some(picked) = rfd::FileDialog::new()
                                            .add_filter(
                                                "Media files",
                                                crate::storage::ALLOWED_MEDIA_EXTENSIONS,
                                            )
                                            .set_directory(&snapshot.recordings_dir)
                                            .pick_file()
                                    {
                                        actions.push(UiAction::RelinkHistoryEntry {
                                            id: entry.id.clone(),
                                            new_path: picked,
                                        });
                                    }
                                    if ui.button("Remove").clicked() {
                                        actions.push(UiAction::DeleteHistoryEntry {
                                            id: entry.id.clone(),
                                            delete_file: false,
                                        });
                                    }
                                }
                            });
                        });
                    });
                }
            });

        if let Some(target) = open_rename {
            history_ui.rename_target = Some(target);
            rename_just_opened = true;
        }
        if let Some(target) = open_delete {
            history_ui.delete_target = Some(target);
        }
    }

    // Rename modal
    if let Some((id, mut draft)) = history_ui.rename_target.take() {
        let mut keep_open = true;
        let mut submit = false;

        egui::Window::new("Rename Recording")
            .id(egui::Id::unique("history_rename_modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                ui.label("Enter a new filename (extension is preserved if omitted):");
                ui.add_space(4.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .desired_width(320.0)
                        .char_limit(MAX_RENAME_LEN),
                );
                if rename_just_opened {
                    resp.request_focus();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }

                let trimmed = draft.trim();
                let valid = !trimmed.is_empty();
                if !valid {
                    ui.colored_label(err_color, "Filename cannot be empty.");
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(valid, egui::Button::new("Rename"))
                        .clicked()
                        || (submit && valid)
                    {
                        actions.push(UiAction::RenameHistoryEntry {
                            id: id.clone(),
                            new_name: trimmed.to_owned(),
                        });
                        keep_open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if keep_open {
            history_ui.rename_target = Some((id, draft));
        }
    }

    // Delete confirmation modal
    if let Some((id, filename, file_exists)) = history_ui.delete_target.take() {
        let mut keep_open = true;

        egui::Window::new("Delete Recording")
            .id(egui::Id::unique("history_delete_modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                ui.label(format!("Choose how to remove \"{filename}\":"));
                ui.small("Deleting the file permanently removes it from disk.");
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    if file_exists && ui.button("Delete File & Entry").clicked() {
                        actions.push(UiAction::DeleteHistoryEntry {
                            id: id.clone(),
                            delete_file: true,
                        });
                        keep_open = false;
                    }
                    if ui.button("Remove Entry Only").clicked() {
                        actions.push(UiAction::DeleteHistoryEntry {
                            id: id.clone(),
                            delete_file: false,
                        });
                        keep_open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        keep_open = false;
                    }
                });
            });

        if keep_open {
            history_ui.delete_target = Some((id, filename, file_exists));
        }
    }

    actions
}
