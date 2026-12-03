//! SQLite WAL + FTS5 connection manager and repository queries for `twilit-library`.

use crate::LibraryError;
use crate::cache::blake3_hex;
use crate::migrations::{current_schema_version, run_migrations};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ts_rs::TS;
use twilit_core::{AudioFormat, CanonicalTrack, Playlist, PlaylistId, ProviderId, TrackId};

static PLAYLIST_SEQ: AtomicU64 = AtomicU64::new(0);

const TRACK_COLUMNS: &str = "
    t.id, t.provider_id, t.external_id, t.title, t.artist, t.album,
    t.album_artist, t.track_number, t.disc_number, t.duration_ms,
    t.genre, t.year, t.file_path, t.file_size, t.bitrate_kbps,
    t.sample_rate_hz, t.format, t.added_at_unix, t.updated_at_unix
";

/// SQLite health and schema diagnostic snapshot exposed over CLI and desktop IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DbHealth {
    pub ok: bool,
    pub schema_version: u32,
    pub journal_mode: String,
    pub foreign_keys_enabled: bool,
    pub track_count: u64,
    pub playlist_count: u64,
}

/// Embedded SQLite library connection and repository wrapper.
#[derive(Debug)]
pub struct LibraryDb {
    conn: Connection,
}

impl LibraryDb {
    /// Opens (or creates) a file-backed SQLite database with WAL, foreign keys, and busy timeout.
    pub fn open(path: &Path) -> Result<Self, LibraryError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        configure_connection(&conn)?;
        Ok(Self { conn })
    }

    /// Opens an isolated in-memory SQLite database for deterministic unit/integration testing.
    pub fn open_in_memory() -> Result<Self, LibraryError> {
        let conn = Connection::open_in_memory()?;
        configure_connection(&conn)?;
        Ok(Self { conn })
    }

    /// Runs all pending embedded forward-only migrations and returns the active schema version.
    pub fn migrate(&mut self) -> Result<u32, LibraryError> {
        run_migrations(&mut self.conn)
    }

    /// Returns the currently applied schema version (`0` if unmigrated).
    pub fn schema_version(&self) -> Result<u32, LibraryError> {
        current_schema_version(&self.conn)
    }

    /// Queries SQLite runtime health, pragma status, schema version, and entity counts.
    pub fn db_health(&self) -> Result<DbHealth, LibraryError> {
        let schema_version = self.schema_version()?;
        let journal_mode: String = self
            .conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))?;
        let fk_flag: i64 = self
            .conn
            .query_row("PRAGMA foreign_keys;", [], |row| row.get(0))?;
        let foreign_keys_enabled = fk_flag == 1;

        let track_count = if schema_version > 0 {
            count_table(&self.conn, "SELECT COUNT(*) FROM tracks")?
        } else {
            0
        };
        let playlist_count = if schema_version > 0 {
            count_table(&self.conn, "SELECT COUNT(*) FROM playlists")?
        } else {
            0
        };

        Ok(DbHealth {
            ok: schema_version > 0 && foreign_keys_enabled,
            schema_version,
            journal_mode,
            foreign_keys_enabled,
            track_count,
            playlist_count,
        })
    }

    /// Inserts or updates a canonical track and synchronizes artist/album normalization rows.
    pub fn upsert_track(&mut self, track: &CanonicalTrack) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        let artist_id = upsert_artist(&tx, &track.artist, track.updated_at_unix)?;
        let album_id = upsert_album(
            &tx,
            &track.album,
            &artist_id,
            track.year,
            track.updated_at_unix,
        )?;

        tx.execute(
            "INSERT INTO tracks (
                id, provider_id, external_id, album_id, artist_id,
                title, artist, album, album_artist, track_number,
                disc_number, duration_ms, genre, year, file_path,
                file_size, bitrate_kbps, sample_rate_hz, format,
                added_at_unix, updated_at_unix
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14, ?15,
                ?16, ?17, ?18, ?19,
                ?20, ?21
            )
            ON CONFLICT(id) DO UPDATE SET
                provider_id     = excluded.provider_id,
                external_id     = excluded.external_id,
                album_id        = excluded.album_id,
                artist_id       = excluded.artist_id,
                title           = excluded.title,
                artist          = excluded.artist,
                album           = excluded.album,
                album_artist    = excluded.album_artist,
                track_number    = excluded.track_number,
                disc_number     = excluded.disc_number,
                duration_ms     = excluded.duration_ms,
                genre           = excluded.genre,
                year            = excluded.year,
                file_path       = excluded.file_path,
                file_size       = excluded.file_size,
                bitrate_kbps    = excluded.bitrate_kbps,
                sample_rate_hz  = excluded.sample_rate_hz,
                format          = excluded.format,
                updated_at_unix = excluded.updated_at_unix",
            params![
                track.id.as_str(),
                track.provider_id.as_str(),
                track.external_id,
                album_id,
                artist_id,
                track.title,
                track.artist,
                track.album,
                track.album_artist,
                track.track_number.map(i64::from),
                track.disc_number.map(i64::from),
                i64::try_from(track.duration_ms).unwrap_or(i64::MAX),
                track.genre,
                track.year.map(i64::from),
                track.file_path,
                i64::try_from(track.file_size).unwrap_or(i64::MAX),
                track.bitrate_kbps.map(i64::from),
                track.sample_rate_hz.map(i64::from),
                track.format.as_str(),
                track.added_at_unix,
                track.updated_at_unix,
            ],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Fetches a single track by its strong `TrackId`.
    pub fn get_track(&self, id: &TrackId) -> Result<Option<CanonicalTrack>, LibraryError> {
        let sql = format!("SELECT {TRACK_COLUMNS} FROM tracks t WHERE t.id = ?1");
        let track = self
            .conn
            .query_row(&sql, params![id.as_str()], row_to_track)
            .optional()?;
        Ok(track)
    }

    /// Removes a track by ID, returning `true` if a row existed and was deleted.
    pub fn delete_track(&mut self, id: &TrackId) -> Result<bool, LibraryError> {
        let changed = self
            .conn
            .execute("DELETE FROM tracks WHERE id = ?1", params![id.as_str()])?;
        Ok(changed > 0)
    }

    /// Searches indexed tracks using SQLite FTS5 with safe token escaping and parameter binding.
    pub fn search_tracks_fts(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        let Some(fts_query) = sanitize_fts_query(query) else {
            return Ok(Vec::new());
        };
        if limit == 0 {
            return Ok(Vec::new());
        }

        let sql = format!(
            "SELECT {TRACK_COLUMNS}
             FROM tracks_fts fts
             JOIN tracks t ON t.rowid = fts.rowid
             WHERE tracks_fts MATCH ?1
             ORDER BY bm25(tracks_fts), t.title ASC
             LIMIT ?2"
        );
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![fts_query, limit_i64], row_to_track)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }
        Ok(results)
    }

    /// Creates a new local playlist and returns its persisted metadata.
    pub fn create_playlist(
        &mut self,
        name: &str,
        description: Option<&str>,
    ) -> Result<Playlist, LibraryError> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err(LibraryError::InvalidInput(
                "playlist name cannot be empty".to_owned(),
            ));
        }

        let now = unix_now_secs();
        let seq = PLAYLIST_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let digest = blake3_hex(format!("playlist:{clean_name}:{nanos}:{seq}").as_bytes());
        let short_hash = digest.get(..16).unwrap_or(&digest);
        let playlist_id = PlaylistId::new(format!("pl_{short_hash}"))?;
        let clean_desc = description.map(str::trim).filter(|s| !s.is_empty());

        self.conn.execute(
            "INSERT INTO playlists (id, name, description, created_at_unix, updated_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![playlist_id.as_str(), clean_name, clean_desc, now, now],
        )?;

        Ok(Playlist {
            id: playlist_id,
            name: clean_name.to_owned(),
            description: clean_desc.map(ToOwned::to_owned),
            track_count: 0,
            created_at_unix: now,
            updated_at_unix: now,
        })
    }

    /// Appends a track to the end of an existing playlist.
    pub fn add_track_to_playlist(
        &mut self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        let playlist_exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM playlists WHERE id = ?1",
            params![playlist_id.as_str()],
            |row| row.get(0),
        )?;
        if playlist_exists == 0 {
            return Err(LibraryError::NotFound(format!(
                "playlist {}",
                playlist_id.as_str()
            )));
        }

        let track_exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM tracks WHERE id = ?1",
            params![track_id.as_str()],
            |row| row.get(0),
        )?;
        if track_exists == 0 {
            return Err(LibraryError::NotFound(format!(
                "track {}",
                track_id.as_str()
            )));
        }

        let next_pos: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_tracks WHERE playlist_id = ?1",
            params![playlist_id.as_str()],
            |row| row.get(0),
        )?;
        let now = unix_now_secs();

        tx.execute(
            "INSERT INTO playlist_tracks (playlist_id, position, track_id, added_at_unix)
             VALUES (?1, ?2, ?3, ?4)",
            params![playlist_id.as_str(), next_pos, track_id.as_str(), now],
        )?;
        tx.execute(
            "UPDATE playlists SET updated_at_unix = ?2 WHERE id = ?1",
            params![playlist_id.as_str(), now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Returns all tracks in a playlist ordered by their stored position.
    pub fn get_playlist_tracks(
        &self,
        playlist_id: &PlaylistId,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        let sql = format!(
            "SELECT {TRACK_COLUMNS}
             FROM playlist_tracks pt
             JOIN tracks t ON t.id = pt.track_id
             WHERE pt.playlist_id = ?1
             ORDER BY pt.position ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![playlist_id.as_str()], row_to_track)?;
        let mut tracks = Vec::new();
        for row in rows {
            tracks.push(row?);
        }
        Ok(tracks)
    }
}

fn configure_connection(conn: &Connection) -> Result<(), LibraryError> {
    conn.busy_timeout(Duration::from_millis(5000))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;",
    )?;
    Ok(())
}

fn count_table(conn: &Connection, sql: &str) -> Result<u64, LibraryError> {
    let count: i64 = conn.query_row(sql, [], |row| row.get(0))?;
    Ok(u64::try_from(count).unwrap_or(0))
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn upsert_artist(
    conn: &Connection,
    artist_name: &str,
    now_unix: i64,
) -> Result<String, LibraryError> {
    let clean_name = artist_name.trim();
    let canonical_name = if clean_name.is_empty() {
        "Unknown Artist"
    } else {
        clean_name
    };
    let digest = blake3_hex(format!("artist:{}", canonical_name.to_lowercase()).as_bytes());
    let candidate_id = format!("ar_{}", digest.get(..16).unwrap_or(&digest));

    conn.execute(
        "INSERT INTO artists (id, name, created_at_unix, updated_at_unix)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(name) DO UPDATE SET updated_at_unix = excluded.updated_at_unix",
        params![candidate_id, canonical_name, now_unix, now_unix],
    )?;

    let existing_id: String = conn.query_row(
        "SELECT id FROM artists WHERE name = ?1",
        params![canonical_name],
        |row| row.get(0),
    )?;
    Ok(existing_id)
}

fn upsert_album(
    conn: &Connection,
    album_title: &str,
    artist_id: &str,
    year: Option<u32>,
    now_unix: i64,
) -> Result<String, LibraryError> {
    let clean_title = album_title.trim();
    let canonical_title = if clean_title.is_empty() {
        "Unknown Album"
    } else {
        clean_title
    };
    let digest =
        blake3_hex(format!("album:{artist_id}:{}", canonical_title.to_lowercase()).as_bytes());
    let candidate_id = format!("al_{}", digest.get(..16).unwrap_or(&digest));

    conn.execute(
        "INSERT INTO albums (id, title, artist_id, year, artwork_hash, created_at_unix, updated_at_unix)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6)
         ON CONFLICT(title, artist_id) DO UPDATE SET
            year = COALESCE(excluded.year, albums.year),
            updated_at_unix = excluded.updated_at_unix",
        params![
            candidate_id,
            canonical_title,
            artist_id,
            year.map(i64::from),
            now_unix,
            now_unix
        ],
    )?;

    let existing_id: String = conn.query_row(
        "SELECT id FROM albums WHERE title = ?1 AND artist_id = ?2",
        params![canonical_title, artist_id],
        |row| row.get(0),
    )?;
    Ok(existing_id)
}

fn sanitize_fts_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .filter_map(|token| {
            let cleaned: String = token
                .chars()
                .filter(|ch| *ch != '"' && !ch.is_control())
                .collect();
            let trimmed = cleaned.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(format!("\"{trimmed}\"*"))
            }
        })
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

fn row_to_track(row: &Row<'_>) -> rusqlite::Result<CanonicalTrack> {
    let format_raw: String = row.get(16)?;
    let format = AudioFormat::from_str(&format_raw).unwrap_or(AudioFormat::Unknown);

    Ok(CanonicalTrack {
        id: TrackId(row.get(0)?),
        provider_id: ProviderId(row.get(1)?),
        external_id: row.get(2)?,
        title: row.get(3)?,
        artist: row.get(4)?,
        album: row.get(5)?,
        album_artist: row.get(6)?,
        track_number: row
            .get::<_, Option<i64>>(7)?
            .and_then(|v| u32::try_from(v).ok()),
        disc_number: row
            .get::<_, Option<i64>>(8)?
            .and_then(|v| u32::try_from(v).ok()),
        duration_ms: row
            .get::<_, i64>(9)
            .map(|v| u64::try_from(v).unwrap_or(0))?,
        genre: row.get(10)?,
        year: row
            .get::<_, Option<i64>>(11)?
            .and_then(|v| u32::try_from(v).ok()),
        file_path: row.get(12)?,
        file_size: row
            .get::<_, i64>(13)
            .map(|v| u64::try_from(v).unwrap_or(0))?,
        bitrate_kbps: row
            .get::<_, Option<i64>>(14)?
            .and_then(|v| u32::try_from(v).ok()),
        sample_rate_hz: row
            .get::<_, Option<i64>>(15)?
            .and_then(|v| u32::try_from(v).ok()),
        format,
        added_at_unix: row.get(17)?,
        updated_at_unix: row.get(18)?,
    })
}
