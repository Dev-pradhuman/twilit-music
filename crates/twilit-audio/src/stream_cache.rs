//! Bounded disk cache for streamed remote audio assets with deterministic BLAKE3 keys and LRU eviction.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default maximum HTTP stream cache size on disk (512 MiB).
pub const DEFAULT_MAX_STREAM_CACHE_BYTES: u64 = 512 * 1024 * 1024;
static PART_SEQ: AtomicU64 = AtomicU64::new(0);

/// Disk-backed LRU stream cache under `<cache_dir>/streams/`.
#[derive(Debug, Clone)]
pub struct StreamCache {
    dir: PathBuf,
    max_bytes: u64,
}

impl StreamCache {
    /// Creates a bounded `StreamCache` rooted at `dir`.
    #[must_use]
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        Self { dir, max_bytes }
    }

    /// Returns a standalone default stream cache under the OS temp directory when no explicit path is supplied.
    #[must_use]
    pub fn default_ephemeral() -> Self {
        Self {
            dir: std::env::temp_dir().join("twilit-music-stream-cache"),
            max_bytes: DEFAULT_MAX_STREAM_CACHE_BYTES,
        }
    }

    /// Cache root directory.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Maximum byte budget retained across completed `.cache` entries.
    #[must_use]
    pub const fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    /// Computes a deterministic 64-character lowercase BLAKE3 hex key for `(provider_id, external_id)`.
    #[must_use]
    pub fn key_for_track(provider_id: &str, external_id: &str) -> String {
        blake3::hash(format!("stream:{provider_id}:{external_id}").as_bytes())
            .to_hex()
            .to_string()
    }

    /// Returns a completed `.cache` path if present on disk and refreshes its LRU timestamp.
    #[must_use]
    pub fn get_cached(&self, key: &str) -> Option<PathBuf> {
        if !is_valid_hex_key(key) {
            return None;
        }
        let path = self.dir.join(format!("{key}.cache"));
        if !path.is_file() {
            return None;
        }
        if let Ok(file) = File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(path)
    }

    /// Allocates a unique staging `.part` file path inside the cache directory.
    pub fn allocate_part_path(&self, key: &str) -> std::io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
        Ok(self
            .dir
            .join(format!(".{key}.{}.{seq}.part", std::process::id())))
    }

    /// Atomically promotes a finished `.part` file to `<key>.cache` and enforces LRU eviction.
    pub fn commit_part(&self, part_path: &Path, key: &str) -> std::io::Result<PathBuf> {
        if !is_valid_hex_key(key) {
            let _ = fs::remove_file(part_path);
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid stream cache key",
            ));
        }

        let target = self.dir.join(format!("{key}.cache"));
        if fs::rename(part_path, &target).is_err() {
            let _ = fs::remove_file(part_path);
        } else if let Ok(file) = File::options().write(true).open(&target) {
            let _ = file.set_modified(SystemTime::now());
        }

        self.evict_lru()?;
        Ok(target)
    }

    /// Evicts oldest completed `.cache` entries until total stored size is within `max_bytes`.
    pub fn evict_lru(&self) -> std::io::Result<usize> {
        if !self.dir.is_dir() {
            return Ok(0);
        }

        let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes = 0_u64;

        for entry in fs::read_dir(&self.dir)?.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("cache") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let len = meta.len();
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(len);
            entries.push((path, len, modified));
        }

        if total_bytes <= self.max_bytes {
            return Ok(0);
        }

        entries.sort_by_key(|(_, _, modified)| *modified);
        let mut removed = 0_usize;

        for (path, len, _) in entries {
            if total_bytes <= self.max_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
                removed += 1;
            }
        }

        Ok(removed)
    }
}

fn is_valid_hex_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}
