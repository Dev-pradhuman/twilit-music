//! Pluggable music providers crate for `twilit-music`.
//!
//! v0.1 provides `LocalProvider` backed by `twilit-library`.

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
            items.push(QueueItem {
                queue_item_id: format!("local:{idx}:{}", track.id.as_str()),
                track,
                added_by_user: true,
            });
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
    use super::LocalProvider;
    use std::fs::File;
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use twilit_core::{
        AudioFormat, CanonicalTrack, MusicProvider, ProviderId, StreamSource, TrackId,
    };
    use twilit_library::LibraryDb;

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
            is_liked: false,
            added_at_unix: 10,
            updated_at_unix: 10,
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
}
