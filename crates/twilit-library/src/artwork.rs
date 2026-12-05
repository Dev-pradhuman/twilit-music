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
    let (hash, _, _) = cache_artwork_thumbnail_with_colors(artwork_cache_dir, raw_bytes)?;
    Ok(hash)
}

/// Decodes, caches (`<= 256x256` WebP), and extracts a dark-mode-safe primary and secondary
/// cover color palette (`#rrggbb`).
pub fn cache_artwork_thumbnail_with_colors(
    artwork_cache_dir: &Path,
    raw_bytes: &[u8],
) -> Result<(String, Option<String>, Option<String>), LibraryError> {
    if raw_bytes.is_empty() {
        return Err(LibraryError::Artwork(
            "cover artwork payload is empty".to_owned(),
        ));
    }

    let hash = blake3_hex(raw_bytes);
    let dest = artwork_cache_dir.join(format!("{hash}.webp"));
    if dest.is_file()
        && let Some((dominant, secondary)) = extract_cover_palette_from_file(&dest)
    {
        return Ok((hash, Some(dominant), Some(secondary)));
    }

    fs::create_dir_all(artwork_cache_dir)?;

    let decoded = image::load_from_memory(raw_bytes)
        .map_err(|err| LibraryError::Artwork(format!("failed to decode cover artwork: {err}")))?;

    let resized = if decoded.width() > MAX_THUMBNAIL_DIM || decoded.height() > MAX_THUMBNAIL_DIM {
        decoded.resize(MAX_THUMBNAIL_DIM, MAX_THUMBNAIL_DIM, FilterType::Lanczos3)
    } else {
        decoded
    };

    let (dominant, secondary) = extract_cover_palette(&resized);

    if !dest.is_file() {
        let mut encoded = Vec::new();
        let rgba = DynamicImage::ImageRgba8(resized.to_rgba8());
        rgba.write_to(&mut Cursor::new(&mut encoded), ImageFormat::WebP)
            .map_err(|err| {
                LibraryError::Artwork(format!("failed to encode WebP thumbnail: {err}"))
            })?;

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
                return Ok((hash, Some(dominant), Some(secondary)));
            }
            return Err(LibraryError::Io(err));
        }
    }

    Ok((hash, Some(dominant), Some(secondary)))
}

/// Extracts dark-mode-safe `(dominant_color_hex, secondary_color_hex)` from a cached image file.
#[must_use]
pub fn extract_cover_palette_from_file(path: &Path) -> Option<(String, String)> {
    let image = image::open(path).ok()?;
    Some(extract_cover_palette(&image))
}

/// Extracts a primary and secondary `#rrggbb` color palette clamped for readable dark-mode ambient glow.
#[must_use]
pub fn extract_cover_palette(image: &DynamicImage) -> (String, String) {
    const HUE_BINS: usize = 24;
    #[derive(Clone, Copy, Default)]
    struct Bucket {
        weight: f32,
        hue_x: f32,
        hue_y: f32,
        sat_sum: f32,
        light_sum: f32,
    }

    let sample = image.resize_exact(32, 32, FilterType::Triangle).to_rgba8();
    let mut hue_buckets = [Bucket::default(); HUE_BINS];
    let mut neutral_weight = 0.0_f32;
    let mut neutral_light_sum = 0.0_f32;

    for pixel in sample.pixels() {
        let [r, g, b, a] = pixel.0;
        if a < 96 {
            continue;
        }
        let (h, s, l) = rgb_to_hsl(r, g, b);
        if s < 0.14 {
            // Down-weight near-black/near-white margins relative to neutral midtones.
            let mid_bias = 1.0 - (2.0 * l - 1.0).abs();
            let w = 0.15 + 0.5 * mid_bias;
            neutral_weight += w;
            neutral_light_sum += l * w;
            continue;
        }

        let bin = ((h / 360.0) * HUE_BINS as f32).floor() as usize % HUE_BINS;
        // Favor saturated midtone colors while gently discounting clipped whites/blacks.
        let mid_bias = 1.0 - (2.0 * l - 1.0).abs() * 0.65;
        let w = (0.3 + 2.5 * s) * mid_bias.max(0.2);
        let rad = h.to_radians();
        let entry = &mut hue_buckets[bin];
        entry.weight += w;
        entry.hue_x += rad.cos() * w;
        entry.hue_y += rad.sin() * w;
        entry.sat_sum += s * w;
        entry.light_sum += l * w;
    }

    let mut ranked: Vec<(usize, Bucket)> = hue_buckets
        .into_iter()
        .enumerate()
        .filter(|(_, bucket)| bucket.weight > 0.0)
        .collect();
    ranked.sort_by(|a, b| {
        b.1.weight
            .partial_cmp(&a.1.weight)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if let Some((primary_bin, primary)) = ranked.first().copied() {
        let primary_h = (primary.hue_y.atan2(primary.hue_x).to_degrees()).rem_euclid(360.0);
        let primary_s = (primary.sat_sum / primary.weight).clamp(0.38, 0.78);
        let primary_l = (primary.light_sum / primary.weight).clamp(0.34, 0.54);
        let primary_hex = hsl_to_hex(primary_h, primary_s, primary_l);

        let secondary_candidate = ranked
            .iter()
            .skip(1)
            .find(|(bin, _)| circular_bin_distance(*bin, primary_bin, HUE_BINS) >= 2)
            .copied()
            .or_else(|| ranked.get(1).copied());

        let secondary_hex = if let Some((_, sec)) = secondary_candidate {
            let sec_h = (sec.hue_y.atan2(sec.hue_x).to_degrees()).rem_euclid(360.0);
            let sec_s = (sec.sat_sum / sec.weight).clamp(0.32, 0.72);
            let sec_l = (sec.light_sum / sec.weight).clamp(0.28, 0.48);
            hsl_to_hex(sec_h, sec_s, sec_l)
        } else {
            let shifted_h = (primary_h + 36.0).rem_euclid(360.0);
            let shifted_l = (primary_l - 0.08).clamp(0.26, 0.46);
            hsl_to_hex(shifted_h, (primary_s * 0.85).clamp(0.30, 0.72), shifted_l)
        };

        (primary_hex, secondary_hex)
    } else {
        // Pure monochrome / grayscale artwork: stay neutral slate-charcoal within readable dark-mode bounds.
        let avg_l = if neutral_weight > 0.0 {
            neutral_light_sum / neutral_weight
        } else {
            0.38
        };
        let dom_l = avg_l.clamp(0.30, 0.46);
        let sec_l = (dom_l - 0.07).clamp(0.24, 0.40);
        (
            hsl_to_hex(220.0, 0.14, dom_l),
            hsl_to_hex(232.0, 0.12, sec_l),
        )
    }
}

fn circular_bin_distance(a: usize, b: usize, total: usize) -> usize {
    let diff = a.abs_diff(b);
    diff.min(total.saturating_sub(diff))
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = f32::from(r) / 255.0;
    let gf = f32::from(g) / 255.0;
    let bf = f32::from(b) / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    let d = max - min;

    if d <= f32::EPSILON {
        return (0.0, 0.0, l);
    }

    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };

    let mut h = if (max - rf).abs() <= f32::EPSILON {
        (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
    } else if (max - gf).abs() <= f32::EPSILON {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_hex(h_deg: f32, s: f32, l: f32) -> String {
    let h = h_deg.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);

    let (r, g, b) = if s <= f32::EPSILON {
        (l, l, l)
    } else {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        (
            hue_to_rgb(p, q, h + 1.0 / 3.0),
            hue_to_rgb(p, q, h),
            hue_to_rgb(p, q, h - 1.0 / 3.0),
        )
    };

    let rb = (r * 255.0).round().clamp(0.0, 255.0) as u8;
    let gb = (g * 255.0).round().clamp(0.0, 255.0) as u8;
    let bb = (b * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{rb:02x}{gb:02x}{bb:02x}")
}

fn hue_to_rgb(p: f32, q: f32, t_in: f32) -> f32 {
    let mut t = t_in.rem_euclid(1.0);
    if t < 0.0 {
        t += 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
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
