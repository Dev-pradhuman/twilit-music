//! Canonical synced/unsynced lyric domain models shared between library and UI.

use crate::TrackId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A single line of plain or time-synchronized lyrics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LyricLine {
    /// Start offset in milliseconds for synced `.lrc` lines (`None` for plain text).
    pub timestamp_ms: Option<u64>,
    /// Displayed lyric line text (may be empty for timed instrumental breaks).
    pub text: String,
}

/// Resolved lyrics payload for a track along with sync metadata and provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TrackLyrics {
    pub track_id: TrackId,
    /// `true` when at least one valid timestamped line is present.
    pub synced: bool,
    /// Provenance key (`"sidecar_lrc"`, `"embedded_tag"`, `"lrclib"`).
    pub source: String,
    pub lines: Vec<LyricLine>,
}
