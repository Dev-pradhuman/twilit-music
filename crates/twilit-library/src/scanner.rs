//! Incremental parallel filesystem scanner (`walkdir` + `rayon`) for local audio libraries.

use crate::LibraryError;
use crate::artwork::{cache_artwork_thumbnail_with_colors, resolve_artwork_path};
use crate::cache::blake3_hex;
use crate::db::{LibraryDb, ScannedTrackWrite, TrackFingerprint};
use crate::metadata::{extract_metadata, is_supported_audio_extension};
use crossbeam_channel::Sender;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use ts_rs::TS;
use twilit_core::{CanonicalTrack, DomainEvent, ProviderId, TrackId};
use walkdir::WalkDir;

const SCAN_BATCH_SIZE: usize = 500;

/// Summary metrics emitted after scanning local music directories.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScanSummary {
    pub scanned_files: u64,
    pub added: u32,
    pub updated: u32,
    pub unchanged: u32,
    pub removed: u32,
    pub errors: u32,
    pub duration_ms: u64,
}

#[derive(Debug, Clone)]
struct DiscoveredFile {
    path: PathBuf,
    path_str: String,
    file_size: u64,
    file_mtime_unix: i64,
}

enum ScanWorkOutcome {
    Upsert {
        write: Box<ScannedTrackWrite>,
        is_update: bool,
    },
    Error,
}

/// Scans all enabled `library_roots` stored in `db` incrementally in parallel.
pub fn scan_library(
    db: &mut LibraryDb,
    artwork_cache_dir: &Path,
    event_tx: Option<&Sender<DomainEvent>>,
) -> Result<ScanSummary, LibraryError> {
    let roots = db.list_library_roots()?;
    let enabled_paths: Vec<PathBuf> = roots
        .into_iter()
        .filter(|r| r.enabled)
        .map(|r| PathBuf::from(r.path))
        .collect();

    let summary = scan_roots(db, &enabled_paths, artwork_cache_dir, true, event_tx)?;
    let now = unix_now_secs();
    for root in &enabled_paths {
        let root_str = canonical_or_raw_string(root);
        db.mark_root_scanned(&root_str, now)?;
    }
    Ok(summary)
}

/// Scans an explicit list of root directories, extracting tags in parallel for new/changed files.
pub fn scan_roots(
    db: &mut LibraryDb,
    roots: &[PathBuf],
    artwork_cache_dir: &Path,
    prune_missing_under_roots: bool,
    event_tx: Option<&Sender<DomainEvent>>,
) -> Result<ScanSummary, LibraryError> {
    let started = Instant::now();
    let canonical_roots: Vec<PathBuf> = roots
        .iter()
        .filter(|p| p.exists() && p.is_dir())
        .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
        .collect();

    if canonical_roots.is_empty() {
        return Ok(ScanSummary {
            scanned_files: 0,
            added: 0,
            updated: 0,
            unchanged: 0,
            removed: 0,
            errors: 0,
            duration_ms: 0,
        });
    }

    let discovered = discover_audio_files(&canonical_roots);
    let total_files = u64::try_from(discovered.len()).unwrap_or(u64::MAX);
    let existing = db.list_track_fingerprints()?;

    let mut work_items: Vec<(DiscoveredFile, Option<TrackFingerprint>)> = Vec::new();
    let mut unchanged: u32 = 0;

    for file in &discovered {
        if let Some(fp) = existing.get(&file.path_str)
            && is_fingerprint_unchanged(fp, file, artwork_cache_dir)
        {
            unchanged = unchanged.saturating_add(1);
            continue;
        }
        let prev = existing.get(&file.path_str).cloned();
        work_items.push((file.clone(), prev));
    }

    let discovered_set: HashSet<&str> = discovered.iter().map(|f| f.path_str.as_str()).collect();
    let delete_ids = if prune_missing_under_roots {
        collect_deleted_ids(&existing, &discovered_set, &canonical_roots)
    } else {
        Vec::new()
    };

    let now = unix_now_secs();
    let outcomes: Vec<ScanWorkOutcome> = work_items
        .par_iter()
        .map(|(file, prev)| parse_discovered_file(file, prev.as_ref(), artwork_cache_dir, now))
        .collect();

    let mut upserts = Vec::new();
    let mut added: u32 = 0;
    let mut updated: u32 = 0;
    let mut errors: u32 = 0;

    for outcome in outcomes {
        match outcome {
            ScanWorkOutcome::Upsert { write, is_update } => {
                if is_update {
                    updated = updated.saturating_add(1);
                } else {
                    added = added.saturating_add(1);
                }
                upserts.push(*write);
            }
            ScanWorkOutcome::Error => {
                errors = errors.saturating_add(1);
            }
        }
    }

    let removed = u32::try_from(delete_ids.len()).unwrap_or(u32::MAX);
    apply_batched_writes(db, &upserts, &delete_ids, total_files, event_tx)?;

    if let Some(tx) = event_tx {
        let _ = tx.try_send(DomainEvent::LibraryScanProgress {
            scanned: total_files,
            total: Some(total_files),
            current_path: None,
        });
        if added > 0 || updated > 0 || removed > 0 {
            let _ = tx.try_send(DomainEvent::LibraryUpdated {
                added,
                updated,
                removed,
            });
        }
    }

    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(ScanSummary {
        scanned_files: total_files,
        added,
        updated,
        unchanged,
        removed,
        errors,
        duration_ms,
    })
}

/// Incrementally scans a single file (used by live watcher events), returning `(added, updated)`.
pub fn scan_single_file(
    db: &mut LibraryDb,
    path: &Path,
    artwork_cache_dir: &Path,
) -> Result<(u32, u32), LibraryError> {
    if !path.is_file() || !is_supported_audio_extension(path) {
        return Ok((0, 0));
    }
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let path_str = canonical.to_string_lossy().into_owned();
    let meta = fs::metadata(&canonical)?;
    let file_size = meta.len();
    let file_mtime_unix = modified_unix_secs(&meta);

    let file = DiscoveredFile {
        path: canonical,
        path_str: path_str.clone(),
        file_size,
        file_mtime_unix,
    };

    let prev = db.get_track_fingerprint_by_path(&path_str)?;
    if let Some(ref fp) = prev
        && is_fingerprint_unchanged(fp, &file, artwork_cache_dir)
    {
        return Ok((0, 0));
    }

    let now = unix_now_secs();
    match parse_discovered_file(&file, prev.as_ref(), artwork_cache_dir, now) {
        ScanWorkOutcome::Upsert { write, is_update } => {
            db.apply_scan_batch(&[*write], &[])?;
            Ok(if is_update { (0, 1) } else { (1, 0) })
        }
        ScanWorkOutcome::Error => Ok((0, 0)),
    }
}

fn discover_audio_files(roots: &[PathBuf]) -> Vec<DiscoveredFile> {
    let mut seen_paths = HashSet::new();
    let mut files = Vec::new();

    for root in roots {
        for entry in WalkDir::new(root).follow_links(false).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if !is_supported_audio_extension(path) {
                continue;
            }
            let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let path_str = canonical.to_string_lossy().into_owned();
            if !seen_paths.insert(path_str.clone()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            files.push(DiscoveredFile {
                path: canonical,
                path_str,
                file_size: meta.len(),
                file_mtime_unix: modified_unix_secs(&meta),
            });
        }
    }

    files
}

fn is_fingerprint_unchanged(
    fp: &TrackFingerprint,
    file: &DiscoveredFile,
    artwork_cache_dir: &Path,
) -> bool {
    if fp.file_size != file.file_size || fp.file_mtime_unix != file.file_mtime_unix {
        return false;
    }
    if let Some(hash) = fp.artwork_hash.as_deref()
        && (resolve_artwork_path(artwork_cache_dir, hash).is_none() || !fp.has_colors)
    {
        return false;
    }
    true
}

fn collect_deleted_ids(
    existing: &HashMap<String, TrackFingerprint>,
    discovered_set: &HashSet<&str>,
    scanned_roots: &[PathBuf],
) -> Vec<String> {
    let mut delete_ids = Vec::new();
    for (db_path, fp) in existing {
        if discovered_set.contains(db_path.as_str()) {
            continue;
        }
        let path = Path::new(db_path);
        if scanned_roots.iter().any(|root| path.starts_with(root)) {
            delete_ids.push(fp.id.clone());
        }
    }
    delete_ids
}

fn parse_discovered_file(
    file: &DiscoveredFile,
    prev: Option<&TrackFingerprint>,
    artwork_cache_dir: &Path,
    now_unix: i64,
) -> ScanWorkOutcome {
    let meta = match extract_metadata(&file.path) {
        Ok(m) => m,
        Err(err) => {
            tracing::warn!(
                path = %file.path.display(),
                error = %err,
                "failed to extract audio metadata during scan"
            );
            return ScanWorkOutcome::Error;
        }
    };

    let (artwork_hash, dominant_color_hex, secondary_color_hex) =
        match meta.cover_art_bytes.as_deref() {
            Some(bytes) => match cache_artwork_thumbnail_with_colors(artwork_cache_dir, bytes) {
                Ok((hash, dom, sec)) => (Some(hash), dom, sec),
                Err(err) => {
                    tracing::debug!(
                        path = %file.path.display(),
                        error = %err,
                        "skipping invalid embedded cover art"
                    );
                    (None, None, None)
                }
            },
            None => (None, None, None),
        };

    let (track_id_str, is_update) = match prev {
        Some(existing_fp) => (existing_fp.id.clone(), true),
        None => (deterministic_track_id(&file.path_str), false),
    };

    let track = CanonicalTrack {
        id: TrackId(track_id_str),
        provider_id: ProviderId::local(),
        external_id: file.path_str.clone(),
        title: meta.title,
        artist: meta.artist,
        album: meta.album,
        album_artist: meta.album_artist,
        track_number: meta.track_number,
        disc_number: meta.disc_number,
        duration_ms: meta.duration_ms,
        genre: meta.genre,
        year: meta.year,
        file_path: file.path_str.clone(),
        file_size: file.file_size,
        bitrate_kbps: meta.bitrate_kbps,
        sample_rate_hz: meta.sample_rate_hz,
        format: meta.format,
        artwork_hash,
        dominant_color_hex,
        secondary_color_hex,
        is_liked: false,
        added_at_unix: now_unix,
        updated_at_unix: now_unix,
        replay_gain: meta.replay_gain,
    };

    ScanWorkOutcome::Upsert {
        write: Box::new(ScannedTrackWrite {
            track,
            file_mtime_unix: file.file_mtime_unix,
        }),
        is_update,
    }
}

fn apply_batched_writes(
    db: &mut LibraryDb,
    upserts: &[ScannedTrackWrite],
    delete_ids: &[String],
    total_files: u64,
    event_tx: Option<&Sender<DomainEvent>>,
) -> Result<(), LibraryError> {
    if upserts.is_empty() && delete_ids.is_empty() {
        return Ok(());
    }

    let mut processed: u64 = 0;
    for chunk in upserts.chunks(SCAN_BATCH_SIZE) {
        db.apply_scan_batch(chunk, &[])?;
        processed = processed.saturating_add(u64::try_from(chunk.len()).unwrap_or(0));
        if let Some(tx) = event_tx {
            let last_path = chunk.last().map(|w| w.track.file_path.clone());
            let _ = tx.try_send(DomainEvent::LibraryScanProgress {
                scanned: processed.min(total_files),
                total: Some(total_files),
                current_path: last_path,
            });
        }
    }

    if !delete_ids.is_empty() {
        db.apply_scan_batch(&[], delete_ids)?;
    }

    Ok(())
}

fn deterministic_track_id(path_str: &str) -> String {
    let digest = blake3_hex(format!("track:{path_str}").as_bytes());
    let short = digest.get(..20).unwrap_or(&digest);
    format!("trk_{short}")
}

fn canonical_or_raw_string(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn modified_unix_secs(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
