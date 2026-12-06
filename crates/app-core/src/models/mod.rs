use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Classification of a saved clipboard item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../ui-web/src/bindings/")]
pub enum ClipKind {
    Text,
    Url,
    Code,
    Image,
}

impl ClipKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ClipKind::Text => "text",
            ClipKind::Url => "url",
            ClipKind::Code => "code",
            ClipKind::Image => "image",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "url" => ClipKind::Url,
            "code" => ClipKind::Code,
            "image" => ClipKind::Image,
            _ => ClipKind::Text,
        }
    }
}

/// A persisted clipboard entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../ui-web/src/bindings/")]
pub struct ClipItem {
    pub id: String,
    pub kind: ClipKind,
    pub title: String,
    pub content_text: Option<String>,
    /// Relative filename inside the application's images directory.
    pub image_path: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub language_hint: Option<String>,
    pub content_hash: String,
    pub is_pinned: bool,
    pub folder_id: Option<String>,
    /// Optional shortcut string (e.g. "Ctrl+Alt+1") bound to paste this snippet.
    pub shortcut: Option<String>,
    #[ts(type = "number")]
    pub use_count: u64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A user-defined folder for organizing clips.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../ui-web/src/bindings/")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub sort_order: i32,
    #[ts(type = "number")]
    pub clip_count: u64,
    pub created_at: DateTime<Utc>,
}

/// Filter parameters for searching clipboard history.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../ui-web/src/bindings/")]
pub struct SearchQuery {
    pub text: Option<String>,
    pub kind: Option<ClipKind>,
    pub folder_id: Option<String>,
    pub pinned_only: bool,
    pub limit: Option<u32>,
}

/// Summary statistics for the UI sidebar/footer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../ui-web/src/bindings/")]
pub struct AppStats {
    #[ts(type = "number")]
    pub total_clips: u64,
    #[ts(type = "number")]
    pub pinned_clips: u64,
    #[ts(type = "number")]
    pub folder_count: u64,
}

/// Result returned after triggering a snippet paste action.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../ui-web/src/bindings/")]
pub struct PasteOutcome {
    pub clip_id: String,
    pub copied_to_clipboard: bool,
    pub simulated_paste: bool,
    pub note: Option<String>,
}
