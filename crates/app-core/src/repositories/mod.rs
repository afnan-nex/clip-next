use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, Row};
use uuid::Uuid;

use crate::db::Database;
use crate::error::{CoreError, CoreResult};
use crate::models::{AppStats, ClipItem, ClipKind, Folder, SearchQuery};

/// Persistence operations for clipboard items.
#[derive(Clone)]
pub struct ClipRepository {
    db: Database,
}

impl ClipRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Inserts a new clip or bumps `updated_at` if a clip with the same `content_hash` already exists.
    pub fn upsert_by_hash(&self, item: &ClipItem) -> CoreResult<ClipItem> {
        let conn = self.db.lock()?;
        let existing_id: Option<String> = conn
            .query_row(
                "SELECT id FROM clips WHERE content_hash = ?1",
                params![item.content_hash],
                |row| row.get(0),
            )
            .optional()?;

        if let Some(id) = existing_id {
            let now = Utc::now().to_rfc3339();
            conn.execute(
                "UPDATE clips SET updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            drop(conn);
            return self.find_by_id(&id);
        }

        conn.execute(
            "INSERT INTO clips (
                id, kind, title, content_text, image_path, image_width, image_height,
                language_hint, content_hash, is_pinned, folder_id, shortcut,
                use_count, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                item.id,
                item.kind.as_str(),
                item.title,
                item.content_text,
                item.image_path,
                item.image_width,
                item.image_height,
                item.language_hint,
                item.content_hash,
                item.is_pinned as i32,
                item.folder_id,
                item.shortcut,
                item.use_count as i64,
                item.created_at.to_rfc3339(),
                item.updated_at.to_rfc3339(),
            ],
        )?;
        drop(conn);
        self.find_by_id(&item.id)
    }

    pub fn find_by_id(&self, id: &str) -> CoreResult<ClipItem> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT id, kind, title, content_text, image_path, image_width, image_height,
                    language_hint, content_hash, is_pinned, folder_id, shortcut,
                    use_count, created_at, updated_at
             FROM clips WHERE id = ?1",
            params![id],
            Self::map_row,
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("clip {id}")))
    }

    pub fn find_by_shortcut(&self, shortcut: &str) -> CoreResult<Option<ClipItem>> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT id, kind, title, content_text, image_path, image_width, image_height,
                    language_hint, content_hash, is_pinned, folder_id, shortcut,
                    use_count, created_at, updated_at
             FROM clips WHERE shortcut = ?1",
            params![shortcut],
            Self::map_row,
        )
        .optional()
        .map_err(CoreError::from)
    }

    pub fn list_with_shortcuts(&self) -> CoreResult<Vec<ClipItem>> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, kind, title, content_text, image_path, image_width, image_height,
                    language_hint, content_hash, is_pinned, folder_id, shortcut,
                    use_count, created_at, updated_at
             FROM clips
             WHERE shortcut IS NOT NULL AND shortcut != ''
             ORDER BY is_pinned DESC, updated_at DESC",
        )?;
        let rows = stmt.query_map([], Self::map_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub fn search(&self, query: &SearchQuery) -> CoreResult<Vec<ClipItem>> {
        let conn = self.db.lock()?;
        let mut sql = String::from(
            "SELECT id, kind, title, content_text, image_path, image_width, image_height,
                    language_hint, content_hash, is_pinned, folder_id, shortcut,
                    use_count, created_at, updated_at
             FROM clips WHERE 1=1",
        );
        let mut owned_params: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(ref text) = query.text {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                let pattern = format!("%{trimmed}%");
                let idx1 = owned_params.len() + 1;
                let idx2 = owned_params.len() + 2;
                let idx3 = owned_params.len() + 3;
                sql.push_str(&format!(
                    " AND (title LIKE ?{idx1} OR content_text LIKE ?{idx2} OR language_hint LIKE ?{idx3})"
                ));
                owned_params.push(pattern.clone().into());
                owned_params.push(pattern.clone().into());
                owned_params.push(pattern.into());
            }
        }

        if let Some(kind) = query.kind {
            let idx = owned_params.len() + 1;
            sql.push_str(&format!(" AND kind = ?{idx}"));
            owned_params.push(kind.as_str().to_string().into());
        }

        if let Some(ref folder_id) = query.folder_id {
            let idx = owned_params.len() + 1;
            sql.push_str(&format!(" AND folder_id = ?{idx}"));
            owned_params.push(folder_id.clone().into());
        }

        if query.pinned_only {
            sql.push_str(" AND is_pinned = 1");
        }

        let limit = query.limit.unwrap_or(250).min(1000) as i64;
        let limit_idx = owned_params.len() + 1;
        sql.push_str(&format!(
            " ORDER BY is_pinned DESC, updated_at DESC LIMIT ?{limit_idx}"
        ));
        owned_params.push(limit.into());

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(owned_params), Self::map_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> CoreResult<ClipItem> {
        let conn = self.db.lock()?;
        let changed = conn.execute(
            "UPDATE clips SET is_pinned = ?1, updated_at = ?2 WHERE id = ?3",
            params![pinned as i32, Utc::now().to_rfc3339(), id],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("clip {id}")));
        }
        drop(conn);
        self.find_by_id(id)
    }

    pub fn move_to_folder(&self, id: &str, folder_id: Option<&str>) -> CoreResult<ClipItem> {
        let conn = self.db.lock()?;
        let changed = conn.execute(
            "UPDATE clips SET folder_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![folder_id, Utc::now().to_rfc3339(), id],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("clip {id}")));
        }
        drop(conn);
        self.find_by_id(id)
    }

    pub fn set_shortcut(&self, id: &str, shortcut: Option<&str>) -> CoreResult<ClipItem> {
        let normalized = shortcut
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        let conn = self.db.lock()?;
        if let Some(ref sc) = normalized {
            let conflict: Option<String> = conn
                .query_row(
                    "SELECT id FROM clips WHERE shortcut = ?1 AND id != ?2",
                    params![sc, id],
                    |row| row.get(0),
                )
                .optional()?;
            if conflict.is_some() {
                return Err(CoreError::ShortcutConflict(format!(
                    "shortcut '{sc}' is already assigned to another clip"
                )));
            }
        }

        let changed = conn.execute(
            "UPDATE clips SET shortcut = ?1, updated_at = ?2 WHERE id = ?3",
            params![normalized, Utc::now().to_rfc3339(), id],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("clip {id}")));
        }
        drop(conn);
        self.find_by_id(id)
    }

    pub fn increment_use_count(&self, id: &str) -> CoreResult<ClipItem> {
        let conn = self.db.lock()?;
        let changed = conn.execute(
            "UPDATE clips SET use_count = use_count + 1, updated_at = ?1 WHERE id = ?2",
            params![Utc::now().to_rfc3339(), id],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("clip {id}")));
        }
        drop(conn);
        self.find_by_id(id)
    }

    pub fn delete(&self, id: &str) -> CoreResult<Option<String>> {
        let conn = self.db.lock()?;
        let image_path: Option<String> = conn
            .query_row(
                "SELECT image_path FROM clips WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();

        let changed = conn.execute("DELETE FROM clips WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("clip {id}")));
        }
        Ok(image_path)
    }

    /// Deletes all unpinned clips and returns any associated image filenames for cleanup.
    pub fn clear_unpinned(&self) -> CoreResult<Vec<String>> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT image_path FROM clips WHERE is_pinned = 0 AND image_path IS NOT NULL",
        )?;
        let image_paths = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        conn.execute("DELETE FROM clips WHERE is_pinned = 0", [])?;
        Ok(image_paths)
    }

    pub fn stats(&self) -> CoreResult<AppStats> {
        let conn = self.db.lock()?;
        let total_clips: i64 =
            conn.query_row("SELECT COUNT(*) FROM clips", [], |row| row.get(0))?;
        let pinned_clips: i64 = conn.query_row(
            "SELECT COUNT(*) FROM clips WHERE is_pinned = 1",
            [],
            |row| row.get(0),
        )?;
        let folder_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM folders", [], |row| row.get(0))?;
        Ok(AppStats {
            total_clips: total_clips.max(0) as u64,
            pinned_clips: pinned_clips.max(0) as u64,
            folder_count: folder_count.max(0) as u64,
        })
    }

    fn map_row(row: &Row<'_>) -> rusqlite::Result<ClipItem> {
        let kind_str: String = row.get(1)?;
        let is_pinned_int: i32 = row.get(9)?;
        let use_count_int: i64 = row.get(12)?;
        let created_str: String = row.get(13)?;
        let updated_str: String = row.get(14)?;

        let created_at = DateTime::parse_from_rfc3339(&created_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());
        let updated_at = DateTime::parse_from_rfc3339(&updated_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now());

        Ok(ClipItem {
            id: row.get(0)?,
            kind: ClipKind::from_db_str(&kind_str),
            title: row.get(2)?,
            content_text: row.get(3)?,
            image_path: row.get(4)?,
            image_width: row.get(5)?,
            image_height: row.get(6)?,
            language_hint: row.get(7)?,
            content_hash: row.get(8)?,
            is_pinned: is_pinned_int != 0,
            folder_id: row.get(10)?,
            shortcut: row.get(11)?,
            use_count: use_count_int.max(0) as u64,
            created_at,
            updated_at,
        })
    }
}

/// Persistence operations for clip folders.
#[derive(Clone)]
pub struct FolderRepository {
    db: Database,
}

impl FolderRepository {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn create(&self, name: &str, color: Option<&str>) -> CoreResult<Folder> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Validation(
                "folder name cannot be empty".to_string(),
            ));
        }
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let conn = self.db.lock()?;
        let max_order: i32 = conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), -1) FROM folders",
                [],
                |row| row.get(0),
            )
            .unwrap_or(-1);

        conn.execute(
            "INSERT INTO folders (id, name, color, sort_order, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, trimmed, color, max_order + 1, now.to_rfc3339()],
        )?;

        Ok(Folder {
            id,
            name: trimmed.to_string(),
            color: color.map(ToOwned::to_owned),
            sort_order: max_order + 1,
            clip_count: 0,
            created_at: now,
        })
    }

    pub fn rename(&self, id: &str, name: &str) -> CoreResult<Folder> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Validation(
                "folder name cannot be empty".to_string(),
            ));
        }
        let conn = self.db.lock()?;
        let changed = conn.execute(
            "UPDATE folders SET name = ?1 WHERE id = ?2",
            params![trimmed, id],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("folder {id}")));
        }
        drop(conn);
        self.list_with_counts()?
            .into_iter()
            .find(|f| f.id == id)
            .ok_or_else(|| CoreError::NotFound(format!("folder {id}")))
    }

    pub fn delete(&self, id: &str) -> CoreResult<()> {
        let conn = self.db.lock()?;
        let changed = conn.execute("DELETE FROM folders WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(CoreError::NotFound(format!("folder {id}")));
        }
        Ok(())
    }

    pub fn list_with_counts(&self) -> CoreResult<Vec<Folder>> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT f.id, f.name, f.color, f.sort_order, f.created_at, COUNT(c.id)
             FROM folders f
             LEFT JOIN clips c ON c.folder_id = f.id
             GROUP BY f.id
             ORDER BY f.sort_order ASC, f.name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let created_str: String = row.get(4)?;
            let count_int: i64 = row.get(5)?;
            let created_at = DateTime::parse_from_rfc3339(&created_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            Ok(Folder {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                sort_order: row.get(3)?,
                clip_count: count_int.max(0) as u64,
                created_at,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(CoreError::from)
    }
}
