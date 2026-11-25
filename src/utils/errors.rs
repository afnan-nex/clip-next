use std::path::PathBuf;

/// Errors originating from portable/AppData path resolution, config persistence,
/// output directory writability probes, or disk space validation.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("failed to resolve executable directory")]
    ExeDirUnavailable,

    #[error("failed to resolve %LOCALAPPDATA% directory")]
    LocalAppDataUnavailable,

    #[error("bundled ffmpeg.exe not found at expected path: {expected}")]
    FfmpegNotFound { expected: PathBuf },

    #[error("bundled ffprobe.exe not found at expected path: {expected}")]
    FfprobeNotFound { expected: PathBuf },

    #[error("invalid path '{path}': {reason}")]
    InvalidPath { path: PathBuf, reason: String },

    #[error("directory '{path}' is not writable: {source}")]
    DirectoryNotWritable {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(
        "insufficient disk space at '{path}': {available_bytes} bytes available, {required_bytes} bytes required"
    )]
    InsufficientDiskSpace {
        path: PathBuf,
        available_bytes: u64,
        required_bytes: u64,
    },

    #[error("failed to write configuration file '{path}': {source}")]
    ConfigWriteFailed {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("storage I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Errors originating from bundled FFmpeg/FFprobe discovery and 1-frame probing.
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error("required binary '{name}' missing at expected path: {expected}")]
    BinaryMissing { name: String, expected: PathBuf },

    #[error("failed to spawn '{binary}': {source}")]
    SpawnFailed {
        binary: String,
        #[source]
        source: std::io::Error,
    },

    #[error("'{binary}' timed out while probing encoder '{encoder}'")]
    Timeout { binary: String, encoder: String },

    #[error("'{binary}' exited with code {code:?}: {stderr}")]
    NonZeroExit {
        binary: String,
        code: Option<i32>,
        stderr: String,
    },
}

/// Top-level application error unifying storage, discovery, COM, and orchestration failures.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("storage error: {0}")]
    Storage(#[from] StorageError),

    #[error("discovery error: {0}")]
    Discovery(#[from] DiscoveryError),

    #[error("Windows COM/WinRT error: {0}")]
    Com(#[from] windows::core::Error),

    #[error(transparent)]
    Other(#[from] anyhow::Error),
}
