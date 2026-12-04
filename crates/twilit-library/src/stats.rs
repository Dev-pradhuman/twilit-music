//! Local-only playback listening insight aggregations backed strictly by SQLite `play_history`.

use crate::LibraryError;
use crate::db::{
    LibraryDb, TRACK_COLUMNS, collect_mapped_rows, current_unix_secs, map_track_row_offset,
};
use rusqlite::params;
use twilit_core::{AlbumPlayStat, ArtistPlayStat, ListeningStats, TrackPlayStat};

impl LibraryDb {
    /// Aggregates total plays, total listened time, and Top Tracks/Artists/Albums locally.
    pub fn listening_stats(
        &self,
        window_days: Option<u32>,
        top_limit: u32,
    ) -> Result<ListeningStats, LibraryError> {
        let normalized_window = window_days.filter(|&d| d > 0);
        let cutoff_unix = normalized_window.map_or(i64::MIN, |days| {
            current_unix_secs().saturating_sub(i64::from(days) * 86_400)
        });
        let limit_i64 = i64::from(top_limit.clamp(1, 200));

        let (total_plays, total_duration_ms) = self.conn().query_row(
            "SELECT COUNT(ph.id), COALESCE(SUM(ph.played_ms), 0)
             FROM play_history ph
             JOIN tracks t ON t.id = ph.track_id
             WHERE ph.played_at_unix >= ?1",
            params![cutoff_unix],
            |row| {
                let plays: i64 = row.get(0)?;
                let dur: i64 = row.get(1)?;
                Ok((
                    u64::try_from(plays).unwrap_or(0),
                    u64::try_from(dur).unwrap_or(0),
                ))
            },
        )?;

        let top_tracks_sql = format!(
            "SELECT COUNT(ph.id) AS play_count, COALESCE(SUM(ph.played_ms), 0) AS total_played_ms, {TRACK_COLUMNS}
             FROM play_history ph
             JOIN tracks t ON t.id = ph.track_id
             WHERE ph.played_at_unix >= ?1
             GROUP BY t.id
             ORDER BY play_count DESC, total_played_ms DESC, t.title COLLATE NOCASE ASC
             LIMIT ?2"
        );
        let mut stmt = self.conn().prepare(&top_tracks_sql)?;
        let track_rows = stmt.query_map(params![cutoff_unix, limit_i64], |row| {
            let play_count_i64: i64 = row.get(0)?;
            let total_ms_i64: i64 = row.get(1)?;
            let track = map_track_row_offset(row, 2)?;
            Ok(TrackPlayStat {
                track,
                play_count: u64::try_from(play_count_i64).unwrap_or(0),
                total_played_ms: u64::try_from(total_ms_i64).unwrap_or(0),
            })
        })?;
        let top_tracks = collect_mapped_rows(track_rows)?;

        let mut artist_stmt = self.conn().prepare(
            "SELECT t.artist, COUNT(ph.id) AS play_count, COALESCE(SUM(ph.played_ms), 0) AS total_played_ms
             FROM play_history ph
             JOIN tracks t ON t.id = ph.track_id
             WHERE ph.played_at_unix >= ?1
             GROUP BY t.artist
             ORDER BY play_count DESC, total_played_ms DESC, t.artist COLLATE NOCASE ASC
             LIMIT ?2",
        )?;
        let artist_rows = artist_stmt.query_map(params![cutoff_unix, limit_i64], |row| {
            let play_count_i64: i64 = row.get(1)?;
            let total_ms_i64: i64 = row.get(2)?;
            Ok(ArtistPlayStat {
                artist: row.get(0)?,
                play_count: u64::try_from(play_count_i64).unwrap_or(0),
                total_played_ms: u64::try_from(total_ms_i64).unwrap_or(0),
            })
        })?;
        let top_artists = collect_mapped_rows(artist_rows)?;

        let mut album_stmt = self.conn().prepare(
            "SELECT
                t.album,
                COALESCE(t.album_artist, t.artist) AS display_artist,
                MAX(t.artwork_hash) AS artwork_hash,
                COUNT(ph.id) AS play_count,
                COALESCE(SUM(ph.played_ms), 0) AS total_played_ms
             FROM play_history ph
             JOIN tracks t ON t.id = ph.track_id
             WHERE ph.played_at_unix >= ?1
             GROUP BY t.album, display_artist
             ORDER BY play_count DESC, total_played_ms DESC, t.album COLLATE NOCASE ASC
             LIMIT ?2",
        )?;
        let album_rows = album_stmt.query_map(params![cutoff_unix, limit_i64], |row| {
            let play_count_i64: i64 = row.get(3)?;
            let total_ms_i64: i64 = row.get(4)?;
            Ok(AlbumPlayStat {
                album: row.get(0)?,
                artist: row.get(1)?,
                artwork_hash: row.get(2)?,
                play_count: u64::try_from(play_count_i64).unwrap_or(0),
                total_played_ms: u64::try_from(total_ms_i64).unwrap_or(0),
            })
        })?;
        let top_albums = collect_mapped_rows(album_rows)?;

        Ok(ListeningStats {
            window_days: normalized_window,
            total_plays,
            total_duration_ms,
            top_tracks,
            top_artists,
            top_albums,
        })
    }
}
