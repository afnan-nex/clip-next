use std::collections::VecDeque;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::process::{Child, Command};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::capture::backend::PipePixelFormat;
use crate::utils::AudioOutputMode;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PIPE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PIPE_WRITER_DRAIN_TIMEOUT: Duration = Duration::from_secs(3);
const FFMPEG_STOP_GRACE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_STDERR_LINES: usize = 64;

static NEXT_PIPE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Live progress counters parsed from FFmpeg `-progress pipe:1`.
#[derive(Debug, Clone, Default)]
pub struct PipeProgress {
    pub out_time_us: u64,
    pub encoded_fps: f32,
    pub total_size_bytes: u64,
    pub ended: bool,
}

/// Summary returned when the named-pipe writer and FFmpeg process finish.
#[derive(Debug, Clone)]
pub struct PipeStopReport {
    pub exit_code: Option<i32>,
    pub success: bool,
    pub frames_written: u64,
    pub bytes_written: u64,
    pub dropped_frames: u64,
    pub timed_out: bool,
    pub stderr_tail: Vec<String>,
}

/// Bounded drop-oldest queue feeding raw BGRA frames from the pacer to the async pipe writer.
#[derive(Debug, Clone)]
pub struct BoundedPipeQueue {
    capacity: usize,
    inner: Arc<Mutex<QueueState>>,
    notify: Arc<Notify>,
    dropped_frames: Arc<AtomicU64>,
    closed: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
struct QueueState {
    frames: VecDeque<Vec<u8>>,
}

impl BoundedPipeQueue {
    /// Creates a bounded drop-oldest queue with capacity clamped to `2..=16`.
    pub fn new(limit: usize) -> Self {
        Self {
            capacity: limit.clamp(2, 16),
            inner: Arc::new(Mutex::new(QueueState::default())),
            notify: Arc::new(Notify::new()),
            dropped_frames: Arc::new(AtomicU64::new(0)),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Push a frame into the bounded queue, dropping the oldest frame if full (`T-04-03`).
    pub fn push_drop_oldest(&self, frame: Vec<u8>) -> bool {
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        if let Ok(mut guard) = self.inner.lock() {
            if guard.frames.len() >= self.capacity {
                guard.frames.pop_front();
                self.dropped_frames.fetch_add(1, Ordering::Relaxed);
            }
            guard.frames.push_back(frame);
            self.notify.notify_one();
            true
        } else {
            false
        }
    }

    /// Closes the queue so the writer drains remaining frames and closes the pipe EOF.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    /// Total frames dropped due to pipe backpressure.
    pub fn dropped_frames(&self) -> u64 {
        self.dropped_frames.load(Ordering::Relaxed)
    }

    async fn pop_next(&self) -> Option<Vec<u8>> {
        loop {
            {
                let mut guard = self.inner.lock().ok()?;
                if let Some(frame) = guard.frames.pop_front() {
                    return Some(frame);
                }
                if self.closed.load(Ordering::Acquire) {
                    return None;
                }
            }
            self.notify.notified().await;
        }
    }
}

/// Identifies an independent audio named pipe stream (`T-05-05`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioPipeKind {
    System,
    Mic,
}

impl AudioPipeKind {
    /// Internal named-pipe prefix (`ur_audio_sys` or `ur_audio_mic`) — never uses device names (`T-05-06`).
    pub fn pipe_prefix(&self) -> &'static str {
        match self {
            AudioPipeKind::System => "ur_audio_sys",
            AudioPipeKind::Mic => "ur_audio_mic",
        }
    }
}

/// Configuration for a single `f32le` stereo named-pipe audio input to FFmpeg.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioPipeSpec {
    pub kind: AudioPipeKind,
    pub sample_rate: u32,
    pub queue_limit: usize,
}

/// Build the ordered list of audio pipe specs matching `mode` (`1:a`, `2:a` in FFmpeg `-i` order).
pub fn build_audio_pipe_specs(
    mode: AudioOutputMode,
    sample_rate: u32,
    queue_limit: usize,
) -> Vec<AudioPipeSpec> {
    let rate = if sample_rate == 44100 { 44100 } else { 48000 };
    let limit = queue_limit.clamp(2, 16);
    match mode {
        AudioOutputMode::Combined | AudioOutputMode::SeparateTracks => vec![
            AudioPipeSpec {
                kind: AudioPipeKind::System,
                sample_rate: rate,
                queue_limit: limit,
            },
            AudioPipeSpec {
                kind: AudioPipeKind::Mic,
                sample_rate: rate,
                queue_limit: limit,
            },
        ],
        AudioOutputMode::SystemOnly => vec![AudioPipeSpec {
            kind: AudioPipeKind::System,
            sample_rate: rate,
            queue_limit: limit,
        }],
        AudioOutputMode::MicOnly => vec![AudioPipeSpec {
            kind: AudioPipeKind::Mic,
            sample_rate: rate,
            queue_limit: limit,
        }],
        AudioOutputMode::None => Vec::new(),
    }
}

/// Dedicated overlapped Windows named-pipe writer streaming raw BGRA video and optional `f32le`
/// stereo audio pipes to bundled `ffmpeg.exe`.
pub struct NamedPipeVideoWriter {
    pipe_name: String,
    audio_pipe_names: Vec<String>,
    queue: BoundedPipeQueue,
    system_audio_queue: Option<BoundedPipeQueue>,
    mic_audio_queue: Option<BoundedPipeQueue>,
    progress: Arc<Mutex<PipeProgress>>,
    stderr_lines: Arc<Mutex<VecDeque<String>>>,
    frames_written: Arc<AtomicU64>,
    bytes_written: Arc<AtomicU64>,
    writer_task: Option<JoinHandle<Result<(), String>>>,
    audio_writer_tasks: Vec<JoinHandle<Result<(), String>>>,
    stdout_task: Option<JoinHandle<()>>,
    stderr_task: Option<JoinHandle<()>>,
    child: Option<Child>,
}

impl NamedPipeVideoWriter {
    /// Creates `\\.\pipe\ur_video_<pid>_<seq>`, spawns bundled `ffmpeg.exe`, drains
    /// `stdout`/`stderr`, and connects the pipe with a 5s startup timeout (`T-04-01`, `T-04-02`).
    pub async fn start(
        ffmpeg_exe: &Path,
        pipe_w: u32,
        pipe_h: u32,
        fps: u32,
        frame_queue_limit: usize,
        output_args: Vec<String>,
    ) -> Result<Self, String> {
        Self::start_with_cancel(
            ffmpeg_exe,
            pipe_w,
            pipe_h,
            fps,
            frame_queue_limit,
            output_args,
            CancellationToken::new(),
        )
        .await
    }

    /// Cancellable variant of [`Self::start`] that aborts FFmpeg startup immediately if
    /// `cancel_token` is triggered (e.g. during application shutdown).
    pub async fn start_with_cancel(
        ffmpeg_exe: &Path,
        pipe_w: u32,
        pipe_h: u32,
        fps: u32,
        frame_queue_limit: usize,
        output_args: Vec<String>,
        cancel_token: CancellationToken,
    ) -> Result<Self, String> {
        Self::start_with_audio_cancel(
            ffmpeg_exe,
            pipe_w,
            pipe_h,
            fps,
            frame_queue_limit,
            &[],
            output_args,
            cancel_token,
        )
        .await
    }

    /// Creates `\\.\pipe\ur_video_<pid>_<seq>` and any active audio pipes (`ur_audio_{sys,mic}_<pid>_<seq>`)
    /// before spawning `ffmpeg.exe`, then connects all active pipes concurrently via `tokio::try_join!` (`T-05-05`).
    #[allow(clippy::too_many_arguments)]
    pub async fn start_with_audio_cancel(
        ffmpeg_exe: &Path,
        pipe_w: u32,
        pipe_h: u32,
        fps: u32,
        frame_queue_limit: usize,
        audio_specs: &[AudioPipeSpec],
        output_args: Vec<String>,
        cancel_token: CancellationToken,
    ) -> Result<Self, String> {
        Self::start_with_audio_format_cancel(
            ffmpeg_exe,
            pipe_w,
            pipe_h,
            fps,
            frame_queue_limit,
            PipePixelFormat::Bgra,
            audio_specs,
            output_args,
            cancel_token,
        )
        .await
    }

    /// Creates `\\.\pipe\ur_video_<pid>_<seq>` with the specified [`PipePixelFormat`] (`Bgra` or
    /// `Nv12`) and any active audio pipes before spawning `ffmpeg.exe` (`D-01`, `D-02`, `T-08-03`).
    #[allow(clippy::too_many_arguments)]
    pub async fn start_with_audio_format_cancel(
        ffmpeg_exe: &Path,
        pipe_w: u32,
        pipe_h: u32,
        fps: u32,
        frame_queue_limit: usize,
        pixel_format: PipePixelFormat,
        audio_specs: &[AudioPipeSpec],
        output_args: Vec<String>,
        cancel_token: CancellationToken,
    ) -> Result<Self, String> {
        if cancel_token.is_cancelled() {
            return Err("Recording startup cancelled".to_owned());
        }
        let seq = NEXT_PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pipe_name = format!(r"\\.\pipe\ur_video_{}_{}", std::process::id(), seq);

        let frame_bytes = pixel_format.frame_byte_len(pipe_w, pipe_h).unwrap_or_else(|| {
            (pipe_w as usize)
                .saturating_mul(pipe_h as usize)
                .saturating_mul(4)
        });
        let out_buffer = (frame_bytes.saturating_mul(2)).clamp(1024 * 1024, 16 * 1024 * 1024) as u32;

        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .access_inbound(false)
            .access_outbound(true)
            .out_buffer_size(out_buffer)
            .create(&pipe_name)
            .map_err(|err| format!("Failed to create named pipe {pipe_name}: {err}"))?;

        let mut audio_servers: Vec<(AudioPipeSpec, String, NamedPipeServer)> =
            Vec::with_capacity(audio_specs.len());
        for spec in audio_specs {
            let audio_seq = NEXT_PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
            let audio_pipe_name = format!(
                r"\\.\pipe\{}_{}_{}",
                spec.kind.pipe_prefix(),
                std::process::id(),
                audio_seq
            );
            let audio_server = ServerOptions::new()
                .first_pipe_instance(true)
                .access_inbound(false)
                .access_outbound(true)
                .out_buffer_size(128 * 1024)
                .create(&audio_pipe_name)
                .map_err(|err| {
                    format!("Failed to create audio named pipe {audio_pipe_name}: {err}")
                })?;
            audio_servers.push((*spec, audio_pipe_name, audio_server));
        }

        let mut args: Vec<String> = vec![
            "-hide_banner".to_owned(),
            "-y".to_owned(),
            "-progress".to_owned(),
            "pipe:1".to_owned(),
            "-nostats".to_owned(),
            "-f".to_owned(),
            "rawvideo".to_owned(),
            "-pix_fmt".to_owned(),
            pixel_format.ffmpeg_pix_fmt().to_owned(),
            "-s".to_owned(),
            format!("{pipe_w}x{pipe_h}"),
            "-r".to_owned(),
            fps.to_string(),
            "-i".to_owned(),
            pipe_name.clone(),
        ];

        for (spec, audio_pipe_name, _) in &audio_servers {
            args.extend([
                "-thread_queue_size".to_owned(),
                "1024".to_owned(),
                "-f".to_owned(),
                "f32le".to_owned(),
                "-ar".to_owned(),
                spec.sample_rate.to_string(),
                "-ac".to_owned(),
                "2".to_owned(),
                "-i".to_owned(),
                audio_pipe_name.clone(),
            ]);
        }

        args.extend([
            "-colorspace".to_owned(),
            "bt709".to_owned(),
            "-color_primaries".to_owned(),
            "bt709".to_owned(),
            "-color_trc".to_owned(),
            "bt709".to_owned(),
            "-color_range".to_owned(),
            "tv".to_owned(),
        ]);
        args.extend(output_args);

        let mut child = Command::new(ffmpeg_exe)
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| format!("Failed to spawn ffmpeg.exe ({}): {err}", ffmpeg_exe.display()))?;

        let progress = Arc::new(Mutex::new(PipeProgress::default()));
        let stderr_lines = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_STDERR_LINES)));

        let stdout_task = child.stdout.take().map(|stdout| {
            let progress_ref = Arc::clone(&progress);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    parse_progress_line(&line, &progress_ref);
                }
            })
        });

        let stderr_task = child.stderr.take().map(|stderr| {
            let stderr_ref = Arc::clone(&stderr_lines);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(mut guard) = stderr_ref.lock() {
                        if guard.len() >= MAX_STDERR_LINES {
                            guard.pop_front();
                        }
                        guard.push_back(line);
                    }
                }
            })
        });

        let frames_written = Arc::new(AtomicU64::new(0));
        let bytes_written = Arc::new(AtomicU64::new(0));

        // Spawn audio pipe connect+writer tasks concurrently before waiting for video connect,
        // because FFmpeg probes input 0 (rawvideo) before opening input 1/2 (audio pipes).
        let mut audio_pipe_names = Vec::with_capacity(audio_servers.len());
        let mut system_audio_queue = None;
        let mut mic_audio_queue = None;
        let mut audio_writer_tasks = Vec::with_capacity(audio_servers.len());

        let mut audio_connect_rxs = Vec::with_capacity(audio_servers.len());

        for (spec, audio_pipe_name, audio_server) in audio_servers {
            let audio_queue = BoundedPipeQueue::new(spec.queue_limit);
            match spec.kind {
                AudioPipeKind::System => system_audio_queue = Some(audio_queue.clone()),
                AudioPipeKind::Mic => mic_audio_queue = Some(audio_queue.clone()),
            }
            audio_pipe_names.push(audio_pipe_name.clone());
            let dummy_frames = Arc::new(AtomicU64::new(0));
            let audio_bytes = Arc::clone(&bytes_written);
            let (conn_tx, conn_rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
            audio_connect_rxs.push(conn_rx);
            audio_writer_tasks.push(tokio::spawn(async move {
                let conn_res = tokio::time::timeout(PIPE_CONNECT_TIMEOUT, audio_server.connect())
                    .await
                    .map_err(|_| {
                        format!("Timed out waiting 5s for ffmpeg.exe to open {audio_pipe_name}")
                    })
                    .and_then(|res| {
                        res.map_err(|err| {
                            format!("Audio named pipe connect failed ({audio_pipe_name}): {err}")
                        })
                    });
                if let Err(err) = conn_res {
                    let _ = conn_tx.send(Err(err.clone()));
                    return Err(err);
                }
                let _ = conn_tx.send(Ok(()));
                run_pipe_writer_loop(audio_server, audio_queue, dummy_frames, audio_bytes).await
            }));
        }

        let connect_result = tokio::select! {
            res = tokio::time::timeout(PIPE_CONNECT_TIMEOUT, server.connect()) => {
                match res {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(err)) => Err(format!("Named pipe connect failed: {err}")),
                    Err(_) => Err("Timed out waiting 5s for ffmpeg.exe to open video pipe".to_owned()),
                }
            }
            status = child.wait() => {
                let code = status.ok().and_then(|s| s.code());
                Err(format!("ffmpeg.exe exited early during startup (exit code {code:?})"))
            }
            _ = cancel_token.cancelled() => {
                Err("Recording startup cancelled".to_owned())
            }
        };

        if let Err(err) = connect_result {
            for handle in audio_writer_tasks.drain(..) {
                handle.abort();
            }
            let _ = child.kill().await;
            if let Some(t) = stdout_task {
                let _ = t.await;
            }
            if let Some(t) = stderr_task {
                let _ = t.await;
            }
            let tail = snapshot_stderr(&stderr_lines);
            let tail_msg = if tail.is_empty() {
                String::new()
            } else {
                format!(" | stderr: {}", tail.join(" | "))
            };
            return Err(format!("{err}{tail_msg}"));
        }

        // Brief post-connect health check: FFmpeg validates output encoders (e.g. NVENC/QSV/AMF)
        // right after opening the input pipe and may exit immediately on init failure.
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(120)) => {}
            _ = cancel_token.cancelled() => {
                for handle in audio_writer_tasks.drain(..) {
                    handle.abort();
                }
                let _ = child.kill().await;
                if let Some(t) = stdout_task {
                    let _ = t.await;
                }
                if let Some(t) = stderr_task {
                    let _ = t.await;
                }
                return Err("Recording startup cancelled".to_owned());
            }
        }
        if let Ok(Some(status)) = child.try_wait() {
            for handle in audio_writer_tasks.drain(..) {
                handle.abort();
            }
            if let Some(t) = stdout_task {
                let _ = t.await;
            }
            if let Some(t) = stderr_task {
                let _ = t.await;
            }
            let tail = snapshot_stderr(&stderr_lines);
            let tail_msg = if tail.is_empty() {
                String::new()
            } else {
                format!(" | stderr: {}", tail.join(" | "))
            };
            return Err(format!(
                "ffmpeg.exe exited immediately after pipe connect (exit code {:?}){tail_msg}",
                status.code()
            ));
        }

        // Non-blocking check: if any audio pipe connect task already failed during startup,
        // abort and surface the error immediately without deadlocking FFmpeg's sequential input open.
        for mut rx in audio_connect_rxs.drain(..) {
            if let Ok(Err(err)) = rx.try_recv() {
                for handle in audio_writer_tasks.drain(..) {
                    handle.abort();
                }
                let _ = child.kill().await;
                if let Some(t) = stdout_task {
                    let _ = t.await;
                }
                if let Some(t) = stderr_task {
                    let _ = t.await;
                }
                return Err(err);
            }
        }

        let queue = BoundedPipeQueue::new(frame_queue_limit);
        let writer_queue = queue.clone();
        let writer_frames = Arc::clone(&frames_written);
        let writer_bytes = Arc::clone(&bytes_written);
        let writer_task = tokio::spawn(async move {
            run_pipe_writer_loop(server, writer_queue, writer_frames, writer_bytes).await
        });

        Ok(Self {
            pipe_name,
            audio_pipe_names,
            queue,
            system_audio_queue,
            mic_audio_queue,
            progress,
            stderr_lines,
            frames_written,
            bytes_written,
            writer_task: Some(writer_task),
            audio_writer_tasks,
            stdout_task,
            stderr_task,
            child: Some(child),
        })
    }

    /// Pipe path (`\\.\pipe\ur_video_<pid>_<seq>`).
    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    /// Active audio pipe paths (`\\.\pipe\ur_audio_{sys,mic}_<pid>_<seq>`).
    pub fn audio_pipe_names(&self) -> &[String] {
        &self.audio_pipe_names
    }

    /// Cloneable bounded drop-oldest queue handle for the video pacer thread.
    pub fn queue(&self) -> BoundedPipeQueue {
        self.queue.clone()
    }

    /// Cloneable bounded queue handle for the system loopback audio pipe, if active.
    pub fn system_audio_queue(&self) -> Option<BoundedPipeQueue> {
        self.system_audio_queue.clone()
    }

    /// Cloneable bounded queue handle for the microphone audio pipe, if active.
    pub fn mic_audio_queue(&self) -> Option<BoundedPipeQueue> {
        self.mic_audio_queue.clone()
    }

    /// Snapshot of latest FFmpeg `-progress` counters.
    pub fn progress_snapshot(&self) -> PipeProgress {
        self.progress
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Total bytes written to the named pipe.
    pub fn bytes_written(&self) -> u64 {
        self.bytes_written.load(Ordering::Relaxed)
    }

    /// Total frames dropped in the bounded queue.
    pub fn dropped_frames(&self) -> u64 {
        self.queue.dropped_frames()
    }

    /// OS process ID of the active `ffmpeg.exe` child, if still running.
    pub fn ffmpeg_pid(&self) -> Option<u32> {
        self.child.as_ref().and_then(|c| c.id())
    }

    /// Checks whether FFmpeg has exited unexpectedly while still recording.
    pub fn try_poll_exit(&mut self) -> Option<Option<i32>> {
        let child = self.child.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            _ => None,
        }
    }

    /// Closes all pipes cleanly (EOF), awaits FFmpeg exit up to 15s grace timeout, and returns report.
    pub async fn stop(&mut self) -> PipeStopReport {
        self.queue.close();
        if let Some(q) = &self.system_audio_queue {
            q.close();
        }
        if let Some(q) = &self.mic_audio_queue {
            q.close();
        }

        let mut writer_timed_out = false;
        let drain_deadline = tokio::time::Instant::now() + PIPE_WRITER_DRAIN_TIMEOUT;

        if let Some(mut handle) = self.writer_task.take() {
            match tokio::time::timeout_at(drain_deadline, &mut handle).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(err))) => {
                    tracing::warn!(pipe = %self.pipe_name, error = %err, "pipe writer loop ended with error");
                }
                Ok(Err(err)) => {
                    tracing::warn!(pipe = %self.pipe_name, error = %err, "pipe writer task panicked");
                }
                Err(_) => {
                    writer_timed_out = true;
                    tracing::warn!(
                        pipe = %self.pipe_name,
                        timeout = ?PIPE_WRITER_DRAIN_TIMEOUT,
                        "pipe writer drain timed out; aborting writer task and closing pipe server"
                    );
                    handle.abort();
                    let _ = handle.await;
                }
            }
        }

        for mut handle in self.audio_writer_tasks.drain(..) {
            match tokio::time::timeout_at(drain_deadline, &mut handle).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(err))) => {
                    tracing::warn!(error = %err, "audio pipe writer loop ended with error");
                }
                Ok(Err(err)) => {
                    tracing::warn!(error = %err, "audio pipe writer task panicked");
                }
                Err(_) => {
                    writer_timed_out = true;
                    tracing::warn!("audio pipe writer drain timed out; aborting task");
                    handle.abort();
                    let _ = handle.await;
                }
            }
        }

        let mut timed_out = writer_timed_out;
        let mut exit_code = None;
        let mut success = false;

        if let Some(mut child) = self.child.take() {
            match tokio::time::timeout(FFMPEG_STOP_GRACE_TIMEOUT, child.wait()).await {
                Ok(Ok(status)) => {
                    exit_code = status.code();
                    success = status.success();
                }
                Ok(Err(err)) => {
                    tracing::warn!(error = %err, "failed waiting for ffmpeg.exe exit");
                }
                Err(_) => {
                    timed_out = true;
                    tracing::warn!("ffmpeg.exe did not exit within 15s grace timeout; killing");
                    let _ = child.kill().await;
                    if let Ok(status) = child.wait().await {
                        exit_code = status.code();
                    }
                }
            }
        }

        if let Some(t) = self.stdout_task.take() {
            let _ = t.await;
        }
        if let Some(t) = self.stderr_task.take() {
            let _ = t.await;
        }

        PipeStopReport {
            exit_code,
            success,
            frames_written: self.frames_written.load(Ordering::Relaxed),
            bytes_written: self.bytes_written.load(Ordering::Relaxed),
            dropped_frames: self.queue.dropped_frames(),
            timed_out,
            stderr_tail: snapshot_stderr(&self.stderr_lines),
        }
    }
}

async fn run_pipe_writer_loop(
    mut server: NamedPipeServer,
    queue: BoundedPipeQueue,
    frames_written: Arc<AtomicU64>,
    bytes_written: Arc<AtomicU64>,
) -> Result<(), String> {
    while let Some(frame) = queue.pop_next().await {
        server
            .write_all(&frame)
            .await
            .map_err(|err| format!("Named pipe write_all failed: {err}"))?;
        frames_written.fetch_add(1, Ordering::Relaxed);
        bytes_written.fetch_add(frame.len() as u64, Ordering::Relaxed);
    }

    let _ = server.flush().await;
    drop(server);
    Ok(())
}

fn parse_progress_line(line: &str, progress: &Arc<Mutex<PipeProgress>>) {
    let Some((key, value)) = line.split_once('=') else {
        return;
    };
    let Ok(mut guard) = progress.lock() else {
        return;
    };
    match key.trim() {
        "out_time_us" => {
            if let Ok(v) = value.trim().parse::<u64>() {
                guard.out_time_us = v;
            }
        }
        "fps" => {
            if let Ok(v) = value.trim().parse::<f32>() {
                guard.encoded_fps = v;
            }
        }
        "total_size" => {
            if let Ok(v) = value.trim().parse::<u64>() {
                guard.total_size_bytes = v;
            }
        }
        "progress" if value.trim() == "end" => {
            guard.ended = true;
        }
        _ => {}
    }
}

fn snapshot_stderr(stderr_lines: &Arc<Mutex<VecDeque<String>>>) -> Vec<String> {
    stderr_lines
        .lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default()
}

impl Drop for NamedPipeVideoWriter {
    fn drop(&mut self) {
        self.queue.close();
        if let Some(q) = &self.system_audio_queue {
            q.close();
        }
        if let Some(q) = &self.mic_audio_queue {
            q.close();
        }
        if let Some(handle) = self.writer_task.take() {
            handle.abort();
        }
        for handle in self.audio_writer_tasks.drain(..) {
            handle.abort();
        }
        if let Some(handle) = self.stdout_task.take() {
            handle.abort();
        }
        if let Some(handle) = self.stderr_task.take() {
            handle.abort();
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.start_kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::ClientOptions;

    #[tokio::test]
    async fn stop_completes_within_timeout_when_pipe_reader_stalls() {
        let seq = NEXT_PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pipe_name = format!(r"\\.\pipe\ur_video_test_stall_{}_{}", std::process::id(), seq);

        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .access_inbound(false)
            .access_outbound(true)
            .out_buffer_size(65_536)
            .create(&pipe_name)
            .expect("create named pipe server");

        let client = ClientOptions::new()
            .read(true)
            .write(false)
            .open(&pipe_name)
            .expect("connect named pipe client");
        server.connect().await.expect("server connect");

        let queue = BoundedPipeQueue::new(4);
        let frames_written = Arc::new(AtomicU64::new(0));
        let bytes_written = Arc::new(AtomicU64::new(0));

        // Push large frames so write_all blocks once the 64 KiB kernel pipe buffer fills.
        queue.push_drop_oldest(vec![0xAA; 256 * 1024]);
        queue.push_drop_oldest(vec![0xBB; 256 * 1024]);

        let writer_task = tokio::spawn(run_pipe_writer_loop(
            server,
            queue.clone(),
            Arc::clone(&frames_written),
            Arc::clone(&bytes_written),
        ));

        // Give writer_task a moment to enter blocked write_all.
        tokio::time::sleep(Duration::from_millis(50)).await;

        let mut writer = NamedPipeVideoWriter {
            pipe_name,
            audio_pipe_names: Vec::new(),
            queue,
            system_audio_queue: None,
            mic_audio_queue: None,
            progress: Arc::new(Mutex::new(PipeProgress::default())),
            stderr_lines: Arc::new(Mutex::new(VecDeque::new())),
            frames_written,
            bytes_written,
            writer_task: Some(writer_task),
            audio_writer_tasks: Vec::new(),
            stdout_task: None,
            stderr_task: None,
            child: None,
        };

        let report = tokio::time::timeout(
            PIPE_WRITER_DRAIN_TIMEOUT + Duration::from_secs(2),
            writer.stop(),
        )
        .await
        .expect("stop() must not deadlock when pipe reader stops draining");

        assert!(report.timed_out);
        drop(client);
    }

    #[tokio::test]
    async fn concurrent_multi_pipe_creation_and_try_join_connect_succeeds() {
        let specs = build_audio_pipe_specs(AudioOutputMode::SeparateTracks, 48000, 8);
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].kind, AudioPipeKind::System);
        assert_eq!(specs[1].kind, AudioPipeKind::Mic);

        let pid = std::process::id();
        let v_name = format!(r"\\.\pipe\ur_video_test_multi_{}_{}", pid, NEXT_PIPE_SEQ.fetch_add(1, Ordering::Relaxed));
        let s_name = format!(r"\\.\pipe\{}_test_{}_{}", specs[0].kind.pipe_prefix(), pid, NEXT_PIPE_SEQ.fetch_add(1, Ordering::Relaxed));
        let m_name = format!(r"\\.\pipe\{}_test_{}_{}", specs[1].kind.pipe_prefix(), pid, NEXT_PIPE_SEQ.fetch_add(1, Ordering::Relaxed));

        let v_srv = ServerOptions::new().first_pipe_instance(true).access_inbound(false).access_outbound(true).create(&v_name).expect("v_srv");
        let s_srv = ServerOptions::new().first_pipe_instance(true).access_inbound(false).access_outbound(true).create(&s_name).expect("s_srv");
        let m_srv = ServerOptions::new().first_pipe_instance(true).access_inbound(false).access_outbound(true).create(&m_name).expect("m_srv");

        let v_cli = ClientOptions::new().read(true).write(false).open(&v_name).expect("v_cli");
        let s_cli = ClientOptions::new().read(true).write(false).open(&s_name).expect("s_cli");
        let m_cli = ClientOptions::new().read(true).write(false).open(&m_name).expect("m_cli");

        tokio::try_join!(v_srv.connect(), s_srv.connect(), m_srv.connect())
            .expect("all three pipes must connect concurrently via try_join!");

        drop((v_cli, s_cli, m_cli));
    }
}
