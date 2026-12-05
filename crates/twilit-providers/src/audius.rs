//! Opt-in zero-auth public REST streaming provider for Audius (`api.audius.co/v1`).

use crate::artwork_proxy::ArtworkProxy;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use twilit_core::{
    AudioFormat, CanonicalTrack, CoreError, MusicProvider, ProviderCapabilities, ProviderId,
    StreamSource, TrackId, redact_sensitive_url,
};

pub const DEFAULT_AUDIUS_BASE_URL: &str = "https://api.audius.co/v1";
const APP_NAME: &str = "twilit-music";
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
struct AudiusListResponse {
    data: Vec<AudiusTrackDto>,
}

#[derive(Debug, Deserialize)]
struct AudiusSingleResponse {
    data: AudiusTrackDto,
}

#[derive(Debug, Deserialize)]
struct AudiusTrackDto {
    id: String,
    title: String,
    #[serde(default)]
    duration: u64,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    user: Option<AudiusUserDto>,
    #[serde(default)]
    artwork: Option<AudiusArtworkDto>,
}

#[derive(Debug, Deserialize)]
struct AudiusUserDto {
    name: String,
}

#[derive(Debug, Deserialize)]
struct AudiusArtworkDto {
    #[serde(rename = "150x150")]
    small: Option<String>,
    #[serde(rename = "480x480")]
    medium: Option<String>,
    #[serde(rename = "1000x1000")]
    large: Option<String>,
}

/// Opt-in Audius REST catalog and stream resolver (disabled until explicitly opted in).
#[derive(Debug)]
pub struct AudiusProvider {
    id: ProviderId,
    enabled: bool,
    base_url: String,
    artwork: Arc<ArtworkProxy>,
    client: Mutex<Option<Client>>,
}

impl AudiusProvider {
    /// Creates an `AudiusProvider` (zero network connections performed on construction).
    #[must_use]
    pub fn new(enabled: bool, base_url: Option<String>, artwork: Arc<ArtworkProxy>) -> Self {
        let normalized = normalize_base_url(
            base_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(DEFAULT_AUDIUS_BASE_URL),
        );
        Self {
            id: ProviderId("audius".to_owned()),
            enabled,
            base_url: normalized,
            artwork,
            client: Mutex::new(None),
        }
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_base_url(&mut self, url: &str) -> Result<(), CoreError> {
        let trimmed = normalize_base_url(url);
        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
            return Err(CoreError::InvalidInput(format!(
                "Audius base URL must start with http:// or https://: {url}"
            )));
        }
        self.base_url = trimmed;
        Ok(())
    }

    /// Probes the Audius trending endpoint to verify connectivity.
    pub fn test_connection(&self) -> Result<(), CoreError> {
        let _ = self.fetch_trending(1)?;
        Ok(())
    }

    fn require_enabled(&self) -> Result<(), CoreError> {
        if !self.enabled {
            return Err(CoreError::Provider {
                provider: "audius".to_owned(),
                message: "Audius provider is disabled (enable it in Settings)".to_owned(),
            });
        }
        Ok(())
    }

    fn http_client(&self) -> Result<Client, CoreError> {
        let mut guard = self
            .client
            .lock()
            .map_err(|_| CoreError::Storage("audius HTTP client lock poisoned".to_owned()))?;
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.clone());
        }
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(HTTP_TIMEOUT)
            .build()
            .map_err(|err| CoreError::Provider {
                provider: "audius".to_owned(),
                message: format!("failed to build HTTP client: {err}"),
            })?;
        *guard = Some(client.clone());
        Ok(client)
    }

    fn fetch_trending(&self, limit: usize) -> Result<Vec<CanonicalTrack>, CoreError> {
        let client = self.http_client()?;
        let endpoint = format!("{}/tracks/trending", self.base_url);
        let resp = client
            .get(&endpoint)
            .query(&[("app_name", APP_NAME)])
            .send()
            .map_err(|err| CoreError::Provider {
                provider: "audius".to_owned(),
                message: redact_sensitive_url(&format!("trending request failed: {err}")),
            })?;
        if !resp.status().is_success() {
            return Err(CoreError::Provider {
                provider: "audius".to_owned(),
                message: format!("Audius returned HTTP {}", resp.status()),
            });
        }
        let parsed: AudiusListResponse = resp.json().map_err(|err| CoreError::Provider {
            provider: "audius".to_owned(),
            message: format!("invalid Audius JSON response: {err}"),
        })?;
        Ok(self.convert_tracks(parsed.data, limit))
    }

    fn convert_tracks(&self, items: Vec<AudiusTrackDto>, limit: usize) -> Vec<CanonicalTrack> {
        items
            .into_iter()
            .take(limit)
            .map(|dto| self.dto_to_track(dto))
            .collect()
    }

    fn dto_to_track(&self, dto: AudiusTrackDto) -> CanonicalTrack {
        let artist = dto
            .user
            .map_or_else(|| "Audius Artist".to_owned(), |u| u.name);
        let artwork_url = dto.artwork.and_then(|a| a.medium.or(a.large).or(a.small));
        let artwork_hash = artwork_url
            .as_deref()
            .and_then(|u| self.artwork.cache_remote_artwork(u, u));

        let external_id = dto.id.clone();
        CanonicalTrack {
            id: TrackId(format!("audius:{}", dto.id)),
            provider_id: self.id.clone(),
            external_id: external_id.clone(),
            title: dto.title,
            artist,
            album: "Audius".to_owned(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms: dto.duration.saturating_mul(1_000),
            genre: dto.genre,
            year: None,
            file_path: String::new(),
            file_size: 0,
            bitrate_kbps: Some(320),
            sample_rate_hz: Some(44_100),
            format: AudioFormat::Mp3,
            artwork_hash,
            dominant_color_hex: None,
            secondary_color_hex: None,
            is_liked: false,
            added_at_unix: 0,
            updated_at_unix: 0,
            replay_gain: None,
        }
    }
}

impl MusicProvider for AudiusProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn display_name(&self) -> &str {
        "Audius (Free Catalog)"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            supports_search: true,
            supports_browse: true,
            supports_playlists: false,
            supports_streaming: true,
            requires_network: true,
            supports_offline_cache: true,
        }
    }

    fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<CanonicalTrack>, CoreError> {
        self.require_enabled()?;
        let clean = query.trim();
        if clean.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }

        let client = self.http_client()?;
        let endpoint = format!("{}/tracks/search", self.base_url);
        let resp = client
            .get(&endpoint)
            .query(&[("query", clean), ("app_name", APP_NAME)])
            .send()
            .map_err(|err| CoreError::Provider {
                provider: "audius".to_owned(),
                message: redact_sensitive_url(&format!("search request failed: {err}")),
            })?;
        if !resp.status().is_success() {
            return Err(CoreError::Provider {
                provider: "audius".to_owned(),
                message: format!("Audius returned HTTP {}", resp.status()),
            });
        }
        let parsed: AudiusListResponse = resp.json().map_err(|err| CoreError::Provider {
            provider: "audius".to_owned(),
            message: format!("invalid Audius search JSON: {err}"),
        })?;
        Ok(self.convert_tracks(parsed.data, limit))
    }

    fn browse_tracks(&self, limit: usize) -> Result<Vec<CanonicalTrack>, CoreError> {
        self.require_enabled()?;
        if limit == 0 {
            return Ok(Vec::new());
        }
        self.fetch_trending(limit)
    }

    fn get_track(&self, external_id: &str) -> Result<Option<CanonicalTrack>, CoreError> {
        self.require_enabled()?;
        let clean_id = external_id.trim();
        if clean_id.is_empty() {
            return Ok(None);
        }

        let client = self.http_client()?;
        let endpoint = format!("{}/tracks/{clean_id}", self.base_url);
        let resp = client
            .get(&endpoint)
            .query(&[("app_name", APP_NAME)])
            .send()
            .map_err(|err| CoreError::Provider {
                provider: "audius".to_owned(),
                message: redact_sensitive_url(&format!("track lookup failed: {err}")),
            })?;
        if resp.status().as_u16() == 404 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(CoreError::Provider {
                provider: "audius".to_owned(),
                message: format!("Audius returned HTTP {}", resp.status()),
            });
        }
        let parsed: AudiusSingleResponse = resp.json().map_err(|err| CoreError::Provider {
            provider: "audius".to_owned(),
            message: format!("invalid Audius track JSON: {err}"),
        })?;
        Ok(Some(self.dto_to_track(parsed.data)))
    }

    fn resolve_stream(&self, external_id: &str) -> Result<StreamSource, CoreError> {
        self.require_enabled()?;
        let clean_id = external_id.trim();
        if clean_id.is_empty() {
            return Err(CoreError::InvalidInput(
                "audius track ID cannot be empty".to_owned(),
            ));
        }
        Ok(StreamSource::HttpStream {
            url: format!(
                "{}/tracks/{clean_id}/stream?app_name={APP_NAME}",
                self.base_url
            ),
            headers: Vec::new(),
        })
    }
}

fn normalize_base_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}
