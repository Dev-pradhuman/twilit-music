//! Parameterized rule-based smart playlists stored in SQLite (`smart_playlists`).

use crate::LibraryError;
use crate::cache::blake3_hex;
use crate::db::{LibraryDb, TRACK_COLUMNS, collect_mapped_rows, current_unix_secs, map_track_row};
use rusqlite::types::Value;
use rusqlite::{OptionalExtension, params, params_from_iter};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use twilit_core::{
    CanonicalTrack, SmartPlaylist, SmartPlaylistRule, SmartPlaylistSort, SmartPlaylistSpec,
};

static SMART_PLAYLIST_SEQ: AtomicU64 = AtomicU64::new(0);

/// Escapes `%`, `_`, and `\` for `LIKE ? ESCAPE '\'` queries cleanly.
#[must_use]
pub fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    format!("%{out}%")
}

impl LibraryDb {
    /// Creates a new dynamic smart playlist persisted cleanly as JSON in `smart_playlists`.
    pub fn create_smart_playlist(
        &mut self,
        name: &str,
        spec: &SmartPlaylistSpec,
    ) -> Result<SmartPlaylist, LibraryError> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err(LibraryError::InvalidInput(
                "smart playlist name cannot be empty".to_owned(),
            ));
        }

        // Validate rule filters eagerly so invalid specs fail clearly at creation time.
        let _ = build_smart_playlist_sql(spec, current_unix_secs())?;
        let spec_json = serde_json::to_string(spec).map_err(|err| {
            LibraryError::InvalidInput(format!("failed to serialize smart playlist spec: {err}"))
        })?;

        let now = current_unix_secs();
        let seq = SMART_PLAYLIST_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let digest = blake3_hex(format!("smart_pl:{clean_name}:{nanos}:{seq}").as_bytes());
        let id = format!("spl_{}", digest.get(..16).unwrap_or(&digest));

        self.conn().execute(
            "INSERT INTO smart_playlists (id, name, spec_json, created_at_unix, updated_at_unix)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, clean_name, spec_json, now, now],
        )?;

        let tracks = self.evaluate_smart_playlist_spec(spec)?;
        let track_count = u32::try_from(tracks.len()).unwrap_or(u32::MAX);

        Ok(SmartPlaylist {
            id,
            name: clean_name.to_owned(),
            spec: spec.clone(),
            track_count,
            created_at_unix: now,
            updated_at_unix: now,
        })
    }

    /// Lists all persisted smart playlists with their live evaluated track counts.
    pub fn list_smart_playlists(&self) -> Result<Vec<SmartPlaylist>, LibraryError> {
        let mut stmt = self.conn().prepare(
            "SELECT id, name, spec_json, created_at_unix, updated_at_unix
             FROM smart_playlists
             ORDER BY updated_at_unix DESC, name COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let spec_json: String = row.get(2)?;
            let created_at_unix: i64 = row.get(3)?;
            let updated_at_unix: i64 = row.get(4)?;
            Ok((id, name, spec_json, created_at_unix, updated_at_unix))
        })?;
        let raw_items = collect_mapped_rows(rows)?;

        let mut playlists = Vec::with_capacity(raw_items.len());
        for (id, name, spec_json, created_at_unix, updated_at_unix) in raw_items {
            let spec: SmartPlaylistSpec = serde_json::from_str(&spec_json).map_err(|err| {
                LibraryError::InvalidInput(format!("corrupt smart playlist spec for '{id}': {err}"))
            })?;
            let count = self.count_smart_playlist_spec(&spec)?;
            playlists.push(SmartPlaylist {
                id,
                name,
                spec,
                track_count: count,
                created_at_unix,
                updated_at_unix,
            });
        }
        Ok(playlists)
    }

    /// Loads a smart playlist by ID and dynamically evaluates its matching tracks.
    pub fn get_smart_playlist_tracks(&self, id: &str) -> Result<Vec<CanonicalTrack>, LibraryError> {
        let spec_json: Option<String> = self
            .conn()
            .query_row(
                "SELECT spec_json FROM smart_playlists WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(raw) = spec_json else {
            return Err(LibraryError::NotFound(format!("smart playlist {id}")));
        };
        let spec: SmartPlaylistSpec = serde_json::from_str(&raw).map_err(|err| {
            LibraryError::InvalidInput(format!("corrupt smart playlist spec for '{id}': {err}"))
        })?;
        self.evaluate_smart_playlist_spec(&spec)
    }

    /// Deletes a smart playlist by ID, returning `true` if a row existed.
    pub fn delete_smart_playlist(&mut self, id: &str) -> Result<bool, LibraryError> {
        let changed = self
            .conn()
            .execute("DELETE FROM smart_playlists WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    /// Dynamically evaluates a `SmartPlaylistSpec` via strictly parameterized SQL.
    pub fn evaluate_smart_playlist_spec(
        &self,
        spec: &SmartPlaylistSpec,
    ) -> Result<Vec<CanonicalTrack>, LibraryError> {
        let (sql, bound_values) = build_smart_playlist_sql(spec, current_unix_secs())?;
        let mut stmt = self.conn().prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bound_values), map_track_row)?;
        collect_mapped_rows(rows)
    }

    fn count_smart_playlist_spec(&self, spec: &SmartPlaylistSpec) -> Result<u32, LibraryError> {
        let tracks = self.evaluate_smart_playlist_spec(spec)?;
        Ok(u32::try_from(tracks.len()).unwrap_or(u32::MAX))
    }
}

fn build_smart_playlist_sql(
    spec: &SmartPlaylistSpec,
    now_unix: i64,
) -> Result<(String, Vec<Value>), LibraryError> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<Value> = Vec::new();

    for rule in &spec.rules {
        let param_idx = values.len() + 1;
        match rule {
            SmartPlaylistRule::LikedOnly => {
                clauses.push("t.is_liked = 1".to_owned());
            }
            SmartPlaylistRule::MinPlayCount(min) => {
                clauses.push(format!("COALESCE(ps.play_count, 0) >= ?{param_idx}"));
                values.push(Value::Integer(i64::from(*min)));
            }
            SmartPlaylistRule::GenreContains(pat) => {
                let clean = pat.trim();
                if clean.is_empty() {
                    return Err(LibraryError::InvalidInput(
                        "genreContains filter requires non-empty text".to_owned(),
                    ));
                }
                clauses.push(format!(
                    "COALESCE(t.genre, '') LIKE ?{param_idx} ESCAPE '\\' COLLATE NOCASE"
                ));
                values.push(Value::Text(escape_like_pattern(clean)));
            }
            SmartPlaylistRule::ArtistContains(pat) => {
                let clean = pat.trim();
                if clean.is_empty() {
                    return Err(LibraryError::InvalidInput(
                        "artistContains filter requires non-empty text".to_owned(),
                    ));
                }
                clauses.push(format!(
                    "t.artist LIKE ?{param_idx} ESCAPE '\\' COLLATE NOCASE"
                ));
                values.push(Value::Text(escape_like_pattern(clean)));
            }
            SmartPlaylistRule::FormatEquals(fmt) => {
                clauses.push(format!("t.format = ?{param_idx}"));
                values.push(Value::Text(fmt.as_str().to_owned()));
            }
            SmartPlaylistRule::AddedWithinDays(days) => {
                let cutoff = now_unix.saturating_sub(i64::from(*days) * 86_400);
                clauses.push(format!("t.added_at_unix >= ?{param_idx}"));
                values.push(Value::Integer(cutoff));
            }
        }
    }

    let where_expr = if clauses.is_empty() {
        "1 = 1".to_owned()
    } else if spec.match_all {
        clauses.join(" AND ")
    } else {
        format!("({})", clauses.join(" OR "))
    };

    let order_clause = match spec.sort_by {
        SmartPlaylistSort::RecentlyAddedDesc => "t.added_at_unix DESC, t.title COLLATE NOCASE ASC",
        SmartPlaylistSort::MostPlayedDesc => {
            "COALESCE(ps.play_count, 0) DESC, t.title COLLATE NOCASE ASC"
        }
        SmartPlaylistSort::RecentlyPlayedDesc => {
            "COALESCE(ps.last_played_unix, 0) DESC, t.title COLLATE NOCASE ASC"
        }
        SmartPlaylistSort::TitleAsc => "t.title COLLATE NOCASE ASC, t.id ASC",
        SmartPlaylistSort::ArtistAsc => {
            "t.artist COLLATE NOCASE ASC, t.album COLLATE NOCASE ASC, t.title COLLATE NOCASE ASC"
        }
    };

    let limit_val = spec.limit.unwrap_or(500).clamp(1, 50_000);
    let limit_idx = values.len() + 1;
    values.push(Value::Integer(i64::from(limit_val)));

    let sql = format!(
        "SELECT {TRACK_COLUMNS}
         FROM tracks t
         LEFT JOIN (
             SELECT
                 track_id,
                 COUNT(*) AS play_count,
                 MAX(played_at_unix) AS last_played_unix
             FROM play_history
             GROUP BY track_id
         ) ps ON ps.track_id = t.id
         WHERE {where_expr}
         ORDER BY {order_clause}
         LIMIT ?{limit_idx}"
    );

    Ok((sql, values))
}
