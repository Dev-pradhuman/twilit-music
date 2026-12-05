//! Core domain types, errors, OS path resolution, logging, and provider traits for `twilit-music`.

pub mod dsp;
pub mod error;
pub mod event;
pub mod id;
pub mod logging;
pub mod lyrics;
pub mod model;
pub mod paths;
pub mod provider;
pub mod smart_playlist;
pub mod stats;

pub use dsp::{
    AudioDspSettings, EQ_BAND_COUNT, EQ_CENTER_FREQS_HZ, EQ_MAX_DB, EQ_MIN_DB, EqPreset,
    EqSettings, MAX_CROSSFADE_MS, ReplayGainInfo, ReplayGainMode,
};
pub use error::{AppError, CoreError, redact_sensitive_url};
pub use event::DomainEvent;
pub use id::{AlbumId, ArtistId, PlaylistId, ProviderId, TrackId};
pub use logging::init_tracing;
pub use lyrics::{LyricLine, TrackLyrics};
pub use model::{
    AlbumSummary, ArtistSummary, AudioFormat, AudioSignalPath, CanonicalTrack, HealthStatus,
    PlaybackSnapshot, PlaybackState, Playlist, QueueItem, RepeatMode,
};
pub use paths::AppPaths;
pub use provider::{
    AudiusConfig, AutoplayRadioProvider, LocalFileStreamResolver, MusicProvider,
    ProviderCapabilities, ProviderKind, ProviderStatus, StreamResolver, StreamSource,
    SubsonicConfigInput,
};
pub use smart_playlist::{SmartPlaylist, SmartPlaylistRule, SmartPlaylistSort, SmartPlaylistSpec};
pub use stats::{AlbumPlayStat, ArtistPlayStat, ListeningStats, TrackPlayStat};

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn sample_track() -> CanonicalTrack {
        CanonicalTrack {
            id: TrackId("track-1".to_owned()),
            provider_id: ProviderId::local(),
            external_id: "/music/test.flac".to_owned(),
            title: "Nocturne".to_owned(),
            artist: "Test Artist".to_owned(),
            album: "Midnight Tests".to_owned(),
            album_artist: Some("Test Artist".to_owned()),
            track_number: Some(1),
            disc_number: Some(1),
            duration_ms: 185_000,
            genre: Some("Ambient".to_owned()),
            year: Some(2026),
            file_path: "/music/test.flac".to_owned(),
            file_size: 12_345_678,
            bitrate_kbps: Some(920),
            sample_rate_hz: Some(44_100),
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

    #[test]
    fn healthy_status_reports_expected_metadata() {
        let health = HealthStatus::healthy();
        assert_eq!(health.app, "twilit-music");
        assert_eq!(health.status, "ok");
        assert!(!health.core_version.is_empty());
    }

    #[test]
    fn strong_ids_validate_non_empty_and_trim() {
        assert!(TrackId::new("   ").is_err());
        let id = TrackId::new("  abc-123  ").expect("valid id");
        assert_eq!(id.as_str(), "abc-123");
        assert_eq!(ProviderId::local().as_str(), "local");
    }

    #[test]
    fn core_error_maps_to_serializable_app_error() {
        let err = CoreError::NotFound("missing track".to_owned());
        let dto = AppError::from(&err);
        assert_eq!(dto.code, "NOT_FOUND");
        assert!(dto.recoverable);
        assert!(dto.message.contains("missing track"));

        let json = serde_json::to_string(&dto).expect("serialize AppError");
        assert!(json.contains("\"code\":\"NOT_FOUND\""));
        assert!(json.contains("\"recoverable\":true"));
    }

    #[test]
    fn redact_sensitive_url_strips_tokens_salts_and_passwords() {
        let wrapped = "error sending request for url (https://music.example.com/rest/stream.view?u=alice&t=secret_md5_token&s=saltsalt&p=rawpass&password=pw2&token=tok_val_999&api_key=key123&id=trk-1): tcp reset";
        let scrubbed = redact_sensitive_url(wrapped);
        assert!(scrubbed.contains("u=alice"));
        assert!(scrubbed.contains("id=trk-1"));
        assert!(scrubbed.contains("t=[REDACTED]"));
        assert!(scrubbed.contains("s=[REDACTED]"));
        assert!(scrubbed.contains("p=[REDACTED]"));
        assert!(scrubbed.contains("password=[REDACTED]"));
        assert!(scrubbed.contains("token=[REDACTED]"));
        assert!(scrubbed.contains("api_key=[REDACTED]"));
        for secret in [
            "secret_md5_token",
            "saltsalt",
            "rawpass",
            "pw2",
            "tok_val_999",
            "key123",
        ] {
            assert!(!scrubbed.contains(secret), "secret leaked: {secret}");
        }

        let app_err = AppError::new("PROVIDER_ERROR", wrapped, true);
        assert!(!app_err.message.contains("secret_md5_token"));
        assert!(!app_err.message.contains("saltsalt"));
    }

    #[test]
    fn domain_models_and_events_serialize_cleanly() {
        let track = sample_track();
        let snapshot = PlaybackSnapshot {
            state: PlaybackState::Playing,
            current_track: Some(track.clone()),
            position_ms: 42_000,
            duration_ms: 185_000,
            volume: 0.85,
            muted: false,
            shuffle: false,
            repeat_mode: RepeatMode::All,
            queue_len: 3,
            current_index: Some(0),
        };
        let snap_json = serde_json::to_string(&snapshot).expect("serialize PlaybackSnapshot");
        assert!(snap_json.contains("\"repeatMode\":\"all\""));
        assert!(snap_json.contains("\"durationMs\":185000"));

        let event = DomainEvent::PlaybackPosition {
            position_ms: 42_000,
            duration_ms: 185_000,
        };
        let event_json = serde_json::to_string(&event).expect("serialize DomainEvent");
        assert!(event_json.contains("\"type\":\"playbackPosition\""));
        assert!(event_json.contains("\"positionMs\":42000"));
        assert_eq!(
            AudioFormat::from_str("FLAC").expect("infallible"),
            AudioFormat::Flac
        );
        assert_eq!(track.format.as_str(), "flac");
    }

    #[test]
    fn app_paths_resolve_and_create_directories() {
        let resolved = AppPaths::resolve().expect("AppPaths::resolve should succeed on Linux");
        assert!(resolved.db_path.ends_with("library.db"));
        assert!(resolved.artwork_cache_dir.ends_with("artwork"));

        let temp = tempfile::tempdir().expect("create tempdir");
        let custom = AppPaths::from_base_dir(temp.path());
        custom.ensure_dirs().expect("ensure_dirs should succeed");
        assert!(custom.config_dir.is_dir());
        assert!(custom.data_dir.is_dir());
        assert!(custom.cache_dir.is_dir());
        assert!(custom.log_dir.is_dir());
        assert!(custom.artwork_cache_dir.is_dir());
    }

    #[test]
    fn init_tracing_is_idempotent_and_non_panicking() {
        let _first = init_tracing(Some("warn"));
        let second = init_tracing(Some("debug"));
        assert!(!second);
    }
}
