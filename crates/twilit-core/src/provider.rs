//! Pluggable `MusicProvider` trait boundary, lazy `StreamResolver`, and provider config DTOs.

use crate::{CanonicalTrack, CoreError, ProviderId, TrackId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// Supported catalog provider implementations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ProviderKind {
    Local,
    Audius,
    Subsonic,
}

impl ProviderKind {
    /// Canonical storage key for the provider kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Audius => "audius",
            Self::Subsonic => "subsonic",
        }
    }
}

/// Capability flags advertised by a `MusicProvider` implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProviderCapabilities {
    pub supports_search: bool,
    pub supports_browse: bool,
    pub supports_playlists: bool,
    pub supports_streaming: bool,
    pub requires_network: bool,
    pub supports_offline_cache: bool,
}

/// Public, non-secret status summary exposed to thin UI settings views.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProviderStatus {
    pub id: ProviderId,
    pub kind: ProviderKind,
    pub display_name: String,
    pub enabled: bool,
    pub requires_network: bool,
    pub configured: bool,
    pub base_url: Option<String>,
    pub username: Option<String>,
    pub connected: bool,
    pub last_error: Option<String>,
    pub capabilities: ProviderCapabilities,
}

/// Write-only input payload for configuring an OpenSubsonic / Navidrome / Jellyfin server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SubsonicConfigInput {
    pub server_url: String,
    pub username: String,
    pub password: String,
}

/// Configuration DTO for the opt-in public Audius streaming provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AudiusConfig {
    pub enabled: bool,
    pub base_url: String,
}

/// Resolved audio stream handle consumed by `twilit-audio` without leaking provider details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamSource {
    /// Local filesystem audio asset.
    LocalFile(PathBuf),
    /// Remote HTTP/HTTPS stream resolved lazily for opt-in streaming providers.
    HttpStream {
        /// Stream target URL.
        url: String,
        /// Optional HTTP request headers (e.g., auth token from OS keyring).
        headers: Vec<(String, String)>,
    },
}

/// Lazy audio stream resolver invoked right before container decoding starts.
pub trait StreamResolver: Send + Sync {
    /// Resolves a playable `StreamSource` for a `(provider_id, external_id)` pair.
    fn resolve_stream(
        &self,
        provider_id: &ProviderId,
        external_id: &str,
    ) -> Result<StreamSource, CoreError>;
}

/// Standalone offline-only `StreamResolver` handling local filesystem tracks.
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalFileStreamResolver;

impl StreamResolver for LocalFileStreamResolver {
    fn resolve_stream(
        &self,
        provider_id: &ProviderId,
        external_id: &str,
    ) -> Result<StreamSource, CoreError> {
        if provider_id.as_str() != "local" {
            return Err(CoreError::Provider {
                provider: provider_id.as_str().to_owned(),
                message: "no stream resolver registered for external provider".to_owned(),
            });
        }
        let path = Path::new(external_id);
        if !path.is_file() {
            return Err(CoreError::NotFound(format!(
                "local audio file missing: {}",
                path.display()
            )));
        }
        Ok(StreamSource::LocalFile(path.to_path_buf()))
    }
}

/// Uniform boundary implemented by local and opt-in online music catalog providers.
pub trait MusicProvider: Send + Sync {
    /// Unique stable identifier for this provider instance.
    fn id(&self) -> &ProviderId;

    /// Human-readable provider display name.
    fn display_name(&self) -> &str;

    /// Declares supported provider capabilities (including whether network calls are required).
    fn capabilities(&self) -> ProviderCapabilities;

    /// Searches tracks belonging to this provider.
    fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<CanonicalTrack>, CoreError>;

    /// Browses featured or trending tracks exposed by this provider.
    fn browse_tracks(&self, _limit: usize) -> Result<Vec<CanonicalTrack>, CoreError> {
        Ok(Vec::new())
    }

    /// Resolves canonical metadata for a provider-specific track key.
    fn get_track(&self, external_id: &str) -> Result<Option<CanonicalTrack>, CoreError>;

    /// Lazily resolves a playback stream source right before decoding begins.
    fn resolve_stream(&self, external_id: &str) -> Result<StreamSource, CoreError>;
}

/// Supplies similar follow-up tracks when a non-looping playback queue reaches its end.
pub trait AutoplayRadioProvider: Send + Sync {
    /// Selects up to `limit` follow-up tracks seeded by `seed_track`, excluding `exclude_ids`.
    fn recommend_next(
        &self,
        seed_track: &CanonicalTrack,
        exclude_ids: &[TrackId],
        limit: usize,
    ) -> Result<Vec<CanonicalTrack>, CoreError>;
}
