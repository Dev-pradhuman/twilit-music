//! Opt-in OpenSubsonic / Navidrome / Jellyfin REST provider with OS keyring credentials and salted MD5 auth.

use crate::artwork_proxy::ArtworkProxy;
use crate::secrets::SecretStore;
use md5::{Digest, Md5};
use rand::RngExt;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use twilit_core::{
    AudioFormat, CanonicalTrack, CoreError, MusicProvider, ProviderCapabilities, ProviderId,
    StreamSource, TrackId, redact_sensitive_url,
};

pub const SUBSONIC_SECRET_SERVICE: &str = "io.github.twilitmusic.desktop";
pub const SUBSONIC_SECRET_KEY: &str = "subsonic:password";
const API_VERSION: &str = "1.16.1";
const CLIENT_NAME: &str = "twilit-music";
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Deserialize)]
struct SubsonicEnvelope {
    #[serde(rename = "subsonic-response")]
    subsonic_response: SubsonicResponseBody,
}

#[derive(Debug, Deserialize)]
struct SubsonicResponseBody {
    status: String,
    #[serde(default)]
    error: Option<SubsonicApiError>,
    #[serde(rename = "searchResult3", default)]
    search_result_3: Option<SearchResult3Dto>,
    #[serde(rename = "albumList2", default)]
    album_list_2: Option<AlbumList2Dto>,
    #[serde(default)]
    album: Option<SubsonicAlbumDto>,
    #[serde(default)]
    song: Option<SubsonicSongDto>,
}

#[derive(Debug, Deserialize)]
struct SubsonicApiError {
    code: Option<i64>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SearchResult3Dto {
    #[serde(default)]
    song: Vec<SubsonicSongDto>,
}

#[derive(Debug, Deserialize)]
struct AlbumList2Dto {
    #[serde(default)]
    album: Vec<SubsonicAlbumSummaryDto>,
}

#[derive(Debug, Deserialize)]
struct SubsonicAlbumSummaryDto {
    id: String,
}

#[derive(Debug, Deserialize)]
struct SubsonicAlbumDto {
    #[serde(default)]
    song: Vec<SubsonicSongDto>,
}

#[derive(Debug, Deserialize)]
struct SubsonicSongDto {
    id: String,
    title: String,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    track: Option<u32>,
    #[serde(rename = "discNumber", default)]
    disc_number: Option<u32>,
    #[serde(default)]
    duration: Option<u64>,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    year: Option<u32>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(rename = "bitRate", default)]
    bit_rate: Option<u32>,
    #[serde(default)]
    suffix: Option<String>,
    #[serde(rename = "coverArt", default)]
    cover_art: Option<String>,
}

/// Computes OpenSubsonic token `t = md5(password + salt)` as lowercase hex.
#[must_use]
pub fn compute_subsonic_token(password: &str, salt: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Generates a random 12-character alphanumeric salt for OpenSubsonic auth.
#[must_use]
pub fn generate_salt() -> String {
    const CHARSET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    let mut out = String::with_capacity(12);
    for _ in 0..12 {
        let idx = rng.random_range(0..CHARSET.len());
        if let Some(&ch) = CHARSET.get(idx) {
            out.push(ch as char);
        }
    }
    out
}

/// Normalizes an OpenSubsonic server base URL (stripping trailing `/rest` and slashes).
pub fn normalize_server_url(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(CoreError::InvalidInput(format!(
            "Subsonic server URL must start with http:// or https://: {raw}"
        )));
    }
    let without_rest = trimmed.strip_suffix("/rest").unwrap_or(trimmed);
    Ok(without_rest.trim_end_matches('/').to_owned())
}

/// Opt-in OpenSubsonic / Navidrome / Jellyfin streaming provider.
#[derive(Debug)]
pub struct SubsonicProvider {
    id: ProviderId,
    enabled: bool,
    server_url: Option<String>,
    username: Option<String>,
    secrets: Arc<dyn SecretStore>,
    artwork: Arc<ArtworkProxy>,
    client: Mutex<Option<Client>>,
}

impl SubsonicProvider {
    /// Creates a `SubsonicProvider` from persisted non-secret config (no keyring/network work at startup).
    #[must_use]
    pub fn new(
        enabled: bool,
        server_url: Option<String>,
        username: Option<String>,
        secrets: Arc<dyn SecretStore>,
        artwork: Arc<ArtworkProxy>,
    ) -> Self {
        Self {
            id: ProviderId("subsonic".to_owned()),
            enabled,
            server_url,
            username,
            secrets,
            artwork,
            client: Mutex::new(None),
        }
    }

    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.server_url.as_ref().is_some_and(|s| !s.is_empty())
            && self.username.as_ref().is_some_and(|u| !u.is_empty())
    }

    #[must_use]
    pub fn server_url(&self) -> Option<&str> {
        self.server_url.as_deref()
    }

    #[must_use]
    pub fn username(&self) -> Option<&str> {
        self.username.as_deref()
    }

    /// Updates Subsonic config and persists secret strictly via `SecretStore` (never SQLite).
    pub fn configure(
        &mut self,
        server_url: &str,
        username: &str,
        password: &str,
    ) -> Result<String, CoreError> {
        let normalized_url = normalize_server_url(server_url)?;
        let clean_user = username.trim();
        if clean_user.is_empty() {
            return Err(CoreError::InvalidInput(
                "Subsonic username cannot be empty".to_owned(),
            ));
        }
        if password.is_empty() {
            return Err(CoreError::InvalidInput(
                "Subsonic password cannot be empty".to_owned(),
            ));
        }
        self.secrets
            .set_secret(SUBSONIC_SECRET_SERVICE, SUBSONIC_SECRET_KEY, password)?;
        self.server_url = Some(normalized_url.clone());
        self.username = Some(clean_user.to_owned());
        self.enabled = true;
        Ok(normalized_url)
    }

    /// Disables Subsonic and removes its stored password from the OS keyring.
    pub fn disable(&mut self) -> Result<(), CoreError> {
        self.enabled = false;
        self.secrets
            .delete_secret(SUBSONIC_SECRET_SERVICE, SUBSONIC_SECRET_KEY)?;
        Ok(())
    }

    /// Executes `rest/ping.view` to validate server reachability and credentials.
    pub fn ping(&self) -> Result<(), CoreError> {
        let _body = self.call_json("ping.view", &[])?;
        Ok(())
    }

    fn require_ready(&self) -> Result<(&str, &str, String), CoreError> {
        if !self.enabled {
            return Err(CoreError::Provider {
                provider: "subsonic".to_owned(),
                message: "OpenSubsonic provider is disabled".to_owned(),
            });
        }
        let server = self
            .server_url
            .as_deref()
            .ok_or_else(|| CoreError::Provider {
                provider: "subsonic".to_owned(),
                message: "OpenSubsonic server URL is not configured".to_owned(),
            })?;
        let user = self
            .username
            .as_deref()
            .ok_or_else(|| CoreError::Provider {
                provider: "subsonic".to_owned(),
                message: "OpenSubsonic username is not configured".to_owned(),
            })?;
        let password = self
            .secrets
            .get_secret(SUBSONIC_SECRET_SERVICE, SUBSONIC_SECRET_KEY)?
            .ok_or_else(|| CoreError::Provider {
                provider: "subsonic".to_owned(),
                message:
                    "OpenSubsonic password missing from OS keyring; re-save credentials in Settings"
                        .to_owned(),
            })?;
        Ok((server, user, password))
    }

    fn http_client(&self) -> Result<Client, CoreError> {
        let mut guard = self
            .client
            .lock()
            .map_err(|_| CoreError::Storage("subsonic HTTP client lock poisoned".to_owned()))?;
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.clone());
        }
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(HTTP_TIMEOUT)
            .build()
            .map_err(|err| CoreError::Provider {
                provider: "subsonic".to_owned(),
                message: format!("failed to build HTTP client: {err}"),
            })?;
        *guard = Some(client.clone());
        Ok(client)
    }

    fn call_json(
        &self,
        endpoint_name: &str,
        extra_params: &[(&str, String)],
    ) -> Result<SubsonicResponseBody, CoreError> {
        let (server, user, password) = self.require_ready()?;
        let salt = generate_salt();
        let token = compute_subsonic_token(&password, &salt);
        let url = format!("{server}/rest/{endpoint_name}");

        let mut query: Vec<(&str, &str)> = vec![
            ("u", user),
            ("t", &token),
            ("s", &salt),
            ("v", API_VERSION),
            ("c", CLIENT_NAME),
            ("f", "json"),
        ];
        for (k, v) in extra_params {
            query.push((*k, v.as_str()));
        }

        let client = self.http_client()?;
        let resp = client
            .get(&url)
            .query(&query)
            .send()
            .map_err(|err| CoreError::Provider {
                provider: "subsonic".to_owned(),
                message: redact_sensitive_url(&format!("{endpoint_name} request failed: {err}")),
            })?;
        if !resp.status().is_success() {
            return Err(CoreError::Provider {
                provider: "subsonic".to_owned(),
                message: format!("OpenSubsonic server returned HTTP {}", resp.status()),
            });
        }
        let envelope: SubsonicEnvelope = resp.json().map_err(|err| CoreError::Provider {
            provider: "subsonic".to_owned(),
            message: redact_sensitive_url(&format!("invalid OpenSubsonic JSON response: {err}")),
        })?;
        let body = envelope.subsonic_response;
        if body.status != "ok" {
            let err_msg = body
                .error
                .map(|e| {
                    let code = e.code.map_or_else(String::new, |c| format!("code {c}: "));
                    format!(
                        "{code}{}",
                        e.message.unwrap_or_else(|| "unknown error".to_owned())
                    )
                })
                .unwrap_or_else(|| "request failed".to_owned());
            return Err(CoreError::Provider {
                provider: "subsonic".to_owned(),
                message: err_msg,
            });
        }
        Ok(body)
    }

    fn convert_song(
        &self,
        song: SubsonicSongDto,
        server: &str,
        user: &str,
        password: &str,
    ) -> CanonicalTrack {
        let artwork_hash = song.cover_art.as_deref().and_then(|cover_id| {
            let salt = generate_salt();
            let token = compute_subsonic_token(password, &salt);
            let dedup_key = format!("subsonic:{server}:{cover_id}");
            let fetch_url = format!(
                "{server}/rest/getCoverArt.view?id={}&size=512&u={}&t={}&s={}&v={}&c={}",
                url_encode_component(cover_id),
                url_encode_component(user),
                token,
                salt,
                API_VERSION,
                CLIENT_NAME
            );
            self.artwork.cache_remote_artwork(&dedup_key, &fetch_url)
        });

        let format = song
            .suffix
            .as_deref()
            .and_then(|s| s.parse::<AudioFormat>().ok())
            .unwrap_or(AudioFormat::Unknown);

        CanonicalTrack {
            id: TrackId(format!("subsonic:{}", song.id)),
            provider_id: self.id.clone(),
            external_id: song.id,
            title: song.title,
            artist: song.artist.unwrap_or_else(|| "Unknown Artist".to_owned()),
            album: song.album.unwrap_or_else(|| "Unknown Album".to_owned()),
            album_artist: None,
            track_number: song.track,
            disc_number: song.disc_number,
            duration_ms: song.duration.unwrap_or(0).saturating_mul(1_000),
            genre: song.genre,
            year: song.year,
            file_path: String::new(),
            file_size: song.size.unwrap_or(0),
            bitrate_kbps: song.bit_rate,
            sample_rate_hz: None,
            format,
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

impl MusicProvider for SubsonicProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn display_name(&self) -> &str {
        "OpenSubsonic / Navidrome"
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
        let (server, user, password) = self.require_ready()?;
        let clean = query.trim();
        if clean.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let body = self.call_json(
            "search3.view",
            &[
                ("query", clean.to_owned()),
                ("songCount", limit.to_string()),
                ("albumCount", "0".to_owned()),
                ("artistCount", "0".to_owned()),
            ],
        )?;
        let songs = body.search_result_3.map_or_else(Vec::new, |s| s.song);
        Ok(songs
            .into_iter()
            .take(limit)
            .map(|dto| self.convert_song(dto, server, user, &password))
            .collect())
    }

    fn browse_tracks(&self, limit: usize) -> Result<Vec<CanonicalTrack>, CoreError> {
        let (server, user, password) = self.require_ready()?;
        if limit == 0 {
            return Ok(Vec::new());
        }
        let body = self.call_json(
            "getAlbumList2.view",
            &[("type", "newest".to_owned()), ("size", "8".to_owned())],
        )?;
        let albums = body.album_list_2.map_or_else(Vec::new, |a| a.album);
        let mut tracks = Vec::new();
        for album in albums {
            if tracks.len() >= limit {
                break;
            }
            if let Ok(album_body) = self.call_json("getAlbum.view", &[("id", album.id)])
                && let Some(album_dto) = album_body.album
            {
                for song in album_dto.song {
                    if tracks.len() >= limit {
                        break;
                    }
                    tracks.push(self.convert_song(song, server, user, &password));
                }
            }
        }
        Ok(tracks)
    }

    fn get_track(&self, external_id: &str) -> Result<Option<CanonicalTrack>, CoreError> {
        let (server, user, password) = self.require_ready()?;
        let clean = external_id.trim();
        if clean.is_empty() {
            return Ok(None);
        }
        let body = self.call_json("getSong.view", &[("id", clean.to_owned())])?;
        Ok(body
            .song
            .map(|dto| self.convert_song(dto, server, user, &password)))
    }

    fn resolve_stream(&self, external_id: &str) -> Result<StreamSource, CoreError> {
        let (server, user, password) = self.require_ready()?;
        let clean = external_id.trim();
        if clean.is_empty() {
            return Err(CoreError::InvalidInput(
                "Subsonic song ID cannot be empty".to_owned(),
            ));
        }
        let salt = generate_salt();
        let token = compute_subsonic_token(&password, &salt);
        let url = format!(
            "{server}/rest/stream.view?id={}&u={}&t={}&s={}&v={}&c={}",
            url_encode_component(clean),
            url_encode_component(user),
            token,
            salt,
            API_VERSION,
            CLIENT_NAME
        );
        Ok(StreamSource::HttpStream {
            url,
            headers: Vec::new(),
        })
    }
}

fn url_encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        let ch = *byte as char;
        if matches!(ch, 'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
