use std::sync::{Arc, OnceLock, RwLock};
use std::thread::{self, JoinHandle};

use eframe::egui;
use tokio::sync::mpsc::{self, Receiver, Sender};
use tokio_util::sync::CancellationToken;

use crate::encoder::discovery;
use crate::storage::{self, AppPaths, AppSettings, DEFAULT_MIN_FREE_BYTES};
use crate::ui::{self, UiAction};
use crate::utils::{AppSnapshot, ComMtaGuard, EncoderStatus, NavView, UiCommand};

/// Internal coordinator commands sent from the STA UI thread to the MTA Tokio worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CoordinatorCommand {
    Ui(UiCommand),
    SaveSettings(Box<AppSettings>),
}

/// Root `eframe::App` desktop shell bridging the COM STA UI thread and COM MTA Tokio worker.
pub struct UniversalRecorderApp {
    cmd_tx: Sender<CoordinatorCommand>,
    snapshot: Arc<RwLock<AppSnapshot>>,
    current_view: NavView,
    settings: AppSettings,
    pending_save: Option<Box<AppSettings>>,
    cancel_token: CancellationToken,
    worker_handle: Option<JoinHandle<()>>,
}

impl UniversalRecorderApp {
    /// Build initial immutable `AppSnapshot` populated with all resolved `AppPaths` fields.
    pub fn initial_snapshot(paths: &AppPaths) -> AppSnapshot {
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
            status_banner: Some("Validating output directory and probing bundled FFmpeg...".to_string()),
            windows: Vec::new(),
            displays: Vec::new(),
            selected_source: None,
            selected_window_missing: false,
            enumeration_in_flight: false,
            last_enumerated_at: None,
        }
    }

    /// Spawn the dedicated COM MTA Tokio worker thread and construct `UniversalRecorderApp`.
    pub fn launch(
        paths: AppPaths,
        settings: AppSettings,
        ui_ctx_slot: Arc<OnceLock<egui::Context>>,
    ) -> anyhow::Result<Self> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<CoordinatorCommand>(32);
        let snapshot = Arc::new(RwLock::new(Self::initial_snapshot(&paths)));
        let cancel_token = CancellationToken::new();

        let worker_paths = paths;
        let worker_settings = settings.clone();
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_cancel = cancel_token.clone();
        let worker_handle = thread::Builder::new()
            .name("ur-mta-worker".to_string())
            .spawn(move || {
                let _com_guard = match ComMtaGuard::enter_mta() {
                    Ok(guard) => guard,
                    Err(err) => {
                        tracing::error!(error = %err, "Failed to enter COM MTA on worker thread");
                        if let Ok(mut guard) = worker_snapshot.write() {
                            guard.probe_in_flight = false;
                            guard.status_banner =
                                Some(format!("Worker COM initialization failed: {err}"));
                        }
                        notify_ui(&ui_ctx_slot);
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
                        if let Ok(mut guard) = worker_snapshot.write() {
                            guard.probe_in_flight = false;
                            guard.status_banner =
                                Some(format!("Worker runtime initialization failed: {err}"));
                        }
                        notify_ui(&ui_ctx_slot);
                        return;
                    }
                };

                runtime.block_on(run_coordinator_loop(
                    worker_paths,
                    worker_settings,
                    cmd_rx,
                    worker_snapshot,
                    ui_ctx_slot,
                    worker_cancel,
                ));
            })?;

        Ok(Self {
            cmd_tx,
            snapshot,
            current_view: NavView::Dashboard,
            settings,
            pending_save: None,
            cancel_token,
            worker_handle: Some(worker_handle),
        })
    }

    /// Translate a `UiAction` into a worker `CoordinatorCommand`, if the action requires worker execution.
    pub(crate) fn translate_action(action: UiAction) -> Option<CoordinatorCommand> {
        match action {
            UiAction::ReprobeFfmpeg => Some(CoordinatorCommand::Ui(UiCommand::ReprobeFfmpeg)),
            UiAction::ValidateOutputDir(dir) => {
                Some(CoordinatorCommand::Ui(UiCommand::ValidateOutputDir(dir)))
            }
            UiAction::SaveSettings(settings) => Some(CoordinatorCommand::SaveSettings(settings)),
            UiAction::SelectView(_) => None,
        }
    }

    /// Process UI-emitted `UiAction`s without blocking the STA UI thread.
    fn handle_actions(&mut self, actions: Vec<UiAction>, ctx: &egui::Context) {
        for action in actions {
            match action {
                UiAction::SelectView(view) => {
                    self.current_view = view;
                }
                UiAction::ReprobeFfmpeg => {
                    if let Some(cmd) = Self::translate_action(UiAction::ReprobeFfmpeg) {
                        if self.cmd_tx.try_send(cmd).is_ok() {
                            if let Ok(mut guard) = self.snapshot.write() {
                                guard.probe_in_flight = true;
                            }
                        } else {
                            tracing::warn!(
                                "Coordinator command channel full or disconnected; dropping ReprobeFfmpeg"
                            );
                        }
                    }
                }
                UiAction::ValidateOutputDir(dir) => {
                    if let Some(cmd) = Self::translate_action(UiAction::ValidateOutputDir(dir))
                        && self.cmd_tx.try_send(cmd).is_err()
                    {
                        tracing::warn!("Coordinator command channel full or disconnected; dropping ValidateOutputDir");
                    }
                }
                UiAction::SaveSettings(settings) => {
                    // Coalesce rapid settings edits so the latest value is never lost.
                    self.pending_save = Some(settings);
                }
            }
        }

        self.flush_pending_save(ctx);
    }

    /// Attempt to send any coalesced `SaveSettings` command, retaining it if the channel is full.
    fn flush_pending_save(&mut self, ctx: &egui::Context) {
        let Some(settings) = self.pending_save.take() else {
            return;
        };

        match self
            .cmd_tx
            .try_send(CoordinatorCommand::SaveSettings(settings))
        {
            Ok(()) => {}
            Err(tokio::sync::mpsc::error::TrySendError::Full(
                CoordinatorCommand::SaveSettings(unsent),
            )) => {
                self.pending_save = Some(unsent);
                ctx.request_repaint();
            }
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => {}
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                tracing::warn!("Coordinator command channel closed; dropping pending SaveSettings");
            }
        }
    }

    /// Read-only snapshot accessor.
    pub fn snapshot_clone(&self) -> AppSnapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl eframe::App for UniversalRecorderApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.flush_pending_save(&ctx);

        let snapshot = self.snapshot_clone();

        let mut actions = ui::render_sidebar(ui, &mut self.current_view);
        actions.extend(ui::render_active_view(
            ui,
            &ctx,
            self.current_view,
            &snapshot,
            &mut self.settings,
        ));

        if !actions.is_empty() {
            self.handle_actions(actions, &ctx);
        }
    }
}

impl Drop for UniversalRecorderApp {
    fn drop(&mut self) {
        self.cancel_token.cancel();
        let _ = self
            .cmd_tx
            .try_send(CoordinatorCommand::Ui(UiCommand::Shutdown));
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }
}

async fn run_coordinator_loop(
    paths: AppPaths,
    initial_settings: AppSettings,
    mut cmd_rx: Receiver<CoordinatorCommand>,
    snapshot: Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: Arc<OnceLock<egui::Context>>,
    cancel_token: CancellationToken,
) {
    // 1. Startup output directory validation
    run_disk_validation(
        &initial_settings.recording.output_directory,
        &snapshot,
        &ui_ctx_slot,
    );

    // 2. Startup FFmpeg/FFprobe discovery & 1-frame 256x256 encoder probing
    if !cancel_token.is_cancelled() {
        run_discovery_probe(&paths, &snapshot, &ui_ctx_slot, &cancel_token).await;
    }

    // 3. Command loop on MTA worker
    loop {
        let cmd = tokio::select! {
            biased;
            _ = cancel_token.cancelled() => {
                tracing::debug!("MTA coordinator cancelled");
                break;
            }
            maybe_cmd = cmd_rx.recv() => match maybe_cmd {
                Some(cmd) => cmd,
                None => {
                    tracing::debug!("MTA coordinator channel closed");
                    break;
                }
            }
        };

        match cmd {
            CoordinatorCommand::Ui(UiCommand::Shutdown) => {
                tracing::debug!("MTA coordinator shutting down");
                break;
            }
            CoordinatorCommand::Ui(UiCommand::SelectView(_)) => {
                // Navigation state is owned solely by the UI thread.
            }
            CoordinatorCommand::Ui(UiCommand::RefreshSources)
            | CoordinatorCommand::Ui(UiCommand::SelectSource(_)) => {
                // Wired in Phase 2 Plan 03.
            }
            CoordinatorCommand::Ui(UiCommand::ValidateOutputDir(dir)) => {
                run_disk_validation(&dir, &snapshot, &ui_ctx_slot);
            }
            CoordinatorCommand::Ui(UiCommand::ReprobeFfmpeg) => {
                {
                    if let Ok(mut guard) = snapshot.write() {
                        guard.probe_in_flight = true;
                        guard.status_banner = Some("Re-probing bundled FFmpeg...".to_string());
                    }
                    notify_ui(&ui_ctx_slot);
                }
                if !cancel_token.is_cancelled() {
                    run_discovery_probe(&paths, &snapshot, &ui_ctx_slot, &cancel_token).await;
                }
            }
            CoordinatorCommand::SaveSettings(new_settings) => {
                let settings_path = paths.config_dir().join("settings.json");
                match storage::save_atomic(&settings_path, &new_settings) {
                    Ok(()) => {
                        tracing::info!("Saved settings.json atomically");
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner = Some("Settings saved.".to_string());
                        }
                        notify_ui(&ui_ctx_slot);
                    }
                    Err(err) => {
                        tracing::error!(error = %err, "Failed to save settings.json");
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner = Some(format!("Failed to save settings: {err}"));
                        }
                        notify_ui(&ui_ctx_slot);
                    }
                }
                run_disk_validation(
                    &new_settings.recording.output_directory,
                    &snapshot,
                    &ui_ctx_slot,
                );
            }
        }
    }
}

fn run_disk_validation(
    dir: &std::path::Path,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    match storage::validate_output_directory(dir, DEFAULT_MIN_FREE_BYTES) {
        Ok(disk) => {
            tracing::info!(
                path = %disk.path.display(),
                writable = disk.writable,
                sufficient = disk.sufficient,
                available_bytes = disk.available_bytes,
                "Validated output directory"
            );
            if let Ok(mut guard) = snapshot.write() {
                if !disk.sufficient {
                    guard.status_banner = Some(disk.message.clone());
                }
                guard.disk_status = Some(disk);
            }
        }
        Err(err) => {
            tracing::warn!(path = %dir.display(), error = %err, "Output directory validation failed");
            if let Ok(mut guard) = snapshot.write() {
                guard.status_banner = Some(format!("Output directory error: {err}"));
                guard.disk_status = Some(crate::utils::DiskCheckStatus {
                    path: dir.to_path_buf(),
                    writable: false,
                    available_bytes: 0,
                    total_bytes: 0,
                    sufficient: false,
                    message: err.to_string(),
                });
            }
        }
    }
    notify_ui(ui_ctx_slot);
}

async fn run_discovery_probe(
    paths: &AppPaths,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
    cancel_token: &CancellationToken,
) {
    let Some(report) = discovery::probe_startup_with_cancel(
        paths.ffmpeg_exe(),
        paths.ffprobe_exe(),
        cancel_token,
    )
    .await
    else {
        tracing::debug!("FFmpeg discovery probe cancelled");
        return;
    };
    let available_count = report
        .encoders
        .iter()
        .filter(|enc| enc.status == EncoderStatus::Available)
        .count();
    let total_count = report.encoders.len();

    let banner = if let Some(fatal) = &report.fatal_error {
        tracing::warn!(error = %fatal, "Bundled FFmpeg discovery failed");
        format!("FFmpeg discovery error: {fatal}")
    } else {
        let ver = report
            .ffmpeg_version
            .as_deref()
            .unwrap_or("ffmpeg (unknown version)");
        tracing::info!(
            ffmpeg_version = ver,
            available = available_count,
            total = total_count,
            "Bundled FFmpeg discovery complete"
        );
        format!("FFmpeg ready ({ver}) — {available_count}/{total_count} encoders available")
    };

    if let Ok(mut guard) = snapshot.write() {
        guard.discovery = Some(report);
        guard.probe_in_flight = false;
        guard.status_banner = Some(banner);
    }
    notify_ui(ui_ctx_slot);
}

fn notify_ui(ui_ctx_slot: &Arc<OnceLock<egui::Context>>) {
    if let Some(ctx) = ui_ctx_slot.get() {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    #[test]
    fn snapshot_clones_and_preserves_resolved_paths() {
        let temp_dir = TempDir::new().expect("tempdir");
        let bin_dir = temp_dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        fs::write(bin_dir.join("ffmpeg.exe"), b"stub").expect("write ffmpeg");
        fs::write(bin_dir.join("ffprobe.exe"), b"stub").expect("write ffprobe");

        let paths = AppPaths::resolve_with_exe_dir(temp_dir.path()).expect("resolve paths");
        let snap = UniversalRecorderApp::initial_snapshot(&paths);
        let cloned = snap.clone();

        assert_eq!(snap, cloned);
        assert_eq!(cloned.current_view, NavView::Dashboard);
        assert_eq!(cloned.data_root, paths.data_root());
        assert_eq!(cloned.recordings_dir, paths.recordings_dir());
        assert_eq!(cloned.temp_dir, paths.temp_dir());
        assert_eq!(cloned.ffmpeg_path, paths.ffmpeg_exe());
        assert_eq!(cloned.ffprobe_path, paths.ffprobe_exe());
    }

    #[test]
    fn ui_action_translates_to_coordinator_command_over_bounded_channel() {
        let (tx, mut rx) = mpsc::channel::<CoordinatorCommand>(8);

        let dir = PathBuf::from(r"C:\Recordings");
        let mut settings = AppSettings::default();
        settings.general.theme = crate::utils::ThemeMode::Light;

        assert!(UniversalRecorderApp::translate_action(UiAction::SelectView(NavView::Settings)).is_none());

        let actions = vec![
            UiAction::ReprobeFfmpeg,
            UiAction::ValidateOutputDir(dir.clone()),
            UiAction::SaveSettings(Box::new(settings.clone())),
        ];

        for action in actions {
            let cmd = UniversalRecorderApp::translate_action(action)
                .expect("worker action must translate to CoordinatorCommand");
            tx.try_send(cmd).expect("send translated command");
        }

        assert_eq!(
            rx.try_recv().expect("recv 1"),
            CoordinatorCommand::Ui(UiCommand::ReprobeFfmpeg)
        );
        assert_eq!(
            rx.try_recv().expect("recv 2"),
            CoordinatorCommand::Ui(UiCommand::ValidateOutputDir(dir))
        );
        assert_eq!(
            rx.try_recv().expect("recv 3"),
            CoordinatorCommand::SaveSettings(Box::new(settings))
        );
    }
}
