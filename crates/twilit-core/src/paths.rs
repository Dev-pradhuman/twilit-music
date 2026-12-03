//! Cross-platform OS path resolution via `directories`.

use crate::CoreError;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// Canonical platform-native application directory layout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppPaths {
    /// Configuration directory (XDG config on Linux, AppData\Roaming on Windows).
    pub config_dir: PathBuf,
    /// Persistent application data directory (XDG data on Linux, AppData\Local on Windows).
    pub data_dir: PathBuf,
    /// Cache directory (XDG cache on Linux, AppData\Local\cache on Windows).
    pub cache_dir: PathBuf,
    /// Structured log directory.
    pub log_dir: PathBuf,
    /// SQLite library database path.
    pub db_path: PathBuf,
    /// Content-addressed BLAKE3 artwork cache directory.
    pub artwork_cache_dir: PathBuf,
}

impl AppPaths {
    /// Resolves OS-appropriate directories for `twilit-music` without hardcoded platform paths.
    pub fn resolve() -> Result<Self, CoreError> {
        let proj_dirs =
            ProjectDirs::from("io.github", "twilitmusic", "twilit-music").ok_or_else(|| {
                CoreError::PathResolution("unable to determine user home/app directories".into())
            })?;

        let config_dir = proj_dirs.config_dir().to_path_buf();
        let data_dir = proj_dirs.data_local_dir().to_path_buf();
        let cache_dir = proj_dirs.cache_dir().to_path_buf();
        let log_dir = data_dir.join("logs");
        let db_path = data_dir.join("library.db");
        let artwork_cache_dir = cache_dir.join("artwork");

        Ok(Self {
            config_dir,
            data_dir,
            cache_dir,
            log_dir,
            db_path,
            artwork_cache_dir,
        })
    }

    /// Constructs deterministic paths rooted under `base_dir` (for CLI overrides and tests).
    #[must_use]
    pub fn from_base_dir(base_dir: &Path) -> Self {
        let config_dir = base_dir.join("config");
        let data_dir = base_dir.join("data");
        let cache_dir = base_dir.join("cache");
        let log_dir = data_dir.join("logs");
        let db_path = data_dir.join("library.db");
        let artwork_cache_dir = cache_dir.join("artwork");

        Self {
            config_dir,
            data_dir,
            cache_dir,
            log_dir,
            db_path,
            artwork_cache_dir,
        }
    }

    /// Derives the bounded HTTP stream cache directory (`<cache_dir>/streams`).
    #[must_use]
    pub fn stream_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("streams")
    }

    /// Creates all required application directories on disk idempotently.
    pub fn ensure_dirs(&self) -> Result<(), CoreError> {
        let streams = self.stream_cache_dir();
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.cache_dir,
            &self.log_dir,
            &self.artwork_cache_dir,
            &streams,
        ] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}
