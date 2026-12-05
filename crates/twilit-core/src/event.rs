//! Canonical domain events pushed from the Rust coordinator to thin UI listeners.

use crate::{AppError, AudioDspSettings, CanonicalTrack, PlaybackState, QueueItem, RepeatMode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Authoritative domain event stream emitted by Rust state owners.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    content = "payload",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum DomainEvent {
    /// Playback lifecycle changed (`Stopped`, `Playing`, `Paused`, `Buffering`).
    PlaybackStateChanged { state: PlaybackState },
    /// Throttled playback progress update.
    PlaybackPosition { position_ms: u64, duration_ms: u64 },
    /// Active playback control properties changed (volume, mute, shuffle, or repeat mode).
    PlaybackControlsChanged {
        volume: f32,
        muted: bool,
        shuffle: bool,
        repeat_mode: RepeatMode,
    },
    /// Active playing track changed (or cleared when playback stopped).
    TrackChanged { track: Option<Box<CanonicalTrack>> },
    /// Playback queue contents or cursor index changed.
    QueueUpdated {
        items: Vec<QueueItem>,
        current_index: Option<u32>,
    },
    /// Library background scan progress tick.
    LibraryScanProgress {
        scanned: u64,
        total: Option<u64>,
        current_path: Option<String>,
    },
    /// Library index mutation summary after scan or filesystem watcher batch.
    LibraryUpdated {
        added: u32,
        updated: u32,
        removed: u32,
    },
    /// Active audio DSP configuration changed (EQ, ReplayGain, crossfade).
    DspSettingsUpdated { settings: AudioDspSettings },
    /// Structured error notification raised outside a direct request/response call.
    ErrorOccurred { error: AppError },
}
