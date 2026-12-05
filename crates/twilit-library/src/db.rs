//! SQLite WAL + FTS5 connection manager and repository queries for `twilit-library`.

use crate::LibraryError;
use crate::artwork;
use crate::cache::blake3_hex;
use crate::migrations::{current_schema_version, run_migrations};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ts_rs::TS;
use twilit_core::{
    AlbumId, AlbumSummary, ArtistId, ArtistSummary, AudioDspSettings, AudioFormat, CanonicalTrack,
    Playlist, PlaylistId, ProviderId, ProviderKind, ReplayGainInfo, TrackId,
};

static PLAYLIST_SEQ: AtomicU64 = AtomicU64::new(0);
const DSP_SETTINGS_KEY: &str = "audio.dsp_settings";
const LRCLIB_ENABLED_KEY: &str = "lyrics.lrclib_enabled";
const AUTOPLAY_RADIO_ENABLED_KEY: &str = "playback.autoplay_radio_enabled";

pub(crate) const TRACK_COLUMNS: &str = "
    t.id, t.provider_id, t.external_id, t.title, t.artist, t.album,
    t.album_artist, t.track_number, t.disc_number, t.duration_ms,
    t.genre, t.year, t.file_path, t.file_size, t.bitrate_kbps,
    t.sample_rate_hz, t.format, t.added_at_unix, t.updated_at_unix,
    t.artwork_hash, t.is_liked,
    t.replaygain_track_db, t.replaygain_track_peak,
    t.replaygain_album_db, t.replaygain_album_peak,
    t.dominant_color_hex, t.secondary_color_hex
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

/// Configured local music directory watched and scanned by `twilit-library`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LibraryRoot {
    pub id: String,
    pub path: String,
    pub enabled: bool,
    pub last_scanned_unix: Option<i64>,
    pub created_at_unix: i64,
}

/// Supported track sort orders for paginated library browsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TrackSort {
    #[default]
    TitleAsc,
    ArtistAsc,
    AlbumAsc,
    RecentlyAddedDesc,
    TrackNumberAsc,
}

/// Recorded local playback history item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlayHistoryEntry {
    pub id: i64,
    pub track: CanonicalTrack,
    pub played_at_unix: i64,
    pub played_ms: u64,
}

/// Persisted non-secret streaming/catalog provider settings row (`provider_configs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConfigRecord {
    pub provider_id: String,
    pub kind: ProviderKind,
    pub enabled: bool,
    pub base_url: Option<String>,
    pub username: Option<String>,
    pub updated_at_unix: i64,
}

/// Cached fingerprint for fast incremental scan change detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrackFingerprint {
    pub id: String,
    pub file_size: u64,
    pub file_mtime_unix: i64,
    pub artwork_hash: Option<String>,
    pub has_colors: bool,
}

/// Track payload plus filesystem mtime ready for batched SQLite upsert.
#[derive(Debug, Clone)]
pub(crate) struct ScannedTrackWrite {
    pub track: CanonicalTrack,
    pub file_mtime_unix: i64,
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

    /// Adds (or re-enables) a local music directory root after canonicalizing and verifying it.
    pub fn add_library_root(&mut self, path: &Path) -> Result<LibraryRoot, LibraryError> {
        if !path.exists() || !path.is_dir() {
            return Err(LibraryError::InvalidInput(format!(
                "library root must be an existing directory: {}",
                path.display()
            )));
        }
        let canonical = fs::canonicalize(path)?;
        let path_str = canonical.to_string_lossy().into_owned();
        let digest = blake3_hex(format!("root:{path_str}").as_bytes());
        let id = format!("root_{}", digest.get(..16).unwrap_or(&digest));
        let now = unix_now_secs();

        self.conn.execute(
            "INSERT INTO library_roots (id, path, enabled, last_scanned_unix, created_at_unix)
             VALUES (?1, ?2, 1, NULL, ?3)
             ON CONFLICT(path) DO UPDATE SET enabled = 1",
            params![id, path_str, now],
        )?;

        self.conn
            .query_row(
                "SELECT id, path, enabled, last_scanned_unix, created_at_unix
                 FROM library_roots WHERE path = ?1",
                params![path_str],
                row_to_library_root,
            )
            .map_err(LibraryError::from)
    }

    /// Removes a configured library root and prunes tracks exclusively rooted under it.
    pub fn remove_library_root(&mut self, path: &Path) -> Result<bool, LibraryError> {
        self.remove_library_root_and_prune(path)
            .map(|(removed, _)| removed)
    }

    /// Removes a configured library root, prunes orphaned tracks/albums/artists, and returns `(removed_root, deleted_tracks)`.
    pub fn remove_library_root_and_prune(
        &mut self,
        path: &Path,
    ) -> Result<(bool, u32), LibraryError> {
        let canonical_str = fs::canonicalize(path)
            .map(|p| p.to_string_lossy().into_owned())
            .ok();
        let raw_str = path.to_string_lossy().into_owned();

        let tx = self.conn.transaction()?;
        let mut candidate_roots: Vec<PathBuf> = vec![path.to_path_buf()];
        if let Some(ref canon) = canonical_str {
            candidate_roots.push(PathBuf::from(canon));
        }

        let deleted = match canonical_str {
            Some(ref canon) => tx.execute(
                "DELETE FROM library_roots WHERE path = ?1 OR path = ?2",
                params![canon, raw_str],
            )?,
            None => tx.execute(
                "DELETE FROM library_roots WHERE path = ?1",
                params![raw_str],
            )?,
        };
        if deleted == 0 {
            tx.commit()?;
            return Ok((false, 0));
        }

        let remaining_roots: Vec<PathBuf> = {
            let mut stmt = tx.prepare("SELECT path FROM library_roots")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            collect_rows(rows)?.into_iter().map(PathBuf::from).collect()
        };

        let track_ids_to_delete: Vec<String> = {
            let mut stmt =
                tx.prepare("SELECT id, file_path FROM tracks WHERE provider_id = 'local'")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut ids = Vec::new();
            for row in rows {
                let (id, file_path) = row?;
                let track_path = Path::new(&file_path);
                let under_removed = candidate_roots.iter().any(|r| track_path.starts_with(r));
                let under_remaining = remaining_roots.iter().any(|r| track_path.starts_with(r));
                if under_removed && !under_remaining {
                    ids.push(id);
                }
            }
            ids
        };

        let mut deleted_tracks: u32 = 0;
        for tid in &track_ids_to_delete {
            let changed = tx.execute("DELETE FROM tracks WHERE id = ?1", params![tid])?;
            if changed > 0 {
                deleted_tracks = deleted_tracks.saturating_add(1);
            }
        }
        if deleted_tracks > 0 {
            prune_orphan_albums_and_artists(&tx)?;
        }
        tx.commit()?;
        Ok((true, deleted_tracks))
    }

    /// Lists all configured library roots ordered by creation time.
    pub fn list_library_roots(&self) -> Result<Vec<LibraryRoot>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, path, enabled, last_scanned_unix, created_at_unix
             FROM library_roots
             ORDER BY created_at_unix ASC, path ASC",
        )?;
        let rows = stmt.query_map([], row_to_library_root)?;
        collect_rows(rows)
    }

    /// Records completion timestamp for a scanned library root.
    pub fn mark_root_scanned(
        &mut self,
        root_path: &str,
        scanned_at_unix: i64,
    ) -> Result<(), LibraryError> {
        self.conn.execute(
            "UPDATE library_roots SET last_scanned_unix = ?2 WHERE path = ?1",
            params![root_path, scanned_at_unix],
        )?;
        Ok(())
    }

    /// Inserts or updates a canonical track and synchronizes artist/album normalization rows.
    pub fn upsert_track(&mut self, track: &CanonicalTrack) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        upsert_track_in_tx(&tx, track, 0)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn list_track_fingerprints(
        &self,
    ) -> Result<HashMap<String, TrackFingerprint>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                id,
                file_path,
                file_size,
                file_mtime_unix,
                artwork_hash,
                (COALESCE(dominant_color_hex, '') != '' AND COALESCE(secondary_color_hex, '') != '') AS has_colors
             FROM tracks",
        )?;
        let mut map = HashMap::new();
        let rows = stmt.query_map([], |row| {
            let file_path: String = row.get(1)?;
            let size_i64: i64 = row.get(2)?;
            let mtime: i64 = row.get(3)?;
            let has_colors_i64: i64 = row.get(5)?;
            let fp = TrackFingerprint {
                id: row.get(0)?,
                file_size: u64::try_from(size_i64).unwrap_or(0),
                file_mtime_unix: mtime,
                artwork_hash: row.get(4)?,
                has_colors: has_colors_i64 != 0,
            };
            Ok((file_path, fp))
        })?;
        for row in rows {
            let (path, fp) = row?;
            map.insert(path, fp);
        }
        Ok(map)
    }

    pub(crate) fn get_track_fingerprint_by_path(
        &self,
        file_path: &str,
    ) -> Result<Option<TrackFingerprint>, LibraryError> {
        self.conn
            .query_row(
                "SELECT
                    id,
                    file_size,
                    file_mtime_unix,
                    artwork_hash,
                    (COALESCE(dominant_color_hex, '') != '' AND COALESCE(secondary_color_hex, '') != '') AS has_colors
                 FROM tracks WHERE file_path = ?1",
                params![file_path],
                |row| {
                    let size_i64: i64 = row.get(1)?;
                    let has_colors_i64: i64 = row.get(4)?;
                    Ok(TrackFingerprint {
                        id: row.get(0)?,
                        file_size: u64::try_from(size_i64).unwrap_or(0),
                        file_mtime_unix: row.get(2)?,
                        artwork_hash: row.get(3)?,
                        has_colors: has_colors_i64 != 0,
                    })
                },
            )
            .optional()
            .map_err(LibraryError::from)
    }

    pub(crate) fn apply_scan_batch(
        &mut self,
        upserts: &[ScannedTrackWrite],
        delete_ids: &[String],
    ) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        for item in upserts {
            upsert_track_in_tx(&tx, &item.track, item.file_mtime_unix)?;
        }
        for id in delete_ids {
            tx.execute("DELETE FROM tracks WHERE id = ?1", params![id])?;
        }
        if !delete_ids.is_empty() || !upserts.is_empty() {
            prune_orphan_albums_and_artists(&tx)?;
        }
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

    /// Fetches a single track by its canonical local filesystem path.
    pub fn get_track_by_path(
        &self,
        file_path: &str,
    ) -> Result<Option<CanonicalTrack>, LibraryError> {
        let sql = format!("SELECT {TRACK_COLUMNS} FROM tracks t WHERE t.file_path = ?1");
        let track = self
            .conn
            .query_row(&sql, params![file_path], row_to_track)
            .optional()?;
        Ok(track)
    }

    /// Removes a track by ID, returning `true` if a row existed and was deleted.
    pub fn delete_track(&mut self, id: &TrackId) -> Result<bool, LibraryError> {
        let tx = self.conn.transaction()?;
        let changed = tx.execute("DELETE FROM tracks WHERE id = ?1", params![id.as_str()])?;
        if changed > 0 {
            prune_orphan_albums_and_artists(&tx)?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Removes a track by its `file_path`, returning `true` if a row existed and was deleted.
    pub fn delete_track_by_path(&mut self, file_path: &str) -> Result<bool, LibraryError> {
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "DELETE FROM tracks WHERE file_path = ?1",
            params![file_path],
        )?;
        if changed > 0 {
            prune_orphan_albums_and_artists(&tx)?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Lists indexed tracks with pagination and deterministic sort order.
    pub fn list_tracks(
        &self,
        limit: u32,
        offset: u32,
        sort: TrackSort,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let order_clause = match sort {
            TrackSort::TitleAsc => {
                "t.title COLLATE NOCASE ASC, t.artist COLLATE NOCASE ASC, t.id ASC"
            }
            TrackSort::ArtistAsc => {
                "t.artist COLLATE NOCASE ASC, t.album COLLATE NOCASE ASC, COALESCE(t.disc_number, 1) ASC, COALESCE(t.track_number, 0) ASC, t.title COLLATE NOCASE ASC"
            }
            TrackSort::AlbumAsc => {
                "t.album COLLATE NOCASE ASC, COALESCE(t.disc_number, 1) ASC, COALESCE(t.track_number, 0) ASC, t.title COLLATE NOCASE ASC"
            }
            TrackSort::RecentlyAddedDesc => "t.added_at_unix DESC, t.title COLLATE NOCASE ASC",
            TrackSort::TrackNumberAsc => {
                "COALESCE(t.disc_number, 1) ASC, COALESCE(t.track_number, 0) ASC, t.title COLLATE NOCASE ASC"
            }
        };
        let sql = format!(
            "SELECT {TRACK_COLUMNS}
             FROM tracks t
             ORDER BY {order_clause}
             LIMIT ?1 OFFSET ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![i64::from(limit), i64::from(offset)], row_to_track)?;
        collect_rows(rows)
    }

    /// Lists indexed albums aggregated with track count, total duration, and cover art hash.
    pub fn list_albums(&self, limit: u32, offset: u32) -> Result<Vec<AlbumSummary>, LibraryError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT
                al.id,
                al.title,
                COALESCE(ar.name, 'Unknown Artist') AS artist_name,
                al.year,
                COUNT(t.id) AS track_count,
                COALESCE(SUM(t.duration_ms), 0) AS total_duration_ms,
                COALESCE(al.artwork_hash, MAX(t.artwork_hash)) AS artwork_hash,
                MAX(t.dominant_color_hex) AS dominant_color_hex,
                MAX(t.secondary_color_hex) AS secondary_color_hex
             FROM albums al
             JOIN tracks t ON t.album_id = al.id
             LEFT JOIN artists ar ON ar.id = al.artist_id
             GROUP BY al.id
             ORDER BY al.title COLLATE NOCASE ASC, artist_name COLLATE NOCASE ASC
             LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(
            params![i64::from(limit), i64::from(offset)],
            row_to_album_summary,
        )?;
        collect_rows(rows)
    }

    /// Resolves the canonical `AlbumSummary` associated with a track ID.
    pub fn get_track_album(
        &self,
        track_id: &TrackId,
    ) -> Result<Option<AlbumSummary>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                al.id,
                al.title,
                COALESCE(ar.name, 'Unknown Artist') AS artist_name,
                al.year,
                COUNT(t.id) AS track_count,
                COALESCE(SUM(t.duration_ms), 0) AS total_duration_ms,
                COALESCE(al.artwork_hash, MAX(t.artwork_hash)) AS artwork_hash,
                MAX(t.dominant_color_hex) AS dominant_color_hex,
                MAX(t.secondary_color_hex) AS secondary_color_hex
             FROM albums al
             JOIN tracks t ON t.album_id = al.id
             LEFT JOIN artists ar ON ar.id = al.artist_id
             WHERE al.id = (SELECT album_id FROM tracks WHERE id = ?1)
             GROUP BY al.id",
        )?;
        stmt.query_row(params![track_id.as_str()], row_to_album_summary)
            .optional()
            .map_err(LibraryError::from)
    }

    /// Searches indexed albums matching an FTS5 query across track title/artist/album/genre.
    pub fn search_albums_fts(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<AlbumSummary>, LibraryError> {
        let Some(fts_query) = sanitize_fts_query(query) else {
            return Ok(Vec::new());
        };
        if limit == 0 {
            return Ok(Vec::new());
        }
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.conn.prepare(
            "SELECT
                al.id,
                al.title,
                COALESCE(ar.name, 'Unknown Artist') AS artist_name,
                al.year,
                COUNT(t.id) AS track_count,
                COALESCE(SUM(t.duration_ms), 0) AS total_duration_ms,
                COALESCE(al.artwork_hash, MAX(t.artwork_hash)) AS artwork_hash,
                MAX(t.dominant_color_hex) AS dominant_color_hex,
                MAX(t.secondary_color_hex) AS secondary_color_hex
             FROM albums al
             JOIN tracks t ON t.album_id = al.id
             LEFT JOIN artists ar ON ar.id = al.artist_id
             WHERE al.id IN (
                 SELECT DISTINCT matched.album_id
                 FROM tracks_fts fts
                 JOIN tracks matched ON matched.rowid = fts.rowid
                 WHERE tracks_fts MATCH ?1 AND matched.album_id IS NOT NULL
             )
             GROUP BY al.id
             ORDER BY al.title COLLATE NOCASE ASC, artist_name COLLATE NOCASE ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![fts_query, limit_i64], row_to_album_summary)?;
        collect_rows(rows)
    }

    /// Lists indexed artists aggregated with album and track counts.
    pub fn list_artists(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ArtistSummary>, LibraryError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT
                ar.id,
                ar.name,
                COUNT(DISTINCT t.album_id) AS album_count,
                COUNT(t.id) AS track_count
             FROM artists ar
             JOIN tracks t ON t.artist_id = ar.id
             GROUP BY ar.id
             ORDER BY ar.name COLLATE NOCASE ASC
             LIMIT ?1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(
            params![i64::from(limit), i64::from(offset)],
            row_to_artist_summary,
        )?;
        collect_rows(rows)
    }

    /// Resolves the canonical `ArtistSummary` associated with a track ID.
    pub fn get_track_artist(
        &self,
        track_id: &TrackId,
    ) -> Result<Option<ArtistSummary>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                ar.id,
                ar.name,
                COUNT(DISTINCT t.album_id) AS album_count,
                COUNT(t.id) AS track_count
             FROM artists ar
             JOIN tracks t ON t.artist_id = ar.id
             WHERE ar.id = (SELECT artist_id FROM tracks WHERE id = ?1)
             GROUP BY ar.id",
        )?;
        stmt.query_row(params![track_id.as_str()], row_to_artist_summary)
            .optional()
            .map_err(LibraryError::from)
    }

    /// Searches indexed artists matching an FTS5 query across track title/artist/album/genre.
    pub fn search_artists_fts(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ArtistSummary>, LibraryError> {
        let Some(fts_query) = sanitize_fts_query(query) else {
            return Ok(Vec::new());
        };
        if limit == 0 {
            return Ok(Vec::new());
        }
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.conn.prepare(
            "SELECT
                ar.id,
                ar.name,
                COUNT(DISTINCT t.album_id) AS album_count,
                COUNT(t.id) AS track_count
             FROM artists ar
             JOIN tracks t ON t.artist_id = ar.id
             WHERE ar.id IN (
                 SELECT DISTINCT matched.artist_id
                 FROM tracks_fts fts
                 JOIN tracks matched ON matched.rowid = fts.rowid
                 WHERE tracks_fts MATCH ?1 AND matched.artist_id IS NOT NULL
             )
             GROUP BY ar.id
             ORDER BY ar.name COLLATE NOCASE ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![fts_query, limit_i64], row_to_artist_summary)?;
        collect_rows(rows)
    }

    /// Returns all tracks belonging to `album_id` ordered by disc, track number, and title.
    pub fn get_album_tracks(
        &self,
        album_id: &AlbumId,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        let sql = format!(
            "SELECT {TRACK_COLUMNS}
             FROM tracks t
             WHERE t.album_id = ?1
             ORDER BY COALESCE(t.disc_number, 1) ASC, COALESCE(t.track_number, 0) ASC, t.title COLLATE NOCASE ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![album_id.as_str()], row_to_track)?;
        collect_rows(rows)
    }

    /// Returns all tracks belonging to `artist_id` ordered by album, disc, track number, and title.
    pub fn get_artist_tracks(
        &self,
        artist_id: &ArtistId,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        let sql = format!(
            "SELECT {TRACK_COLUMNS}
             FROM tracks t
             WHERE t.artist_id = ?1
             ORDER BY t.album COLLATE NOCASE ASC, COALESCE(t.disc_number, 1) ASC, COALESCE(t.track_number, 0) ASC, t.title COLLATE NOCASE ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![artist_id.as_str()], row_to_track)?;
        collect_rows(rows)
    }

    /// Toggles liked status for a track, returning `NotFound` if the track does not exist.
    pub fn set_track_liked(&mut self, track_id: &TrackId, liked: bool) -> Result<(), LibraryError> {
        let liked_int: i64 = if liked { 1 } else { 0 };
        let liked_at = if liked { Some(unix_now_secs()) } else { None };
        let updated = self.conn.execute(
            "UPDATE tracks SET is_liked = ?2, liked_at_unix = ?3 WHERE id = ?1",
            params![track_id.as_str(), liked_int, liked_at],
        )?;
        if updated == 0 {
            return Err(LibraryError::NotFound(format!(
                "track {}",
                track_id.as_str()
            )));
        }
        Ok(())
    }

    /// Lists liked tracks ordered from most recently liked to oldest.
    pub fn list_liked_tracks(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT {TRACK_COLUMNS}
             FROM tracks t
             WHERE t.is_liked = 1
             ORDER BY COALESCE(t.liked_at_unix, 0) DESC, t.title COLLATE NOCASE ASC
             LIMIT ?1 OFFSET ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![i64::from(limit), i64::from(offset)], row_to_track)?;
        collect_rows(rows)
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
             ORDER BY bm25(tracks_fts), t.title COLLATE NOCASE ASC
             LIMIT ?2"
        );
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![fts_query, limit_i64], row_to_track)?;
        collect_rows(rows)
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

    /// Fetches a single playlist summary by ID.
    pub fn get_playlist(&self, playlist_id: &PlaylistId) -> Result<Option<Playlist>, LibraryError> {
        self.conn
            .query_row(
                "SELECT
                    p.id, p.name, p.description, COUNT(pt.track_id) AS track_count,
                    p.created_at_unix, p.updated_at_unix
                 FROM playlists p
                 LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
                 WHERE p.id = ?1
                 GROUP BY p.id",
                params![playlist_id.as_str()],
                |row| {
                    let count_i64: i64 = row.get(3)?;
                    Ok(Playlist {
                        id: PlaylistId(row.get(0)?),
                        name: row.get(1)?,
                        description: row.get(2)?,
                        track_count: u32::try_from(count_i64).unwrap_or(0),
                        created_at_unix: row.get(4)?,
                        updated_at_unix: row.get(5)?,
                    })
                },
            )
            .optional()
            .map_err(LibraryError::from)
    }

    /// Lists all local playlists with their live track counts.
    pub fn list_playlists(&self) -> Result<Vec<Playlist>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT
                p.id, p.name, p.description, COUNT(pt.track_id) AS track_count,
                p.created_at_unix, p.updated_at_unix
             FROM playlists p
             LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
             GROUP BY p.id
             ORDER BY p.updated_at_unix DESC, p.name COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let count_i64: i64 = row.get(3)?;
            Ok(Playlist {
                id: PlaylistId(row.get(0)?),
                name: row.get(1)?,
                description: row.get(2)?,
                track_count: u32::try_from(count_i64).unwrap_or(0),
                created_at_unix: row.get(4)?,
                updated_at_unix: row.get(5)?,
            })
        })?;
        collect_rows(rows)
    }

    /// Renames an existing playlist and returns its updated summary.
    pub fn rename_playlist(
        &mut self,
        playlist_id: &PlaylistId,
        new_name: &str,
    ) -> Result<Playlist, LibraryError> {
        let clean_name = new_name.trim();
        if clean_name.is_empty() {
            return Err(LibraryError::InvalidInput(
                "playlist name cannot be empty".to_owned(),
            ));
        }
        let now = unix_now_secs();
        let changed = self.conn.execute(
            "UPDATE playlists SET name = ?2, updated_at_unix = ?3 WHERE id = ?1",
            params![playlist_id.as_str(), clean_name, now],
        )?;
        if changed == 0 {
            return Err(LibraryError::NotFound(format!(
                "playlist {}",
                playlist_id.as_str()
            )));
        }
        self.conn
            .query_row(
                "SELECT p.id, p.name, p.description, COUNT(pt.track_id), p.created_at_unix, p.updated_at_unix
                 FROM playlists p
                 LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
                 WHERE p.id = ?1
                 GROUP BY p.id",
                params![playlist_id.as_str()],
                |row| {
                    let count_i64: i64 = row.get(3)?;
                    Ok(Playlist {
                        id: PlaylistId(row.get(0)?),
                        name: row.get(1)?,
                        description: row.get(2)?,
                        track_count: u32::try_from(count_i64).unwrap_or(0),
                        created_at_unix: row.get(4)?,
                        updated_at_unix: row.get(5)?,
                    })
                },
            )
            .map_err(LibraryError::from)
    }

    /// Deletes a playlist by ID (cascading its entries in `playlist_tracks`).
    pub fn delete_playlist(&mut self, playlist_id: &PlaylistId) -> Result<bool, LibraryError> {
        let changed = self.conn.execute(
            "DELETE FROM playlists WHERE id = ?1",
            params![playlist_id.as_str()],
        )?;
        Ok(changed > 0)
    }

    /// Appends a track to the end of an existing playlist.
    pub fn add_track_to_playlist(
        &mut self,
        playlist_id: &PlaylistId,
        track_id: &TrackId,
    ) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        ensure_playlist_exists(&tx, playlist_id)?;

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

    /// Removes the track at `position` (`0`-based) from a playlist and compacts remaining indices.
    pub fn remove_track_from_playlist(
        &mut self,
        playlist_id: &PlaylistId,
        position: u32,
    ) -> Result<bool, LibraryError> {
        let tx = self.conn.transaction()?;
        ensure_playlist_exists(&tx, playlist_id)?;

        let mut entries = load_playlist_entries(&tx, playlist_id)?;
        let idx = position as usize;
        if idx >= entries.len() {
            return Ok(false);
        }
        entries.remove(idx);
        rewrite_playlist_entries(&tx, playlist_id, &entries)?;
        tx.commit()?;
        Ok(true)
    }

    /// Moves a track within a playlist from `from_index` to `to_index` (`0`-based).
    pub fn reorder_playlist_track(
        &mut self,
        playlist_id: &PlaylistId,
        from_index: u32,
        to_index: u32,
    ) -> Result<(), LibraryError> {
        let tx = self.conn.transaction()?;
        ensure_playlist_exists(&tx, playlist_id)?;

        let mut entries = load_playlist_entries(&tx, playlist_id)?;
        let from = from_index as usize;
        let to = to_index as usize;
        if from >= entries.len() || to >= entries.len() {
            return Err(LibraryError::InvalidInput(format!(
                "playlist reorder indices out of bounds: {from_index} -> {to_index} (len={})",
                entries.len()
            )));
        }
        if from != to {
            let item = entries.remove(from);
            entries.insert(to, item);
            rewrite_playlist_entries(&tx, playlist_id, &entries)?;
        }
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
        collect_rows(rows)
    }

    /// Records a playback event into `play_history`.
    pub fn record_play(&mut self, track_id: &TrackId, played_ms: u64) -> Result<(), LibraryError> {
        let _ = self.record_play_returning_id(track_id, played_ms)?;
        Ok(())
    }

    /// Records a playback event into `play_history` and returns the inserted row ID.
    pub fn record_play_returning_id(
        &mut self,
        track_id: &TrackId,
        played_ms: u64,
    ) -> Result<i64, LibraryError> {
        self.record_play_at(track_id, unix_now_secs(), played_ms)
    }

    /// Updates the played duration on an existing `play_history` row.
    pub fn update_play_played_ms(
        &mut self,
        play_id: i64,
        played_ms: u64,
    ) -> Result<(), LibraryError> {
        self.conn.execute(
            "UPDATE play_history SET played_ms = ?2 WHERE id = ?1",
            params![play_id, i64::try_from(played_ms).unwrap_or(i64::MAX)],
        )?;
        Ok(())
    }

    /// Inserts a playback event at an explicit UNIX timestamp (`play_history`) and returns its ID.
    pub fn record_play_at(
        &mut self,
        track_id: &TrackId,
        played_at_unix: i64,
        played_ms: u64,
    ) -> Result<i64, LibraryError> {
        let track_exists: i64 = self.conn.query_row(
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

        self.conn.execute(
            "INSERT INTO play_history (track_id, played_at_unix, played_ms)
             VALUES (?1, ?2, ?3)",
            params![
                track_id.as_str(),
                played_at_unix,
                i64::try_from(played_ms).unwrap_or(i64::MAX)
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Returns recently played tracks ordered newest-first.
    pub fn recent_tracks(&self, limit: u32) -> Result<Vec<PlayHistoryEntry>, LibraryError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT ph.id, ph.played_at_unix, ph.played_ms, {TRACK_COLUMNS}
             FROM play_history ph
             JOIN tracks t ON t.id = ph.track_id
             ORDER BY ph.played_at_unix DESC, ph.id DESC
             LIMIT ?1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![i64::from(limit)], |row| {
            let entry_id: i64 = row.get(0)?;
            let played_at_unix: i64 = row.get(1)?;
            let played_ms_i64: i64 = row.get(2)?;
            let track = row_to_track_offset(row, 3)?;
            Ok(PlayHistoryEntry {
                id: entry_id,
                track,
                played_at_unix,
                played_ms: u64::try_from(played_ms_i64).unwrap_or(0),
            })
        })?;
        collect_rows(rows)
    }

    /// Resolves a cached artwork BLAKE3 hash safely to its file path under `artwork_cache_dir`.
    #[must_use]
    pub fn resolve_artwork_path(
        &self,
        artwork_cache_dir: &Path,
        artwork_hash: &str,
    ) -> Option<PathBuf> {
        artwork::resolve_artwork_path(artwork_cache_dir, artwork_hash)
    }

    /// Inserts or updates a non-secret provider configuration row in `provider_configs`.
    pub fn upsert_provider_config(
        &mut self,
        record: &ProviderConfigRecord,
    ) -> Result<ProviderConfigRecord, LibraryError> {
        let now = unix_now_secs();
        let enabled_int: i64 = if record.enabled { 1 } else { 0 };
        self.conn.execute(
            "INSERT INTO provider_configs (provider_id, kind, enabled, base_url, username, updated_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(provider_id) DO UPDATE SET
                kind = excluded.kind,
                enabled = excluded.enabled,
                base_url = excluded.base_url,
                username = excluded.username,
                updated_at_unix = excluded.updated_at_unix",
            params![
                record.provider_id,
                record.kind.as_str(),
                enabled_int,
                record.base_url,
                record.username,
                now
            ],
        )?;
        self.get_provider_config(&record.provider_id)?
            .ok_or_else(|| {
                LibraryError::NotFound(format!("provider config '{}'", record.provider_id))
            })
    }

    /// Fetches a single non-secret provider config row by `provider_id`.
    pub fn get_provider_config(
        &self,
        provider_id: &str,
    ) -> Result<Option<ProviderConfigRecord>, LibraryError> {
        self.conn
            .query_row(
                "SELECT provider_id, kind, enabled, base_url, username, updated_at_unix
                 FROM provider_configs WHERE provider_id = ?1",
                params![provider_id],
                row_to_provider_config,
            )
            .optional()
            .map_err(LibraryError::from)
    }

    /// Lists all saved non-secret provider configuration rows.
    pub fn list_provider_configs(&self) -> Result<Vec<ProviderConfigRecord>, LibraryError> {
        let mut stmt = self.conn.prepare(
            "SELECT provider_id, kind, enabled, base_url, username, updated_at_unix
             FROM provider_configs
             ORDER BY provider_id ASC",
        )?;
        let rows = stmt.query_map([], row_to_provider_config)?;
        collect_rows(rows)
    }

    /// Deletes a provider config row by `provider_id`.
    pub fn delete_provider_config(&mut self, provider_id: &str) -> Result<bool, LibraryError> {
        let changed = self.conn.execute(
            "DELETE FROM provider_configs WHERE provider_id = ?1",
            params![provider_id],
        )?;
        Ok(changed > 0)
    }

    /// Reads an arbitrary setting from `app_settings`.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>, LibraryError> {
        self.conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(LibraryError::from)
    }

    /// Persists an arbitrary setting key/value pair into `app_settings`.
    pub fn set_setting(&mut self, key: &str, value: &str) -> Result<(), LibraryError> {
        self.conn.execute(
            "INSERT INTO app_settings (key, value, updated_at_unix)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
                value = excluded.value,
                updated_at_unix = excluded.updated_at_unix",
            params![key, value, unix_now_secs()],
        )?;
        Ok(())
    }

    /// Loads persisted `AudioDspSettings`, falling back cleanly to `Default`.
    pub fn get_audio_dsp_settings(&self) -> Result<AudioDspSettings, LibraryError> {
        let Some(raw) = self.get_setting(DSP_SETTINGS_KEY)? else {
            return Ok(AudioDspSettings::default());
        };
        let parsed: AudioDspSettings = serde_json::from_str(&raw).unwrap_or_default();
        Ok(parsed.sanitized())
    }

    /// Persists sanitized `AudioDspSettings` into SQLite `app_settings`.
    pub fn set_audio_dsp_settings(
        &mut self,
        settings: &AudioDspSettings,
    ) -> Result<AudioDspSettings, LibraryError> {
        let clean = settings.sanitized();
        let json = serde_json::to_string(&clean).map_err(|err| {
            LibraryError::InvalidInput(format!("failed to serialize DSP settings: {err}"))
        })?;
        self.set_setting(DSP_SETTINGS_KEY, &json)?;
        Ok(clean)
    }

    /// Returns whether opt-in online LRCLIB lookup is enabled (`false` by default).
    pub fn is_lrclib_enabled(&self) -> Result<bool, LibraryError> {
        Ok(self
            .get_setting(LRCLIB_ENABLED_KEY)?
            .is_some_and(|v| v == "true" || v == "1"))
    }

    /// Persists opt-in online LRCLIB toggle into SQLite `app_settings`.
    pub fn set_lrclib_enabled(&mut self, enabled: bool) -> Result<bool, LibraryError> {
        self.set_setting(LRCLIB_ENABLED_KEY, if enabled { "true" } else { "false" })?;
        Ok(enabled)
    }

    /// Returns whether local Track Radio autoplay on queue completion is enabled.
    pub fn is_autoplay_radio_enabled(&self) -> Result<bool, LibraryError> {
        Ok(self
            .get_setting(AUTOPLAY_RADIO_ENABLED_KEY)?
            .is_some_and(|v| v == "true" || v == "1"))
    }

    /// Persists the local Track Radio autoplay toggle into SQLite `app_settings`.
    pub fn set_autoplay_radio_enabled(&mut self, enabled: bool) -> Result<bool, LibraryError> {
        self.set_setting(
            AUTOPLAY_RADIO_ENABLED_KEY,
            if enabled { "true" } else { "false" },
        )?;
        Ok(enabled)
    }

    /// Generates up to `limit` local radio recommendations seeded from `seed_track`,
    /// excluding `seed_track.id` and all `exclude_ids`, ranked by genre, artist, era, and mood fit.
    pub fn generate_track_radio(
        &self,
        seed_track: &CanonicalTrack,
        exclude_ids: &[TrackId],
        limit: usize,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let mut excluded: HashSet<String> = HashSet::with_capacity(exclude_ids.len() + 1);
        excluded.insert(seed_track.id.as_str().to_owned());
        for id in exclude_ids {
            excluded.insert(id.as_str().to_owned());
        }

        let sql = format!("SELECT {TRACK_COLUMNS} FROM tracks t WHERE t.id != ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![seed_track.id.as_str()], row_to_track)?;

        let mut scored: Vec<(i64, String, CanonicalTrack)> = Vec::new();
        for row in rows {
            let candidate = row?;
            if excluded.contains(candidate.id.as_str()) {
                continue;
            }
            let score = score_radio_candidate(seed_track, &candidate);
            let tie = blake3_hex(
                format!("{}:{}", seed_track.id.as_str(), candidate.id.as_str()).as_bytes(),
            );
            scored.push((score, tie, candidate));
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

        // Favor artist variety first (at most 2 tracks per primary artist), then fill if needed.
        let mut selected: Vec<CanonicalTrack> = Vec::with_capacity(limit.min(scored.len()));
        let mut artist_counts: HashMap<String, usize> = HashMap::new();
        let mut deferred: Vec<CanonicalTrack> = Vec::new();

        for (_, _, candidate) in scored {
            if selected.len() >= limit {
                break;
            }
            let artist_key = candidate.artist.trim().to_ascii_lowercase();
            let count = artist_counts.get(&artist_key).copied().unwrap_or(0);
            if count < 2 {
                artist_counts.insert(artist_key, count + 1);
                selected.push(candidate);
            } else {
                deferred.push(candidate);
            }
        }

        for candidate in deferred {
            if selected.len() >= limit {
                break;
            }
            selected.push(candidate);
        }

        Ok(selected)
    }

    pub(crate) const fn conn(&self) -> &Connection {
        &self.conn
    }
}

pub(crate) fn collect_mapped_rows<T, F>(
    rows: rusqlite::MappedRows<'_, F>,
) -> Result<Vec<T>, LibraryError>
where
    F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
{
    collect_rows(rows)
}

pub(crate) fn map_track_row(row: &Row<'_>) -> rusqlite::Result<CanonicalTrack> {
    row_to_track(row)
}

pub(crate) fn map_track_row_offset(
    row: &Row<'_>,
    offset: usize,
) -> rusqlite::Result<CanonicalTrack> {
    row_to_track_offset(row, offset)
}

pub(crate) fn current_unix_secs() -> i64 {
    unix_now_secs()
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

fn collect_rows<T, F>(rows: rusqlite::MappedRows<'_, F>) -> Result<Vec<T>, LibraryError>
where
    F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
{
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn ensure_playlist_exists(
    tx: &Transaction<'_>,
    playlist_id: &PlaylistId,
) -> Result<(), LibraryError> {
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM playlists WHERE id = ?1",
        params![playlist_id.as_str()],
        |row| row.get(0),
    )?;
    if count == 0 {
        return Err(LibraryError::NotFound(format!(
            "playlist {}",
            playlist_id.as_str()
        )));
    }
    Ok(())
}

fn load_playlist_entries(
    tx: &Transaction<'_>,
    playlist_id: &PlaylistId,
) -> Result<Vec<(String, i64)>, LibraryError> {
    let mut stmt = tx.prepare(
        "SELECT track_id, added_at_unix
         FROM playlist_tracks
         WHERE playlist_id = ?1
         ORDER BY position ASC",
    )?;
    let rows = stmt.query_map(params![playlist_id.as_str()], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    collect_rows(rows)
}

fn rewrite_playlist_entries(
    tx: &Transaction<'_>,
    playlist_id: &PlaylistId,
    entries: &[(String, i64)],
) -> Result<(), LibraryError> {
    tx.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id = ?1",
        params![playlist_id.as_str()],
    )?;
    for (pos, (track_id, added_at)) in entries.iter().enumerate() {
        let pos_i64 = i64::try_from(pos).unwrap_or(i64::MAX);
        tx.execute(
            "INSERT INTO playlist_tracks (playlist_id, position, track_id, added_at_unix)
             VALUES (?1, ?2, ?3, ?4)",
            params![playlist_id.as_str(), pos_i64, track_id, added_at],
        )?;
    }
    tx.execute(
        "UPDATE playlists SET updated_at_unix = ?2 WHERE id = ?1",
        params![playlist_id.as_str(), unix_now_secs()],
    )?;
    Ok(())
}

fn prune_orphan_albums_and_artists(tx: &Transaction<'_>) -> Result<(), LibraryError> {
    tx.execute(
        "DELETE FROM albums
         WHERE id NOT IN (SELECT DISTINCT album_id FROM tracks WHERE album_id IS NOT NULL)",
        [],
    )?;
    tx.execute(
        "DELETE FROM artists
         WHERE id NOT IN (SELECT DISTINCT artist_id FROM tracks WHERE artist_id IS NOT NULL)
           AND id NOT IN (SELECT DISTINCT artist_id FROM albums WHERE artist_id IS NOT NULL)",
        [],
    )?;
    Ok(())
}

fn dir_prefix_range(dir: &Path) -> Option<(String, String)> {
    let raw = dir.to_string_lossy();
    if raw.is_empty() || raw == "/" || raw == "\\" {
        return None;
    }
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }
    let (sep, next_char) = if raw.contains('\\') && !raw.contains('/') {
        ('\\', ']')
    } else {
        ('/', '0')
    };
    Some((format!("{trimmed}{sep}"), format!("{trimmed}{next_char}")))
}

fn resolve_album_id_in_tx(
    tx: &Transaction<'_>,
    track: &CanonicalTrack,
    track_artist_id: &str,
) -> Result<String, LibraryError> {
    let clean_album = track.album.trim();
    let canonical_album = if clean_album.is_empty() {
        "Unknown Album"
    } else {
        clean_album
    };

    if let Some(explicit_aa) = track
        .album_artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let aa_id = upsert_artist(tx, explicit_aa, track.updated_at_unix)?;
        return upsert_album(
            tx,
            canonical_album,
            &aa_id,
            track.year,
            track.artwork_hash.as_deref(),
            track.updated_at_unix,
        );
    }

    if canonical_album != "Unknown Album"
        && let Some(parent_dir) = Path::new(&track.file_path).parent()
        && let Some((lower, upper)) = dir_prefix_range(parent_dir)
    {
        let mut stmt = tx.prepare(
            "SELECT id, file_path, artist, album, album_artist
             FROM tracks
             WHERE id != ?1 AND file_path >= ?2 AND file_path < ?3",
        )?;
        let rows = stmt.query_map(params![track.id.as_str(), lower, upper], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })?;

        let mut same_dir_siblings = Vec::new();
        let mut is_compilation = false;
        let track_artist_clean = track.artist.trim();

        for row in rows {
            let (sib_id, sib_path, sib_artist, sib_album, sib_album_artist) = row?;
            if Path::new(&sib_path).parent() != Some(parent_dir) {
                continue;
            }
            if !sib_album.trim().eq_ignore_ascii_case(canonical_album) {
                continue;
            }
            let sib_aa_clean = sib_album_artist
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let compatible_aa = sib_aa_clean.is_none()
                || sib_aa_clean.is_some_and(|s| s.eq_ignore_ascii_case("Various Artists"));
            if !compatible_aa {
                continue;
            }
            if sib_aa_clean.is_some_and(|s| s.eq_ignore_ascii_case("Various Artists"))
                || !sib_artist.trim().eq_ignore_ascii_case(track_artist_clean)
            {
                is_compilation = true;
            }
            same_dir_siblings.push(sib_id);
        }

        if is_compilation {
            let va_artist_id = upsert_artist(tx, "Various Artists", track.updated_at_unix)?;
            let va_album_id = upsert_album(
                tx,
                canonical_album,
                &va_artist_id,
                track.year,
                track.artwork_hash.as_deref(),
                track.updated_at_unix,
            )?;
            for sib_id in same_dir_siblings {
                tx.execute(
                    "UPDATE tracks SET album_id = ?2 WHERE id = ?1",
                    params![sib_id, va_album_id],
                )?;
            }
            return Ok(va_album_id);
        }
    }

    upsert_album(
        tx,
        canonical_album,
        track_artist_id,
        track.year,
        track.artwork_hash.as_deref(),
        track.updated_at_unix,
    )
}

fn upsert_track_in_tx(
    tx: &Transaction<'_>,
    track: &CanonicalTrack,
    file_mtime_unix: i64,
) -> Result<(), LibraryError> {
    let artist_id = upsert_artist(tx, &track.artist, track.updated_at_unix)?;
    let album_id = resolve_album_id_in_tx(tx, track, &artist_id)?;

    let (rg_track_db, rg_track_peak, rg_album_db, rg_album_peak) = match track.replay_gain {
        Some(rg) => (
            rg.track_gain_db.map(f64::from),
            rg.track_peak.map(f64::from),
            rg.album_gain_db.map(f64::from),
            rg.album_peak.map(f64::from),
        ),
        None => (None, None, None, None),
    };

    tx.execute(
        "INSERT INTO tracks (
            id, provider_id, external_id, album_id, artist_id,
            title, artist, album, album_artist, track_number,
            disc_number, duration_ms, genre, year, file_path,
            file_size, bitrate_kbps, sample_rate_hz, format,
            added_at_unix, updated_at_unix,
            file_mtime_unix, artwork_hash, is_liked, liked_at_unix,
            replaygain_track_db, replaygain_track_peak,
            replaygain_album_db, replaygain_album_peak,
            dominant_color_hex, secondary_color_hex
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5,
            ?6, ?7, ?8, ?9, ?10,
            ?11, ?12, ?13, ?14, ?15,
            ?16, ?17, ?18, ?19,
            ?20, ?21,
            ?22, ?23, ?24, NULL,
            ?25, ?26, ?27, ?28,
            ?29, ?30
        )
        ON CONFLICT(id) DO UPDATE SET
            provider_id           = excluded.provider_id,
            external_id           = excluded.external_id,
            album_id              = excluded.album_id,
            artist_id             = excluded.artist_id,
            title                 = excluded.title,
            artist                = excluded.artist,
            album                 = excluded.album,
            album_artist          = excluded.album_artist,
            track_number          = excluded.track_number,
            disc_number           = excluded.disc_number,
            duration_ms           = excluded.duration_ms,
            genre                 = excluded.genre,
            year                  = excluded.year,
            file_path             = excluded.file_path,
            file_size             = excluded.file_size,
            bitrate_kbps          = excluded.bitrate_kbps,
            sample_rate_hz        = excluded.sample_rate_hz,
            format                = excluded.format,
            updated_at_unix       = excluded.updated_at_unix,
            file_mtime_unix       = excluded.file_mtime_unix,
            artwork_hash          = excluded.artwork_hash,
            replaygain_track_db   = excluded.replaygain_track_db,
            replaygain_track_peak = excluded.replaygain_track_peak,
            replaygain_album_db   = excluded.replaygain_album_db,
            replaygain_album_peak = excluded.replaygain_album_peak,
            dominant_color_hex    = excluded.dominant_color_hex,
            secondary_color_hex   = excluded.secondary_color_hex",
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
            file_mtime_unix,
            track.artwork_hash,
            if track.is_liked { 1_i64 } else { 0_i64 },
            rg_track_db,
            rg_track_peak,
            rg_album_db,
            rg_album_peak,
            track.dominant_color_hex,
            track.secondary_color_hex,
        ],
    )?;

    Ok(())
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

    if let Some(existing_id) = conn
        .query_row(
            "SELECT id FROM artists WHERE id = ?1 OR name = ?2 COLLATE NOCASE LIMIT 1",
            params![candidate_id, canonical_name],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        conn.execute(
            "UPDATE artists SET updated_at_unix = ?2 WHERE id = ?1",
            params![existing_id, now_unix],
        )?;
        return Ok(existing_id);
    }

    conn.execute(
        "INSERT INTO artists (id, name, created_at_unix, updated_at_unix)
         VALUES (?1, ?2, ?3, ?4)",
        params![candidate_id, canonical_name, now_unix, now_unix],
    )?;
    Ok(candidate_id)
}

fn upsert_album(
    conn: &Connection,
    album_title: &str,
    artist_id: &str,
    year: Option<u32>,
    artwork_hash: Option<&str>,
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

    if let Some(existing_id) = conn
        .query_row(
            "SELECT id FROM albums
             WHERE id = ?1 OR (artist_id = ?2 AND title = ?3 COLLATE NOCASE)
             LIMIT 1",
            params![candidate_id, artist_id, canonical_title],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    {
        conn.execute(
            "UPDATE albums
             SET year = COALESCE(?2, year),
                 artwork_hash = COALESCE(?3, artwork_hash),
                 updated_at_unix = ?4
             WHERE id = ?1",
            params![existing_id, year.map(i64::from), artwork_hash, now_unix],
        )?;
        return Ok(existing_id);
    }

    conn.execute(
        "INSERT INTO albums (id, title, artist_id, year, artwork_hash, created_at_unix, updated_at_unix)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            candidate_id,
            canonical_title,
            artist_id,
            year.map(i64::from),
            artwork_hash,
            now_unix,
            now_unix
        ],
    )?;
    Ok(candidate_id)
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
            if trimmed.is_empty() || trimmed.chars().all(|c| c.is_ascii_punctuation()) {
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

fn score_radio_candidate(seed: &CanonicalTrack, candidate: &CanonicalTrack) -> i64 {
    let mut score: i64 = 0;

    if let (Some(sg), Some(cg)) = (seed.genre.as_deref(), candidate.genre.as_deref()) {
        let sg_clean = sg.trim().to_ascii_lowercase();
        let cg_clean = cg.trim().to_ascii_lowercase();
        if !sg_clean.is_empty() && !cg_clean.is_empty() {
            if sg_clean == cg_clean {
                score += 60;
            } else if sg_clean.contains(&cg_clean) || cg_clean.contains(&sg_clean) {
                score += 28;
            }
        }
    }

    let same_artist = !seed.artist.trim().is_empty()
        && seed
            .artist
            .trim()
            .eq_ignore_ascii_case(candidate.artist.trim());
    if same_artist {
        score += 35;
    }

    if !seed
        .album
        .trim()
        .eq_ignore_ascii_case(candidate.album.trim())
    {
        // Nudge away from queueing the exact same album consecutively when alternatives exist.
        score += 10;
    }

    if let (Some(sy), Some(cy)) = (seed.year, candidate.year) {
        let diff = sy.abs_diff(cy);
        if diff <= 3 {
            score += 24;
        } else if diff <= 7 {
            score += 14;
        } else if diff <= 12 {
            score += 6;
        }
    }

    if seed.duration_ms > 0 && candidate.duration_ms > 0 {
        let delta = seed.duration_ms.abs_diff(candidate.duration_ms);
        if delta * 4 <= seed.duration_ms {
            score += 10;
        }
    }

    if candidate.is_liked {
        score += 8;
    }

    score
}

fn row_to_library_root(row: &Row<'_>) -> rusqlite::Result<LibraryRoot> {
    let enabled_i64: i64 = row.get(2)?;
    Ok(LibraryRoot {
        id: row.get(0)?,
        path: row.get(1)?,
        enabled: enabled_i64 != 0,
        last_scanned_unix: row.get(3)?,
        created_at_unix: row.get(4)?,
    })
}

fn row_to_album_summary(row: &Row<'_>) -> rusqlite::Result<AlbumSummary> {
    let track_count_i64: i64 = row.get(4)?;
    let dur_i64: i64 = row.get(5)?;
    Ok(AlbumSummary {
        id: AlbumId(row.get(0)?),
        title: row.get(1)?,
        artist: row.get(2)?,
        year: row
            .get::<_, Option<i64>>(3)?
            .and_then(|v| u32::try_from(v).ok()),
        track_count: u32::try_from(track_count_i64).unwrap_or(0),
        total_duration_ms: u64::try_from(dur_i64).unwrap_or(0),
        artwork_hash: row.get(6)?,
        dominant_color_hex: row.get(7)?,
        secondary_color_hex: row.get(8)?,
    })
}

fn row_to_artist_summary(row: &Row<'_>) -> rusqlite::Result<ArtistSummary> {
    let album_count_i64: i64 = row.get(2)?;
    let track_count_i64: i64 = row.get(3)?;
    Ok(ArtistSummary {
        id: ArtistId(row.get(0)?),
        name: row.get(1)?,
        album_count: u32::try_from(album_count_i64).unwrap_or(0),
        track_count: u32::try_from(track_count_i64).unwrap_or(0),
    })
}

fn row_to_provider_config(row: &Row<'_>) -> rusqlite::Result<ProviderConfigRecord> {
    let kind_raw: String = row.get(1)?;
    let kind = match kind_raw.as_str() {
        "audius" => ProviderKind::Audius,
        "subsonic" => ProviderKind::Subsonic,
        _ => ProviderKind::Local,
    };
    let enabled_i64: i64 = row.get(2)?;
    Ok(ProviderConfigRecord {
        provider_id: row.get(0)?,
        kind,
        enabled: enabled_i64 != 0,
        base_url: row.get(3)?,
        username: row.get(4)?,
        updated_at_unix: row.get(5)?,
    })
}

fn row_to_track(row: &Row<'_>) -> rusqlite::Result<CanonicalTrack> {
    row_to_track_offset(row, 0)
}

fn row_to_track_offset(row: &Row<'_>, offset: usize) -> rusqlite::Result<CanonicalTrack> {
    let format_raw: String = row.get(offset + 16)?;
    let format = AudioFormat::from_str(&format_raw).unwrap_or(AudioFormat::Unknown);
    let liked_i64: i64 = row.get(offset + 20)?;

    let track_gain_db = row.get::<_, Option<f64>>(offset + 21)?.map(|v| v as f32);
    let track_peak = row.get::<_, Option<f64>>(offset + 22)?.map(|v| v as f32);
    let album_gain_db = row.get::<_, Option<f64>>(offset + 23)?.map(|v| v as f32);
    let album_peak = row.get::<_, Option<f64>>(offset + 24)?.map(|v| v as f32);
    let replay_gain = if track_gain_db.is_some()
        || track_peak.is_some()
        || album_gain_db.is_some()
        || album_peak.is_some()
    {
        Some(ReplayGainInfo {
            track_gain_db,
            track_peak,
            album_gain_db,
            album_peak,
        })
    } else {
        None
    };

    Ok(CanonicalTrack {
        id: TrackId(row.get(offset)?),
        provider_id: ProviderId(row.get(offset + 1)?),
        external_id: row.get(offset + 2)?,
        title: row.get(offset + 3)?,
        artist: row.get(offset + 4)?,
        album: row.get(offset + 5)?,
        album_artist: row.get(offset + 6)?,
        track_number: row
            .get::<_, Option<i64>>(offset + 7)?
            .and_then(|v| u32::try_from(v).ok()),
        disc_number: row
            .get::<_, Option<i64>>(offset + 8)?
            .and_then(|v| u32::try_from(v).ok()),
        duration_ms: row
            .get::<_, i64>(offset + 9)
            .map(|v| u64::try_from(v).unwrap_or(0))?,
        genre: row.get(offset + 10)?,
        year: row
            .get::<_, Option<i64>>(offset + 11)?
            .and_then(|v| u32::try_from(v).ok()),
        file_path: row.get(offset + 12)?,
        file_size: row
            .get::<_, i64>(offset + 13)
            .map(|v| u64::try_from(v).unwrap_or(0))?,
        bitrate_kbps: row
            .get::<_, Option<i64>>(offset + 14)?
            .and_then(|v| u32::try_from(v).ok()),
        sample_rate_hz: row
            .get::<_, Option<i64>>(offset + 15)?
            .and_then(|v| u32::try_from(v).ok()),
        format,
        artwork_hash: row.get(offset + 19)?,
        dominant_color_hex: row.get(offset + 25)?,
        secondary_color_hex: row.get(offset + 26)?,
        is_liked: liked_i64 != 0,
        added_at_unix: row.get(offset + 17)?,
        updated_at_unix: row.get(offset + 18)?,
        replay_gain,
    })
}
