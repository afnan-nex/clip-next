use std::sync::Arc;

use app_core::services::sha256_hex;
use app_core::{AppStats, ClipItem, ClipKind, ClipboardService, Folder, PasteOutcome, SearchQuery};
use app_platform::{ClipboardProvider, PasteSimulationOutcome, PasteSimulator};
use base64::Engine;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tokio::sync::Mutex;

/// Shared application state managed by Tauri.
pub struct AppState {
    pub service: ClipboardService,
    pub clipboard: Arc<dyn ClipboardProvider>,
    pub paste_sim: Arc<dyn PasteSimulator>,
    pub last_seen_hash: Mutex<Option<String>>,
}

impl AppState {
    /// Copies a clip to the OS clipboard and optionally simulates Ctrl+V / Cmd+V.
    pub async fn execute_paste(
        &self,
        app: &AppHandle,
        clip_id: &str,
        simulate_paste: bool,
    ) -> Result<PasteOutcome, String> {
        let clip = self.service.get_clip(clip_id).map_err(|e| e.to_string())?;

        // Prevent the background watcher from re-capturing our own clipboard write.
        {
            let mut last = self.last_seen_hash.lock().await;
            *last = Some(clip.content_hash.clone());
        }

        match clip.kind {
            ClipKind::Image => {
                let rel = clip
                    .image_path
                    .as_deref()
                    .ok_or_else(|| "missing image path".to_string())?;
                let path = self
                    .service
                    .resolve_image_path(rel)
                    .map_err(|e| e.to_string())?;
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                let hash = sha256_hex(&bytes);
                {
                    let mut last = self.last_seen_hash.lock().await;
                    *last = Some(hash);
                }
                self.clipboard
                    .write_png(&bytes)
                    .map_err(|e| e.to_string())?;
            }
            ClipKind::Text | ClipKind::Url | ClipKind::Code => {
                let text = clip.content_text.as_deref().unwrap_or_default();
                self.clipboard.write_text(text).map_err(|e| e.to_string())?;
            }
        }

        let _ = self.service.mark_used(clip_id);
        let _ = app.emit("clips-changed", ());

        let mut simulated = false;
        let mut note = None;

        if simulate_paste {
            if let Some(window) = app.get_webview_window("main") {
                if window.is_visible().unwrap_or(false) {
                    let _ = window.hide();
                    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                }
            }

            match self.paste_sim.simulate_paste() {
                Ok(PasteSimulationOutcome::Simulated) => {
                    simulated = true;
                }
                Ok(PasteSimulationOutcome::Unavailable(reason)) => {
                    note = Some(reason);
                }
                Err(err) => {
                    note = Some(format!("Copied to clipboard ({err})"));
                }
            }
        }

        Ok(PasteOutcome {
            clip_id: clip_id.to_string(),
            copied_to_clipboard: true,
            simulated_paste: simulated,
            note,
        })
    }
}

#[tauri::command]
pub async fn search_clips(
    state: State<'_, Arc<AppState>>,
    query: SearchQuery,
) -> Result<Vec<ClipItem>, String> {
    state.service.search(&query).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_stats(state: State<'_, Arc<AppState>>) -> Result<AppStats, String> {
    state.service.stats().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_clip_image_data_url(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<String, String> {
    let clip = state.service.get_clip(&id).map_err(|e| e.to_string())?;
    let rel = clip
        .image_path
        .as_deref()
        .ok_or_else(|| "clip has no image".to_string())?;
    let full_path = state
        .service
        .resolve_image_path(rel)
        .map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&full_path).map_err(|e| e.to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:image/png;base64,{b64}"))
}

#[tauri::command]
pub async fn toggle_pin(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<ClipItem, String> {
    let updated = state.service.toggle_pin(&id).map_err(|e| e.to_string())?;
    let _ = app.emit("clips-changed", ());
    Ok(updated)
}

#[tauri::command]
pub async fn move_clip_to_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    folder_id: Option<String>,
) -> Result<ClipItem, String> {
    let updated = state
        .service
        .move_to_folder(&id, folder_id.as_deref())
        .map_err(|e| e.to_string())?;
    let _ = app.emit("clips-changed", ());
    Ok(updated)
}

#[tauri::command]
pub async fn assign_clip_shortcut(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    shortcut: Option<String>,
) -> Result<ClipItem, String> {
    let previous = state.service.get_clip(&id).map_err(|e| e.to_string())?;
    let updated = state
        .service
        .assign_shortcut(&id, shortcut.as_deref())
        .map_err(|e| e.to_string())?;

    let gs = app.global_shortcut();
    if let Some(ref old_sc) = previous.shortcut {
        let _ = gs.unregister(old_sc.as_str());
    }
    if let Some(ref new_sc) = updated.shortcut {
        if let Err(err) = gs.register(new_sc.as_str()) {
            // Rollback DB shortcut if OS rejected the global hotkey
            let _ = state
                .service
                .assign_shortcut(&id, previous.shortcut.as_deref());
            if let Some(ref old_sc) = previous.shortcut {
                let _ = gs.register(old_sc.as_str());
            }
            return Err(format!(
                "could not register global shortcut '{new_sc}': {err}"
            ));
        }
    }

    let _ = app.emit("clips-changed", ());
    Ok(updated)
}

#[tauri::command]
pub async fn paste_clip(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    simulate_paste: bool,
) -> Result<PasteOutcome, String> {
    state.execute_paste(&app, &id, simulate_paste).await
}

#[tauri::command]
pub async fn delete_clip(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    let clip = state.service.get_clip(&id).map_err(|e| e.to_string())?;
    if let Some(ref sc) = clip.shortcut {
        let _ = app.global_shortcut().unregister(sc.as_str());
    }
    state.service.delete_clip(&id).map_err(|e| e.to_string())?;
    let _ = app.emit("clips-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn clear_unpinned(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<usize, String> {
    let removed = state.service.clear_unpinned().map_err(|e| e.to_string())?;
    let _ = app.emit("clips-changed", ());
    Ok(removed)
}

#[tauri::command]
pub async fn list_folders(state: State<'_, Arc<AppState>>) -> Result<Vec<Folder>, String> {
    state.service.list_folders().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
    color: Option<String>,
) -> Result<Folder, String> {
    let folder = state
        .service
        .create_folder(&name, color.as_deref())
        .map_err(|e| e.to_string())?;
    let _ = app.emit("clips-changed", ());
    Ok(folder)
}

#[tauri::command]
pub async fn rename_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    name: String,
) -> Result<Folder, String> {
    let folder = state
        .service
        .rename_folder(&id, &name)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("clips-changed", ());
    Ok(folder)
}

#[tauri::command]
pub async fn delete_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<(), String> {
    state
        .service
        .delete_folder(&id)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("clips-changed", ());
    Ok(())
}

#[tauri::command]
pub async fn create_manual_clip(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    text: String,
    folder_id: Option<String>,
) -> Result<Option<ClipItem>, String> {
    let created = state
        .service
        .capture_text(&text)
        .map_err(|e| e.to_string())?;
    if let Some(ref item) = created {
        if let Some(ref fid) = folder_id {
            let updated = state
                .service
                .move_to_folder(&item.id, Some(fid))
                .map_err(|e| e.to_string())?;
            let _ = app.emit("clips-changed", ());
            return Ok(Some(updated));
        }
        let _ = app.emit("clips-changed", ());
    }
    Ok(created)
}
