//! Local-only listening insights and aggregated playback statistic DTOs.

use crate::CanonicalTrack;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Aggregated play statistics for a single track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrackPlayStat {
    pub track: CanonicalTrack,
    pub play_count: u64,
    pub total_played_ms: u64,
}

/// Aggregated play statistics for an artist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ArtistPlayStat {
    pub artist: String,
    pub play_count: u64,
    pub total_played_ms: u64,
}

/// Aggregated play statistics for an album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AlbumPlayStat {
    pub album: String,
    pub artist: String,
    pub artwork_hash: Option<String>,
    pub play_count: u64,
    pub total_played_ms: u64,
}

/// Aggregate local listening overview over an optional day window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListeningStats {
    pub window_days: Option<u32>,
    pub total_plays: u64,
    pub total_duration_ms: u64,
    pub top_tracks: Vec<TrackPlayStat>,
    pub top_artists: Vec<ArtistPlayStat>,
    pub top_albums: Vec<AlbumPlayStat>,
}
