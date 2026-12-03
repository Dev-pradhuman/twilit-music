//! Pluggable `MusicProvider` trait boundary and stream source descriptors.

use crate::{CanonicalTrack, CoreError, ProviderId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ts_rs::TS;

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

/// Resolved audio stream handle consumed by `twilit-audio` without leaking provider details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamSource {
    /// Local filesystem audio asset.
    LocalFile(PathBuf),
    /// Remote HTTP/HTTPS stream resolved lazily for opt-in post-MVP providers.
    HttpStream {
        /// Stream target URL.
        url: String,
        /// Optional HTTP request headers (e.g., auth token from OS keyring).
        headers: Vec<(String, String)>,
    },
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

    /// Resolves canonical metadata for a provider-specific track key.
    fn get_track(&self, external_id: &str) -> Result<Option<CanonicalTrack>, CoreError>;

    /// Lazily resolves a playback stream source right before decoding begins.
    fn resolve_stream(&self, external_id: &str) -> Result<StreamSource, CoreError>;
}
