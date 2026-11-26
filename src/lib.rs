pub mod app;
pub mod audio;
pub mod capture;
pub mod compression;
pub mod encoder;
pub mod recorder;
pub mod storage;
pub mod ui;
pub mod utils;

use std::sync::{Arc, OnceLock};

use eframe::egui;

use crate::app::UniversalRecorderApp;
use crate::storage::AppPaths;

/// Launch the Universal Recorder desktop shell on the COM STA UI thread
/// with a dedicated COM MTA Tokio background worker.
pub fn run_app() -> anyhow::Result<()> {
    let paths = AppPaths::resolve()?;
    utils::install_panic_hook();
    let _log_guard = utils::init_logging(paths.logs_dir())?;
    let settings = storage::load_or_default(&paths);

    tracing::info!(
        storage_mode = paths.storage_mode().label(),
        data_root = %paths.data_root().display(),
        ffmpeg = %paths.ffmpeg_exe().display(),
        ffprobe = %paths.ffprobe_exe().display(),
        "Universal Recorder starting"
    );

    let ui_ctx_slot: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
    let app = UniversalRecorderApp::launch(paths.clone(), settings.clone(), Arc::clone(&ui_ctx_slot))?;

    let start_minimized = settings.general.start_minimized;
    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        persistence_path: Some(paths.config_dir().join("ui_state.ron")),
        run_and_return: true,
        ..Default::default()
    };

    let initial_theme = settings.general.theme;
    let mut app_slot = Some(app);

    let run_result = eframe::run_native(
        "Universal Recorder",
        native_options,
        Box::new(move |cc| {
            ui::apply_theme(&cc.egui_ctx, initial_theme);
            if start_minimized {
                cc.egui_ctx
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            let _ = ui_ctx_slot.set(cc.egui_ctx.clone());
            let app = app_slot
                .take()
                .expect("eframe creation closure invoked more than once");
            Ok(Box::new(app))
        }),
    );

    if let Err(err) = run_result {
        anyhow::bail!("eframe::run_native failed: {err}");
    }

    tracing::info!("Universal Recorder exited cleanly");
    Ok(())
}
