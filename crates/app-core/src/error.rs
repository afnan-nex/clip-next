use thiserror::Error;

/// Core domain and persistence errors for ClipNext.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("filesystem error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("item not found: {0}")]
    NotFound(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("shortcut conflict: {0}")]
    ShortcutConflict(String),
}

pub type CoreResult<T> = Result<T, CoreError>;
