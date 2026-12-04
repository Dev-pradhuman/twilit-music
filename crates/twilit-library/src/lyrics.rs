//! Offline-first synced/unsynced lyrics parser, sidecar/tag reader, SQLite cache, and opt-in LRCLIB lookup.

use crate::LibraryError;
use crate::db::{LibraryDb, current_unix_secs};
use crate::metadata::extract_embedded_lyrics;
use reqwest::blocking::Client;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use twilit_core::{
    CanonicalTrack, LyricLine, ProviderId, TrackId, TrackLyrics, redact_sensitive_url,
};

/// Default public LRCLIB lookup endpoint (used ONLY when `lrclib_enabled = true`).
pub const DEFAULT_LRCLIB_API_URL: &str = "https://lrclib.net/api/get";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrclibResponse {
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    #[serde(default)]
    instrumental: bool,
}

/// Parses `.lrc` timestamped lines (including multi-timestamp rows) or falls back to plain lines.
#[must_use]
pub fn parse_lrc(raw: &str) -> (bool, Vec<LyricLine>) {
    let cleaned = raw.trim_start_matches('\u{feff}');
    let mut offset_ms: i64 = 0;
    let mut timed: Vec<(i64, String)> = Vec::new();
    let mut plain_candidates: Vec<String> = Vec::new();

    for raw_line in cleaned.lines() {
        let line = raw_line.trim();
        if let Some(off) = parse_offset_header(line) {
            offset_ms = off;
            continue;
        }
        if is_lrc_metadata_header(line) {
            continue;
        }

        let (timestamps, remainder) = extract_leading_timestamps(line);
        if !timestamps.is_empty() {
            let text = remainder.trim().to_owned();
            for ts in timestamps {
                timed.push((ts, text.clone()));
            }
        } else if !line.is_empty() {
            plain_candidates.push(line.to_owned());
        }
    }

    if !timed.is_empty() {
        for (ts, _) in &mut timed {
            *ts = (*ts + offset_ms).max(0);
        }
        timed.sort_by_key(|(ts, _)| *ts);
        let lines = timed
            .into_iter()
            .map(|(ts, text)| LyricLine {
                timestamp_ms: Some(u64::try_from(ts).unwrap_or(0)),
                text,
            })
            .collect();
        return (true, lines);
    }

    let lines = plain_candidates
        .into_iter()
        .map(|text| LyricLine {
            timestamp_ms: None,
            text,
        })
        .collect();
    (false, lines)
}

fn parse_offset_header(line: &str) -> Option<i64> {
    let inner = line.strip_prefix('[')?.strip_suffix(']')?;
    let val = inner.strip_prefix("offset:")?.trim();
    val.parse::<i64>().ok()
}

fn is_lrc_metadata_header(line: &str) -> bool {
    let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return false;
    };
    let Some((tag, _)) = inner.split_once(':') else {
        return false;
    };
    matches!(
        tag.trim().to_ascii_lowercase().as_str(),
        "ti" | "ar" | "al" | "au" | "by" | "re" | "ve" | "length" | "tool" | "id"
    )
}

fn extract_leading_timestamps(mut s: &str) -> (Vec<i64>, &str) {
    let mut stamps = Vec::new();
    while s.starts_with('[') {
        let Some(close_idx) = s.find(']') else {
            break;
        };
        let token = &s[1..close_idx];
        let Some(ms) = parse_timestamp_token(token) else {
            break;
        };
        stamps.push(ms);
        s = &s[close_idx + 1..];
    }
    (stamps, s)
}

fn parse_timestamp_token(token: &str) -> Option<i64> {
    let trimmed = token.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    let (hours, mins, sec_str) = match parts.as_slice() {
        [mm, ss] => (0_i64, parse_uint_digits(mm)?, *ss),
        [hh, mm, ss] => {
            let h = parse_uint_digits(hh)?;
            let m = parse_uint_digits(mm)?;
            if m >= 60 {
                return None;
            }
            (h, m, *ss)
        }
        _ => return None,
    };

    let (secs_part, frac_ms) = match sec_str.split_once('.') {
        Some((s, frac)) => {
            if s.is_empty() || frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let s_val = parse_uint_digits(s)?;
            if s_val >= 60 {
                return None;
            }
            (s_val, parse_frac_millis(frac)?)
        }
        None => {
            let s_val = parse_uint_digits(sec_str)?;
            if s_val >= 60 {
                return None;
            }
            (s_val, 0)
        }
    };

    let total_secs = hours
        .checked_mul(3_600)?
        .checked_add(mins.checked_mul(60)?)?
        .checked_add(secs_part)?;
    total_secs.checked_mul(1_000)?.checked_add(frac_ms)
}

fn parse_uint_digits(raw: &str) -> Option<i64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<i64>().ok()
}

fn parse_frac_millis(frac: &str) -> Option<i64> {
    let mut digits = [b'0'; 3];
    for (dst, src) in digits.iter_mut().zip(frac.bytes()) {
        *dst = src;
    }
    std::str::from_utf8(&digits).ok()?.parse::<i64>().ok()
}

impl LibraryDb {
    /// Reads cached lyrics row (`synced`, `source`, `raw_lrc`) from SQLite `track_lyrics`.
    pub fn get_cached_track_lyrics(
        &self,
        track_id: &TrackId,
    ) -> Result<Option<(bool, String, String)>, LibraryError> {
        self.conn()
            .query_row(
                "SELECT synced, source, raw_lrc FROM track_lyrics WHERE track_id = ?1",
                params![track_id.as_str()],
                |row| {
                    let synced_i64: i64 = row.get(0)?;
                    let source: String = row.get(1)?;
                    let raw: String = row.get(2)?;
                    Ok((synced_i64 != 0, source, raw))
                },
            )
            .optional()
            .map_err(LibraryError::from)
    }

    /// Inserts or updates a cached lyrics entry in `track_lyrics`.
    pub fn cache_track_lyrics(
        &mut self,
        track_id: &TrackId,
        synced: bool,
        source: &str,
        raw_lrc: &str,
    ) -> Result<(), LibraryError> {
        self.conn().execute(
            "INSERT INTO track_lyrics (track_id, synced, source, raw_lrc, updated_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(track_id) DO UPDATE SET
                synced = excluded.synced,
                source = excluded.source,
                raw_lrc = excluded.raw_lrc,
                updated_at_unix = excluded.updated_at_unix",
            params![
                track_id.as_str(),
                if synced { 1_i64 } else { 0_i64 },
                source,
                raw_lrc,
                current_unix_secs(),
            ],
        )?;
        Ok(())
    }
}

/// Resolves lyrics offline-first (`track_lyrics` SQLite -> sidecar `.lrc` -> embedded tag -> opt-in LRCLIB).
pub fn resolve_track_lyrics(
    db: &Arc<Mutex<LibraryDb>>,
    track: &CanonicalTrack,
) -> Result<Option<TrackLyrics>, LibraryError> {
    resolve_track_lyrics_with_url(db, track, DEFAULT_LRCLIB_API_URL)
}

/// Offline-first lyrics resolver parameterized by `lrclib_url` for deterministic mock-HTTP tests.
pub fn resolve_track_lyrics_with_url(
    db: &Arc<Mutex<LibraryDb>>,
    track: &CanonicalTrack,
    lrclib_url: &str,
) -> Result<Option<TrackLyrics>, LibraryError> {
    let lrclib_enabled = {
        let guard = db
            .lock()
            .map_err(|_| LibraryError::InvalidInput("library database lock poisoned".to_owned()))?;
        if let Some((_synced, source, raw)) = guard.get_cached_track_lyrics(&track.id)? {
            let (synced, lines) = parse_lrc(&raw);
            if !lines.is_empty() {
                return Ok(Some(TrackLyrics {
                    track_id: track.id.clone(),
                    synced,
                    source,
                    lines,
                }));
            }
        }
        guard.is_lrclib_enabled()?
    };

    if track.provider_id == ProviderId::local() {
        let audio_path = Path::new(&track.file_path);
        let sidecar_path = audio_path.with_extension("lrc");
        if sidecar_path.is_file()
            && let Ok(raw) = fs::read_to_string(&sidecar_path)
        {
            let (synced, lines) = parse_lrc(&raw);
            if !lines.is_empty() {
                return Ok(Some(TrackLyrics {
                    track_id: track.id.clone(),
                    synced,
                    source: "sidecar_lrc".to_owned(),
                    lines,
                }));
            }
        }

        if let Some(raw) = extract_embedded_lyrics(audio_path) {
            let (synced, lines) = parse_lrc(&raw);
            if !lines.is_empty() {
                return Ok(Some(TrackLyrics {
                    track_id: track.id.clone(),
                    synced,
                    source: "embedded_tag".to_owned(),
                    lines,
                }));
            }
        }
    }

    if !lrclib_enabled {
        return Ok(None);
    }

    let Some(raw_lrc) = fetch_lrclib_raw(track, lrclib_url)? else {
        return Ok(None);
    };
    let (synced, lines) = parse_lrc(&raw_lrc);
    if lines.is_empty() {
        return Ok(None);
    }

    {
        let mut guard = db
            .lock()
            .map_err(|_| LibraryError::InvalidInput("library database lock poisoned".to_owned()))?;
        if guard.get_track(&track.id)?.is_some() {
            guard.cache_track_lyrics(&track.id, synced, "lrclib", &raw_lrc)?;
        }
    }

    Ok(Some(TrackLyrics {
        track_id: track.id.clone(),
        synced,
        source: "lrclib".to_owned(),
        lines,
    }))
}

fn fetch_lrclib_raw(
    track: &CanonicalTrack,
    endpoint_url: &str,
) -> Result<Option<String>, LibraryError> {
    let client = Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent(concat!(
            "twilit-music/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/Dev-pradhuman/twilit-music)"
        ))
        .build()
        .map_err(|err| LibraryError::InvalidInput(format!("failed to build HTTP client: {err}")))?;

    let mut params_vec: Vec<(&str, String)> = vec![
        ("track_name", track.title.clone()),
        ("artist_name", track.artist.clone()),
    ];
    if !track.album.trim().is_empty() && track.album != "Unknown Album" {
        params_vec.push(("album_name", track.album.clone()));
    }
    if track.duration_ms > 0 {
        params_vec.push(("duration", (track.duration_ms / 1_000).to_string()));
    }

    let resp = client
        .get(endpoint_url)
        .query(&params_vec)
        .send()
        .map_err(|err| {
            LibraryError::InvalidInput(redact_sensitive_url(&format!(
                "LRCLIB request failed: {err}"
            )))
        })?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(LibraryError::InvalidInput(format!(
            "LRCLIB returned HTTP {}",
            resp.status()
        )));
    }

    let dto: LrclibResponse = resp.json().map_err(|err| {
        LibraryError::InvalidInput(redact_sensitive_url(&format!(
            "invalid LRCLIB JSON response: {err}"
        )))
    })?;

    if dto.instrumental {
        return Ok(None);
    }
    let chosen = dto
        .synced_lyrics
        .filter(|s| !s.trim().is_empty())
        .or_else(|| dto.plain_lyrics.filter(|s| !s.trim().is_empty()));
    Ok(chosen)
}
