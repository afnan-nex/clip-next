use thiserror::Error;

/// Errors raised by OS-level platform integrations.
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("clipboard unavailable: {0}")]
    Clipboard(String),

    #[error("image encoding error: {0}")]
    Image(String),

    #[error("paths unavailable for current OS")]
    PathsUnavailable,

    #[error("paste simulation failed: {0}")]
    PasteFailed(String),
}

pub type PlatformResult<T> = Result<T, PlatformError>;

/// Snapshot of the current system clipboard contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardSnapshot {
    Text(String),
    Image {
        png_bytes: Vec<u8>,
        width: u32,
        height: u32,
    },
    Empty,
}

/// Cross-platform abstraction over system clipboard read/write.
pub trait ClipboardProvider: Send + Sync {
    fn read_snapshot(&self) -> PlatformResult<ClipboardSnapshot>;
    fn write_text(&self, text: &str) -> PlatformResult<()>;
    fn write_png(&self, png_bytes: &[u8]) -> PlatformResult<()>;
}

/// Outcome of attempting to simulate a native paste keystroke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteSimulationOutcome {
    Simulated,
    Unavailable(String),
}

/// Cross-platform abstraction for simulating Ctrl+V / Cmd+V into the active window.
pub trait PasteSimulator: Send + Sync {
    fn simulate_paste(&self) -> PlatformResult<PasteSimulationOutcome>;
}
