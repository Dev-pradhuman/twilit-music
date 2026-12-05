//! Local library indexing, SQLite WAL + FTS5 persistence, tag parsing, watcher, and artwork cache.

pub mod artwork;
pub mod cache;
pub mod db;
pub mod error;
pub mod lyrics;
pub mod m3u;
pub mod metadata;
pub mod migrations;
pub mod scanner;
pub mod smart_playlists;
pub mod stats;
pub mod watcher;

pub use artwork::{
    cache_artwork_thumbnail, cache_artwork_thumbnail_with_colors, extract_cover_palette,
    extract_cover_palette_from_file, resolve_artwork_path,
};
pub use cache::{artwork_cache_path, blake3_hex};
pub use db::{DbHealth, LibraryDb, LibraryRoot, PlayHistoryEntry, ProviderConfigRecord, TrackSort};
pub use error::LibraryError;
pub use lyrics::{
    DEFAULT_LRCLIB_API_URL, parse_lrc, resolve_track_lyrics, resolve_track_lyrics_with_url,
};
pub use m3u::{M3uImportResult, export_playlist_m3u8, import_playlist_m3u8};
pub use metadata::{
    ExtractedMetadata, audio_format_from_path, extract_embedded_lyrics, extract_metadata,
    is_supported_audio_extension,
};
pub use scanner::{ScanSummary, scan_library, scan_roots, scan_single_file};
pub use smart_playlists::escape_like_pattern;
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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use twilit_core::{
        AudioDspSettings, AudioFormat, CanonicalTrack, EqPreset, EqSettings, ProviderId,
        ReplayGainInfo, ReplayGainMode, SmartPlaylistRule, SmartPlaylistSort, SmartPlaylistSpec,
        TrackId,
    };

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
            dominant_color_hex: None,
            secondary_color_hex: None,
            is_liked: false,
            added_at_unix: 1_700_000_000,
            updated_at_unix: 1_700_000_000,
            replay_gain: None,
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
        let upgraded_version = db.migrate().expect("upgrade v1 -> v5");
        assert_eq!(upgraded_version, 5);
        assert_eq!(db.migrate().expect("idempotent v5"), 5);

        let legacy = db
            .get_track(&TrackId("legacy-1".to_owned()))
            .expect("query legacy track")
            .expect("legacy track survived upgrade");
        assert_eq!(legacy.title, "Legacy Track");
        assert!(!legacy.is_liked);
        assert!(legacy.artwork_hash.is_none());
        assert!(legacy.replay_gain.is_none());

        // Also test upgrading directly from v2 -> v4 preserves v2 rows & creates provider_configs + v4 tables.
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
        assert_eq!(db2.migrate().expect("upgrade v2 -> v5"), 5);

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

        // Explicit 0003 -> 0004 upgrade test preserving provider_configs & tracks while adding v4 tables/columns.
        let v3_file = temp.path().join("upgrade_v3.db");
        {
            let conn = rusqlite::Connection::open(&v3_file).expect("open v3 sqlite");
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
            conn.execute_batch(include_str!("../migrations/0003_provider_configs.sql"))
                .expect("v3 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (3, '0003_provider_configs', 300)",
                [],
            )
            .expect("record v3");
            conn.execute(
                "INSERT INTO tracks (id, provider_id, external_id, title, artist, album, duration_ms, file_path, file_size, format, added_at_unix, updated_at_unix)
                 VALUES ('v3-track', 'local', '/v3.wav', 'V3 Song', 'V3 Artist', 'V3 Album', 2000, '/v3.wav', 1024, 'wav', 300, 300)",
                [],
            )
            .expect("insert v3 track");
            conn.execute(
                "INSERT INTO provider_configs (provider_id, kind, enabled, base_url, username, updated_at_unix)
                 VALUES ('audius', 'audius', 1, 'https://api.audius.co/v1', NULL, 300)",
                [],
            )
            .expect("insert v3 provider");
        }
        let mut db3 = LibraryDb::open(&v3_file).expect("re-open v3 db");
        assert_eq!(db3.schema_version().expect("pre-upgrade v3"), 3);
        assert_eq!(db3.migrate().expect("upgrade v3 -> v5"), 5);
        assert_eq!(
            db3.get_track(&TrackId("v3-track".to_owned()))
                .expect("v3 track")
                .expect("exists")
                .title,
            "V3 Song"
        );
        assert!(
            db3.get_provider_config("audius")
                .expect("v3 provider config")
                .expect("exists")
                .enabled
        );
    }

    #[test]
    fn migrations_are_idempotent_and_wal_enabled_on_disk() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let db_file = temp.path().join("library.db");

        let mut db = LibraryDb::open(&db_file).expect("open file-backed SQLite");
        assert_eq!(db.schema_version().expect("initial version"), 0);

        let v = db.migrate().expect("first migrate");
        assert_eq!(v, 5);
        assert_eq!(db.migrate().expect("idempotent second migrate"), 5);

        let health = db.db_health().expect("query db health");
        assert!(health.ok);
        assert_eq!(health.schema_version, 5);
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

    #[test]
    fn lrc_parser_sidecar_embedded_and_lrclib_offline_caching() {
        // Multi-timestamp synced LRC parsing + header stripping + offset shift.
        let lrc_raw = "\
[ti:Midnight Pulse]
[ar:Synth Artist]
[offset:500]
[00:10.00][00:30.250]Chorus line
[00:02.05]Opening verse
";
        let (synced, lines) = parse_lrc(lrc_raw);
        assert!(synced);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].timestamp_ms, Some(2_550));
        assert_eq!(lines[0].text, "Opening verse");
        assert_eq!(lines[1].timestamp_ms, Some(10_500));
        assert_eq!(lines[2].timestamp_ms, Some(30_750));

        // Unsynced plain text fallback preserves non-empty lines cleanly.
        let (plain_synced, plain_lines) = parse_lrc("First stanza\n\nSecond stanza\n");
        assert!(!plain_synced);
        assert_eq!(plain_lines.len(), 2);
        assert_eq!(plain_lines[0].timestamp_ms, None);

        // Setup track + embedded tag + sidecar resolution priority + mock LRCLIB HTTP caching.
        let temp = tempfile::tempdir().expect("tempdir");
        let audio_path = temp.path().join("song.wav");
        let no_local_path = temp.path().join("remote_song.wav");
        write_synthetic_wav(&audio_path, 44_100, 150);
        write_synthetic_wav(&no_local_path, 44_100, 150);

        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Song".to_owned());
        tag.insert_text(ItemKey::ReplayGainTrackGain, "-5.25 dB".to_owned());
        tag.insert_text(ItemKey::ReplayGainTrackPeak, "0.91".to_owned());
        tag.insert_text(ItemKey::UnsyncLyrics, "Embedded lyric line".to_owned());
        tag.save_to_path(&audio_path, WriteOptions::default())
            .expect("save tag");

        let meta = extract_metadata(&audio_path).expect("extract meta");
        assert_eq!(
            meta.replay_gain,
            Some(ReplayGainInfo {
                track_gain_db: Some(-5.25),
                track_peak: Some(0.91),
                album_gain_db: None,
                album_peak: None,
            })
        );

        let mut db = LibraryDb::open_in_memory().expect("open memory db");
        db.migrate().expect("migrate");
        let mut trk_local = sample_track("trk-lrc", "Song", "Synth", &audio_path.to_string_lossy());
        trk_local.replay_gain = meta.replay_gain;
        db.upsert_track(&trk_local).expect("insert local track");

        let trk_net = sample_track(
            "trk-net",
            "Skyline",
            "Horizon",
            &no_local_path.to_string_lossy(),
        );
        db.upsert_track(&trk_net).expect("insert net track");

        let shared_db = Arc::new(Mutex::new(db));

        // Step 3: Embedded tag lyrics resolved when no sidecar exists.
        let embedded = resolve_track_lyrics(&shared_db, &trk_local)
            .expect("resolve embedded")
            .expect("embedded present");
        assert_eq!(embedded.source, "embedded_tag");
        assert!(!embedded.synced);

        // Step 2: Sidecar `.lrc` overrides embedded tags.
        let sidecar = audio_path.with_extension("lrc");
        fs::write(&sidecar, "[00:01.00]Sidecar line\n").expect("write sidecar");
        let sidecar_res = resolve_track_lyrics(&shared_db, &trk_local)
            .expect("resolve sidecar")
            .expect("sidecar present");
        assert_eq!(sidecar_res.source, "sidecar_lrc");
        assert!(sidecar_res.synced);

        // Privacy default: when lrclib_enabled = false, zero HTTP calls occur.
        let offline =
            resolve_track_lyrics_with_url(&shared_db, &trk_net, "http://127.0.0.1:9/api/get")
                .expect("offline resolve");
        assert!(offline.is_none());

        // Enable opt-in LRCLIB, verify 1 HTTP hit + SQLite cache hit on second lookup!
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock lrclib");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let hit_count = Arc::new(AtomicUsize::new(0));
        let hit_clone = Arc::clone(&hit_count);

        let srv = std::thread::spawn(move || {
            while !stop_clone.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut reader = BufReader::new(&stream);
                        let mut line = String::new();
                        let _ = reader.read_line(&mut line);
                        while {
                            line.clear();
                            reader.read_line(&mut line).unwrap_or(0) > 2
                        } {}
                        hit_clone.fetch_add(1, Ordering::AcqRel);
                        let body = r#"{"syncedLyrics":"[00:04.20]LRCLIB synced","plainLyrics":"LRCLIB plain","instrumental":false}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        shared_db
            .lock()
            .expect("lock")
            .set_lrclib_enabled(true)
            .expect("enable lrclib");

        let endpoint = format!("http://127.0.0.1:{port}/api/get");
        let fetched = resolve_track_lyrics_with_url(&shared_db, &trk_net, &endpoint)
            .expect("lrclib resolve")
            .expect("lyrics returned");
        assert_eq!(fetched.source, "lrclib");
        assert!(fetched.synced);
        assert_eq!(fetched.lines[0].text, "LRCLIB synced");
        assert_eq!(hit_count.load(Ordering::Acquire), 1);

        // Second lookup comes straight from SQLite `track_lyrics` without hitting HTTP server!
        let cached = resolve_track_lyrics_with_url(&shared_db, &trk_net, &endpoint)
            .expect("cached resolve")
            .expect("cached returned");
        assert_eq!(cached.source, "lrclib");
        assert_eq!(hit_count.load(Ordering::Acquire), 1);

        stop.store(true, Ordering::Release);
        let _ = srv.join();
    }

    #[test]
    fn stats_windows_dsp_settings_and_smart_playlist_sql_safety() {
        let mut db = LibraryDb::open_in_memory().expect("open memory db");
        db.migrate().expect("migrate");

        // DSP settings & LRCLIB setting persistence.
        assert!(!db.is_lrclib_enabled().expect("default lrclib false"));
        let dsp = AudioDspSettings {
            eq: EqSettings::preset(EqPreset::BassBoost),
            replay_gain: ReplayGainMode::Album,
            crossfade_ms: 99_999, // clamped to 12_000
        };
        let saved_dsp = db.set_audio_dsp_settings(&dsp).expect("save dsp");
        assert_eq!(saved_dsp.crossfade_ms, 12_000);
        assert_eq!(db.get_audio_dsp_settings().expect("read dsp"), saved_dsp);

        // Insert tracks for stats & smart playlist rules (including LIKE wildcard & SQLi probes).
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
            .unwrap_or(0);

        let mut t1 = sample_track("t1", "Signal 100%", "Alpha", "/music/t1.flac");
        t1.genre = Some("100% Synth".to_owned());
        t1.added_at_unix = now - 2 * 86_400;
        t1.is_liked = true;

        let mut t2 = sample_track("t2", "Quiet Echo", "Beta", "/music/t2.mp3");
        t2.format = AudioFormat::Mp3;
        t2.genre = Some("Ambient".to_owned());
        t2.added_at_unix = now - 20 * 86_400;

        let mut t3 = sample_track("t3", "Archive Dust", "Alpha", "/music/t3.ogg");
        t3.format = AudioFormat::Ogg;
        t3.genre = Some("Classical".to_owned());
        t3.added_at_unix = now - 60 * 86_400;

        db.upsert_track(&t1).expect("t1");
        db.upsert_track(&t2).expect("t2");
        db.upsert_track(&t3).expect("t3");
        db.set_track_liked(&t1.id, true).expect("like t1");

        // Record plays at 2 days ago, 15 days ago, and 45 days ago.
        db.record_play_at(&t1.id, now - 2 * 86_400, 120_000)
            .expect("play t1");
        db.record_play_at(&t1.id, now - 15 * 86_400, 60_000)
            .expect("play t1 old");
        db.record_play_at(&t2.id, now - 45 * 86_400, 90_000)
            .expect("play t2 ancient");

        let stats_7d = db.listening_stats(Some(7), 10).expect("stats 7d");
        assert_eq!(stats_7d.total_plays, 1);
        assert_eq!(stats_7d.total_duration_ms, 120_000);

        let stats_30d = db.listening_stats(Some(30), 10).expect("stats 30d");
        assert_eq!(stats_30d.total_plays, 2);
        assert_eq!(stats_30d.total_duration_ms, 180_000);

        let stats_all = db.listening_stats(None, 10).expect("stats all");
        assert_eq!(stats_all.total_plays, 3);
        assert_eq!(stats_all.total_duration_ms, 270_000);
        assert_eq!(stats_all.top_artists[0].artist, "Alpha");
        assert_eq!(stats_all.top_albums.len(), 2);
        assert_eq!(stats_all.top_albums[0].artist, "Alpha");
        assert_eq!(stats_all.top_albums[0].play_count, 2);

        // Smart playlist rule evaluation + LIKE '%' wildcard escaping + SQL injection safety.
        let liked_and_played = db
            .create_smart_playlist(
                "Favorites 2+",
                &SmartPlaylistSpec {
                    match_all: true,
                    rules: vec![
                        SmartPlaylistRule::LikedOnly,
                        SmartPlaylistRule::MinPlayCount(2),
                    ],
                    sort_by: SmartPlaylistSort::MostPlayedDesc,
                    limit: Some(50),
                },
            )
            .expect("create smart playlist");
        assert_eq!(liked_and_played.track_count, 1);
        let loaded = db
            .get_smart_playlist_tracks(&liked_and_played.id)
            .expect("get tracks");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id.0, "t1");

        // '%' literal in genre only matches t1 ("100% Synth"), NOT Ambient/Classical!
        let wildcard_hits = db
            .evaluate_smart_playlist_spec(&SmartPlaylistSpec {
                match_all: true,
                rules: vec![SmartPlaylistRule::GenreContains("%".to_owned())],
                sort_by: SmartPlaylistSort::TitleAsc,
                limit: None,
            })
            .expect("wildcard eval");
        assert_eq!(wildcard_hits.len(), 1);
        assert_eq!(wildcard_hits[0].id.0, "t1");

        // SQL injection string bound safely as parameter without breaking schema or dropping tables.
        let sqli_hits = db
            .evaluate_smart_playlist_spec(&SmartPlaylistSpec {
                match_all: true,
                rules: vec![SmartPlaylistRule::GenreContains(
                    "Ambient'; DROP TABLE tracks; --".to_owned(),
                )],
                sort_by: SmartPlaylistSort::TitleAsc,
                limit: None,
            })
            .expect("sqli safe");
        assert!(sqli_hits.is_empty());
        assert_eq!(db.db_health().expect("tracks intact").track_count, 3);

        // AddedWithinDays + FormatEquals checks.
        let recent_mp3_or_flac = db
            .evaluate_smart_playlist_spec(&SmartPlaylistSpec {
                match_all: false,
                rules: vec![
                    SmartPlaylistRule::FormatEquals(AudioFormat::Mp3),
                    SmartPlaylistRule::AddedWithinDays(7),
                ],
                sort_by: SmartPlaylistSort::TitleAsc,
                limit: None,
            })
            .expect("or eval");
        assert_eq!(recent_mp3_or_flac.len(), 2);

        assert!(
            db.delete_smart_playlist(&liked_and_played.id)
                .expect("delete smart playlist")
        );
        assert!(db.list_smart_playlists().expect("empty").is_empty());
    }

    #[test]
    fn sequential_migrations_corrupt_scan_and_adversarial_fts_hardening() {
        let temp = tempfile::tempdir().expect("tempdir");

        // 1. Sequential file-backed SQLite upgrade 0001 -> 0002 -> 0003 -> 0004 preserving rows across all tables.
        let step_db_path = temp.path().join("sequential.db");
        {
            let mut db = LibraryDb::open(&step_db_path).expect("open");
            // Apply v1 raw first, insert track, playlist, and app_setting.
            let conn = rusqlite::Connection::open(&step_db_path).expect("raw v1");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at INTEGER NOT NULL);",
            )
            .expect("schema table");
            conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
                .expect("v1 sql");
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (1, '0001_initial', 100)",
                [],
            )
            .expect("v1 version");
            conn.execute(
                "INSERT INTO artists (id, name, created_at_unix, updated_at_unix) VALUES ('ar1', '夜明け Artist', 100, 100)",
                [],
            )
            .expect("artist");
            conn.execute(
                "INSERT INTO albums (id, title, artist_id, year, created_at_unix, updated_at_unix) VALUES ('al1', 'Midnight', 'ar1', 2026, 100, 100)",
                [],
            )
            .expect("album");
            conn.execute(
                "INSERT INTO tracks (id, provider_id, external_id, album_id, artist_id, title, artist, album, duration_ms, file_path, file_size, format, added_at_unix, updated_at_unix)
                 VALUES ('seq-1', 'local', '/seq.wav', 'al1', 'ar1', '夜明け Track 🎵', '夜明け Artist', 'Midnight', 5000, '/seq.wav', 1024, 'wav', 100, 100)",
                [],
            )
            .expect("track");
            conn.execute(
                "INSERT INTO playlists (id, name, description, created_at_unix, updated_at_unix) VALUES ('pl1', 'Keep Mix', 'Preserved', 100, 100)",
                [],
            )
            .expect("playlist");
            conn.execute(
                "INSERT INTO app_settings (key, value, updated_at_unix) VALUES ('lyrics.lrclib_enabled', 'false', 100)",
                [],
            )
            .expect("setting");
            drop(conn);

            assert_eq!(db.migrate().expect("upgrade v1 -> v5"), 5);
            assert_eq!(db.list_playlists().expect("playlists").len(), 1);
            assert_eq!(
                db.get_track(&TrackId("seq-1".to_owned()))
                    .expect("track")
                    .expect("exists")
                    .title,
                "夜明け Track 🎵"
            );
            assert!(!db.is_lrclib_enabled().expect("setting kept"));
        }

        // 2. Scan resilience against corrupt headers, zero-byte files, unknown extensions, Unicode & path separators.
        let scan_dir = temp.path().join("dirty_music");
        let cache_dir = temp.path().join("art_cache");
        fs::create_dir_all(&scan_dir).expect("mkdir");
        fs::write(scan_dir.join("zero.flac"), b"").expect("zero");
        fs::write(scan_dir.join("bad.mp3"), b"BADHEADER_NOT_VALID_AUDIO").expect("corrupt mp3");
        fs::write(scan_dir.join("readme.txt"), b"hello world").expect("txt");
        let good_wav = scan_dir.join("cjk_track.wav");
        write_synthetic_wav(&good_wav, 44_100, 120);

        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("星空 Nocturne 🎶".to_owned());
        tag.set_artist("水瀬 Synth".to_owned());
        tag.set_album("100%_Album_Test".to_owned());
        tag.set_genre("Ambient_100%".to_owned());
        tag.save_to_path(&good_wav, WriteOptions::default())
            .expect("save unicode tag");

        let scan_db_path = temp.path().join("scan_hardened.db");
        let mut sdb = LibraryDb::open(&scan_db_path).expect("open scan db");
        sdb.migrate().expect("migrate");
        sdb.add_library_root(&scan_dir).expect("add root");
        let summary = scan_library(&mut sdb, &cache_dir, None).expect("scan dirty folder");
        assert!(summary.scanned_files >= 1);
        assert_eq!(summary.errors, 0);

        // Windows backslash-style path normalization alongside POSIX slash track verification.
        let mut win_track = sample_track(
            "win-1",
            "CrossPlatform",
            "PathTester",
            r"C:\Music\Artist\track_01.flac",
        );
        win_track.genre = Some("Electronic".to_owned());
        sdb.upsert_track(&win_track).expect("upsert windows path");
        assert!(
            sdb.get_track_by_path(r"C:\Music\Artist\track_01.flac")
                .expect("lookup windows path")
                .is_some()
        );

        // 3. Adversarial FTS5 & SmartPlaylist fuzz queries must never return SQL/FTS syntax errors.
        let adversarial_queries = [
            "",
            "   \t\n  ",
            "\"unclosed",
            "AND OR NOT * ( ) : ^",
            "\0\u{0007}bad\"quote",
            "'; DROP TABLE tracks; --",
            "星空",
            "🎶",
            "Nocturne",
        ];
        for q in adversarial_queries {
            assert!(
                sdb.search_tracks_fts(q, 50).is_ok(),
                "search_tracks_fts errored on {q:?}"
            );
            assert!(
                sdb.search_albums_fts(q, 50).is_ok(),
                "search_albums_fts errored on {q:?}"
            );
            assert!(
                sdb.search_artists_fts(q, 50).is_ok(),
                "search_artists_fts errored on {q:?}"
            );
        }
        assert_eq!(sdb.search_tracks_fts("星空", 10).expect("cjk hit").len(), 1);
        assert!(
            sdb.evaluate_smart_playlist_spec(&SmartPlaylistSpec {
                match_all: true,
                rules: vec![SmartPlaylistRule::GenreContains("_100%".to_owned())],
                sort_by: SmartPlaylistSort::TitleAsc,
                limit: None,
            })
            .expect("escaped underscore & percent")
            .iter()
            .any(|t| t.title.contains("Nocturne"))
        );
    }

    #[test]
    fn compilation_album_grouping_case_variants_and_root_pruning_work_cleanly() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut db = LibraryDb::open_in_memory().expect("open mem");
        db.migrate().expect("migrate");

        // 1. Compilation with explicit album_artist unifies into one album across distinct artists.
        let mut t1 = sample_track("comp-1", "Track One", "Alice", "/music/va_tagged/01.flac");
        t1.album = "Midnight Anthology".to_owned();
        t1.album_artist = Some("Various Artists".to_owned());

        let mut t2 = sample_track("comp-2", "Track Two", "Bob", "/music/va_tagged/02.flac");
        t2.album = "Midnight Anthology".to_owned();
        t2.album_artist = Some("Various Artists".to_owned());
        db.upsert_track(&t1).expect("upsert comp-1");
        db.upsert_track(&t2).expect("upsert comp-2");

        // 2. Compilation without album_artist inside the same directory also unifies under "Various Artists",
        //    whereas a same-titled album in a DIFFERENT directory stays separate.
        let mut untagged1 = sample_track(
            "dir-comp-1",
            "OST Opening",
            "Composer One",
            "/music/ost_bundle/01.flac",
        );
        untagged1.album = "Solaris OST".to_owned();
        untagged1.album_artist = None;

        let mut untagged2 = sample_track(
            "dir-comp-2",
            "OST Finale",
            "Composer Two",
            "/music/ost_bundle/02.flac",
        );
        untagged2.album = "Solaris OST".to_owned();
        untagged2.album_artist = None;

        let mut separate_dir = sample_track(
            "sep-1",
            "Other Release",
            "Solo Band",
            "/music/solo_band/01.flac",
        );
        separate_dir.album = "Solaris OST".to_owned();
        separate_dir.album_artist = None;

        db.upsert_track(&untagged1).expect("upsert dir-comp-1");
        db.upsert_track(&untagged2).expect("upsert dir-comp-2");
        db.upsert_track(&separate_dir).expect("upsert separate dir");

        let albums = db.list_albums(50, 0).expect("list albums");
        assert_eq!(albums.len(), 3);
        let ost_va = albums
            .iter()
            .find(|a| a.title == "Solaris OST" && a.artist == "Various Artists")
            .expect("merged same-directory compilation under Various Artists");
        assert_eq!(ost_va.track_count, 2);
        let ost_solo = albums
            .iter()
            .find(|a| a.title == "Solaris OST" && a.artist == "Solo Band")
            .expect("separate directory album kept distinct");
        assert_eq!(ost_solo.track_count, 1);

        // 3. Capitalization variants of the same artist & album never cause primary-key collisions.
        let mut cap1 = sample_track("cap-1", "Aerodynamic", "Daft Punk", "/music/dp/01.flac");
        cap1.album = "Discovery".to_owned();
        cap1.album_artist = Some("Daft Punk".to_owned());
        let mut cap2 = sample_track("cap-2", "Digital Love", "daft punk", "/music/dp/02.flac");
        cap2.album = "discovery".to_owned();
        cap2.album_artist = Some("daft punk".to_owned());
        db.upsert_track(&cap1).expect("upsert cap-1");
        db.upsert_track(&cap2).expect("upsert cap-2");
        let dp_album = db
            .list_albums(50, 0)
            .expect("albums")
            .into_iter()
            .find(|a| a.title.eq_ignore_ascii_case("Discovery"))
            .expect("merged case-variant album");
        assert_eq!(dp_album.track_count, 2);

        // 4. Removing a configured library root prunes exclusive tracks & orphaned albums/artists.
        let root_a = temp.path().join("root_a");
        let root_b = temp.path().join("root_b");
        fs::create_dir_all(&root_a).expect("mkdir a");
        fs::create_dir_all(&root_b).expect("mkdir b");
        write_synthetic_wav(&root_a.join("a.wav"), 44_100, 80);
        write_synthetic_wav(&root_b.join("b.wav"), 44_100, 80);

        let mut fs_db = LibraryDb::open_in_memory().expect("fs mem");
        fs_db.migrate().expect("migrate");
        fs_db.add_library_root(&root_a).expect("add root a");
        fs_db.add_library_root(&root_b).expect("add root b");
        let cache_dir = temp.path().join("cache");
        let summary = scan_library(&mut fs_db, &cache_dir, None).expect("scan both roots");
        assert_eq!(summary.added, 2);

        let (removed_flag, deleted_count) = fs_db
            .remove_library_root_and_prune(&root_a)
            .expect("remove root a");
        assert!(removed_flag);
        assert_eq!(deleted_count, 1);
        let remaining = fs_db
            .list_tracks(10, 0, TrackSort::TitleAsc)
            .expect("remaining");
        assert_eq!(remaining.len(), 1);
        assert!(remaining[0].file_path.contains("root_b"));
    }

    fn parse_hex_lightness(hex: &str) -> f32 {
        assert_eq!(hex.len(), 7);
        assert!(hex.starts_with('#'));
        let r = u8::from_str_radix(&hex[1..3], 16).expect("r hex") as f32 / 255.0;
        let g = u8::from_str_radix(&hex[3..5], 16).expect("g hex") as f32 / 255.0;
        let b = u8::from_str_radix(&hex[5..7], 16).expect("b hex") as f32 / 255.0;
        (r.max(g).max(b) + r.min(g).min(b)) * 0.5
    }

    #[test]
    fn migration_v4_to_v5_preserves_tracks_and_backfills_radio_setting() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_file = temp.path().join("upgrade_v4_to_v5.db");
        {
            let conn = rusqlite::Connection::open(&db_file).expect("open raw sqlite");
            conn.execute_batch(
                "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at INTEGER NOT NULL);",
            )
            .expect("schema table");
            conn.execute_batch(include_str!("../migrations/0001_initial.sql"))
                .expect("v1");
            conn.execute_batch(include_str!(
                "../migrations/0002_library_scanner_and_likes.sql"
            ))
            .expect("v2");
            conn.execute_batch(include_str!("../migrations/0003_provider_configs.sql"))
                .expect("v3");
            conn.execute_batch(include_str!("../migrations/0004_advanced_features.sql"))
                .expect("v4");
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (4, '0004_advanced_features', 400)",
                [],
            )
            .expect("record v4");
            conn.execute(
                "INSERT INTO tracks (id, provider_id, external_id, title, artist, album, duration_ms, file_path, file_size, format, added_at_unix, updated_at_unix)
                 VALUES ('v4-trk', 'local', '/v4.flac', 'V4 Song', 'V4 Artist', 'V4 Album', 180000, '/v4.flac', 2048, 'flac', 400, 400)",
                [],
            )
            .expect("insert v4 track");
        }

        let mut db = LibraryDb::open(&db_file).expect("open upgraded db");
        assert_eq!(db.schema_version().expect("v4 before migrate"), 4);
        assert_eq!(db.migrate().expect("upgrade v4 -> v5"), 5);
        assert!(
            !db.is_autoplay_radio_enabled()
                .expect("default autoplay radio off")
        );

        db.set_autoplay_radio_enabled(true)
            .expect("enable autoplay radio");
        assert!(db.is_autoplay_radio_enabled().expect("persisted on"));

        let track = db
            .get_track(&TrackId("v4-trk".to_owned()))
            .expect("query track")
            .expect("v4 track survived");
        assert_eq!(track.title, "V4 Song");
        assert!(track.dominant_color_hex.is_none());
        assert!(track.secondary_color_hex.is_none());
    }

    #[test]
    fn extract_cover_palette_clamps_extreme_brightness_and_backfills_colors() {
        let white_img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(32, 32, Rgba([255, 255, 255, 255])));
        let (white_dom, white_sec) = extract_cover_palette(&white_img);
        let white_l = parse_hex_lightness(&white_dom);
        assert!(
            (0.24..=0.58).contains(&white_l),
            "white image lightness should clamp cleanly, got {white_dom} (L={white_l})"
        );
        assert_eq!(white_sec.len(), 7);

        let black_img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(32, 32, Rgba([0, 0, 0, 255])));
        let (black_dom, _) = extract_cover_palette(&black_img);
        let black_l = parse_hex_lightness(&black_dom);
        assert!(
            (0.24..=0.58).contains(&black_l),
            "black image lightness should clamp cleanly, got {black_dom} (L={black_l})"
        );

        let cyan_img = DynamicImage::ImageRgba8(RgbaImage::from_fn(64, 64, |x, _| {
            if x < 48 {
                Rgba([20, 184, 166, 255])
            } else {
                Rgba([244, 63, 94, 255])
            }
        }));
        let (dom, sec) = extract_cover_palette(&cyan_img);
        assert_ne!(dom, sec);
        assert!((0.28..=0.58).contains(&parse_hex_lightness(&dom)));

        let mut raw_png = Vec::new();
        cyan_img
            .write_to(&mut Cursor::new(&mut raw_png), ImageFormat::Png)
            .expect("png");
        let temp = tempfile::tempdir().expect("tempdir");
        let wav_path = temp.path().join("colorful.wav");
        write_synthetic_wav(&wav_path, 44_100, 100);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Chromatic Pulse".to_owned());
        tag.set_artist("Colorist".to_owned());
        tag.set_album("Prism".to_owned());
        tag.push_picture(
            Picture::unchecked(raw_png)
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        tag.save_to_path(&wav_path, WriteOptions::default())
            .expect("save art tag");

        let mut db = LibraryDb::open_in_memory().expect("open");
        db.migrate().expect("migrate");
        db.add_library_root(temp.path()).expect("add root");
        let summary = scan_library(&mut db, &temp.path().join("cache"), None).expect("scan");
        assert_eq!(summary.added, 1);

        let scanned = db
            .list_tracks(10, 0, TrackSort::TitleAsc)
            .expect("tracks")
            .pop()
            .expect("one track");
        assert!(scanned.dominant_color_hex.is_some());
        assert!(scanned.secondary_color_hex.is_some());
        let album = db
            .get_track_album(&scanned.id)
            .expect("album")
            .expect("exists");
        assert_eq!(album.dominant_color_hex, scanned.dominant_color_hex);
    }

    #[test]
    fn generate_track_radio_ranks_similarity_and_respects_exclusions() {
        let mut db = LibraryDb::open_in_memory().expect("open");
        db.migrate().expect("migrate");

        let mut seed = sample_track("seed", "Midnight Run", "Synth Band", "/music/seed.flac");
        seed.genre = Some("Synthwave".to_owned());
        seed.year = Some(2022);
        seed.album = "Neon Dreams".to_owned();

        let mut best_match = sample_track("t-best", "Cyber Dawn", "Other Neon", "/music/best.flac");
        best_match.genre = Some("Synthwave".to_owned());
        best_match.year = Some(2023);
        best_match.album = "Horizon".to_owned();
        best_match.is_liked = true;

        let mut same_artist =
            sample_track("t-artist", "Night Echo", "Synth Band", "/music/art.flac");
        same_artist.genre = Some("Synthwave".to_owned());
        same_artist.year = Some(2021);
        same_artist.album = "Earlier".to_owned();

        let mut excluded_match =
            sample_track("t-excl", "Skip Me", "Synth Band", "/music/excl.flac");
        excluded_match.genre = Some("Synthwave".to_owned());

        let mut unrelated =
            sample_track("t-far", "Baroque Fugue", "Chamber", "/music/baroque.flac");
        unrelated.genre = Some("Classical".to_owned());
        unrelated.year = Some(1975);
        unrelated.duration_ms = 620_000;
        unrelated.album = "Cathedral".to_owned();

        for track in [
            &seed,
            &best_match,
            &same_artist,
            &excluded_match,
            &unrelated,
        ] {
            db.upsert_track(track).expect("upsert");
        }

        let radio = db
            .generate_track_radio(&seed, &[TrackId("t-excl".to_owned())], 5)
            .expect("generate radio");
        let ids: Vec<&str> = radio.iter().map(|t| t.id.as_str()).collect();
        assert!(!ids.contains(&"seed"));
        assert!(!ids.contains(&"t-excl"));
        assert_eq!(ids.len(), 3);
        // Unrelated classical track should rank last compared to matching Synthwave tracks.
        assert_eq!(ids.last().copied(), Some("t-far"));
    }

    #[test]
    fn m3u8_export_and_import_round_trip_preserves_order_and_skips_missing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let music_dir = temp.path().join("music");
        fs::create_dir_all(&music_dir).expect("mkdir");
        let wav_a = music_dir.join("01 First.wav");
        let wav_b = music_dir.join("02 Second Space.wav");
        write_synthetic_wav(&wav_a, 44_100, 120);
        write_synthetic_wav(&wav_b, 44_100, 150);

        let mut db = LibraryDb::open_in_memory().expect("open");
        db.migrate().expect("migrate");
        db.add_library_root(&music_dir).expect("add root");
        scan_library(&mut db, &temp.path().join("cache"), None).expect("scan");
        let indexed = db
            .list_tracks(10, 0, TrackSort::TitleAsc)
            .expect("list tracks");
        assert_eq!(indexed.len(), 2);

        let pl = db
            .create_playlist("Roadtrip Mix", Some("Favorite drives"))
            .expect("create playlist");
        db.add_track_to_playlist(&pl.id, &indexed[1].id)
            .expect("add b first");
        db.add_track_to_playlist(&pl.id, &indexed[0].id)
            .expect("add a second");

        let m3u_path = temp.path().join("roadtrip.m3u8");
        let exported = export_playlist_m3u8(&db, &pl.id, &m3u_path).expect("export m3u8");
        assert_eq!(exported, 2);
        let raw_m3u = fs::read_to_string(&m3u_path).expect("read exported m3u8");
        assert!(raw_m3u.starts_with("#EXTM3U"));
        assert!(raw_m3u.contains("#PLAYLIST:Roadtrip Mix"));

        // Append a missing track line and test relative + file URI resolution on import.
        let encoded_uri = indexed[0].file_path.replace(' ', "%20");
        let augmented = format!(
            "#EXTM3U\n#PLAYLIST:Imported Roadtrip\n{}\nfile://{encoded_uri}\n/nonexistent/missing.flac\n",
            indexed[1].file_path,
        );
        let import_path = temp.path().join("import_test.m3u8");
        fs::write(&import_path, augmented).expect("write import m3u8");

        let imported =
            import_playlist_m3u8(&mut db, &import_path, None, None).expect("import m3u8");
        assert_eq!(imported.playlist.name, "Imported Roadtrip");
        assert_eq!(imported.matched_tracks, 2);
        assert_eq!(imported.skipped_entries, 1);

        let imported_tracks = db
            .get_playlist_tracks(&imported.playlist.id)
            .expect("playlist tracks");
        assert_eq!(imported_tracks.len(), 2);
        assert_eq!(imported_tracks[0].id, indexed[1].id);
        assert_eq!(imported_tracks[1].id, indexed[0].id);
    }
}
