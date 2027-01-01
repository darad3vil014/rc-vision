use rc_vision_core::{RcError, RcResult};
use std::path::{Path, PathBuf};

/// XDG-compliant filesystem paths isolated for future cross-platform ports.
#[derive(Debug, Clone)]
pub struct PlatformPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub recordings_dir: PathBuf,
    pub snapshots_dir: PathBuf,
    pub database_path: PathBuf,
    pub fallback_vault_path: PathBuf,
    pub fallback_key_path: PathBuf,
}

impl PlatformPaths {
    /// Resolve paths using XDG Base Directories (Linux) / platform conventions.
    pub fn discover() -> RcResult<Self> {
        let project = directories::ProjectDirs::from("org", "rcvision", "rc-vision")
            .ok_or_else(|| RcError::Storage("unable to resolve XDG project directories".into()))?;
        let user_dirs = directories::UserDirs::new();

        let config_dir = project.config_dir().to_path_buf();
        let data_dir = project.data_local_dir().to_path_buf();
        let cache_dir = project.cache_dir().to_path_buf();

        let recordings_dir = user_dirs
            .as_ref()
            .and_then(|u| u.video_dir().map(Path::to_path_buf))
            .unwrap_or_else(|| data_dir.join("recordings"))
            .join("RC-Vision");

        let snapshots_dir = user_dirs
            .as_ref()
            .and_then(|u| u.picture_dir().map(Path::to_path_buf))
            .unwrap_or_else(|| data_dir.join("snapshots"))
            .join("RC-Vision");

        let database_path = data_dir.join("rc-vision.db");
        let fallback_vault_path = data_dir.join("credentials.vault.enc");
        let fallback_key_path = data_dir.join(".vault.key");

        Ok(Self {
            config_dir,
            data_dir,
            cache_dir,
            recordings_dir,
            snapshots_dir,
            database_path,
            fallback_vault_path,
            fallback_key_path,
        })
    }

    /// Build paths rooted in a temporary or custom base directory (useful for tests).
    pub fn from_base_dir(base: &Path) -> Self {
        let config_dir = base.join("config");
        let data_dir = base.join("data");
        let cache_dir = base.join("cache");
        let recordings_dir = base.join("recordings");
        let snapshots_dir = base.join("snapshots");
        let database_path = data_dir.join("rc-vision.db");
        let fallback_vault_path = data_dir.join("credentials.vault.enc");
        let fallback_key_path = data_dir.join(".vault.key");

        Self {
            config_dir,
            data_dir,
            cache_dir,
            recordings_dir,
            snapshots_dir,
            database_path,
            fallback_vault_path,
            fallback_key_path,
        }
    }

    pub fn ensure_dirs(&self) -> RcResult<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.cache_dir,
            &self.recordings_dir,
            &self.snapshots_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}
