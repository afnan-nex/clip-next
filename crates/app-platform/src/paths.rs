use std::path::PathBuf;

use directories::ProjectDirs;

use crate::traits::{PlatformError, PlatformResult};

/// OS-appropriate storage paths for ClipNext (Windows AppData, Linux XDG, macOS Application Support).
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub db_path: PathBuf,
    pub images_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> PlatformResult<Self> {
        let dirs = ProjectDirs::from("io", "artcraft", "ClipNext")
            .ok_or(PlatformError::PathsUnavailable)?;
        let data_dir = dirs.data_local_dir().to_path_buf();
        let config_dir = dirs.config_dir().to_path_buf();
        let db_path = data_dir.join("clipnext.db");
        let images_dir = data_dir.join("images");

        Ok(Self {
            data_dir,
            config_dir,
            db_path,
            images_dir,
        })
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.config_dir)?;
        std::fs::create_dir_all(&self.images_dir)?;
        Ok(())
    }
}
