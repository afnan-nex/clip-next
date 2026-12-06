use std::path::{Path, PathBuf};

use chrono::Utc;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::db::Database;
use crate::error::{CoreError, CoreResult};
use crate::models::{AppStats, ClipItem, ClipKind, Folder, SearchQuery};
use crate::repositories::{ClipRepository, FolderRepository};
use crate::services::classifier::classify_text;

/// High-level application service for ClipNext clipboard management.
#[derive(Clone)]
pub struct ClipboardService {
    clips: ClipRepository,
    folders: FolderRepository,
    images_dir: PathBuf,
}

impl ClipboardService {
    pub fn new(db: Database, images_dir: PathBuf) -> CoreResult<Self> {
        std::fs::create_dir_all(&images_dir)?;
        Ok(Self {
            clips: ClipRepository::new(db.clone()),
            folders: FolderRepository::new(db),
            images_dir,
        })
    }

    pub fn images_dir(&self) -> &Path {
        &self.images_dir
    }

    /// Resolves a stored relative image filename safely inside `images_dir`.
    pub fn resolve_image_path(&self, relative_name: &str) -> CoreResult<PathBuf> {
        let candidate = Path::new(relative_name);
        if candidate.is_absolute()
            || candidate
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(CoreError::Validation("invalid image path".to_string()));
        }
        Ok(self.images_dir.join(candidate))
    }

    /// Captures and classifies a copied text string, deduplicating by content hash.
    pub fn capture_text(&self, text: &str) -> CoreResult<Option<ClipItem>> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        let hash = sha256_hex(format!("text:{text}").as_bytes());
        let classification = classify_text(text);
        let now = Utc::now();

        let item = ClipItem {
            id: Uuid::new_v4().to_string(),
            kind: classification.kind,
            title: classification.title,
            content_text: Some(text.to_string()),
            image_path: None,
            image_width: None,
            image_height: None,
            language_hint: classification.language_hint,
            content_hash: hash,
            is_pinned: false,
            folder_id: None,
            shortcut: None,
            use_count: 0,
            created_at: now,
            updated_at: now,
        };

        let saved = self.clips.upsert_by_hash(&item)?;
        Ok(Some(saved))
    }

    /// Captures a copied PNG image, persists it to `images_dir`, and records it in SQLite.
    pub fn capture_image_png(
        &self,
        png_bytes: &[u8],
        width: u32,
        height: u32,
    ) -> CoreResult<ClipItem> {
        if png_bytes.is_empty() {
            return Err(CoreError::Validation(
                "image payload cannot be empty".to_string(),
            ));
        }
        let hash = sha256_hex(png_bytes);
        let filename = format!("{hash}.png");
        let full_path = self.resolve_image_path(&filename)?;
        if !full_path.exists() {
            std::fs::write(&full_path, png_bytes)?;
        }

        let now = Utc::now();
        let item = ClipItem {
            id: Uuid::new_v4().to_string(),
            kind: ClipKind::Image,
            title: format!("Image ({width}×{height})"),
            content_text: None,
            image_path: Some(filename),
            image_width: Some(width),
            image_height: Some(height),
            language_hint: None,
            content_hash: hash,
            is_pinned: false,
            folder_id: None,
            shortcut: None,
            use_count: 0,
            created_at: now,
            updated_at: now,
        };

        self.clips.upsert_by_hash(&item)
    }

    pub fn search(&self, query: &SearchQuery) -> CoreResult<Vec<ClipItem>> {
        self.clips.search(query)
    }

    pub fn get_clip(&self, id: &str) -> CoreResult<ClipItem> {
        self.clips.find_by_id(id)
    }

    pub fn find_by_shortcut(&self, shortcut: &str) -> CoreResult<Option<ClipItem>> {
        self.clips.find_by_shortcut(shortcut)
    }

    pub fn list_shortcut_clips(&self) -> CoreResult<Vec<ClipItem>> {
        self.clips.list_with_shortcuts()
    }

    pub fn toggle_pin(&self, id: &str) -> CoreResult<ClipItem> {
        let current = self.clips.find_by_id(id)?;
        self.clips.set_pinned(id, !current.is_pinned)
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> CoreResult<ClipItem> {
        self.clips.set_pinned(id, pinned)
    }

    pub fn move_to_folder(&self, id: &str, folder_id: Option<&str>) -> CoreResult<ClipItem> {
        self.clips.move_to_folder(id, folder_id)
    }

    pub fn assign_shortcut(&self, id: &str, shortcut: Option<&str>) -> CoreResult<ClipItem> {
        self.clips.set_shortcut(id, shortcut)
    }

    pub fn mark_used(&self, id: &str) -> CoreResult<ClipItem> {
        self.clips.increment_use_count(id)
    }

    pub fn delete_clip(&self, id: &str) -> CoreResult<()> {
        if let Some(rel) = self.clips.delete(id)? {
            if let Ok(path) = self.resolve_image_path(&rel) {
                let _ = std::fs::remove_file(path);
            }
        }
        Ok(())
    }

    pub fn clear_unpinned(&self) -> CoreResult<usize> {
        let removed_images = self.clips.clear_unpinned()?;
        let count = removed_images.len();
        for rel in removed_images {
            if let Ok(path) = self.resolve_image_path(&rel) {
                let _ = std::fs::remove_file(path);
            }
        }
        Ok(count)
    }

    pub fn create_folder(&self, name: &str, color: Option<&str>) -> CoreResult<Folder> {
        self.folders.create(name, color)
    }

    pub fn rename_folder(&self, id: &str, name: &str) -> CoreResult<Folder> {
        self.folders.rename(id, name)
    }

    pub fn delete_folder(&self, id: &str) -> CoreResult<()> {
        self.folders.delete(id)
    }

    pub fn list_folders(&self) -> CoreResult<Vec<Folder>> {
        self.folders.list_with_counts()
    }

    pub fn stats(&self) -> CoreResult<AppStats> {
        self.clips.stats()
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
