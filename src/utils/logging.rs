use std::path::Path;

use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;

/// Builds a daily rolling non-blocking file writer targeting `logs_dir/universal-recorder.YYYY-MM-DD.log`.
pub fn build_non_blocking_writer(logs_dir: &Path) -> anyhow::Result<(NonBlocking, WorkerGuard)> {
    std::fs::create_dir_all(logs_dir)?;
    let file_appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("universal-recorder")
        .filename_suffix("log")
        .build(logs_dir)?;
    Ok(tracing_appender::non_blocking(file_appender))
}

/// Initializes the global `tracing` subscriber writing daily rolling logs into `logs_dir`.
///
/// The returned `WorkerGuard` must be kept alive for the lifetime of `main()` so queued log
/// records flush on shutdown. Tolerates an already-registered global subscriber in tests.
pub fn init_logging(logs_dir: &Path) -> anyhow::Result<WorkerGuard> {
    let (non_blocking, guard) = build_non_blocking_writer(logs_dir)?;

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn,naga=warn,eframe=info")
    });

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(non_blocking)
        .with_ansi(false)
        .try_init();

    Ok(guard)
}

/// Installs a panic hook that logs panic location and payload via `tracing::error!`.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "<unknown>".to_string());

        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "<non-string panic payload>".to_string()
        };

        tracing::error!(target: "universal_recorder::panic", location = %location, payload = %payload, "unhandled panic");
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daily_non_blocking_logger_creates_and_flushes_log_file() {
        let temp_dir = tempfile::tempdir().expect("create temp logs dir");
        let (writer, guard) =
            build_non_blocking_writer(temp_dir.path()).expect("build non-blocking writer");

        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(EnvFilter::new("info"))
            .with_writer(writer)
            .with_ansi(false)
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("phase1_logging_smoke_test");
        });

        drop(guard);

        let log_files: Vec<_> = std::fs::read_dir(temp_dir.path())
            .expect("read logs dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("log"))
            .collect();

        assert_eq!(log_files.len(), 1, "expected exactly one .log file");
        let contents = std::fs::read_to_string(&log_files[0]).expect("read log file");
        assert!(
            contents.contains("phase1_logging_smoke_test"),
            "expected flushed log line in {:?}",
            log_files[0]
        );
    }
}
