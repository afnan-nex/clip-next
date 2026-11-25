pub mod encoder;
pub mod storage;
pub mod ui;
pub mod utils;

use std::sync::{Arc, OnceLock};
use std::thread;

use crossbeam_channel::{Receiver, Sender, bounded};
use eframe::egui;

use crate::storage::AppPaths;
use crate::utils::{AppSnapshot, ComMtaGuard, NavView, UiCommand};

/// Walking Skeleton `eframe::App` shell proving STA UI / MTA worker / AppPaths / FFmpeg probe.
pub struct WalkingSkeletonApp {
    snapshot: AppSnapshot,
    cmd_tx: Sender<UiCommand>,
    snap_rx: Receiver<AppSnapshot>,
}

impl WalkingSkeletonApp {
    /// Construct the shell from resolved `AppPaths` and bounded UI<->worker channels.
    pub fn new(
        paths: &AppPaths,
        cmd_tx: Sender<UiCommand>,
        snap_rx: Receiver<AppSnapshot>,
    ) -> Self {
        Self {
            snapshot: initial_snapshot(paths),
            cmd_tx,
            snap_rx,
        }
    }

    /// Current immutable UI snapshot.
    pub fn snapshot(&self) -> &AppSnapshot {
        &self.snapshot
    }

    /// Dispatch a `UiCommand` over the bounded command channel without blocking the UI thread.
    pub fn send_command(&self, cmd: UiCommand) -> bool {
        self.cmd_tx.try_send(cmd).is_ok()
    }

    /// Drain any pending snapshots published by the background MTA worker.
    pub fn poll_snapshots(&mut self) {
        while let Ok(next) = self.snap_rx.try_recv() {
            self.snapshot = next;
        }
    }
}

impl eframe::App for WalkingSkeletonApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_snapshots();

        egui::Panel::left("nav_sidebar")
            .resizable(false)
            .exact_size(190.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.heading("Universal Recorder");
                ui.label(format!("Mode: {}", self.snapshot.storage_mode_label));
                ui.separator();

                for view in NavView::ALL {
                    let selected = self.snapshot.current_view == view;
                    if ui.selectable_label(selected, view.label()).clicked() {
                        self.snapshot.current_view = view;
                        let _ = self.send_command(UiCommand::SelectView(view));
                    }
                }
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading(self.snapshot.current_view.label());
            ui.separator();

            if let Some(banner) = &self.snapshot.status_banner {
                ui.label(banner);
                ui.add_space(6.0);
            }

            ui.label(format!(
                "Probe status: {}",
                if self.snapshot.probe_in_flight {
                    "Probing bundled FFmpeg..."
                } else {
                    "Idle"
                }
            ));

            if ui
                .add_enabled(
                    !self.snapshot.probe_in_flight,
                    egui::Button::new("Re-probe FFmpeg"),
                )
                .clicked()
            {
                self.snapshot.probe_in_flight = true;
                let _ = self.send_command(UiCommand::ReprobeFfmpeg);
            }

            ui.add_space(12.0);
            ui.label(format!("Data root: {}", self.snapshot.data_root.display()));
            ui.label(format!("Config: {}", self.snapshot.config_path.display()));
            ui.label(format!("Logs: {}", self.snapshot.logs_dir.display()));
            ui.label(format!(
                "Recordings: {}",
                self.snapshot.recordings_dir.display()
            ));
            ui.label(format!("Temp: {}", self.snapshot.temp_dir.display()));
            ui.label(format!("FFmpeg: {}", self.snapshot.ffmpeg_path.display()));
            ui.label(format!("FFprobe: {}", self.snapshot.ffprobe_path.display()));
        });
    }
}

fn initial_snapshot(paths: &AppPaths) -> AppSnapshot {
    AppSnapshot {
        current_view: NavView::Dashboard,
        storage_mode_label: paths.storage_mode().label().to_string(),
        data_root: paths.data_root().to_path_buf(),
        config_path: paths.config_dir().join("settings.json"),
        logs_dir: paths.logs_dir().to_path_buf(),
        recordings_dir: paths.recordings_dir().to_path_buf(),
        temp_dir: paths.temp_dir().to_path_buf(),
        ffmpeg_path: paths.ffmpeg_exe().to_path_buf(),
        ffprobe_path: paths.ffprobe_exe().to_path_buf(),
        disk_status: None,
        discovery: None,
        probe_in_flight: true,
        status_banner: Some("Starting bundled FFmpeg tracer probe...".to_string()),
    }
}

/// Launch the Universal Recorder desktop shell on the COM STA UI thread
/// with a dedicated COM MTA Tokio background worker.
pub fn run_app() -> anyhow::Result<()> {
    let paths = AppPaths::resolve()?;
    storage::ensure_default_settings(&paths)?;
    utils::install_panic_hook();
    let _log_guard = utils::init_logging(paths.logs_dir())?;

    tracing::info!(
        storage_mode = paths.storage_mode().label(),
        data_root = %paths.data_root().display(),
        ffmpeg = %paths.ffmpeg_exe().display(),
        ffprobe = %paths.ffprobe_exe().display(),
        "Universal Recorder starting"
    );

    let (cmd_tx, cmd_rx) = bounded::<UiCommand>(32);
    let (snap_tx, snap_rx) = bounded::<AppSnapshot>(16);
    let ui_ctx_slot: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());

    let worker_paths = paths.clone();
    let worker_ctx_slot = Arc::clone(&ui_ctx_slot);
    let worker_handle = thread::Builder::new()
        .name("ur-mta-worker".to_string())
        .spawn(move || {
            let _com_guard = match ComMtaGuard::enter_mta() {
                Ok(guard) => guard,
                Err(err) => {
                    tracing::error!(error = %err, "Failed to enter COM MTA on worker thread");
                    return;
                }
            };

            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    tracing::error!(error = %err, "Failed to build Tokio current-thread runtime");
                    return;
                }
            };

            runtime.block_on(run_worker_loop(
                worker_paths,
                cmd_rx,
                snap_tx,
                worker_ctx_slot,
            ));
        })?;

    let native_options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        persistence_path: Some(paths.config_dir().join("ui_state.ron")),
        run_and_return: true,
        ..Default::default()
    };

    let app_paths = paths.clone();
    let app_cmd_tx = cmd_tx.clone();
    let app_ui_ctx_slot = Arc::clone(&ui_ctx_slot);

    let run_result = eframe::run_native(
        "Universal Recorder",
        native_options,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            let _ = app_ui_ctx_slot.set(cc.egui_ctx.clone());
            Ok(Box::new(WalkingSkeletonApp::new(
                &app_paths, app_cmd_tx, snap_rx,
            )))
        }),
    );

    let _ = cmd_tx.try_send(UiCommand::Shutdown);
    let _ = worker_handle.join();

    if let Err(err) = run_result {
        anyhow::bail!("eframe::run_native failed: {err}");
    }

    tracing::info!("Universal Recorder exited cleanly");
    Ok(())
}

async fn run_worker_loop(
    paths: AppPaths,
    cmd_rx: Receiver<UiCommand>,
    snap_tx: Sender<AppSnapshot>,
    ui_ctx_slot: Arc<OnceLock<egui::Context>>,
) {
    let mut snapshot = initial_snapshot(&paths);
    execute_probe_and_publish(&paths, &mut snapshot, &snap_tx, &ui_ctx_slot).await;

    loop {
        match cmd_rx.recv() {
            Ok(UiCommand::Shutdown) | Err(_) => {
                tracing::debug!("MTA worker shutting down");
                break;
            }
            Ok(UiCommand::SelectView(view)) => {
                snapshot.current_view = view;
            }
            Ok(UiCommand::ValidateOutputDir(dir)) => {
                snapshot.status_banner = Some(format!(
                    "Output directory validation queued for {}",
                    dir.display()
                ));
                publish_snapshot(&snapshot, &snap_tx, &ui_ctx_slot);
            }
            Ok(UiCommand::ReprobeFfmpeg) => {
                snapshot.probe_in_flight = true;
                snapshot.status_banner = Some("Re-probing bundled FFmpeg...".to_string());
                publish_snapshot(&snapshot, &snap_tx, &ui_ctx_slot);
                execute_probe_and_publish(&paths, &mut snapshot, &snap_tx, &ui_ctx_slot).await;
            }
        }
    }
}

async fn execute_probe_and_publish(
    paths: &AppPaths,
    snapshot: &mut AppSnapshot,
    snap_tx: &Sender<AppSnapshot>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let (ok, message) =
        encoder::probe_startup_tracer(paths.ffmpeg_exe(), paths.ffprobe_exe()).await;
    if ok {
        tracing::info!("{message}");
    } else {
        tracing::warn!("{message}");
    }
    snapshot.probe_in_flight = false;
    snapshot.status_banner = Some(message);
    publish_snapshot(snapshot, snap_tx, ui_ctx_slot);
}

fn publish_snapshot(
    snapshot: &AppSnapshot,
    snap_tx: &Sender<AppSnapshot>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let _ = snap_tx.try_send(snapshot.clone());
    if let Some(ctx) = ui_ctx_slot.get() {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod skeleton_tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn walking_skeleton_app_initializes_snapshot_and_dispatches_reprobe() {
        let temp_dir = TempDir::new().expect("tempdir");
        let bin_dir = temp_dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin dir");
        fs::write(bin_dir.join("ffmpeg.exe"), b"stub").expect("write ffmpeg stub");
        fs::write(bin_dir.join("ffprobe.exe"), b"stub").expect("write ffprobe stub");

        let paths = AppPaths::resolve_with_exe_dir(temp_dir.path()).expect("resolve paths");
        let (cmd_tx, cmd_rx) = bounded::<UiCommand>(8);
        let (_snap_tx, snap_rx) = bounded::<AppSnapshot>(8);

        let app = WalkingSkeletonApp::new(&paths, cmd_tx, snap_rx);
        assert_eq!(app.snapshot().current_view, NavView::Dashboard);
        assert_eq!(app.snapshot().recordings_dir, paths.recordings_dir());
        assert_eq!(app.snapshot().temp_dir, paths.temp_dir());
        assert_eq!(app.snapshot().ffmpeg_path, paths.ffmpeg_exe());
        assert_eq!(app.snapshot().ffprobe_path, paths.ffprobe_exe());

        assert!(app.send_command(UiCommand::ReprobeFfmpeg));
        assert_eq!(
            cmd_rx.try_recv().expect("receive ReprobeFfmpeg"),
            UiCommand::ReprobeFfmpeg
        );
    }
}
