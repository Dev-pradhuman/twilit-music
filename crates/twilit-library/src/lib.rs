//! Local library indexing, SQLite WAL + FTS5 persistence, tag parsing, watcher, and artwork cache.

pub mod artwork;
pub mod cache;
pub mod db;
pub mod error;
pub mod metadata;
pub mod migrations;
pub mod scanner;
pub mod watcher;

pub use artwork::{cache_artwork_thumbnail, resolve_artwork_path};
pub use cache::{artwork_cache_path, blake3_hex};
pub use db::{DbHealth, LibraryDb, LibraryRoot, PlayHistoryEntry, ProviderConfigRecord, TrackSort};
pub use error::LibraryError;
pub use metadata::{
    ExtractedMetadata, audio_format_from_path, extract_metadata, is_supported_audio_extension,
};
pub use scanner::{ScanSummary, scan_library, scan_roots, scan_single_file};
pub use watcher::LibraryWatcher;

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
    use lofty::config::WriteOptions;
    use lofty::picture::{MimeType, Picture, PictureType};
    use lofty::tag::{Accessor, ItemKey, Tag, TagExt, TagType};
    use std::f32::consts::TAU;
    use std::fs::{self, File};
    use std::io::{Cursor, Write};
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
            artwork_hash: None,
            is_liked: false,
            added_at_unix: 1_700_000_000,
            updated_at_unix: 1_700_000_000,
        }
    }

    fn write_synthetic_wav(path: &Path, sample_rate: u32, duration_ms: u64) {
        let frames = ((u64::from(sample_rate) * duration_ms) / 1_000) as usize;
        let data_bytes = frames * 4;
        let mut f = File::create(path).expect("create wav");
        f.write_all(b"RIFF").expect("riff");
        f.write_all(&(36_u32 + data_bytes as u32).to_le_bytes())
            .expect("size");
        f.write_all(b"WAVEfmt ").expect("fmt");
        f.write_all(&16_u32.to_le_bytes()).expect("fmt len");
        f.write_all(&1_u16.to_le_bytes()).expect("pcm");
        f.write_all(&2_u16.to_le_bytes()).expect("ch");
        f.write_all(&sample_rate.to_le_bytes()).expect("rate");
        f.write_all(&(sample_rate * 4).to_le_bytes()).expect("byte");
        f.write_all(&4_u16.to_le_bytes()).expect("align");
        f.write_all(&16_u16.to_le_bytes()).expect("bits");
        f.write_all(b"data").expect("data");
        f.write_all(&(data_bytes as u32).to_le_bytes())
            .expect("len");
        for i in 0..frames {
            let s = ((TAU * 440.0 * (i as f32 / sample_rate as f32)).sin()
                * 0.3
                * f32::from(i16::MAX)) as i16;
            f.write_all(&s.to_le_bytes()).expect("l");
            f.write_all(&s.to_le_bytes()).expect("r");
        }
    }

    fn synthetic_png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut img = RgbaImage::new(width, height);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255]);
        }
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("encode synthetic png");
        out
    }

    #[test]
    fn migrations_upgrade_cleanly_from_v1_to_v2_preserving_data() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_file = temp.path().join("upgrade.db");

        // Simulate an existing M2 (v1) SQLite database before opening via M4 LibraryDb.
        {
            let conn = rusqlite::Connection::open(&db_file).expect("open raw sqlite");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at INTEGER NOT NULL);",
            )
            .expect("create schema_migrations");
            conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
                .expect("apply v1 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (1, '0001_initial', 100)",
                [],
            )
            .expect("record v1");
            conn.execute(
                "INSERT INTO tracks (id, provider_id, external_id, title, artist, album, duration_ms, file_path, file_size, format, added_at_unix, updated_at_unix)
                 VALUES ('legacy-1', 'local', '/legacy.wav', 'Legacy Track', 'Old Artist', 'Old Album', 1000, '/legacy.wav', 512, 'wav', 100, 100)",
                [],
            )
            .expect("insert v1 track");
        }

        let mut db = LibraryDb::open(&db_file).expect("re-open v1 db");
        assert_eq!(db.schema_version().expect("pre-upgrade version"), 1);
        let upgraded_version = db.migrate().expect("upgrade v1 -> v3");
        assert_eq!(upgraded_version, 3);
        assert_eq!(db.migrate().expect("idempotent v3"), 3);

        let legacy = db
            .get_track(&TrackId("legacy-1".to_owned()))
            .expect("query legacy track")
            .expect("legacy track survived upgrade");
        assert_eq!(legacy.title, "Legacy Track");
        assert!(!legacy.is_liked);
        assert!(legacy.artwork_hash.is_none());

        // Also test upgrading directly from v2 -> v3 preserves v2 rows & creates provider_configs.
        let v2_file = temp.path().join("upgrade_v2.db");
        {
            let conn = rusqlite::Connection::open(&v2_file).expect("open v2 sqlite");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at INTEGER NOT NULL);",
            )
            .expect("schema_migrations");
            conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
                .expect("v1 sql");
            conn.execute_batch(include_str!(
                "../migrations/0002_library_scanner_and_likes.sql"
            ))
            .expect("v2 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (2, '0002_library_scanner_and_likes', 200)",
                [],
            )
            .expect("record v2");
        }
        let mut db2 = LibraryDb::open(&v2_file).expect("re-open v2 db");
        assert_eq!(db2.schema_version().expect("pre-upgrade v2"), 2);
        assert_eq!(db2.migrate().expect("upgrade v2 -> v3"), 3);

        let saved = db2
            .upsert_provider_config(&ProviderConfigRecord {
                provider_id: "subsonic".to_owned(),
                kind: twilit_core::ProviderKind::Subsonic,
                enabled: true,
                base_url: Some("http://127.0.0.1:4533".to_owned()),
                username: Some("alice".to_owned()),
                updated_at_unix: 0,
            })
            .expect("save provider config");
        assert_eq!(saved.username.as_deref(), Some("alice"));
        assert_eq!(db2.list_provider_configs().expect("list configs").len(), 1);
    }

    #[test]
    fn migrations_are_idempotent_and_wal_enabled_on_disk() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let db_file = temp.path().join("library.db");

        let mut db = LibraryDb::open(&db_file).expect("open file-backed SQLite");
        assert_eq!(db.schema_version().expect("initial version"), 0);

        let v = db.migrate().expect("first migrate");
        assert_eq!(v, 3);
        assert_eq!(db.migrate().expect("idempotent second migrate"), 3);

        let health = db.db_health().expect("query db health");
        assert!(health.ok);
        assert_eq!(health.schema_version, 3);
        assert_eq!(health.journal_mode.to_lowercase(), "wal");
        assert!(health.foreign_keys_enabled);
    }

    #[test]
    fn metadata_and_blake3_artwork_cache_deduplicate_and_downscale() {
        let temp = tempfile::tempdir().expect("tempdir");
        let wav_tagged = temp.path().join("tagged_track.wav");
        let wav_plain = temp.path().join("plain_fallback_name.wav");
        write_synthetic_wav(&wav_tagged, 44_100, 200);
        write_synthetic_wav(&wav_plain, 44_100, 200);

        let png = synthetic_png_bytes(512, 320);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Synth Sunrise".to_owned());
        tag.set_artist("Neon Rust".to_owned());
        tag.set_album("Waveforms".to_owned());
        tag.set_genre("Ambient".to_owned());
        tag.set_track(3);
        tag.insert_text(ItemKey::AlbumArtist, "Neon Rust Collective".to_owned());
        tag.push_picture(
            Picture::unchecked(png.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        tag.save_to_path(&wav_tagged, WriteOptions::default())
            .expect("write lofty ID3v2 tags to wav");

        let extracted = extract_metadata(&wav_tagged).expect("extract tagged wav");
        assert_eq!(extracted.title, "Synth Sunrise");
        assert_eq!(extracted.artist, "Neon Rust");
        assert_eq!(extracted.album, "Waveforms");
        assert_eq!(extracted.track_number, Some(3));
        assert_eq!(
            extracted.album_artist.as_deref(),
            Some("Neon Rust Collective")
        );
        assert!(extracted.cover_art_bytes.is_some());

        let cache_dir = temp.path().join("artwork");
        let art_bytes = extracted.cover_art_bytes.expect("art bytes");
        let hash1 = cache_artwork_thumbnail(&cache_dir, &art_bytes).expect("cache thumbnail 1");
        let hash2 = cache_artwork_thumbnail(&cache_dir, &art_bytes).expect("cache hit thumbnail 2");
        assert_eq!(hash1, hash2);

        let thumb_path = resolve_artwork_path(&cache_dir, &hash1).expect("resolved thumb path");
        let thumb_img = image::open(&thumb_path).expect("open cached webp");
        assert!(thumb_img.width() <= 256 && thumb_img.height() <= 256);
        assert_eq!(thumb_img.width(), 256);
        assert_eq!(thumb_img.height(), 160);

        // Traversal attempt must be rejected safely.
        assert!(resolve_artwork_path(&cache_dir, "../etc/passwd").is_none());

        // Untagged file falls back cleanly to filename stem.
        let fallback = extract_metadata(&wav_plain).expect("extract untagged wav");
        assert_eq!(fallback.title, "plain_fallback_name");
        assert_eq!(fallback.artist, "Unknown Artist");
        assert_eq!(fallback.album, "Unknown Album");
    }

    #[test]
    fn incremental_scanner_skips_unchanged_updates_modified_and_prunes_deleted() {
        let temp = tempfile::tempdir().expect("tempdir");
        let music_dir = temp.path().join("music");
        let cache_dir = temp.path().join("cache");
        fs::create_dir_all(&music_dir).expect("mkdir music");

        let t1 = music_dir.join("alpha.wav");
        let t2 = music_dir.join("beta.wav");
        write_synthetic_wav(&t1, 44_100, 150);
        write_synthetic_wav(&t2, 48_000, 150);

        let mut db = LibraryDb::open_in_memory().expect("open memory db");
        db.migrate().expect("migrate");
        db.add_library_root(&music_dir).expect("add root");

        // Initial scan adds 2 tracks.
        let s1 = scan_library(&mut db, &cache_dir, None).expect("initial scan");
        assert_eq!(s1.scanned_files, 2);
        assert_eq!(s1.added, 2);
        assert_eq!(s1.updated, 0);
        assert_eq!(s1.unchanged, 0);
        assert_eq!(s1.removed, 0);

        // Second scan skips both unchanged files without duplicates.
        let s2 = scan_library(&mut db, &cache_dir, None).expect("second scan");
        assert_eq!(s2.added, 0);
        assert_eq!(s2.updated, 0);
        assert_eq!(s2.unchanged, 2);
        assert_eq!(
            db.list_tracks(50, 0, TrackSort::TitleAsc)
                .expect("list")
                .len(),
            2
        );

        // Modify alpha.wav size + delete beta.wav -> updates 1, leaves 0 unchanged, prunes 1.
        write_synthetic_wav(&t1, 44_100, 300);
        fs::remove_file(&t2).expect("remove beta");

        let s3 = scan_library(&mut db, &cache_dir, None).expect("third scan");
        assert_eq!(s3.added, 0);
        assert_eq!(s3.updated, 1);
        assert_eq!(s3.removed, 1);
        let remaining = db
            .list_tracks(50, 0, TrackSort::TitleAsc)
            .expect("list remaining");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].title, "alpha");
    }

    #[test]
    fn fts5_triggers_sync_and_library_browse_likes_and_history_work() {
        let mut db = LibraryDb::open_in_memory().expect("open memory DB");
        db.migrate().expect("migrate memory DB");

        let mut track = sample_track(
            "trk-1",
            "Aurora Drift",
            "Starlight Ensemble",
            "/music/1.flac",
        );
        db.upsert_track(&track).expect("insert track");

        // FTS5 insert + update + delete sync.
        assert_eq!(
            db.search_tracks_fts("aur", 10).expect("fts insert").len(),
            1
        );
        track.title = "Solstice Echo".to_owned();
        track.updated_at_unix = 1_700_000_100;
        db.upsert_track(&track).expect("update track");
        assert!(
            db.search_tracks_fts("Aurora", 10)
                .expect("old gone")
                .is_empty()
        );
        assert_eq!(
            db.search_tracks_fts("solstice", 10).expect("new hit").len(),
            1
        );

        // Album / artist browse & liked tracks & play history.
        let albums = db.list_albums(20, 0).expect("list albums");
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].track_count, 1);
        let album_tracks = db.get_album_tracks(&albums[0].id).expect("album tracks");
        assert_eq!(album_tracks.len(), 1);
        assert_eq!(
            db.get_track_album(&track.id).expect("track album"),
            Some(albums[0].clone())
        );
        assert_eq!(
            db.search_albums_fts("solstice", 10).expect("search albums"),
            albums
        );

        let artists = db.list_artists(20, 0).expect("list artists");
        assert_eq!(artists.len(), 1);
        assert_eq!(artists[0].track_count, 1);
        assert_eq!(
            db.get_track_artist(&track.id).expect("track artist"),
            Some(artists[0].clone())
        );
        assert_eq!(
            db.search_artists_fts("starlight", 10)
                .expect("search artists"),
            artists
        );
        assert_eq!(
            db.get_artist_tracks(&artists[0].id)
                .expect("artist tracks")
                .len(),
            1
        );

        db.set_track_liked(&track.id, true).expect("like track");
        let liked = db.list_liked_tracks(20, 0).expect("liked tracks");
        assert_eq!(liked.len(), 1);
        assert!(liked[0].is_liked);

        db.record_play(&track.id, 45_000).expect("record play");
        let recent = db.recent_tracks(10).expect("recent tracks");
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].played_ms, 45_000);

        assert!(db.delete_track(&track.id).expect("delete track"));
        assert!(
            db.search_tracks_fts("solstice", 10)
                .expect("deleted gone")
                .is_empty()
        );
    }

    #[test]
    fn playlists_support_crud_and_reordering() {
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

        db.add_track_to_playlist(&playlist.id, &t1.id)
            .expect("add t1");
        db.add_track_to_playlist(&playlist.id, &t2.id)
            .expect("add t2");
        db.add_track_to_playlist(&playlist.id, &t3.id)
            .expect("add t3");

        // Move index 2 (`t3`) to index 0 -> [t3, t1, t2].
        db.reorder_playlist_track(&playlist.id, 2, 0)
            .expect("reorder");
        let reordered: Vec<String> = db
            .get_playlist_tracks(&playlist.id)
            .expect("get tracks")
            .into_iter()
            .map(|t| t.id.0)
            .collect();
        assert_eq!(reordered, vec!["trk-3", "trk-1", "trk-2"]);

        // Remove middle index 1 (`t1`) -> [t3, t2].
        assert!(
            db.remove_track_from_playlist(&playlist.id, 1)
                .expect("remove middle")
        );
        let after_remove: Vec<String> = db
            .get_playlist_tracks(&playlist.id)
            .expect("get tracks")
            .into_iter()
            .map(|t| t.id.0)
            .collect();
        assert_eq!(after_remove, vec!["trk-3", "trk-2"]);

        let renamed = db
            .rename_playlist(&playlist.id, "Dawn Mix")
            .expect("rename");
        assert_eq!(renamed.name, "Dawn Mix");
        assert_eq!(renamed.track_count, 2);
        assert_eq!(db.list_playlists().expect("list playlists").len(), 1);
        assert!(db.delete_playlist(&playlist.id).expect("delete playlist"));
        assert!(db.list_playlists().expect("empty playlists").is_empty());
    }

    #[test]
    fn library_watcher_indexes_new_file_and_prunes_deleted_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let music_dir = temp.path().join("watched");
        let cache_dir = temp.path().join("cache");
        let db_file = temp.path().join("watch.db");
        fs::create_dir_all(&music_dir).expect("mkdir");

        let mut db = LibraryDb::open(&db_file).expect("open db");
        db.migrate().expect("migrate");
        db.add_library_root(&music_dir).expect("add root");

        let (ev_tx, ev_rx) = crossbeam_channel::bounded(32);
        let mut watcher = LibraryWatcher::start(
            db_file.clone(),
            cache_dir,
            vec![music_dir.clone()],
            Some(ev_tx),
        )
        .expect("start watcher");

        // Give inotify a brief beat to register the directory watch before writing.
        std::thread::sleep(std::time::Duration::from_millis(100));
        let added_wav = music_dir.join("live_drop.wav");
        write_synthetic_wav(&added_wav, 44_100, 100);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        let mut indexed = false;
        while std::time::Instant::now() < deadline {
            if let Ok(tracks) = db.list_tracks(10, 0, TrackSort::TitleAsc)
                && tracks.len() == 1
            {
                indexed = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(indexed, "watcher should index newly dropped wav file");
        assert!(
            ev_rx.try_recv().is_ok(),
            "watcher should emit LibraryUpdated"
        );

        fs::remove_file(&added_wav).expect("remove watched wav");
        let del_deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        let mut pruned = false;
        while std::time::Instant::now() < del_deadline {
            if let Ok(tracks) = db.list_tracks(10, 0, TrackSort::TitleAsc)
                && tracks.is_empty()
            {
                pruned = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(pruned, "watcher should prune deleted wav file");

        watcher.shutdown();
    }
}
