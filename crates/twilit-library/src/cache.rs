//! Deterministic content-addressed BLAKE3 key and path helpers for artwork caching.

use std::path::{Path, PathBuf};

/// Computes a lowercase hex BLAKE3 digest for raw bytes (e.g., cover artwork or canonical IDs).
#[must_use]
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// Derives a sharded content-addressed file path under `artwork_cache_dir`.
#[must_use]
pub fn artwork_cache_path(artwork_cache_dir: &Path, hash: &str, ext: &str) -> PathBuf {
    let prefix = hash.get(..2).unwrap_or("00");
    let clean_ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let final_ext = if clean_ext.is_empty() {
        "bin"
    } else {
        clean_ext.as_str()
    };
    artwork_cache_dir
        .join(prefix)
        .join(format!("{hash}.{final_ext}"))
}
