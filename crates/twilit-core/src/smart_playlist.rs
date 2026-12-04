//! Rule-based dynamic smart playlist models persisted in SQLite.

use crate::AudioFormat;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Single filter predicate inside a dynamic `SmartPlaylistSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
#[ts(export)]
pub enum SmartPlaylistRule {
    LikedOnly,
    MinPlayCount(u32),
    GenreContains(String),
    ArtistContains(String),
    FormatEquals(AudioFormat),
    AddedWithinDays(u32),
}

/// Enum-validated sort orderings permitted inside dynamic SQL queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SmartPlaylistSort {
    #[default]
    RecentlyAddedDesc,
    MostPlayedDesc,
    RecentlyPlayedDesc,
    TitleAsc,
    ArtistAsc,
}

/// Complete rule specification for dynamically evaluating a smart playlist.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SmartPlaylistSpec {
    /// `true` combines rules with `AND`; `false` combines rules with `OR`.
    pub match_all: bool,
    pub rules: Vec<SmartPlaylistRule>,
    pub sort_by: SmartPlaylistSort,
    pub limit: Option<u32>,
}

/// Persisted smart playlist summary including live evaluated track count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SmartPlaylist {
    pub id: String,
    pub name: String,
    pub spec: SmartPlaylistSpec,
    pub track_count: u32,
    pub created_at_unix: i64,
    pub updated_at_unix: i64,
}
