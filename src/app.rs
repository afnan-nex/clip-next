use std::sync::{Arc, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use tokio::sync::Notify;
use tokio::sync::mpsc::{self, Receiver, Sender};
use tokio_util::sync::CancellationToken;

use crate::audio::AudioCaptureManager;
use crate::audio::devices::{
    enumerate_microphone_devices, enumerate_playback_devices, start_device_watcher,
};
use crate::capture::enumeration::EnumerationResult;
use crate::capture::{CaptureManagerHandle, PreviewSlot};
use crate::compression::{self, CompressionError, CompressionJobConfig, CompressionJobHandle};
use crate::encoder::discovery;
use crate::recorder::{
    AudioCodec, RecordingSessionConfig, RecordingSessionHandle, RecordingSessionStatus,
};
use crate::storage::{
    self, AppPaths, AppSettings, DEFAULT_MIN_FREE_BYTES, HistoryCompressionState, HistoryEntry,
    HistoryStore, JsonHistoryStore,
};
use crate::ui::{
    self, CompressionUiState, HistoryUiState, PreviewPresenter, SourcesUiState, UiAction,
};
use crate::utils::{
    AppSnapshot, CaptureMetrics, CaptureStatus, ComMtaGuard, CompressionJobState, EncoderStatus,
    HistoryEntryStatus, NavView, RecordingState, RecordingTelemetry, SelectedSource, ThemeMode,
    UiCommand,
};

/// Internal coordinator commands sent from the STA UI thread to the MTA Tokio worker.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CoordinatorCommand {
    Ui(UiCommand),
    SaveSettings(Box<AppSettings>),
}

/// Root `eframe::App` desktop shell bridging the COM STA UI thread and COM MTA Tokio worker.
pub struct UniversalRecorderApp {
    cmd_tx: Sender<CoordinatorCommand>,
    snapshot: Arc<RwLock<AppSnapshot>>,
    preview_slot: Arc<PreviewSlot>,
    preview_presenter: PreviewPresenter,
    current_view: NavView,
    settings: AppSettings,
    sources_ui: SourcesUiState,
    compression_ui: CompressionUiState,
    history_ui: HistoryUiState,
    last_source_refresh: Instant,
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
            capture_status: CaptureStatus::Available,
            capture_metrics: CaptureMetrics::default(),
            preview_enabled: true,
            recording_state: crate::utils::RecordingState::Idle,
            recording_telemetry: crate::utils::RecordingTelemetry::default(),
            recording_notice: None,
            recovery_file_path: None,
            can_retry_software: false,
            playback_devices: Vec::new(),
            mic_devices: Vec::new(),
            audio_telemetry: crate::utils::AudioTelemetrySnapshot::default(),
            compression: crate::utils::CompressionSnapshot::default(),
            history_entries: Vec::new(),
        }
    }

    /// Spawn the dedicated COM MTA Tokio worker thread and construct `UniversalRecorderApp`.
    pub fn launch(
        paths: AppPaths,
        settings: AppSettings,
        ui_ctx_slot: Arc<OnceLock<egui::Context>>,
    ) -> anyhow::Result<Self> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<CoordinatorCommand>(32);
        let mut initial = Self::initial_snapshot(&paths);
        initial.preview_enabled = settings.advanced.preview_enabled;
        let snapshot = Arc::new(RwLock::new(initial));
        let preview_slot = Arc::new(PreviewSlot::new(settings.advanced.preview_enabled));
        let cancel_token = CancellationToken::new();

        let worker_paths = paths;
        let worker_settings = settings.clone();
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_preview_slot = Arc::clone(&preview_slot);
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
                    worker_preview_slot,
                    ui_ctx_slot,
                    worker_cancel,
                ));
            })?;

        Ok(Self {
            cmd_tx,
            snapshot,
            preview_slot,
            preview_presenter: PreviewPresenter::default(),
            current_view: NavView::Dashboard,
            settings,
            sources_ui: SourcesUiState::default(),
            compression_ui: CompressionUiState::default(),
            history_ui: HistoryUiState::default(),
            last_source_refresh: Instant::now(),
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
            UiAction::RefreshSources => Some(CoordinatorCommand::Ui(UiCommand::RefreshSources)),
            UiAction::RefreshAudioDevices => {
                Some(CoordinatorCommand::Ui(UiCommand::RefreshAudioDevices))
            }
            UiAction::SelectSource(source) => {
                Some(CoordinatorCommand::Ui(UiCommand::SelectSource(source)))
            }
            UiAction::SetPreviewEnabled(enabled) => {
                Some(CoordinatorCommand::Ui(UiCommand::SetPreviewEnabled(enabled)))
            }
            UiAction::RestoreMinimizedWindow(id) => Some(CoordinatorCommand::Ui(
                UiCommand::RestoreMinimizedWindow(id),
            )),
            UiAction::StartRecording => Some(CoordinatorCommand::Ui(UiCommand::StartRecording)),
            UiAction::PauseRecording => Some(CoordinatorCommand::Ui(UiCommand::PauseRecording)),
            UiAction::ResumeRecording => Some(CoordinatorCommand::Ui(UiCommand::ResumeRecording)),
            UiAction::StopRecording => Some(CoordinatorCommand::Ui(UiCommand::StopRecording)),
            UiAction::RetrySoftwareRecording => {
                Some(CoordinatorCommand::Ui(UiCommand::RetrySoftwareRecording))
            }
            UiAction::DismissRecordingNotice => {
                Some(CoordinatorCommand::Ui(UiCommand::DismissRecordingNotice))
            }
            UiAction::InspectMedia(path) => {
                Some(CoordinatorCommand::Ui(UiCommand::InspectMedia(path)))
            }
            UiAction::StartCompression(req) => {
                Some(CoordinatorCommand::Ui(UiCommand::StartCompression(req)))
            }
            UiAction::CancelCompression => {
                Some(CoordinatorCommand::Ui(UiCommand::CancelCompression))
            }
            UiAction::ClearCompressionResult => {
                Some(CoordinatorCommand::Ui(UiCommand::ClearCompressionResult))
            }
            UiAction::RefreshHistory => Some(CoordinatorCommand::Ui(UiCommand::RefreshHistory)),
            UiAction::OpenHistoryFile(path) => {
                Some(CoordinatorCommand::Ui(UiCommand::OpenHistoryFile(path)))
            }
            UiAction::OpenHistoryFolder(path) => {
                Some(CoordinatorCommand::Ui(UiCommand::OpenHistoryFolder(path)))
            }
            UiAction::PlayHistoryFile(path) => {
                Some(CoordinatorCommand::Ui(UiCommand::PlayHistoryFile(path)))
            }
            UiAction::RenameHistoryEntry { id, new_name } => {
                Some(CoordinatorCommand::Ui(UiCommand::RenameHistoryEntry {
                    id,
                    new_name,
                }))
            }
            UiAction::DeleteHistoryEntry { id, delete_file } => {
                Some(CoordinatorCommand::Ui(UiCommand::DeleteHistoryEntry {
                    id,
                    delete_file,
                }))
            }
            UiAction::RelinkHistoryEntry { id, new_path } => {
                Some(CoordinatorCommand::Ui(UiCommand::RelinkHistoryEntry {
                    id,
                    new_path,
                }))
            }
            UiAction::OpenLogsFolder => Some(CoordinatorCommand::Ui(UiCommand::OpenLogsFolder)),
            UiAction::SelectView(_) | UiAction::CompressHistoryEntry(_) => None,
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
                UiAction::RefreshSources => {
                    if let Some(cmd) = Self::translate_action(UiAction::RefreshSources) {
                        if self.cmd_tx.try_send(cmd).is_ok() {
                            if let Ok(mut guard) = self.snapshot.write() {
                                guard.enumeration_in_flight = true;
                            }
                            self.last_source_refresh = Instant::now();
                        } else {
                            tracing::warn!(
                                "Coordinator command channel full or disconnected; dropping RefreshSources"
                            );
                        }
                    }
                }
                UiAction::RefreshAudioDevices => {
                    if let Some(cmd) = Self::translate_action(UiAction::RefreshAudioDevices)
                        && self.cmd_tx.try_send(cmd).is_err()
                    {
                        tracing::warn!(
                            "Coordinator command channel full or disconnected; dropping RefreshAudioDevices"
                        );
                    }
                }
                UiAction::SelectSource(source) => {
                    if let Some(cmd) = Self::translate_action(UiAction::SelectSource(source))
                        && self.cmd_tx.try_send(cmd).is_err()
                    {
                        tracing::warn!(
                            "Coordinator command channel full or disconnected; dropping SelectSource"
                        );
                    }
                }
                UiAction::SetPreviewEnabled(enabled) => {
                    self.settings.advanced.preview_enabled = enabled;
                    if let Some(cmd) = Self::translate_action(UiAction::SetPreviewEnabled(enabled))
                        && self.cmd_tx.try_send(cmd).is_err()
                    {
                        tracing::warn!(
                            "Coordinator command channel full or disconnected; dropping SetPreviewEnabled"
                        );
                    }
                    self.pending_save = Some(Box::new(self.settings.clone()));
                }
                UiAction::RestoreMinimizedWindow(id) => {
                    if let Some(cmd) =
                        Self::translate_action(UiAction::RestoreMinimizedWindow(id))
                        && self.cmd_tx.try_send(cmd).is_err()
                    {
                        tracing::warn!(
                            "Coordinator command channel full or disconnected; dropping RestoreMinimizedWindow"
                        );
                    }
                }
                UiAction::StartRecording
                | UiAction::PauseRecording
                | UiAction::ResumeRecording
                | UiAction::StopRecording
                | UiAction::RetrySoftwareRecording
                | UiAction::DismissRecordingNotice
                | UiAction::InspectMedia(_)
                | UiAction::StartCompression(_)
                | UiAction::CancelCompression
                | UiAction::ClearCompressionResult => {
                    if let Some(cmd) = Self::translate_action(action)
                        && self.cmd_tx.try_send(cmd).is_err()
                    {
                        tracing::warn!(
                            "Coordinator command channel full or disconnected; dropping recording/compression action"
                        );
                    }
                }
                UiAction::SaveSettings(settings) => {
                    // Coalesce rapid settings edits so the latest value is never lost.
                    self.pending_save = Some(settings);
                }
                UiAction::CompressHistoryEntry(path) => {
                    self.current_view = NavView::Compression;
                    self.compression_ui.output_dir_override = None;
                    if let Err(err) = self
                        .cmd_tx
                        .try_send(CoordinatorCommand::Ui(UiCommand::InspectMedia(path)))
                    {
                        tracing::warn!(
                            error = %err,
                            "Coordinator command channel full or disconnected; dropping CompressHistoryEntry InspectMedia"
                        );
                    }
                }
                UiAction::RefreshHistory
                | UiAction::OpenHistoryFile(_)
                | UiAction::OpenHistoryFolder(_)
                | UiAction::PlayHistoryFile(_)
                | UiAction::RenameHistoryEntry { .. }
                | UiAction::DeleteHistoryEntry { .. }
                | UiAction::RelinkHistoryEntry { .. }
                | UiAction::OpenLogsFolder => {
                    if let Some(cmd) = Self::translate_action(action)
                        && self.cmd_tx.try_send(cmd).is_err()
                    {
                        tracing::warn!(
                            "Coordinator command channel full or disconnected; dropping history/shell action"
                        );
                    }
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

/// Pure keyboard input snapshot for unit-testable shortcut dispatch (`UI-03`, `D-01`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ShortcutInput {
    pub wants_keyboard_input: bool,
    pub escape_pressed: bool,
    pub f9_pressed: bool,
    pub f10_pressed: bool,
    pub ctrl_t_pressed: bool,
    pub ctrl_digit: Option<u8>,
}

/// Pure result of evaluating keyboard shortcuts against current app state.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ShortcutOutcome {
    pub actions: Vec<UiAction>,
    pub toggled_theme: Option<ThemeMode>,
}

/// Map `ShortcutInput` to `UiAction`s and theme changes while respecting `wants_keyboard_input` (`T-07-04`).
pub(crate) fn dispatch_shortcut_intent(
    input: ShortcutInput,
    snapshot: &AppSnapshot,
    history_ui: &mut HistoryUiState,
    current_theme: ThemeMode,
) -> ShortcutOutcome {
    let mut outcome = ShortcutOutcome::default();

    // `Esc` closes open modals even when a modal TextEdit has focus,
    // and only dismisses `recording_notice` when not typing in a text field.
    if input.escape_pressed {
        if history_ui.rename_target.is_some() {
            history_ui.rename_target = None;
            return outcome;
        } else if history_ui.delete_target.is_some() {
            history_ui.delete_target = None;
            return outcome;
        } else if !input.wants_keyboard_input && snapshot.recording_notice.is_some() {
            outcome.actions.push(UiAction::DismissRecordingNotice);
        }
    }

    let modal_open = history_ui.rename_target.is_some() || history_ui.delete_target.is_some();
    if input.wants_keyboard_input || modal_open {
        return outcome;
    }

    if input.f9_pressed {
        if matches!(
            snapshot.recording_state,
            RecordingState::Recording | RecordingState::Paused
        ) {
            outcome.actions.push(UiAction::StopRecording);
        } else if ui::can_start_recording(snapshot) {
            outcome.actions.push(UiAction::StartRecording);
        }
    }

    if input.f10_pressed {
        match snapshot.recording_state {
            RecordingState::Recording => outcome.actions.push(UiAction::PauseRecording),
            RecordingState::Paused => outcome.actions.push(UiAction::ResumeRecording),
            _ => {}
        }
    }

    if let Some(digit) = input.ctrl_digit
        && (1..=7).contains(&digit)
        && let Some(&view) = NavView::ALL.get((digit - 1) as usize)
    {
        outcome.actions.push(UiAction::SelectView(view));
    }

    if input.ctrl_t_pressed {
        let next_theme = match current_theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        outcome.toggled_theme = Some(next_theme);
    }

    outcome
}

fn read_shortcut_input(ctx: &egui::Context) -> ShortcutInput {
    let wants_keyboard_input = ctx.egui_wants_keyboard_input();
    ctx.input(|i| {
        let ctrl_digit = if i.modifiers.command {
            if i.key_pressed(egui::Key::Num1) {
                Some(1)
            } else if i.key_pressed(egui::Key::Num2) {
                Some(2)
            } else if i.key_pressed(egui::Key::Num3) {
                Some(3)
            } else if i.key_pressed(egui::Key::Num4) {
                Some(4)
            } else if i.key_pressed(egui::Key::Num5) {
                Some(5)
            } else if i.key_pressed(egui::Key::Num6) {
                Some(6)
            } else if i.key_pressed(egui::Key::Num7) {
                Some(7)
            } else {
                None
            }
        } else {
            None
        };

        ShortcutInput {
            wants_keyboard_input,
            escape_pressed: i.key_pressed(egui::Key::Escape),
            f9_pressed: i.key_pressed(egui::Key::F9),
            f10_pressed: i.key_pressed(egui::Key::F10),
            ctrl_t_pressed: i.modifiers.command && i.key_pressed(egui::Key::T),
            ctrl_digit,
        }
    })
}

fn handle_keyboard_shortcuts(
    ctx: &egui::Context,
    snapshot: &AppSnapshot,
    settings: &mut AppSettings,
    history_ui: &mut HistoryUiState,
) -> Vec<UiAction> {
    let input = read_shortcut_input(ctx);
    let mut outcome =
        dispatch_shortcut_intent(input, snapshot, history_ui, settings.general.theme);

    if let Some(next_theme) = outcome.toggled_theme {
        settings.general.theme = next_theme;
        ui::apply_theme(ctx, next_theme);
        outcome
            .actions
            .push(UiAction::SaveSettings(Box::new(settings.clone())));
    }

    outcome.actions
}

impl eframe::App for UniversalRecorderApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.flush_pending_save(&ctx);
        self.preview_presenter.sync_from_slot(&ctx, &self.preview_slot);

        let snapshot = self.snapshot_clone();

        let mut actions = handle_keyboard_shortcuts(
            &ctx,
            &snapshot,
            &mut self.settings,
            &mut self.history_ui,
        );
        actions.extend(ui::render_sidebar(ui, &mut self.current_view));
        actions.extend(ui::render_active_view(
            ui,
            &ctx,
            self.current_view,
            &snapshot,
            &mut self.settings,
            &mut self.sources_ui,
            &mut self.compression_ui,
            &mut self.history_ui,
            &self.preview_presenter,
        ));

        if self.current_view == NavView::CaptureSources && self.sources_ui.auto_refresh_enabled {
            if !snapshot.enumeration_in_flight
                && self.last_source_refresh.elapsed() >= Duration::from_millis(2500)
            {
                actions.push(UiAction::RefreshSources);
                self.last_source_refresh = Instant::now();
            }
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        if snapshot.recording_state.is_active() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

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
    preview_slot: Arc<PreviewSlot>,
    ui_ctx_slot: Arc<OnceLock<egui::Context>>,
    cancel_token: CancellationToken,
) {
    let mut current_settings = initial_settings;
    let history_store: Arc<dyn HistoryStore> =
        Arc::new(JsonHistoryStore::new(paths.history_json()));
    let mut active_capture: Option<CaptureManagerHandle> = None;
    let mut active_recording: Option<RecordingSessionHandle> = None;
    let mut active_compression: Option<CompressionJobHandle> = None;
    let (probe_tx, mut probe_rx) = mpsc::channel::<MediaProbeCompleted>(4);
    let mut next_probe_id: u64 = 0;
    let mut active_probe: Option<(u64, CancellationToken)> = None;
    let mut audio_manager = AudioCaptureManager::new(&current_settings.audio);
    let mut telemetry_tick = tokio::time::interval(Duration::from_millis(200));
    telemetry_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut compression_tick = tokio::time::interval(Duration::from_millis(100));
    compression_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut audio_telemetry_tick = tokio::time::interval(Duration::from_millis(16));
    audio_telemetry_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut disk_refresh_ticks: u8 = 0;

    let hotplug_notify = Arc::new(Notify::new());
    let hotplug_tx = Arc::clone(&hotplug_notify);
    let _device_watcher = match start_device_watcher(move |_device_id| {
        hotplug_tx.notify_one();
    }) {
        Ok(watcher) => Some(watcher),
        Err(err) => {
            tracing::warn!(error = %err, "Failed to register WASAPI hot-plug device watcher");
            None
        }
    };

    // 1. Startup output directory validation & history snapshot hydration
    run_disk_validation(
        &current_settings.recording.output_directory,
        &snapshot,
        &ui_ctx_slot,
    );
    refresh_history_snapshot(&history_store, &snapshot, &ui_ctx_slot).await;

    // 1b. Startup audio endpoint enumeration & initial telemetry
    refresh_audio_devices(&snapshot, &ui_ctx_slot).await;
    if let Ok(mut guard) = snapshot.write() {
        guard.audio_telemetry = audio_manager.telemetry_snapshot();
    }
    notify_ui(&ui_ctx_slot);

    // 2. Startup window & display enumeration on MTA worker
    if !cancel_token.is_cancelled() {
        run_source_enumeration(&snapshot, &ui_ctx_slot, &cancel_token).await;
    }

    // 3. Startup FFmpeg/FFprobe discovery & 1-frame 256x256 encoder probing
    if !cancel_token.is_cancelled() {
        run_discovery_probe(&paths, &snapshot, &ui_ctx_slot, &cancel_token).await;
    }

    // 4. Command loop on MTA worker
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
            },
            _ = telemetry_tick.tick(), if active_recording.is_some() => {
                poll_active_recording(
                    &mut active_recording,
                    &mut active_capture,
                    &mut audio_manager,
                    &current_settings,
                    &history_store,
                    &mut disk_refresh_ticks,
                    &snapshot,
                    &ui_ctx_slot,
                ).await;
                continue;
            }
            _ = compression_tick.tick(), if active_compression.is_some() => {
                poll_active_compression(
                    &mut active_compression,
                    &current_settings,
                    &history_store,
                    &snapshot,
                    &ui_ctx_slot,
                ).await;
                continue;
            }
            _ = audio_telemetry_tick.tick() => {
                let tel = audio_manager.telemetry_snapshot();
                let changed = if let Ok(mut guard) = snapshot.write() {
                    if guard.audio_telemetry != tel {
                        guard.audio_telemetry = tel;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if changed {
                    notify_ui(&ui_ctx_slot);
                }
                continue;
            }
            _ = hotplug_notify.notified() => {
                refresh_audio_devices(&snapshot, &ui_ctx_slot).await;
                continue;
            }
            Some(completed) = probe_rx.recv() => {
                handle_media_probe_completed(
                    completed,
                    &mut active_probe,
                    &snapshot,
                    &ui_ctx_slot,
                );
                continue;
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
            CoordinatorCommand::Ui(UiCommand::RefreshSources) => {
                if !cancel_token.is_cancelled() {
                    run_source_enumeration(&snapshot, &ui_ctx_slot, &cancel_token).await;
                }
            }
            CoordinatorCommand::Ui(UiCommand::RefreshAudioDevices) => {
                refresh_audio_devices(&snapshot, &ui_ctx_slot).await;
            }
            CoordinatorCommand::Ui(UiCommand::SelectSource(source)) => {
                if active_recording.is_some() {
                    tracing::warn!("Ignoring SelectSource while recording is active");
                    if let Ok(mut guard) = snapshot.write() {
                        guard.recording_notice = Some(
                            "Stop the active recording before switching capture sources."
                                .to_string(),
                        );
                    }
                    notify_ui(&ui_ctx_slot);
                    continue;
                }

                if let Some(mut handle) = active_capture.take() {
                    handle.stop();
                }
                preview_slot.clear();

                if let Ok(mut guard) = snapshot.write() {
                    guard.selected_source = Some(source.clone());
                    guard.selected_window_missing = false;
                    guard.capture_status = CaptureStatus::Available;
                    guard.capture_metrics = CaptureMetrics::default();
                }

                if current_settings.advanced.preview_enabled {
                    preview_slot.set_enabled(true);
                    active_capture = Some(CaptureManagerHandle::start(
                        source,
                        current_settings.recording.cursor_visible,
                        Arc::clone(&preview_slot),
                        Arc::clone(&snapshot),
                        Arc::clone(&ui_ctx_slot),
                    ));
                }
                notify_ui(&ui_ctx_slot);
            }
            CoordinatorCommand::Ui(UiCommand::SetPreviewEnabled(enabled)) => {
                current_settings.advanced.preview_enabled = enabled;
                preview_slot.set_enabled(enabled);

                let current_source = snapshot
                    .read()
                    .ok()
                    .and_then(|g| g.selected_source.clone());

                if !enabled {
                    preview_slot.clear();
                    if active_recording.is_some() {
                        // Keep active_capture running for the recording pipeline even with preview off.
                        if let Ok(mut guard) = snapshot.write() {
                            guard.preview_enabled = false;
                        }
                    } else {
                        if let Some(mut handle) = active_capture.take() {
                            handle.stop();
                        }
                        if let Ok(mut guard) = snapshot.write() {
                            guard.preview_enabled = false;
                            guard.capture_status = CaptureStatus::Available;
                            guard.capture_metrics = CaptureMetrics::default();
                        }
                    }
                } else {
                    if let Ok(mut guard) = snapshot.write() {
                        guard.preview_enabled = true;
                    }
                    if active_capture.is_none()
                        && let Some(source) = current_source
                    {
                        let sink = active_recording.as_ref().map(|r| r.frame_slot());
                        active_capture = Some(CaptureManagerHandle::start_with_recording_sink(
                            source,
                            current_settings.recording.cursor_visible,
                            Arc::clone(&preview_slot),
                            sink,
                            Arc::clone(&snapshot),
                            Arc::clone(&ui_ctx_slot),
                        ));
                    }
                }
                notify_ui(&ui_ctx_slot);
            }
            CoordinatorCommand::Ui(UiCommand::RestoreMinimizedWindow(window_id)) => {
                crate::capture::restore_minimized_window(window_id);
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
            CoordinatorCommand::Ui(UiCommand::DismissRecordingNotice) => {
                if let Ok(mut guard) = snapshot.write() {
                    guard.recording_notice = None;
                    guard.can_retry_software = false;
                }
                notify_ui(&ui_ctx_slot);
            }
            CoordinatorCommand::Ui(UiCommand::InspectMedia(path)) => {
                spawn_inspect_media(
                    &paths,
                    path,
                    &current_settings,
                    active_compression.is_some(),
                    &mut next_probe_id,
                    &mut active_probe,
                    &probe_tx,
                    &snapshot,
                    &ui_ctx_slot,
                    &cancel_token,
                );
            }
            CoordinatorCommand::Ui(UiCommand::StartCompression(req)) => {
                handle_start_compression(
                    &paths,
                    req,
                    &current_settings,
                    &mut active_compression,
                    &snapshot,
                    &ui_ctx_slot,
                    &cancel_token,
                );
            }
            CoordinatorCommand::Ui(UiCommand::CancelCompression) => {
                if let Some(job) = active_compression.as_ref() {
                    job.cancel();
                    if let Ok(mut guard) = snapshot.write() {
                        guard.compression.pass_label = "Cancelling...".to_owned();
                    }
                    notify_ui(&ui_ctx_slot);
                }
            }
            CoordinatorCommand::Ui(UiCommand::ClearCompressionResult) => {
                if active_compression.is_none()
                    && let Ok(mut guard) = snapshot.write()
                {
                    guard.compression.last_result = None;
                    guard.compression.error_message = None;
                    guard.compression.progress_fraction = 0.0;
                    guard.compression.pass_label.clear();
                    if matches!(
                        guard.compression.job_state,
                        CompressionJobState::Completed
                            | CompressionJobState::Cancelled
                            | CompressionJobState::Failed
                    ) {
                        guard.compression.job_state = CompressionJobState::Idle;
                    }
                }
                notify_ui(&ui_ctx_slot);
            }
            CoordinatorCommand::Ui(UiCommand::StartRecording) => {
                start_recording_session(
                    false,
                    &paths,
                    &current_settings,
                    &audio_manager,
                    &mut active_recording,
                    &mut active_capture,
                    &preview_slot,
                    &snapshot,
                    &ui_ctx_slot,
                    &cancel_token,
                )
                .await;
            }
            CoordinatorCommand::Ui(UiCommand::RetrySoftwareRecording) => {
                start_recording_session(
                    true,
                    &paths,
                    &current_settings,
                    &audio_manager,
                    &mut active_recording,
                    &mut active_capture,
                    &preview_slot,
                    &snapshot,
                    &ui_ctx_slot,
                    &cancel_token,
                )
                .await;
            }
            CoordinatorCommand::Ui(UiCommand::PauseRecording) => {
                if let Some(session) = &active_recording {
                    if let Err(err) = session.pause() {
                        tracing::warn!(error = %err, "Failed to pause recording");
                    } else {
                        let status = session.status();
                        apply_recording_status(&snapshot, &status);
                        notify_ui(&ui_ctx_slot);
                    }
                }
            }
            CoordinatorCommand::Ui(UiCommand::ResumeRecording) => {
                if let Some(session) = &active_recording {
                    if let Err(err) = session.resume() {
                        tracing::warn!(error = %err, "Failed to resume recording");
                    } else {
                        let status = session.status();
                        apply_recording_status(&snapshot, &status);
                        notify_ui(&ui_ctx_slot);
                    }
                }
            }
            CoordinatorCommand::Ui(UiCommand::StopRecording) => {
                stop_recording_session(
                    &mut active_recording,
                    &mut active_capture,
                    &mut audio_manager,
                    &current_settings,
                    &history_store,
                    &snapshot,
                    &ui_ctx_slot,
                )
                .await;
            }
            CoordinatorCommand::Ui(UiCommand::RefreshHistory) => {
                refresh_history_snapshot(&history_store, &snapshot, &ui_ctx_slot).await;
            }
            CoordinatorCommand::Ui(UiCommand::OpenHistoryFile(path))
            | CoordinatorCommand::Ui(UiCommand::PlayHistoryFile(path)) => {
                let res = tokio::task::spawn_blocking(move || storage::shell_open_path(&path))
                    .await
                    .unwrap_or_else(|e| Err(format!("Shell open task panicked: {e}")));
                if let Err(err) = res {
                    tracing::warn!(error = %err, "Failed to open history file");
                    if let Ok(mut guard) = snapshot.write() {
                        guard.status_banner = Some(err);
                    }
                    notify_ui(&ui_ctx_slot);
                }
            }
            CoordinatorCommand::Ui(UiCommand::OpenHistoryFolder(path)) => {
                let res =
                    tokio::task::spawn_blocking(move || storage::shell_reveal_in_explorer(&path))
                        .await
                        .unwrap_or_else(|e| Err(format!("Explorer reveal task panicked: {e}")));
                if let Err(err) = res {
                    tracing::warn!(error = %err, "Failed to reveal history file in Explorer");
                    if let Ok(mut guard) = snapshot.write() {
                        guard.status_banner = Some(err);
                    }
                    notify_ui(&ui_ctx_slot);
                }
            }
            CoordinatorCommand::Ui(UiCommand::OpenLogsFolder) => {
                let logs_dir = paths.logs_dir().to_path_buf();
                let res = tokio::task::spawn_blocking(move || storage::shell_open_path(&logs_dir))
                    .await
                    .unwrap_or_else(|e| Err(format!("Open logs folder task panicked: {e}")));
                if let Err(err) = res {
                    tracing::warn!(error = %err, "Failed to open logs folder");
                    if let Ok(mut guard) = snapshot.write() {
                        guard.status_banner = Some(err);
                    }
                    notify_ui(&ui_ctx_slot);
                }
            }
            CoordinatorCommand::Ui(UiCommand::RenameHistoryEntry { id, new_name }) => {
                let store = Arc::clone(&history_store);
                let res = tokio::task::spawn_blocking(move || {
                    store.rename_entry(&id, &new_name).map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(format!("Rename task panicked: {e}")));
                match res {
                    Ok(updated) => {
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner =
                                Some(format!("Renamed recording to '{}'.", updated.filename));
                        }
                        refresh_history_snapshot(&history_store, &snapshot, &ui_ctx_slot).await;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed to rename history entry");
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner = Some(format!("Rename failed: {err}"));
                        }
                        notify_ui(&ui_ctx_slot);
                    }
                }
            }
            CoordinatorCommand::Ui(UiCommand::DeleteHistoryEntry { id, delete_file }) => {
                let store = Arc::clone(&history_store);
                let res = tokio::task::spawn_blocking(move || {
                    store.remove_entry(&id, delete_file).map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(format!("Delete task panicked: {e}")));
                match res {
                    Ok(removed) => {
                        if let Some(entry) = removed
                            && let Ok(mut guard) = snapshot.write()
                        {
                            guard.status_banner = Some(if delete_file {
                                format!(
                                    "Deleted '{}' and removed history entry.",
                                    entry.filename
                                )
                            } else {
                                format!("Removed '{}' from history.", entry.filename)
                            });
                        }
                        refresh_history_snapshot(&history_store, &snapshot, &ui_ctx_slot).await;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed to delete history entry");
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner = Some(format!("Delete failed: {err}"));
                        }
                        notify_ui(&ui_ctx_slot);
                    }
                }
            }
            CoordinatorCommand::Ui(UiCommand::RelinkHistoryEntry { id, new_path }) => {
                let store = Arc::clone(&history_store);
                let res = tokio::task::spawn_blocking(move || {
                    store.relink_path(&id, new_path).map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|e| Err(format!("Relink task panicked: {e}")));
                match res {
                    Ok(updated) => {
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner =
                                Some(format!("Located recording '{}'.", updated.filename));
                        }
                        refresh_history_snapshot(&history_store, &snapshot, &ui_ctx_slot).await;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed to relink history entry");
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner = Some(format!("Locate failed: {err}"));
                        }
                        notify_ui(&ui_ctx_slot);
                    }
                }
            }
            CoordinatorCommand::SaveSettings(mut new_settings) => {
                new_settings.audio.clamp_validated();
                current_settings = (*new_settings).clone();
                if active_recording.is_some() {
                    audio_manager.apply_live_controls(&current_settings.audio);
                } else {
                    audio_manager.apply_settings(&current_settings.audio);
                }
                preview_slot.set_enabled(current_settings.advanced.preview_enabled);
                if let Ok(mut guard) = snapshot.write() {
                    guard.preview_enabled = current_settings.advanced.preview_enabled;
                    guard.audio_telemetry = audio_manager.telemetry_snapshot();
                }

                let settings_path = paths.config_dir().join("settings.json");
                let settings_to_save = current_settings.clone();
                let output_dir = current_settings.recording.output_directory.clone();
                let (save_res, disk_res) = tokio::task::spawn_blocking(move || {
                    let save_res = storage::save_atomic(&settings_path, &settings_to_save)
                        .map_err(anyhow::Error::from);
                    let disk_res =
                        storage::validate_output_directory(&output_dir, DEFAULT_MIN_FREE_BYTES)
                            .map_err(anyhow::Error::from);
                    (save_res, disk_res)
                })
                .await
                .unwrap_or_else(|err| {
                    (
                        Err(anyhow::anyhow!("Settings save task panicked: {err}")),
                        Err(anyhow::anyhow!("Disk validation task panicked: {err}")),
                    )
                });

                match save_res {
                    Ok(()) => {
                        tracing::info!("Saved settings.json atomically");
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner = Some("Settings saved.".to_string());
                        }
                    }
                    Err(err) => {
                        tracing::error!(error = %err, "Failed to save settings.json");
                        if let Ok(mut guard) = snapshot.write() {
                            guard.status_banner = Some(format!("Failed to save settings: {err}"));
                        }
                    }
                }
                apply_disk_validation_result(
                    &current_settings.recording.output_directory,
                    disk_res,
                    &snapshot,
                    &ui_ctx_slot,
                );
            }
        }
    }

    if let Some(job) = active_compression.take() {
        job.cancel();
        let _ = job.wait().await;
    }

    stop_recording_session(
        &mut active_recording,
        &mut active_capture,
        &mut audio_manager,
        &current_settings,
        &history_store,
        &snapshot,
        &ui_ctx_slot,
    )
    .await;

    audio_manager.shutdown();

    if let Some(mut handle) = active_capture.take() {
        handle.stop();
    }
}

fn resolve_source_dimensions(source: &SelectedSource, metrics: &CaptureMetrics) -> (u32, u32) {
    if metrics.source_width >= 2 && metrics.source_height >= 2 {
        return (metrics.source_width, metrics.source_height);
    }
    match source {
        SelectedSource::Window(win) => {
            if (win.is_minimized || win.bounds.width < 200 || win.bounds.height < 64)
                && let Some((w, h)) = crate::capture::query_window_normal_dimensions(win.id)
            {
                return (w, h);
            }
            (
                win.bounds.width.max(2) as u32,
                win.bounds.height.max(2) as u32,
            )
        }
        SelectedSource::Display(disp) => (
            disp.bounds.width.max(2) as u32,
            disp.bounds.height.max(2) as u32,
        ),
    }
}

fn apply_recording_status(snapshot: &Arc<RwLock<AppSnapshot>>, status: &RecordingSessionStatus) {
    if let Ok(mut guard) = snapshot.write() {
        guard.recording_state = status.telemetry.state;
        guard.recording_telemetry = status.telemetry.clone();
        guard.recording_notice = status
            .telemetry
            .notice
            .clone()
            .or_else(|| status.telemetry.error.clone());
        guard.recovery_file_path = status.recovery_file_path.clone();
        guard.can_retry_software = status.can_retry_software;
    }
}

#[allow(clippy::too_many_arguments)]
async fn start_recording_session(
    force_software: bool,
    paths: &AppPaths,
    current_settings: &AppSettings,
    audio_manager: &AudioCaptureManager,
    active_recording: &mut Option<RecordingSessionHandle>,
    active_capture: &mut Option<CaptureManagerHandle>,
    preview_slot: &Arc<PreviewSlot>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
    cancel_token: &CancellationToken,
) {
    if active_recording.is_some() {
        tracing::warn!("StartRecording ignored: recording session already active");
        return;
    }

    let (selected_source, discovery, metrics) = match snapshot.read() {
        Ok(guard) => (
            guard.selected_source.clone(),
            guard.discovery.clone(),
            guard.capture_metrics.clone(),
        ),
        Err(_) => (None, None, CaptureMetrics::default()),
    };

    let Some(source) = selected_source else {
        if let Ok(mut guard) = snapshot.write() {
            guard.recording_state = RecordingState::Failed;
            guard.recording_telemetry = RecordingTelemetry {
                state: RecordingState::Failed,
                error: Some("Select a capture source before starting recording.".to_string()),
                ..RecordingTelemetry::default()
            };
            guard.recording_notice =
                Some("Select a capture source before starting recording.".to_string());
            guard.can_retry_software = false;
        }
        notify_ui(ui_ctx_slot);
        return;
    };

    run_disk_validation(
        &current_settings.recording.output_directory,
        snapshot,
        ui_ctx_slot,
    );

    let (source_width, source_height) = resolve_source_dimensions(&source, &metrics);
    let hardware_encoding = if force_software {
        "software".to_string()
    } else {
        current_settings.advanced.hardware_encoding.clone()
    };

    if let Ok(mut guard) = snapshot.write() {
        guard.recording_state = RecordingState::Initializing;
        guard.recording_notice = None;
        guard.recovery_file_path = None;
        guard.can_retry_software = false;
    }
    notify_ui(ui_ctx_slot);

    let audio_mode = current_settings.audio.effective_output_mode();
    let audio_consumers = audio_manager.attach_recording_streams(audio_mode);

    let mut config = RecordingSessionConfig::new(
        paths.ffmpeg_exe().to_path_buf(),
        current_settings.recording.clone(),
        hardware_encoding,
        current_settings.advanced.frame_queue_limit,
        discovery,
        source_width,
        source_height,
    );
    config.audio_mode = audio_mode;
    config.audio_codec = AudioCodec::Aac;
    config.audio_sample_rate = audio_manager.sample_rate();
    config.system_audio_rx = audio_consumers.system;
    config.mic_audio_rx = audio_consumers.mic;

    match RecordingSessionHandle::start_with_cancel(config, cancel_token.clone()).await {
        Ok(session) => {
            let slot = session.frame_slot();
            let gpu_target = session.gpu_convert_target();
            if let Some(capture) = active_capture.as_ref() {
                capture.set_gpu_convert_target(gpu_target);
                capture.set_recording_sink(Some(slot));
            } else {
                preview_slot.set_enabled(current_settings.advanced.preview_enabled);
                let capture = CaptureManagerHandle::start_with_recording_sink(
                    source,
                    current_settings.recording.cursor_visible,
                    Arc::clone(preview_slot),
                    Some(slot),
                    Arc::clone(snapshot),
                    Arc::clone(ui_ctx_slot),
                );
                capture.set_gpu_convert_target(gpu_target);
                *active_capture = Some(capture);
            }
            let status = session.status();
            apply_recording_status(snapshot, &status);
            *active_recording = Some(session);
        }
        Err(err) => {
            audio_manager.detach_recording_streams();
            tracing::error!(error = %err, "Failed to start recording session");
            if let Ok(mut guard) = snapshot.write() {
                guard.recording_state = RecordingState::Failed;
                guard.recording_telemetry = RecordingTelemetry {
                    state: RecordingState::Failed,
                    error: Some(err.clone()),
                    ..RecordingTelemetry::default()
                };
                guard.recording_notice = Some(err);
                guard.can_retry_software = !force_software;
            }
        }
    }

    notify_ui(ui_ctx_slot);
}

#[allow(clippy::too_many_arguments)]
async fn poll_active_recording(
    active_recording: &mut Option<RecordingSessionHandle>,
    active_capture: &mut Option<CaptureManagerHandle>,
    audio_manager: &mut AudioCaptureManager,
    current_settings: &AppSettings,
    history_store: &Arc<dyn HistoryStore>,
    disk_refresh_ticks: &mut u8,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let Some(session) = active_recording.as_ref() else {
        return;
    };

    let status = session.status();
    let finished = session.is_finished();
    apply_recording_status(snapshot, &status);

    if finished {
        *disk_refresh_ticks = 0;
        if let Some(capture) = active_capture.as_ref() {
            capture.set_recording_sink(None);
            capture.set_gpu_convert_target(None);
        }
        if let Some(mut done_session) = active_recording.take() {
            let final_status = done_session.stop().await;
            apply_recording_status(snapshot, &final_status);
            record_completed_recording_history(
                history_store,
                &final_status,
                current_settings,
                snapshot,
            )
            .await;
            refresh_history_snapshot(history_store, snapshot, ui_ctx_slot).await;
        }
        audio_manager.detach_recording_streams();
        audio_manager.apply_settings(&current_settings.audio);
        if !current_settings.advanced.preview_enabled
            && let Some(mut handle) = active_capture.take()
        {
            handle.stop();
        }
        run_disk_validation(
            &current_settings.recording.output_directory,
            snapshot,
            ui_ctx_slot,
        );
    } else {
        *disk_refresh_ticks = disk_refresh_ticks.wrapping_add(1);
        if *disk_refresh_ticks >= 5 {
            *disk_refresh_ticks = 0;
            run_disk_validation(
                &current_settings.recording.output_directory,
                snapshot,
                ui_ctx_slot,
            );
        } else {
            notify_ui(ui_ctx_slot);
        }
    }
}

async fn stop_recording_session(
    active_recording: &mut Option<RecordingSessionHandle>,
    active_capture: &mut Option<CaptureManagerHandle>,
    audio_manager: &mut AudioCaptureManager,
    current_settings: &AppSettings,
    history_store: &Arc<dyn HistoryStore>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    if let Some(capture) = active_capture.as_ref() {
        capture.set_recording_sink(None);
        capture.set_gpu_convert_target(None);
    }

    if let Some(mut session) = active_recording.take() {
        if let Ok(mut guard) = snapshot.write() {
            guard.recording_state = RecordingState::Stopping;
        }
        notify_ui(ui_ctx_slot);

        let final_status = session.stop().await;
        apply_recording_status(snapshot, &final_status);
        record_completed_recording_history(
            history_store,
            &final_status,
            current_settings,
            snapshot,
        )
        .await;
        refresh_history_snapshot(history_store, snapshot, ui_ctx_slot).await;
        run_disk_validation(
            &current_settings.recording.output_directory,
            snapshot,
            ui_ctx_slot,
        );
    }

    audio_manager.detach_recording_streams();
    audio_manager.apply_settings(&current_settings.audio);

    if !current_settings.advanced.preview_enabled
        && let Some(mut handle) = active_capture.take()
    {
        handle.stop();
    }
    notify_ui(ui_ctx_slot);
}

async fn record_completed_recording_history(
    history_store: &Arc<dyn HistoryStore>,
    status: &RecordingSessionStatus,
    current_settings: &AppSettings,
    snapshot: &Arc<RwLock<AppSnapshot>>,
) {
    if status.telemetry.state != RecordingState::Completed {
        return;
    }
    let Some(output_path) = status.telemetry.output_path.as_ref() else {
        return;
    };

    let (width, height) = if status.telemetry.width > 0 && status.telemetry.height > 0 {
        (status.telemetry.width, status.telemetry.height)
    } else {
        match snapshot.read() {
            Ok(guard) => (
                guard.capture_metrics.source_width,
                guard.capture_metrics.source_height,
            ),
            Err(_) => (0, 0),
        }
    };

    let file_size_bytes = if status.telemetry.bytes_written > 0 {
        status.telemetry.bytes_written
    } else {
        std::fs::metadata(output_path).map(|m| m.len()).unwrap_or(0)
    };

    let filename = output_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let entry = HistoryEntry {
        filename,
        file_path: output_path.clone(),
        recorded_at_utc: chrono::Utc::now().to_rfc3339(),
        duration_ms: status.telemetry.elapsed_ms,
        width,
        height,
        fps: status.telemetry.encoded_fps,
        file_size_bytes,
        audio_mode: current_settings.audio.effective_output_mode().label().to_owned(),
        format: current_settings.recording.format.clone(),
        encoder: status
            .telemetry
            .active_encoder
            .clone()
            .unwrap_or_else(|| current_settings.recording.video_codec.clone()),
        compression: HistoryCompressionState::NotCompressed,
        ..HistoryEntry::default()
    };

    let store = Arc::clone(history_store);
    let path_for_log = output_path.clone();
    match tokio::task::spawn_blocking(move || store.append(entry)).await {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            tracing::warn!(
                path = %path_for_log.display(),
                error = %err,
                "Failed to append completed recording to history.json"
            );
        }
        Err(err) => {
            tracing::warn!(
                path = %path_for_log.display(),
                error = %err,
                "History append task panicked"
            );
        }
    }
}

struct MediaProbeCompleted {
    request_id: u64,
    path: std::path::PathBuf,
    output_dir: std::path::PathBuf,
    result: Result<compression::MediaProbeSummary, CompressionError>,
}

#[allow(clippy::too_many_arguments)]
fn spawn_inspect_media(
    paths: &AppPaths,
    path: std::path::PathBuf,
    current_settings: &AppSettings,
    compression_active: bool,
    next_probe_id: &mut u64,
    active_probe: &mut Option<(u64, CancellationToken)>,
    probe_tx: &Sender<MediaProbeCompleted>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
    cancel_token: &CancellationToken,
) {
    if compression_active {
        if let Ok(mut guard) = snapshot.write() {
            guard.compression.probe_error = Some(
                "Cannot inspect a new file while a compression job is actively running.".to_owned(),
            );
        }
        notify_ui(ui_ctx_slot);
        return;
    }

    if let Some((_, prev_cancel)) = active_probe.take() {
        prev_cancel.cancel();
    }

    *next_probe_id = next_probe_id.wrapping_add(1);
    let request_id = *next_probe_id;
    let probe_cancel = cancel_token.child_token();
    *active_probe = Some((request_id, probe_cancel.clone()));

    if let Ok(mut guard) = snapshot.write() {
        guard.compression.selected_input = Some(path.clone());
        guard.compression.probe = None;
        guard.compression.probe_error = None;
        guard.compression.job_state = CompressionJobState::Probing;
        guard.compression.progress_fraction = 0.0;
        guard.compression.pass_label = "Probing media...".to_owned();
        guard.compression.last_result = None;
        guard.compression.error_message = None;
    }
    notify_ui(ui_ctx_slot);

    let output_dir = if !current_settings
        .recording
        .output_directory
        .as_os_str()
        .is_empty()
    {
        current_settings.recording.output_directory.clone()
    } else {
        path.parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| paths.recordings_dir().to_path_buf())
    };
    let ffprobe_exe = paths.ffprobe_exe().to_path_buf();
    let tx = probe_tx.clone();

    tokio::spawn(async move {
        let result = compression::probe_media(&ffprobe_exe, &path, &probe_cancel).await;
        let _ = tx
            .send(MediaProbeCompleted {
                request_id,
                path,
                output_dir,
                result,
            })
            .await;
    });
}

fn handle_media_probe_completed(
    completed: MediaProbeCompleted,
    active_probe: &mut Option<(u64, CancellationToken)>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let is_current = active_probe
        .as_ref()
        .is_some_and(|(id, _)| *id == completed.request_id);
    if !is_current {
        return;
    }
    *active_probe = None;

    match completed.result {
        Ok(summary) => {
            let disk_status = compression::preflight_output_disk(
                &completed.output_dir,
                summary.size_bytes.max(1024 * 1024),
            )
            .ok();
            if let Ok(mut guard) = snapshot.write() {
                guard.compression.probe = Some(summary);
                guard.compression.probe_error = None;
                guard.compression.job_state = CompressionJobState::Idle;
                guard.compression.pass_label.clear();
                guard.compression.output_disk_status = disk_status;
                guard.compression.error_message = None;
            }
        }
        Err(CompressionError::Cancelled) => {
            tracing::debug!(path = %completed.path.display(), "FFprobe media inspection cancelled");
        }
        Err(err) => {
            let msg = err.to_string();
            tracing::warn!(path = %completed.path.display(), error = %msg, "FFprobe media inspection failed");
            if let Ok(mut guard) = snapshot.write() {
                guard.compression.probe = None;
                guard.compression.probe_error = Some(msg.clone());
                guard.compression.error_message = Some(msg);
                guard.compression.job_state = CompressionJobState::Failed;
                guard.compression.pass_label.clear();
            }
        }
    }
    notify_ui(ui_ctx_slot);
}

fn handle_start_compression(
    paths: &AppPaths,
    req: compression::CompressionRequest,
    current_settings: &AppSettings,
    active_compression: &mut Option<CompressionJobHandle>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
    cancel_token: &CancellationToken,
) {
    if active_compression.is_some() {
        tracing::warn!("StartCompression ignored: compression job already active");
        return;
    }

    if let Err(err) = compression::validate_media_input_path(&req.input_path) {
        if let Ok(mut guard) = snapshot.write() {
            guard.compression.job_state = CompressionJobState::Failed;
            guard.compression.error_message = Some(err.to_string());
        }
        notify_ui(ui_ctx_slot);
        return;
    }

    let (probe, discovery) = match snapshot.read() {
        Ok(guard) => (guard.compression.probe.clone(), guard.discovery.clone()),
        Err(_) => (None, None),
    };

    let Some(probe) = probe else {
        if let Ok(mut guard) = snapshot.write() {
            guard.compression.job_state = CompressionJobState::Failed;
            guard.compression.error_message =
                Some("Please inspect a valid video file before starting compression.".to_owned());
        }
        notify_ui(ui_ctx_slot);
        return;
    };

    if probe.path != req.input_path {
        if let Ok(mut guard) = snapshot.write() {
            guard.compression.job_state = CompressionJobState::Failed;
            guard.compression.error_message =
                Some("Selected input path does not match the inspected media summary.".to_owned());
        }
        notify_ui(ui_ctx_slot);
        return;
    }

    let plan = match compression::calculate_bitrate_plan(
        &probe,
        &req,
        current_settings.compression.safety_margin_percent,
    ) {
        Ok(plan) => plan,
        Err(err) => {
            if let Ok(mut guard) = snapshot.write() {
                guard.compression.job_state = CompressionJobState::Failed;
                guard.compression.error_message = Some(err.to_string());
            }
            notify_ui(ui_ctx_slot);
            return;
        }
    };

    if !plan.is_feasible {
        if let Ok(mut guard) = snapshot.write() {
            guard.compression.job_state = CompressionJobState::Failed;
            guard.compression.error_message = Some(
                plan.warnings
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Target compression parameters are not feasible.".to_owned()),
            );
        }
        notify_ui(ui_ctx_slot);
        return;
    }

    match compression::preflight_output_disk(&req.output_dir, plan.estimated_output_bytes) {
        Ok(disk_status) => {
            let blocked = !disk_status.writable || !disk_status.sufficient;
            let msg = disk_status.message.clone();
            if let Ok(mut guard) = snapshot.write() {
                guard.compression.output_disk_status = Some(disk_status);
                if blocked {
                    guard.compression.job_state = CompressionJobState::Failed;
                    guard.compression.error_message = Some(msg);
                }
            }
            if blocked {
                notify_ui(ui_ctx_slot);
                return;
            }
        }
        Err(err) => {
            if let Ok(mut guard) = snapshot.write() {
                guard.compression.job_state = CompressionJobState::Failed;
                guard.compression.error_message = Some(err.to_string());
            }
            notify_ui(ui_ctx_slot);
            return;
        }
    }

    let config = CompressionJobConfig {
        ffmpeg_path: paths.ffmpeg_exe().to_path_buf(),
        temp_dir: paths.temp_dir().to_path_buf(),
        request: req,
        probe,
        bitrate_plan: plan,
        prefer_hardware: current_settings.advanced.hardware_encoding != "software",
        discovery,
        safety_margin_percent: current_settings.compression.safety_margin_percent,
    };

    let handle = compression::start_compression_job(config, cancel_token.child_token());
    *active_compression = Some(handle);

    if let Ok(mut guard) = snapshot.write() {
        guard.compression.job_state = CompressionJobState::Running;
        guard.compression.progress_fraction = 0.0;
        guard.compression.pass_label = "Starting...".to_owned();
        guard.compression.last_result = None;
        guard.compression.error_message = None;
    }
    notify_ui(ui_ctx_slot);
}

async fn poll_active_compression(
    active_compression: &mut Option<CompressionJobHandle>,
    current_settings: &AppSettings,
    history_store: &Arc<dyn HistoryStore>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let Some(job) = active_compression.as_ref() else {
        return;
    };

    let progress = job.progress();
    let finished = job.is_finished();
    if let Ok(mut guard) = snapshot.write() {
        guard.compression.progress_fraction = progress.fraction;
        guard.compression.pass_label = progress.stage_label;
    }

    if finished {
        if let Some(done_job) = active_compression.take() {
            match done_job.wait().await {
                Ok(result) => {
                    let store = Arc::clone(history_store);
                    let input_path = result.input_path.clone();
                    let output_path = result.output_path.clone();
                    let actual_bytes = result.actual_bytes;
                    let reduction_percent = result.reduction_percent;
                    match tokio::task::spawn_blocking(move || {
                        store.mark_compressed(
                            &input_path,
                            output_path,
                            actual_bytes,
                            reduction_percent,
                        )
                    })
                    .await
                    {
                        Ok(Ok(())) => {}
                        Ok(Err(err)) => {
                            tracing::warn!(
                                input = %result.input_path.display(),
                                output = %result.output_path.display(),
                                error = %err,
                                "Failed to link compressed output in history.json"
                            );
                        }
                        Err(err) => {
                            tracing::warn!(
                                input = %result.input_path.display(),
                                output = %result.output_path.display(),
                                error = %err,
                                "History mark_compressed task panicked"
                            );
                        }
                    }
                    if let Ok(mut guard) = snapshot.write() {
                        guard.compression.job_state = CompressionJobState::Completed;
                        guard.compression.progress_fraction = 1.0;
                        guard.compression.pass_label = "Completed".to_owned();
                        guard.compression.last_result = Some(result);
                        guard.compression.error_message = None;
                    }
                }
                Err(CompressionError::Cancelled) => {
                    if let Ok(mut guard) = snapshot.write() {
                        guard.compression.job_state = CompressionJobState::Cancelled;
                        guard.compression.pass_label = "Cancelled".to_owned();
                        guard.compression.error_message = None;
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Compression job failed");
                    if let Ok(mut guard) = snapshot.write() {
                        guard.compression.job_state = CompressionJobState::Failed;
                        guard.compression.pass_label = "Failed".to_owned();
                        guard.compression.error_message = Some(err.to_string());
                    }
                }
            }
        }
        run_disk_validation(
            &current_settings.recording.output_directory,
            snapshot,
            ui_ctx_slot,
        );
        refresh_history_snapshot(history_store, snapshot, ui_ctx_slot).await;
    } else {
        notify_ui(ui_ctx_slot);
    }
}

fn run_disk_validation(
    dir: &std::path::Path,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let result = storage::validate_output_directory(dir, DEFAULT_MIN_FREE_BYTES)
        .map_err(anyhow::Error::from);
    apply_disk_validation_result(dir, result, snapshot, ui_ctx_slot);
}

fn apply_disk_validation_result(
    dir: &std::path::Path,
    result: anyhow::Result<crate::utils::DiskCheckStatus>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    match result {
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

async fn run_source_enumeration(
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
    cancel_token: &CancellationToken,
) {
    if cancel_token.is_cancelled() {
        return;
    }

    if let Ok(mut guard) = snapshot.write() {
        guard.enumeration_in_flight = true;
    }
    notify_ui(ui_ctx_slot);

    let join_result = tokio::task::spawn_blocking(|| {
        let _com_guard = match ComMtaGuard::enter_mta() {
            Ok(guard) => Some(guard),
            Err(err) => {
                tracing::warn!(error = %err, "Failed to enter COM MTA on enumeration blocking thread");
                None
            }
        };
        crate::capture::enumeration::enumerate_all()
    })
    .await;

    if cancel_token.is_cancelled() {
        if let Ok(mut guard) = snapshot.write() {
            guard.enumeration_in_flight = false;
        }
        return;
    }

    match join_result {
        Ok(result) => {
            let timestamp = chrono::Local::now().format("%H:%M:%S").to_string();
            let win_count = result.windows.len();
            let disp_count = result.displays.len();
            if let Ok(mut guard) = snapshot.write() {
                apply_enumeration_result(&mut guard, result, timestamp);
            }
            tracing::debug!(
                windows = win_count,
                displays = disp_count,
                "Enumerated capture sources on MTA worker"
            );
        }
        Err(err) => {
            tracing::error!(error = %err, "Source enumeration blocking task failed");
            if let Ok(mut guard) = snapshot.write() {
                guard.enumeration_in_flight = false;
            }
        }
    }

    notify_ui(ui_ctx_slot);
}

/// Apply an `EnumerationResult` to `AppSnapshot` while preserving `SelectedSource` stability (D-02).
pub(crate) fn apply_enumeration_result(
    snapshot: &mut AppSnapshot,
    result: EnumerationResult,
    enumerated_at: String,
) {
    snapshot.displays = result.displays;
    snapshot.windows = result.windows;
    snapshot.enumeration_in_flight = false;
    snapshot.last_enumerated_at = Some(enumerated_at);

    match &mut snapshot.selected_source {
        Some(SelectedSource::Window(selected_win)) => {
            if let Some(updated) = snapshot.windows.iter().find(|w| w.id == selected_win.id) {
                *selected_win = updated.clone();
                snapshot.selected_window_missing = false;
            } else {
                // Preserve selected WindowId and flag Closed / Missing rather than silently switching (D-02).
                snapshot.selected_window_missing = true;
            }
        }
        Some(SelectedSource::Display(selected_disp)) => {
            if let Some(updated) = snapshot
                .displays
                .iter()
                .find(|d| d.target == selected_disp.target)
            {
                *selected_disp = updated.clone();
            }
            snapshot.selected_window_missing = false;
        }
        None => {
            snapshot.selected_window_missing = false;
        }
    }
}

async fn refresh_audio_devices(
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let join_result = tokio::task::spawn_blocking(|| {
        let _com_guard = match ComMtaGuard::enter_mta() {
            Ok(guard) => Some(guard),
            Err(err) => {
                tracing::warn!(error = %err, "Failed to enter COM MTA on audio enumeration blocking thread");
                None
            }
        };
        let playback = enumerate_playback_devices();
        let mics = enumerate_microphone_devices();
        (playback, mics)
    })
    .await;

    let (playback_res, mics_res) = match join_result {
        Ok(res) => res,
        Err(err) => {
            tracing::error!(error = %err, "Audio device enumeration blocking task failed");
            return;
        }
    };

    let playback = match playback_res {
        Ok(list) => list,
        Err(err) => {
            tracing::warn!(error = %err, "Failed to enumerate WASAPI playback devices");
            Vec::new()
        }
    };
    let mics = match mics_res {
        Ok(list) => list,
        Err(err) => {
            tracing::warn!(error = %err, "Failed to enumerate WASAPI microphone devices");
            Vec::new()
        }
    };

    tracing::debug!(
        playback_count = playback.len(),
        mic_count = mics.len(),
        "Refreshed WASAPI audio endpoints"
    );

    if let Ok(mut guard) = snapshot.write() {
        guard.playback_devices = playback;
        guard.mic_devices = mics;
    }
    notify_ui(ui_ctx_slot);
}

async fn refresh_history_snapshot(
    history_store: &Arc<dyn HistoryStore>,
    snapshot: &Arc<RwLock<AppSnapshot>>,
    ui_ctx_slot: &Arc<OnceLock<egui::Context>>,
) {
    let store = Arc::clone(history_store);
    let result = tokio::task::spawn_blocking(move || {
        let mut entries = store.load_all()?;
        entries.sort_by(|a, b| b.recorded_at_utc.cmp(&a.recorded_at_utc));
        let statuses = entries
            .into_iter()
            .map(|entry| {
                let file_exists = entry.file_path.exists();
                HistoryEntryStatus { entry, file_exists }
            })
            .collect::<Vec<_>>();
        Ok::<Vec<HistoryEntryStatus>, crate::utils::StorageError>(statuses)
    })
    .await;

    match result {
        Ok(Ok(entries)) => {
            if let Ok(mut guard) = snapshot.write() {
                guard.history_entries = entries;
            }
            notify_ui(ui_ctx_slot);
        }
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "Failed to refresh history snapshot");
        }
        Err(err) => {
            tracing::warn!(error = %err, "History refresh task panicked");
        }
    }
}

fn notify_ui(ui_ctx_slot: &Arc<OnceLock<egui::Context>>) {
    if let Some(ctx) = ui_ctx_slot.get() {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::{
        DisplaySourceInfo, DisplayTarget, SourceRect, WindowCompatibility, WindowId,
        WindowSourceInfo,
    };
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;

    fn sample_window(id: isize, title: &str, is_minimized: bool) -> WindowSourceInfo {
        WindowSourceInfo {
            id: WindowId(id),
            title: title.to_string(),
            process_name: "notepad.exe".to_string(),
            exe_path: Some(r"C:\Windows\System32\notepad.exe".to_string()),
            pid: 4242,
            bounds: SourceRect {
                left: 100,
                top: 100,
                width: 800,
                height: 600,
            },
            is_minimized,
            is_visible: true,
            is_tool_or_hidden: false,
            is_elevated: false,
            compatibility: if is_minimized {
                WindowCompatibility::MinimizedExperimental
            } else {
                WindowCompatibility::Ready
            },
            icon: None,
            icon_key: 12345,
            z_order: 0,
        }
    }

    fn sample_display() -> DisplaySourceInfo {
        DisplaySourceInfo {
            target: DisplayTarget::EntireDesktop,
            name: "Entire Desktop".to_string(),
            device_name: "VIRTUAL_DESKTOP".to_string(),
            bounds: SourceRect {
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            },
            dpi: 96,
            scale_percent: 100,
            is_primary: true,
        }
    }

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
        assert_eq!(cloned.capture_status, CaptureStatus::Available);
        assert!(cloned.preview_enabled);
        assert_eq!(cloned.capture_metrics, CaptureMetrics::default());
    }

    #[test]
    fn ui_action_translates_to_coordinator_command_over_bounded_channel() {
        let (tx, mut rx) = mpsc::channel::<CoordinatorCommand>(16);

        let dir = PathBuf::from(r"C:\Recordings");
        let mut settings = AppSettings::default();
        settings.general.theme = crate::utils::ThemeMode::Light;
        let selected = SelectedSource::Display(sample_display());

        assert!(UniversalRecorderApp::translate_action(UiAction::SelectView(NavView::Settings)).is_none());

        let actions = vec![
            UiAction::ReprobeFfmpeg,
            UiAction::ValidateOutputDir(dir.clone()),
            UiAction::SaveSettings(Box::new(settings.clone())),
            UiAction::RefreshSources,
            UiAction::RefreshAudioDevices,
            UiAction::SelectSource(selected.clone()),
            UiAction::SetPreviewEnabled(false),
            UiAction::RestoreMinimizedWindow(WindowId(777)),
            UiAction::StartRecording,
            UiAction::PauseRecording,
            UiAction::ResumeRecording,
            UiAction::StopRecording,
            UiAction::RetrySoftwareRecording,
            UiAction::DismissRecordingNotice,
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
        assert_eq!(
            rx.try_recv().expect("recv 4"),
            CoordinatorCommand::Ui(UiCommand::RefreshSources)
        );
        assert_eq!(
            rx.try_recv().expect("recv 4b"),
            CoordinatorCommand::Ui(UiCommand::RefreshAudioDevices)
        );
        assert_eq!(
            rx.try_recv().expect("recv 5"),
            CoordinatorCommand::Ui(UiCommand::SelectSource(selected))
        );
        assert_eq!(
            rx.try_recv().expect("recv 6"),
            CoordinatorCommand::Ui(UiCommand::SetPreviewEnabled(false))
        );
        assert_eq!(
            rx.try_recv().expect("recv 7"),
            CoordinatorCommand::Ui(UiCommand::RestoreMinimizedWindow(WindowId(777)))
        );
        assert_eq!(
            rx.try_recv().expect("recv 8"),
            CoordinatorCommand::Ui(UiCommand::StartRecording)
        );
        assert_eq!(
            rx.try_recv().expect("recv 9"),
            CoordinatorCommand::Ui(UiCommand::PauseRecording)
        );
        assert_eq!(
            rx.try_recv().expect("recv 10"),
            CoordinatorCommand::Ui(UiCommand::ResumeRecording)
        );
        assert_eq!(
            rx.try_recv().expect("recv 11"),
            CoordinatorCommand::Ui(UiCommand::StopRecording)
        );
        assert_eq!(
            rx.try_recv().expect("recv 12"),
            CoordinatorCommand::Ui(UiCommand::RetrySoftwareRecording)
        );
        assert_eq!(
            rx.try_recv().expect("recv 13"),
            CoordinatorCommand::Ui(UiCommand::DismissRecordingNotice)
        );
    }

    #[test]
    fn apply_enumeration_result_preserves_missing_window_and_recovers_on_reappear() {
        let temp_dir = TempDir::new().expect("tempdir");
        let bin_dir = temp_dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        fs::write(bin_dir.join("ffmpeg.exe"), b"stub").expect("write ffmpeg");
        fs::write(bin_dir.join("ffprobe.exe"), b"stub").expect("write ffprobe");

        let paths = AppPaths::resolve_with_exe_dir(temp_dir.path()).expect("resolve paths");
        let mut snap = UniversalRecorderApp::initial_snapshot(&paths);
        let win = sample_window(101, "Notes.txt - Notepad", false);
        snap.selected_source = Some(SelectedSource::Window(win.clone()));
        snap.enumeration_in_flight = true;

        // Window vanishes on refresh -> selected_source preserved, selected_window_missing = true
        apply_enumeration_result(
            &mut snap,
            EnumerationResult {
                displays: vec![sample_display()],
                windows: vec![sample_window(202, "Other Window", false)],
            },
            "12:00:01".to_string(),
        );
        assert!(!snap.enumeration_in_flight);
        assert!(snap.selected_window_missing);
        assert_eq!(snap.last_enumerated_at.as_deref(), Some("12:00:01"));
        assert_eq!(
            snap.selected_source,
            Some(SelectedSource::Window(win.clone()))
        );

        // Window reappears with updated title & minimized state -> metadata updated, missing cleared
        let updated_win = sample_window(101, "Notes.txt* - Notepad", true);
        apply_enumeration_result(
            &mut snap,
            EnumerationResult {
                displays: vec![sample_display()],
                windows: vec![updated_win.clone()],
            },
            "12:00:04".to_string(),
        );
        assert!(!snap.selected_window_missing);
        assert_eq!(
            snap.selected_source,
            Some(SelectedSource::Window(updated_win))
        );
    }

    fn test_snapshot() -> AppSnapshot {
        let temp_dir = TempDir::new().expect("tempdir");
        let bin_dir = temp_dir.path().join("bin");
        fs::create_dir_all(&bin_dir).expect("create bin");
        fs::write(bin_dir.join("ffmpeg.exe"), b"stub").expect("write ffmpeg");
        fs::write(bin_dir.join("ffprobe.exe"), b"stub").expect("write ffprobe");
        let paths = AppPaths::resolve_with_exe_dir(temp_dir.path()).expect("resolve paths");
        UniversalRecorderApp::initial_snapshot(&paths)
    }

    #[test]
    fn shortcut_dispatch_f9_starts_and_stops_recording() {
        let mut snap = test_snapshot();
        let mut history_ui = HistoryUiState::default();

        // Without selected source, F9 should not start recording.
        let out = dispatch_shortcut_intent(
            ShortcutInput {
                f9_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert!(out.actions.is_empty());

        // With selected source and Idle state, F9 starts recording.
        snap.selected_source = Some(SelectedSource::Display(sample_display()));
        let out = dispatch_shortcut_intent(
            ShortcutInput {
                f9_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert_eq!(out.actions, vec![UiAction::StartRecording]);

        // While Recording or Paused, F9 stops recording.
        for state in [RecordingState::Recording, RecordingState::Paused] {
            snap.recording_state = state;
            let out = dispatch_shortcut_intent(
                ShortcutInput {
                    f9_pressed: true,
                    ..Default::default()
                },
                &snap,
                &mut history_ui,
                ThemeMode::Dark,
            );
            assert_eq!(out.actions, vec![UiAction::StopRecording]);
        }
    }

    #[test]
    fn shortcut_dispatch_f10_pauses_and_resumes_recording() {
        let mut snap = test_snapshot();
        let mut history_ui = HistoryUiState::default();

        // Idle -> F10 does nothing.
        let out = dispatch_shortcut_intent(
            ShortcutInput {
                f10_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert!(out.actions.is_empty());

        snap.recording_state = RecordingState::Recording;
        let out = dispatch_shortcut_intent(
            ShortcutInput {
                f10_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert_eq!(out.actions, vec![UiAction::PauseRecording]);

        snap.recording_state = RecordingState::Paused;
        let out = dispatch_shortcut_intent(
            ShortcutInput {
                f10_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert_eq!(out.actions, vec![UiAction::ResumeRecording]);
    }

    #[test]
    fn shortcut_dispatch_ctrl_digits_and_theme_toggle() {
        let snap = test_snapshot();
        let mut history_ui = HistoryUiState::default();

        for (idx, expected_view) in NavView::ALL.iter().enumerate() {
            let out = dispatch_shortcut_intent(
                ShortcutInput {
                    ctrl_digit: Some((idx + 1) as u8),
                    ..Default::default()
                },
                &snap,
                &mut history_ui,
                ThemeMode::Dark,
            );
            assert_eq!(out.actions, vec![UiAction::SelectView(*expected_view)]);
        }

        let dark_to_light = dispatch_shortcut_intent(
            ShortcutInput {
                ctrl_t_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert_eq!(dark_to_light.toggled_theme, Some(ThemeMode::Light));

        let light_to_dark = dispatch_shortcut_intent(
            ShortcutInput {
                ctrl_t_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Light,
        );
        assert_eq!(light_to_dark.toggled_theme, Some(ThemeMode::Dark));
    }

    #[test]
    fn shortcut_dispatch_suppresses_non_escape_when_wants_keyboard_input() {
        let mut snap = test_snapshot();
        snap.selected_source = Some(SelectedSource::Display(sample_display()));
        snap.recording_state = RecordingState::Recording;
        snap.recording_notice = Some("Notice".to_string());

        let mut history_ui = HistoryUiState {
            rename_target: Some(("id-1".to_string(), "draft.mp4".to_string())),
            delete_target: Some(("id-2".to_string(), "old.mp4".to_string(), true)),
            ..Default::default()
        };

        // TextEdit has focus: F9, F10, Ctrl+2, Ctrl+T must all be suppressed, while Esc dismisses rename modal first.
        let out = dispatch_shortcut_intent(
            ShortcutInput {
                wants_keyboard_input: true,
                escape_pressed: true,
                f9_pressed: true,
                f10_pressed: true,
                ctrl_t_pressed: true,
                ctrl_digit: Some(2),
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert!(history_ui.rename_target.is_none());
        assert!(history_ui.delete_target.is_some());
        assert!(out.actions.is_empty());
        assert!(out.toggled_theme.is_none());

        // Second Esc dismisses delete modal.
        let out2 = dispatch_shortcut_intent(
            ShortcutInput {
                wants_keyboard_input: true,
                escape_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert!(history_ui.delete_target.is_none());
        assert!(out2.actions.is_empty());

        // Third Esc while still typing (`wants_keyboard_input: true`) must NOT dismiss `recording_notice`.
        let out3 = dispatch_shortcut_intent(
            ShortcutInput {
                wants_keyboard_input: true,
                escape_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert!(out3.actions.is_empty());

        // Esc when not typing (`wants_keyboard_input: false`) dismisses `recording_notice`.
        let out4 = dispatch_shortcut_intent(
            ShortcutInput {
                wants_keyboard_input: false,
                escape_pressed: true,
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert_eq!(out4.actions, vec![UiAction::DismissRecordingNotice]);

        // Open modal suppresses global shortcuts even when `wants_keyboard_input` is false.
        history_ui.delete_target = Some(("id-3".to_string(), "clip.mp4".to_string(), true));
        let out5 = dispatch_shortcut_intent(
            ShortcutInput {
                wants_keyboard_input: false,
                f9_pressed: true,
                f10_pressed: true,
                ctrl_t_pressed: true,
                ctrl_digit: Some(2),
                ..Default::default()
            },
            &snap,
            &mut history_ui,
            ThemeMode::Dark,
        );
        assert!(out5.actions.is_empty());
        assert!(out5.toggled_theme.is_none());
    }

    #[test]
    fn history_and_shell_ui_actions_translate_correctly() {
        let p = PathBuf::from(r"C:\Recordings\clip.mp4");
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::RefreshHistory),
            Some(CoordinatorCommand::Ui(UiCommand::RefreshHistory))
        );
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::OpenHistoryFile(p.clone())),
            Some(CoordinatorCommand::Ui(UiCommand::OpenHistoryFile(p.clone())))
        );
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::OpenHistoryFolder(p.clone())),
            Some(CoordinatorCommand::Ui(UiCommand::OpenHistoryFolder(
                p.clone()
            )))
        );
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::PlayHistoryFile(p.clone())),
            Some(CoordinatorCommand::Ui(UiCommand::PlayHistoryFile(p.clone())))
        );
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::RenameHistoryEntry {
                id: "1".into(),
                new_name: "new.mp4".into()
            }),
            Some(CoordinatorCommand::Ui(UiCommand::RenameHistoryEntry {
                id: "1".into(),
                new_name: "new.mp4".into()
            }))
        );
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::DeleteHistoryEntry {
                id: "1".into(),
                delete_file: true
            }),
            Some(CoordinatorCommand::Ui(UiCommand::DeleteHistoryEntry {
                id: "1".into(),
                delete_file: true
            }))
        );
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::RelinkHistoryEntry {
                id: "1".into(),
                new_path: p.clone()
            }),
            Some(CoordinatorCommand::Ui(UiCommand::RelinkHistoryEntry {
                id: "1".into(),
                new_path: p.clone()
            }))
        );
        assert_eq!(
            UniversalRecorderApp::translate_action(UiAction::OpenLogsFolder),
            Some(CoordinatorCommand::Ui(UiCommand::OpenLogsFolder))
        );
        assert!(
            UniversalRecorderApp::translate_action(UiAction::CompressHistoryEntry(p)).is_none()
        );
    }
}
