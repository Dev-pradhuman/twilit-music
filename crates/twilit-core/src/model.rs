//! Canonical domain models shared across audio, library, providers, CLI, and desktop IPC.

use crate::{AlbumId, ArtistId, PlaylistId, ProviderId, ReplayGainInfo, TrackId};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use ts_rs::TS;

/// Minimal health-check DTO returned across headless CLI and Tauri IPC boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HealthStatus {
    /// Canonical application identifier.
    pub app: String,
    /// Workspace core semantic version.
    pub core_version: String,
    /// Health indicator (`"ok"` when operational).
    pub status: String,
}

impl HealthStatus {
    /// Builds the baseline healthy status snapshot for the workspace core.
    #[must_use]
    pub fn healthy() -> Self {
        Self {
            app: "twilit-music".to_owned(),
            core_version: env!("CARGO_PKG_VERSION").to_owned(),
            status: "ok".to_owned(),
        }
    }
}

/// Supported v0.1 audio container/codec identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AudioFormat {
    Mp3,
    Flac,
    Wav,
    M4a,
    Ogg,
    Unknown,
}

impl AudioFormat {
    /// Canonical lowercase storage key for the audio format.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Wav => "wav",
            Self::M4a => "m4a",
            Self::Ogg => "ogg",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for AudioFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AudioFormat {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let format = match s.trim().to_ascii_lowercase().as_str() {
            "mp3" => Self::Mp3,
            "flac" => Self::Flac,
            "wav" => Self::Wav,
            "m4a" | "mp4" | "aac" => Self::M4a,
            "ogg" | "oga" | "opus" => Self::Ogg,
            _ => Self::Unknown,
        };
        Ok(format)
    }
}

/// Canonical track metadata model independent of storage or provider source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CanonicalTrack {
    pub id: TrackId,
    pub provider_id: ProviderId,
    pub external_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: u64,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub file_path: String,
    pub file_size: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub format: AudioFormat,
    pub artwork_hash: Option<String>,
    #[serde(default)]
    pub dominant_color_hex: Option<String>,
    #[serde(default)]
    pub secondary_color_hex: Option<String>,
    pub is_liked: bool,
    pub added_at_unix: i64,
    pub updated_at_unix: i64,
    #[serde(default)]
    pub replay_gain: Option<ReplayGainInfo>,
}

/// Summary representation of an indexed or remote album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlbumSummary {
    pub id: AlbumId,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub track_count: u32,
    pub total_duration_ms: u64,
    pub artwork_hash: Option<String>,
    #[serde(default)]
    pub dominant_color_hex: Option<String>,
    #[serde(default)]
    pub secondary_color_hex: Option<String>,
}

/// Summary representation of an indexed or remote artist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArtistSummary {
    pub id: ArtistId,
    pub name: String,
    pub album_count: u32,
    pub track_count: u32,
}

/// User-managed or provider-backed playlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Playlist {
    pub id: PlaylistId,
    pub name: String,
    pub description: Option<String>,
    pub track_count: u32,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}

/// An ordered entry in the active playback queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QueueItem {
    pub queue_item_id: String,
    pub provider_id: ProviderId,
    pub external_id: String,
    pub track: CanonicalTrack,
    pub added_by_user: bool,
}

impl QueueItem {
    /// Constructs a canonical `QueueItem` carrying lazy provider identifiers from `track`.
    #[must_use]
    pub fn from_track(
        queue_item_id: impl Into<String>,
        track: CanonicalTrack,
        added_by_user: bool,
    ) -> Self {
        let provider_id = track.provider_id.clone();
        let external_id = track.external_id.clone();
        Self {
            queue_item_id: queue_item_id.into(),
            provider_id,
            external_id,
            track,
            added_by_user,
        }
    }

    /// Returns stored ReplayGain tags for this queued item when present.
    #[must_use]
    pub const fn replay_gain(&self) -> Option<ReplayGainInfo> {
        self.track.replay_gain
    }
}

/// Authoritative playback lifecycle states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
    Buffering,
}

/// Repeat behavior across the active playback queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

/// Complete playback state snapshot emitted from Rust to thin UI clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PlaybackSnapshot {
    pub state: PlaybackState,
    pub current_track: Option<CanonicalTrack>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub queue_len: u32,
    pub current_index: Option<u32>,
}

/// Auditable end-to-end audio signal chain from source file to hardware sink.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AudioSignalPath {
    pub source_format: AudioFormat,
    pub source_sample_rate_hz: Option<u32>,
    pub source_bitrate_kbps: Option<u32>,
    pub source_bit_depth: Option<u16>,
    pub output_sample_rate_hz: u32,
    pub output_channels: u16,
    pub resampler_mode: String,
    pub dsp_summary: String,
    pub backend: String,
    pub replay_gain_mode: String,
    pub eq_enabled: bool,
    pub crossfade_ms: u32,
}
