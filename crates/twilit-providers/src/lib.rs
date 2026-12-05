//! Pluggable music providers crate for `twilit-music`.
//!
//! Provides offline-default `LocalProvider` plus opt-in `AudiusProvider` and
//! `SubsonicProvider` orchestrated behind `ProviderRegistry`.

pub mod artwork_proxy;
pub mod audius;
pub mod registry;
pub mod secrets;
pub mod subsonic;

pub use artwork_proxy::ArtworkProxy;
pub use audius::{AudiusProvider, DEFAULT_AUDIUS_BASE_URL};
pub use registry::ProviderRegistry;
pub use secrets::{MemorySecretStore, OsKeyringSecretStore, SecretStore};
pub use subsonic::{
    SUBSONIC_SECRET_KEY, SUBSONIC_SECRET_SERVICE, SubsonicProvider, compute_subsonic_token,
    generate_salt, normalize_server_url,
};

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use twilit_core::{
    CanonicalTrack, CoreError, MusicProvider, ProviderCapabilities, ProviderId, QueueItem,
    StreamSource, TrackId,
};
use twilit_library::{LibraryDb, LibraryError};

/// Local filesystem and SQLite library implementation of [`MusicProvider`].
#[derive(Debug, Clone)]
pub struct LocalProvider {
    id: ProviderId,
    db: Arc<Mutex<LibraryDb>>,
}

impl LocalProvider {
    /// Creates a `LocalProvider` backed by a shared `LibraryDb` instance.
    #[must_use]
    pub fn new(db: Arc<Mutex<LibraryDb>>) -> Self {
        Self {
            id: ProviderId::local(),
            db,
        }
    }

    /// Resolves ordered `TrackId`s into playable `QueueItem`s, validating local file presence.
    pub fn resolve_queue_items(&self, track_ids: &[TrackId]) -> Result<Vec<QueueItem>, CoreError> {
        let mut items = Vec::with_capacity(track_ids.len());
        let guard = self
            .db
            .lock()
            .map_err(|_| CoreError::Storage("library database lock poisoned".to_owned()))?;

        for (idx, id) in track_ids.iter().enumerate() {
            let track = guard
                .get_track(id)
                .map_err(map_library_err)?
                .ok_or_else(|| CoreError::NotFound(format!("track {}", id.as_str())))?;
            let path = Path::new(&track.file_path);
            if !path.is_file() {
                return Err(CoreError::NotFound(format!(
                    "audio file missing on disk: {}",
                    track.file_path
                )));
            }
            items.push(QueueItem::from_track(
                format!("local:{idx}:{}", track.id.as_str()),
                track,
                true,
            ));
        }
        Ok(items)
    }

    fn lookup_track(&self, external_id: &str) -> Result<Option<CanonicalTrack>, CoreError> {
        let guard = self
            .db
            .lock()
            .map_err(|_| CoreError::Storage("library database lock poisoned".to_owned()))?;

        if let Some(track) = guard
            .get_track(&TrackId(external_id.to_owned()))
            .map_err(map_library_err)?
        {
            return Ok(Some(track));
        }

        guard
            .get_track_by_path(external_id)
            .map_err(map_library_err)
    }
}

impl MusicProvider for LocalProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn display_name(&self) -> &str {
        "Local Library"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_search: true,
            supports_browse: true,
            supports_playlists: true,
            supports_streaming: false,
            requires_network: false,
            supports_offline_cache: true,
        }
    }

    fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<CanonicalTrack>, CoreError> {
        let guard = self
            .db
            .lock()
            .map_err(|_| CoreError::Storage("library database lock poisoned".to_owned()))?;
        guard
            .search_tracks_fts(query, limit)
            .map_err(map_library_err)
    }

    fn get_track(&self, external_id: &str) -> Result<Option<CanonicalTrack>, CoreError> {
        self.lookup_track(external_id)
    }

    fn resolve_stream(&self, external_id: &str) -> Result<StreamSource, CoreError> {
        let track = self
            .lookup_track(external_id)?
            .ok_or_else(|| CoreError::NotFound(format!("track '{external_id}' not found")))?;

        let path = PathBuf::from(&track.file_path);
        if !path.is_file() {
            return Err(CoreError::NotFound(format!(
                "local audio file missing: {}",
                path.display()
            )));
        }
        Ok(StreamSource::LocalFile(path))
    }
}

fn map_library_err(err: LibraryError) -> CoreError {
    match err {
        LibraryError::Core(core_err) => core_err,
        LibraryError::NotFound(msg) => CoreError::NotFound(msg),
        LibraryError::InvalidInput(msg) => CoreError::InvalidInput(msg),
        LibraryError::Io(io_err) => CoreError::Io(io_err),
        other => CoreError::Storage(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::{LocalProvider, MemorySecretStore, ProviderRegistry, compute_subsonic_token};
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
    use std::fs::File;
    use std::io::{BufRead, BufReader, Cursor, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use twilit_core::{
        AudioFormat, CanonicalTrack, MusicProvider, ProviderId, StreamResolver, StreamSource,
        SubsonicConfigInput, TrackId,
    };
    use twilit_library::{LibraryDb, resolve_artwork_path};

    fn synthetic_png_bytes() -> Vec<u8> {
        let mut img = RgbaImage::new(64, 64);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = Rgba([(x * 4) as u8, (y * 4) as u8, 220, 255]);
        }
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("encode png");
        out
    }

    #[test]
    fn local_provider_searches_and_resolves_local_file_streams() {
        let temp = tempfile::tempdir().expect("tempdir");
        let audio_file = temp.path().join("track.wav");
        {
            let mut f = File::create(&audio_file).expect("create file");
            f.write_all(b"RIFF").expect("write placeholder bytes");
        }
        let path_str = audio_file.to_string_lossy().into_owned();

        let mut db = LibraryDb::open_in_memory().expect("open memory db");
        db.migrate().expect("migrate");
        let track = CanonicalTrack {
            id: TrackId("trk-local-1".to_owned()),
            provider_id: ProviderId::local(),
            external_id: path_str.clone(),
            title: "Midnight Resonance".to_owned(),
            artist: "Local Artist".to_owned(),
            album: "Local Album".to_owned(),
            album_artist: None,
            track_number: Some(1),
            disc_number: Some(1),
            duration_ms: 1_000,
            genre: None,
            year: Some(2026),
            file_path: path_str,
            file_size: 4,
            bitrate_kbps: None,
            sample_rate_hz: Some(44_100),
            format: AudioFormat::Wav,
            artwork_hash: None,
            dominant_color_hex: None,
            secondary_color_hex: None,
            is_liked: false,
            added_at_unix: 10,
            updated_at_unix: 10,
            replay_gain: None,
        };
        db.upsert_track(&track).expect("upsert track");

        let provider = LocalProvider::new(Arc::new(Mutex::new(db)));
        assert_eq!(provider.id().as_str(), "local");
        let caps = provider.capabilities();
        assert!(caps.supports_search && caps.supports_browse && caps.supports_playlists);
        assert!(!caps.requires_network);

        let hits = provider.search_tracks("Midnight", 10).expect("search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, track.id);

        let stream = provider
            .resolve_stream(track.id.as_str())
            .expect("resolve stream");
        assert_eq!(stream, StreamSource::LocalFile(audio_file.clone()));

        let queue = provider
            .resolve_queue_items(std::slice::from_ref(&track.id))
            .expect("resolve queue");
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].track.file_path, track.file_path);

        std::fs::remove_file(&audio_file).expect("remove audio file");
        assert!(provider.resolve_stream(track.id.as_str()).is_err());
    }

    #[test]
    fn disabled_providers_make_zero_network_calls_and_resolve_audius_subsonic_when_enabled() {
        let temp = tempfile::tempdir().expect("tempdir");
        let cache_dir = temp.path().join("artwork");
        let mut db = LibraryDb::open_in_memory().expect("open memory db");
        db.migrate().expect("migrate");
        let db_arc = Arc::new(Mutex::new(db));
        let secrets = Arc::new(MemorySecretStore::new());
        let registry =
            ProviderRegistry::new(Arc::clone(&db_arc), secrets.clone(), cache_dir.clone())
                .expect("init registry");

        // Offline-by-default: Audius and Subsonic must be disabled & reject calls with zero HTTP traffic.
        let statuses = registry.list_statuses().expect("list statuses");
        assert!(
            statuses
                .iter()
                .any(|s| s.id.as_str() == "audius" && !s.enabled)
        );
        assert!(
            statuses
                .iter()
                .any(|s| s.id.as_str() == "subsonic" && !s.enabled)
        );
        assert!(
            registry
                .search_tracks(&ProviderId("audius".to_owned()), "synth", 10)
                .is_err()
        );
        assert!(
            registry
                .search_tracks(&ProviderId("subsonic".to_owned()), "synth", 10)
                .is_err()
        );

        let png = synthetic_png_bytes();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        listener.set_nonblocking(true).expect("set nonblocking");
        let addr = listener.local_addr().expect("mock addr");
        let requests = Arc::new(AtomicUsize::new(0));
        let req_counter = Arc::clone(&requests);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_srv = Arc::clone(&stop);
        let base = format!("http://{addr}");
        let base_srv = base.clone();

        let server = std::thread::spawn(move || {
            while !stop_srv.load(Ordering::Acquire) {
                let mut sock = match listener.accept() {
                    Ok((sock, _)) => sock,
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    Err(_) => break,
                };
                let _ = sock.set_nonblocking(false);
                req_counter.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(sock.try_clone().expect("clone sock"));
                let mut req_line = String::new();
                let _ = reader.read_line(&mut req_line);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                }

                if req_line.contains("/audius/tracks/search") {
                    let body = format!(
                        r#"{{"data":[{{"id":"aud-1","title":"Neon Pulse","duration":180,"genre":"Electronic","user":{{"name":"Twilit Synth"}},"artwork":{{"480x480":"{base_srv}/cover.png"}}}}]}}"#
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else if req_line.contains("/audius/tracks/trending") {
                    let body = r#"{"data":[{"id":"aud-2","title":"Trending Waves","duration":95,"genre":"Ambient","user":{"name":"Aether"}}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else if req_line.contains("/cover.png") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        png.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes());
                    let _ = sock.write_all(&png);
                } else if req_line.contains("/rest/ping.view") {
                    // Validate salted MD5 auth query param format: s=<salt> & t=md5(password + salt).
                    assert!(req_line.contains("u=alice"));
                    assert!(req_line.contains("t="));
                    assert!(req_line.contains("s="));
                    let body = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else if req_line.contains("/rest/search3.view") {
                    let body = r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"sub-42","title":"Navidrome Echo","artist":"Sub Artist","album":"Server Vault","duration":205,"suffix":"flac"}]}}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes());
                }
            }
        });

        assert_eq!(requests.load(Ordering::SeqCst), 0);

        // Audius flow: configure -> search (caches remote PNG via BLAKE3) -> browse -> lazy stream URL.
        registry
            .configure_audius(true, &format!("{base}/audius"))
            .expect("enable audius");
        let aud_hits = registry
            .search_tracks(&ProviderId("audius".to_owned()), "neon", 10)
            .expect("search audius");
        assert_eq!(aud_hits.len(), 1);
        assert_eq!(aud_hits[0].title, "Neon Pulse");
        let art_hash = aud_hits[0]
            .artwork_hash
            .as_deref()
            .expect("cached remote cover art hash");
        assert!(resolve_artwork_path(&cache_dir, art_hash).is_some());

        let trending = registry
            .browse_tracks(&ProviderId("audius".to_owned()), 10)
            .expect("browse audius");
        assert_eq!(trending.len(), 1);
        assert_eq!(trending[0].title, "Trending Waves");

        let aud_stream = registry
            .resolve_stream(&ProviderId("audius".to_owned()), "aud-1")
            .expect("resolve audius stream");
        assert_eq!(
            aud_stream,
            StreamSource::HttpStream {
                url: format!("{base}/audius/tracks/aud-1/stream?app_name=twilit-music"),
                headers: Vec::new(),
            }
        );

        // Subsonic flow: salted MD5 auth, keyring-only secret (absent from SQLite), ping, search, lazy stream URL.
        assert_eq!(
            compute_subsonic_token("sesame", "saltsalt"),
            "8ec342e2ec7601f859890c6d5503415c"
        );
        assert_eq!(
            compute_subsonic_token("sesame", "c19b2d"),
            "26719a1196d2a940705a59634eb18eab"
        );
        registry
            .configure_subsonic(&SubsonicConfigInput {
                server_url: base.clone(),
                username: "alice".to_owned(),
                password: "secret-password".to_owned(),
            })
            .expect("configure subsonic");
        let persisted_sub = db_arc
            .lock()
            .expect("lock")
            .get_provider_config("subsonic")
            .expect("query config")
            .expect("row exists");
        assert_eq!(persisted_sub.username.as_deref(), Some("alice"));
        assert!(persisted_sub.enabled);

        let tested = registry
            .test_connection(&ProviderId("subsonic".to_owned()))
            .expect("ping subsonic");
        assert!(tested.connected);

        let sub_hits = registry
            .search_tracks(&ProviderId("subsonic".to_owned()), "echo", 5)
            .expect("search3");
        assert_eq!(sub_hits.len(), 1);
        assert_eq!(sub_hits[0].format, AudioFormat::Flac);

        let sub_stream = registry
            .resolve_stream(&ProviderId("subsonic".to_owned()), "sub-42")
            .expect("resolve subsonic stream");
        assert!(matches!(sub_stream, StreamSource::HttpStream { .. }));
        if let StreamSource::HttpStream { url, .. } = sub_stream {
            assert!(url.starts_with(&format!("{base}/rest/stream.view?id=sub-42")));
            assert!(url.contains("&u=alice&t="));
            assert!(!url.contains("secret-password"));
        }

        stop.store(true, Ordering::Release);
        let _ = server.join();
    }

    #[test]
    fn subsonic_errors_redact_salted_tokens_salts_and_passwords() {
        use std::net::TcpListener;
        use twilit_core::AppError;

        // Grab an ephemeral unused loopback port so reqwest immediately fails connecting with URL details.
        let closed_port = {
            let l = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
            l.local_addr().expect("addr").port()
        };

        let temp = tempfile::tempdir().expect("tempdir");
        let mut db = LibraryDb::open_in_memory().expect("open memory db");
        db.migrate().expect("migrate");
        let db_arc = Arc::new(Mutex::new(db));
        let registry = ProviderRegistry::new(
            db_arc,
            Arc::new(MemorySecretStore::new()),
            temp.path().to_path_buf(),
        )
        .expect("registry");

        let super_secret = "ultra-secret-passphrase-987";
        registry
            .configure_subsonic(&SubsonicConfigInput {
                server_url: format!("http://127.0.0.1:{closed_port}"),
                username: "alice".to_owned(),
                password: super_secret.to_owned(),
            })
            .expect("configure subsonic");

        let status = registry
            .test_connection(&ProviderId("subsonic".to_owned()))
            .expect("test connection handles connection failure cleanly");
        assert!(!status.connected);
        let err_msg = status.last_error.expect("last_error populated");
        assert!(!err_msg.contains(super_secret));
        if err_msg.contains("t=") {
            assert!(err_msg.contains("t=[REDACTED]"));
        }
        if err_msg.contains("s=") {
            assert!(err_msg.contains("s=[REDACTED]"));
        }

        let ping_err = registry
            .search_tracks(&ProviderId("subsonic".to_owned()), "song", 5)
            .expect_err("closed port errors");
        let core_msg = ping_err.to_string();
        assert!(!core_msg.contains(super_secret));
        if core_msg.contains("t=") {
            assert!(core_msg.contains("t=[REDACTED]"));
        }
        if core_msg.contains("s=") {
            assert!(core_msg.contains("s=[REDACTED]"));
        }
        let app_err = AppError::from(&ping_err);
        assert!(!app_err.message.contains(super_secret));
        if app_err.message.contains("t=") {
            assert!(app_err.message.contains("t=[REDACTED]"));
        }
    }
}
