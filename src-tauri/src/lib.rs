mod commands;

use std::sync::Arc;
use std::time::Duration;

use app_core::services::sha256_hex;
use app_core::{ClipboardService, Database};
use app_platform::{AppPaths, ArboardClipboardProvider, ClipboardSnapshot, NativePasteSimulator};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::Mutex;
use tracing::{error, info, warn};

use crate::commands::AppState;

const TOGGLE_SHORTCUT: &str = "CmdOrControl+Shift+V";

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        let focused = window.is_focused().unwrap_or(false);
        if visible && focused {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }
}

fn spawn_clipboard_watcher(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        loop {
            interval.tick().await;
            let clipboard = Arc::clone(&state.clipboard);
            let snapshot_res = tokio::task::spawn_blocking(move || clipboard.read_snapshot()).await;

            let snapshot = match snapshot_res {
                Ok(Ok(snap)) => snap,
                Ok(Err(_)) | Err(_) => continue,
            };

            match snapshot {
                ClipboardSnapshot::Empty => {}
                ClipboardSnapshot::Text(text) => {
                    if text.trim().is_empty() {
                        continue;
                    }
                    let hash = sha256_hex(format!("text:{text}").as_bytes());
                    {
                        let mut last = state.last_seen_hash.lock().await;
                        if last.as_deref() == Some(hash.as_str()) {
                            continue;
                        }
                        *last = Some(hash);
                    }
                    if let Ok(Some(_)) = state.service.capture_text(&text) {
                        let _ = app.emit("clips-changed", ());
                    }
                }
                ClipboardSnapshot::Image {
                    png_bytes,
                    width,
                    height,
                } => {
                    let hash = sha256_hex(&png_bytes);
                    {
                        let mut last = state.last_seen_hash.lock().await;
                        if last.as_deref() == Some(hash.as_str()) {
                            continue;
                        }
                        *last = Some(hash);
                    }
                    if state
                        .service
                        .capture_image_png(&png_bytes, width, height)
                        .is_ok()
                    {
                        let _ = app.emit("clips-changed", ());
                    }
                }
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let paths = AppPaths::resolve()?;
    paths.ensure_dirs()?;
    let db = Database::open(&paths.db_path)?;
    let service = ClipboardService::new(db, paths.images_dir)?;

    let state = Arc::new(AppState {
        service,
        clipboard: Arc::new(ArboardClipboardProvider::new()),
        paste_sim: Arc::new(NativePasteSimulator),
        last_seen_hash: Mutex::new(None),
    });

    let state_for_setup = Arc::clone(&state);
    let state_for_shortcut = Arc::clone(&state);

    tauri::Builder::default()
        .manage(state)
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    let sc_str = shortcut.to_string();
                    if sc_str.eq_ignore_ascii_case(TOGGLE_SHORTCUT)
                        || sc_str.eq_ignore_ascii_case("control+shift+KeyV")
                        || sc_str.eq_ignore_ascii_case("super+shift+KeyV")
                    {
                        toggle_main_window(app);
                        return;
                    }

                    // Check if a clip is bound to this shortcut
                    let app_clone = app.clone();
                    let state_clone = Arc::clone(&state_for_shortcut);
                    tauri::async_runtime::spawn(async move {
                        if let Ok(clips) = state_clone.service.list_shortcut_clips() {
                            if let Some(matched) = clips.into_iter().find(|c| {
                                c.shortcut
                                    .as_deref()
                                    .map(|s| s.eq_ignore_ascii_case(&sc_str))
                                    .unwrap_or(false)
                            }) {
                                if let Err(err) =
                                    state_clone.execute_paste(&app_clone, &matched.id, true).await
                                {
                                    warn!(error = %err, "Failed to paste shortcut clip");
                                }
                            }
                        }
                    });
                })
                .build(),
        )
        .setup(move |app| {
            let handle = app.handle().clone();

            // Register global toggle shortcut
            if let Err(err) = app.global_shortcut().register(TOGGLE_SHORTCUT) {
                warn!(shortcut = TOGGLE_SHORTCUT, error = %err, "Could not register toggle shortcut");
            } else {
                info!(shortcut = TOGGLE_SHORTCUT, "Registered toggle shortcut");
            }

            // Re-register saved clip shortcuts
            if let Ok(clips) = state_for_setup.service.list_shortcut_clips() {
                for clip in clips {
                    if let Some(ref sc) = clip.shortcut {
                        if let Err(err) = app.global_shortcut().register(sc.as_str()) {
                            warn!(shortcut = %sc, error = %err, "Could not register saved clip shortcut");
                        }
                    }
                }
            }

            // System tray setup
            let show_item = MenuItem::with_id(app, "show", "Show ClipNext", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("ClipNext — Clipboard Manager")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.show();
                            let _ = win.unminimize();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            if let Err(err) = tray_builder.build(app) {
                error!(error = %err, "Failed to build system tray icon");
            }

            // Start non-blocking clipboard watcher
            spawn_clipboard_watcher(handle, Arc::clone(&state_for_setup));

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::search_clips,
            commands::get_stats,
            commands::get_clip_image_data_url,
            commands::toggle_pin,
            commands::move_clip_to_folder,
            commands::assign_clip_shortcut,
            commands::paste_clip,
            commands::delete_clip,
            commands::clear_unpinned,
            commands::list_folders,
            commands::create_folder,
            commands::rename_folder,
            commands::delete_folder,
            commands::create_manual_clip,
        ])
        .run(tauri::generate_context!())
        .map_err(|e| anyhow::anyhow!("tauri runtime error: {e}"))
}
