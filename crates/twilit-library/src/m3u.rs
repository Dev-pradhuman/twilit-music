//! M3U / M3U8 playlist import and export for `twilit-library`.

use crate::LibraryError;
use crate::db::LibraryDb;
use crate::metadata::is_supported_audio_extension;
use crate::scanner::scan_single_file;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use ts_rs::TS;
use twilit_core::{Playlist, PlaylistId};

/// Summary returned after importing a local `.m3u` or `.m3u8` playlist file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct M3uImportResult {
    pub playlist: Playlist,
    pub matched_tracks: u32,
    pub skipped_entries: u32,
}

/// Exports an indexed playlist as a UTF-8 `.m3u8` file and returns the number of tracks written.
pub fn export_playlist_m3u8(
    db: &LibraryDb,
    playlist_id: &PlaylistId,
    dest_path: &Path,
) -> Result<usize, LibraryError> {
    let playlist = db
        .get_playlist(playlist_id)?
        .ok_or_else(|| LibraryError::NotFound(format!("playlist {}", playlist_id.as_str())))?;
    let tracks = db.get_playlist_tracks(playlist_id)?;

    if let Some(parent) = dest_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let mut content = String::from("#EXTM3U\n");
    let playlist_title = sanitize_header_text(&playlist.name);
    if !playlist_title.is_empty() {
        content.push_str(&format!("#PLAYLIST:{playlist_title}\n"));
    }

    let mut written = 0usize;
    for track in &tracks {
        let entry_path = if !track.file_path.trim().is_empty() {
            track.file_path.as_str()
        } else if !track.external_id.trim().is_empty() {
            track.external_id.as_str()
        } else {
            continue;
        };

        let seconds = if track.duration_ms > 0 {
            i64::try_from(track.duration_ms / 1_000).unwrap_or(-1)
        } else {
            -1
        };
        let artist = sanitize_header_text(&track.artist);
        let title = sanitize_header_text(&track.title);
        content.push_str(&format!("#EXTINF:{seconds},{artist} - {title}\n"));
        content.push_str(entry_path);
        content.push('\n');
        written += 1;
    }

    let tmp_path = dest_path.with_extension(format!("m3u8.{}.tmp", std::process::id()));
    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
    }
    if let Err(err) = fs::rename(&tmp_path, dest_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(LibraryError::Io(err));
    }

    Ok(written)
}

/// Imports a `.m3u` or `.m3u8` file, matching tracks in SQLite (or indexing newly discovered local files).
pub fn import_playlist_m3u8(
    db: &mut LibraryDb,
    src_path: &Path,
    playlist_name_override: Option<&str>,
    artwork_cache_dir: Option<&Path>,
) -> Result<M3uImportResult, LibraryError> {
    if !src_path.is_file() {
        return Err(LibraryError::NotFound(format!(
            "playlist file missing: {}",
            src_path.display()
        )));
    }

    let raw = fs::read_to_string(src_path)?;
    let normalized = raw.strip_prefix('\u{feff}').unwrap_or(&raw);

    let mut header_playlist_name: Option<String> = None;
    let mut entry_paths: Vec<String> = Vec::new();

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(tag) = trimmed.strip_prefix("#PLAYLIST:") {
            let clean = tag.trim();
            if !clean.is_empty() && header_playlist_name.is_none() {
                header_playlist_name = Some(clean.to_owned());
            }
            continue;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        entry_paths.push(trimmed.to_owned());
    }

    let playlist_name = playlist_name_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or(header_playlist_name)
        .or_else(|| {
            src_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| "Imported Playlist".to_owned());

    let playlist = db.create_playlist(&playlist_name, Some("Imported from M3U"))?;
    let base_dir = src_path.parent();

    let mut matched_tracks: u32 = 0;
    let mut skipped_entries: u32 = 0;

    for raw_entry in entry_paths {
        let resolved_track = resolve_entry_track(db, &raw_entry, base_dir, artwork_cache_dir)?;
        if let Some(track) = resolved_track {
            db.add_track_to_playlist(&playlist.id, &track.id)?;
            matched_tracks = matched_tracks.saturating_add(1);
        } else {
            skipped_entries = skipped_entries.saturating_add(1);
        }
    }

    let refreshed = db.get_playlist(&playlist.id)?.unwrap_or(Playlist {
        track_count: matched_tracks,
        ..playlist
    });

    Ok(M3uImportResult {
        playlist: refreshed,
        matched_tracks,
        skipped_entries,
    })
}

fn resolve_entry_track(
    db: &mut LibraryDb,
    raw_entry: &str,
    base_dir: Option<&Path>,
    artwork_cache_dir: Option<&Path>,
) -> Result<Option<twilit_core::CanonicalTrack>, LibraryError> {
    let decoded = decode_m3u_path(raw_entry);
    let candidate_path = resolve_candidate_path(&decoded, base_dir);
    let candidate_str = candidate_path.to_string_lossy().into_owned();

    if let Some(track) = db.get_track_by_path(&candidate_str)? {
        return Ok(Some(track));
    }

    if let Ok(canonical) = fs::canonicalize(&candidate_path) {
        let canonical_str = canonical.to_string_lossy().into_owned();
        if canonical_str != candidate_str
            && let Some(track) = db.get_track_by_path(&canonical_str)?
        {
            return Ok(Some(track));
        }
        if let Some(cache_dir) = artwork_cache_dir
            && canonical.is_file()
            && is_supported_audio_extension(&canonical)
        {
            let _ = scan_single_file(db, &canonical, cache_dir)?;
            if let Some(track) = db.get_track_by_path(&canonical_str)? {
                return Ok(Some(track));
            }
        }
    }

    // Fallback: raw literal match in case a test/caller inserted a synthetic non-disk file_path.
    if decoded != candidate_str {
        return db.get_track_by_path(&decoded);
    }

    Ok(None)
}

fn resolve_candidate_path(entry: &str, base_dir: Option<&Path>) -> PathBuf {
    let path = Path::new(entry);
    if path.is_absolute() {
        path.to_path_buf()
    } else if let Some(dir) = base_dir {
        dir.join(path)
    } else {
        path.to_path_buf()
    }
}

fn decode_m3u_path(raw: &str) -> String {
    let stripped = raw
        .strip_prefix("file://localhost")
        .or_else(|| raw.strip_prefix("file://"));
    match stripped {
        Some(uri_path) => percent_decode(uri_path),
        None => raw.to_owned(),
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'%'
            && idx + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[idx + 1]), hex_val(bytes[idx + 2]))
        {
            out.push((hi << 4) | lo);
            idx += 3;
            continue;
        }
        out.push(bytes[idx]);
        idx += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn sanitize_header_text(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ").trim().to_owned()
}
