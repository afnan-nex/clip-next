use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;
use tracing::info;

use crate::error::{CoreError, CoreResult};

const CURRENT_SCHEMA_VERSION: i32 = 1;

/// Thread-safe SQLite database handle with schema migration support.
#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Opens or creates a SQLite database at `db_path` and runs pending migrations.
    pub fn open(db_path: &Path) -> CoreResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.configure_and_migrate()?;
        info!(path = %db_path.display(), "SQLite database initialized");
        Ok(db)
    }

    /// Creates an isolated in-memory SQLite database for unit and integration tests.
    pub fn open_in_memory() -> CoreResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.configure_and_migrate()?;
        Ok(db)
    }

    pub fn lock(&self) -> CoreResult<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| CoreError::Validation("database mutex poisoned".to_string()))
    }

    fn configure_and_migrate(&self) -> CoreResult<()> {
        let conn = self.lock()?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;
            ",
        )?;

        let version: i32 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
        if version < CURRENT_SCHEMA_VERSION {
            Self::migrate_v1(&conn)?;
            conn.execute_batch(&format!("PRAGMA user_version = {CURRENT_SCHEMA_VERSION};"))?;
        }
        Ok(())
    }

    fn migrate_v1(conn: &Connection) -> CoreResult<()> {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS folders (
                id          TEXT PRIMARY KEY,
                name        TEXT NOT NULL UNIQUE,
                color       TEXT,
                sort_order  INTEGER NOT NULL DEFAULT 0,
                created_at  TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS clips (
                id            TEXT PRIMARY KEY,
                kind          TEXT NOT NULL,
                title         TEXT NOT NULL,
                content_text  TEXT,
                image_path    TEXT,
                image_width   INTEGER,
                image_height  INTEGER,
                language_hint TEXT,
                content_hash  TEXT NOT NULL UNIQUE,
                is_pinned     INTEGER NOT NULL DEFAULT 0,
                folder_id     TEXT REFERENCES folders(id) ON DELETE SET NULL,
                shortcut      TEXT UNIQUE,
                use_count     INTEGER NOT NULL DEFAULT 0,
                created_at    TEXT NOT NULL,
                updated_at    TEXT NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_clips_updated_at ON clips(updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_clips_is_pinned ON clips(is_pinned DESC, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_clips_folder_id ON clips(folder_id);
            CREATE INDEX IF NOT EXISTS idx_clips_kind ON clips(kind);
            CREATE INDEX IF NOT EXISTS idx_clips_shortcut ON clips(shortcut);
            ",
        )?;
        Ok(())
    }
}
