//! Content-addressed BLAKE3 artwork thumbnail cache (`<= 256x256` WebP).

use crate::LibraryError;
use crate::cache::blake3_hex;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_THUMBNAIL_DIM: u32 = 256;
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Decodes, downscales (max `256x256` preserving aspect ratio), and atomically writes
/// `<artwork_cache_dir>/<blake3>.webp`, skipping re-encoding if the target already exists.
///
/// Returns the 64-character lowercase BLAKE3 hex hash.
pub fn cache_artwork_thumbnail(
    artwork_cache_dir: &Path,
    raw_bytes: &[u8],
) -> Result<String, LibraryError> {
    if raw_bytes.is_empty() {
        return Err(LibraryError::Artwork(
            "cover artwork payload is empty".to_owned(),
        ));
    }

    let hash = blake3_hex(raw_bytes);
    let dest = artwork_cache_dir.join(format!("{hash}.webp"));
    if dest.is_file() {
        return Ok(hash);
    }

    fs::create_dir_all(artwork_cache_dir)?;

    let decoded = image::load_from_memory(raw_bytes)
        .map_err(|err| LibraryError::Artwork(format!("failed to decode cover artwork: {err}")))?;

    let resized = if decoded.width() > MAX_THUMBNAIL_DIM || decoded.height() > MAX_THUMBNAIL_DIM {
        decoded.resize(MAX_THUMBNAIL_DIM, MAX_THUMBNAIL_DIM, FilterType::Lanczos3)
    } else {
        decoded
    };

    let mut encoded = Vec::new();
    let rgba = DynamicImage::ImageRgba8(resized.to_rgba8());
    rgba.write_to(&mut Cursor::new(&mut encoded), ImageFormat::WebP)
        .map_err(|err| LibraryError::Artwork(format!("failed to encode WebP thumbnail: {err}")))?;

    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = artwork_cache_dir.join(format!(".{hash}.{}.{seq}.tmp", std::process::id()));

    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(&encoded)?;
        file.sync_all()?;
    }

    if let Err(err) = fs::rename(&tmp_path, &dest) {
        let _ = fs::remove_file(&tmp_path);
        if dest.is_file() {
            return Ok(hash);
        }
        return Err(LibraryError::Io(err));
    }

    Ok(hash)
}

/// Safely resolves a validated BLAKE3 hash to an existing cached thumbnail file on disk.
#[must_use]
pub fn resolve_artwork_path(artwork_cache_dir: &Path, artwork_hash: &str) -> Option<PathBuf> {
    if !is_valid_blake3_hex(artwork_hash) {
        return None;
    }

    for ext in ["webp", "png", "jpg", "jpeg"] {
        let candidate = artwork_cache_dir.join(format!("{artwork_hash}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn is_valid_blake3_hex(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}
