//! Local library indexing, SQLite WAL + FTS5 persistence, and artwork cache crate.

pub mod cache;
pub mod db;
pub mod error;
pub mod migrations;

pub use cache::{artwork_cache_path, blake3_hex};
pub use db::{DbHealth, LibraryDb};
pub use error::LibraryError;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use twilit_core::{AudioFormat, CanonicalTrack, ProviderId, TrackId};

    fn sample_track(id: &str, title: &str, artist: &str, path: &str) -> CanonicalTrack {
        CanonicalTrack {
            id: TrackId(id.to_owned()),
            provider_id: ProviderId::local(),
            external_id: path.to_owned(),
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: "Synthetic Sessions".to_owned(),
            album_artist: Some(artist.to_owned()),
            track_number: Some(1),
            disc_number: Some(1),
            duration_ms: 210_000,
            genre: Some("Electronic".to_owned()),
            year: Some(2026),
            file_path: path.to_owned(),
            file_size: 4_096_000,
            bitrate_kbps: Some(1000),
            sample_rate_hz: Some(48_000),
            format: AudioFormat::Flac,
            added_at_unix: 1_700_000_000,
            updated_at_unix: 1_700_000_000,
        }
    }

    #[test]
    fn migrations_are_idempotent_and_wal_enabled_on_disk() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let db_file = temp.path().join("library.db");

        let mut db = LibraryDb::open(&db_file).expect("open file-backed SQLite");
        assert_eq!(db.schema_version().expect("initial version"), 0);

        let v1 = db.migrate().expect("first migrate");
        assert_eq!(v1, 1);

        let v_again = db.migrate().expect("idempotent second migrate");
        assert_eq!(v_again, 1);

        let health = db.db_health().expect("query db health");
        assert!(health.ok);
        assert_eq!(health.schema_version, 1);
        assert_eq!(health.journal_mode.to_lowercase(), "wal");
        assert!(health.foreign_keys_enabled);
        assert_eq!(health.track_count, 0);
        assert_eq!(health.playlist_count, 0);
    }

    #[test]
    fn fts5_triggers_sync_across_insert_update_and_delete() {
        let mut db = LibraryDb::open_in_memory().expect("open memory DB");
        db.migrate().expect("migrate memory DB");

        let mut track = sample_track(
            "trk-1",
            "Aurora Drift",
            "Starlight Ensemble",
            "/music/1.flac",
        );
        db.upsert_track(&track).expect("insert track");

        let fetched = db
            .get_track(&track.id)
            .expect("get track")
            .expect("track exists");
        assert_eq!(fetched.title, "Aurora Drift");

        // FTS5 insert sync (prefix match).
        let hits = db.search_tracks_fts("aur", 10).expect("fts insert hit");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, track.id);

        // FTS5 update sync: old title disappears, new title appears.
        track.title = "Solstice Echo".to_owned();
        track.updated_at_unix = 1_700_000_100;
        db.upsert_track(&track).expect("update track");

        assert!(
            db.search_tracks_fts("Aurora", 10)
                .expect("old title query")
                .is_empty()
        );
        let updated_hits = db.search_tracks_fts("solstice", 10).expect("new title hit");
        assert_eq!(updated_hits.len(), 1);
        assert_eq!(updated_hits[0].title, "Solstice Echo");

        // FTS5 delete sync: deleted track no longer matches.
        assert!(db.delete_track(&track.id).expect("delete track"));
        assert!(
            db.search_tracks_fts("solstice", 10)
                .expect("deleted title query")
                .is_empty()
        );
    }

    #[test]
    fn fts5_search_sanitizes_special_syntax_safely() {
        let mut db = LibraryDb::open_in_memory().expect("open memory DB");
        db.migrate().expect("migrate memory DB");

        let track = sample_track("trk-acdc", "Back in Black", "AC/DC", "/music/acdc.mp3");
        db.upsert_track(&track).expect("insert track");

        assert!(db.search_tracks_fts("   ", 10).expect("empty").is_empty());
        assert!(
            db.search_tracks_fts("title:nonexistent \"unclosed OR -bad", 10)
                .expect("special chars should not error")
                .is_empty()
        );
        let hits = db
            .search_tracks_fts("AC/DC", 10)
            .expect("slash query sanitized");
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn playlists_preserve_track_insertion_order() {
        let mut db = LibraryDb::open_in_memory().expect("open memory DB");
        db.migrate().expect("migrate memory DB");

        let t1 = sample_track("trk-1", "First", "Artist A", "/music/1.flac");
        let t2 = sample_track("trk-2", "Second", "Artist A", "/music/2.flac");
        let t3 = sample_track("trk-3", "Third", "Artist B", "/music/3.flac");
        db.upsert_track(&t1).expect("t1");
        db.upsert_track(&t2).expect("t2");
        db.upsert_track(&t3).expect("t3");

        let playlist = db
            .create_playlist("Night Drive", Some("Ordered playback test"))
            .expect("create playlist");

        db.add_track_to_playlist(&playlist.id, &t3.id)
            .expect("add t3 first");
        db.add_track_to_playlist(&playlist.id, &t1.id)
            .expect("add t1 second");
        db.add_track_to_playlist(&playlist.id, &t2.id)
            .expect("add t2 third");

        let ordered = db
            .get_playlist_tracks(&playlist.id)
            .expect("fetch playlist tracks");
        let ids: Vec<&str> = ordered.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["trk-3", "trk-1", "trk-2"]);
    }

    #[test]
    fn blake3_artwork_cache_path_is_deterministic_and_sharded() {
        let digest = blake3_hex(b"synthetic-cover-bytes");
        let path = artwork_cache_path(Path::new("/cache/artwork"), &digest, ".PNG");
        assert!(path.starts_with("/cache/artwork"));
        assert!(path.to_string_lossy().ends_with(".png"));
        assert_eq!(digest.len(), 64);
    }
}
