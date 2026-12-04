//! Audio DSP configuration DTOs (10-band EQ, ReplayGain normalization, crossfade) shared via IPC.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Number of fixed ISO center-frequency bands in the 10-band equalizer.
pub const EQ_BAND_COUNT: usize = 10;

/// Maximum supported crossfade overlap duration in milliseconds (`12s`).
pub const MAX_CROSSFADE_MS: u32 = 12_000;

/// Minimum and maximum per-band and preamp EQ gain adjustment in dB.
pub const EQ_MIN_DB: f32 = -12.0;
pub const EQ_MAX_DB: f32 = 12.0;

/// Canonical 10-band ISO octave center frequencies in Hz (`31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k`).
pub const EQ_CENTER_FREQS_HZ: [f32; EQ_BAND_COUNT] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

/// Built-in 10-band equalizer curve presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum EqPreset {
    #[default]
    Flat,
    BassBoost,
    Vocal,
    Acoustic,
    Electronic,
}

/// 10-band parametric/graphic equalizer configuration in decibels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EqSettings {
    /// Master bypass toggle (`false` disables EQ processing while keeping band values).
    pub enabled: bool,
    /// Pre-amplification gain in dB clamped to `-12.0..=12.0`.
    pub preamp_db: f32,
    /// Gain offsets in dB for `EQ_CENTER_FREQS_HZ` clamped to `-12.0..=12.0`.
    pub bands_db: [f32; EQ_BAND_COUNT],
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            bands_db: [0.0; EQ_BAND_COUNT],
        }
    }
}

impl EqSettings {
    /// Returns a built-in EQ preset curve (`Flat` starts bypassed unless explicitly enabled).
    #[must_use]
    pub fn preset(preset: EqPreset) -> Self {
        match preset {
            EqPreset::Flat => Self {
                enabled: false,
                preamp_db: 0.0,
                bands_db: [0.0; EQ_BAND_COUNT],
            },
            EqPreset::BassBoost => Self {
                enabled: true,
                preamp_db: -2.0,
                bands_db: [5.5, 4.5, 3.5, 2.0, 0.5, 0.0, 0.0, 0.0, 0.5, 1.0],
            },
            EqPreset::Vocal => Self {
                enabled: true,
                preamp_db: -1.5,
                bands_db: [-2.0, -1.5, -0.5, 1.5, 3.5, 4.5, 4.0, 2.5, 0.5, -1.0],
            },
            EqPreset::Acoustic => Self {
                enabled: true,
                preamp_db: -1.0,
                bands_db: [2.5, 2.0, 1.5, 0.5, 1.0, 1.5, 2.5, 3.0, 2.5, 1.5],
            },
            EqPreset::Electronic => Self {
                enabled: true,
                preamp_db: -2.0,
                bands_db: [4.5, 3.5, 1.5, -0.5, -1.5, 0.5, 1.5, 3.0, 4.0, 4.5],
            },
        }
    }

    /// Returns a sanitized copy with finite gains clamped safely to `[-12.0, 12.0]`.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let mut bands = self.bands_db;
        for b in &mut bands {
            *b = sanitize_eq_db(*b);
        }
        Self {
            enabled: self.enabled,
            preamp_db: sanitize_eq_db(self.preamp_db),
            bands_db: bands,
        }
    }
}

/// ReplayGain loudness normalization mode applied prior to EQ/crossfade mixing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

/// Parsed ReplayGain loudness metadata tags stored per track.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReplayGainInfo {
    pub track_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub album_peak: Option<f32>,
}

/// Complete live audio DSP settings persisted in SQLite and applied on `AudioWorker`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AudioDspSettings {
    pub eq: EqSettings,
    pub replay_gain: ReplayGainMode,
    /// Track overlap crossfade window in milliseconds (`0` preserves sample-accurate gapless).
    pub crossfade_ms: u32,
}

impl AudioDspSettings {
    /// Returns a bounded, sanitized settings configuration (`crossfade_ms <= 12_000`).
    #[must_use]
    pub fn sanitized(&self) -> Self {
        Self {
            eq: self.eq.sanitized(),
            replay_gain: self.replay_gain,
            crossfade_ms: self.crossfade_ms.min(MAX_CROSSFADE_MS),
        }
    }
}

fn sanitize_eq_db(db: f32) -> f32 {
    if db.is_finite() {
        db.clamp(EQ_MIN_DB, EQ_MAX_DB)
    } else {
        0.0
    }
}
