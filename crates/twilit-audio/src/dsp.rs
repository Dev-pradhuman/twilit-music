//! Lock-free atomic DSP controls and epoch/frame tracking shared with the RT audio thread.
//!
//! All methods called on the real-time audio callback perform strictly wait-free/lock-free
//! atomic operations with zero allocations, zero mutexes, and zero blocking.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use twilit_core::{ReplayGainInfo, ReplayGainMode};

const MAX_VOLUME: f32 = 1.5;
const FRAME_MASK_48: u64 = (1_u64 << 48) - 1;
const EPOCH_SHIFT: u32 = 48;
const LIMITER_CEILING: f32 = 0.99;
const REPLAYGAIN_MIN_DB: f32 = -24.0;
const REPLAYGAIN_MAX_DB: f32 = 24.0;

/// Computes the linear ReplayGain multiplier with peak-based anti-clipping protection.
#[must_use]
pub fn replay_gain_linear(mode: ReplayGainMode, info: Option<ReplayGainInfo>) -> f32 {
    if mode == ReplayGainMode::Off {
        return 1.0;
    }
    let Some(rg) = info else {
        return 1.0;
    };

    let (gain_db, peak) = match mode {
        ReplayGainMode::Off => return 1.0,
        ReplayGainMode::Track => {
            if let Some(db) = rg.track_gain_db {
                (db, rg.track_peak.or(rg.album_peak))
            } else if let Some(db) = rg.album_gain_db {
                (db, rg.album_peak.or(rg.track_peak))
            } else {
                return 1.0;
            }
        }
        ReplayGainMode::Album => {
            if let Some(db) = rg.album_gain_db {
                (db, rg.album_peak.or(rg.track_peak))
            } else if let Some(db) = rg.track_gain_db {
                (db, rg.track_peak.or(rg.album_peak))
            } else {
                return 1.0;
            }
        }
    };

    if !gain_db.is_finite() {
        return 1.0;
    }
    let clamped_db = gain_db.clamp(REPLAYGAIN_MIN_DB, REPLAYGAIN_MAX_DB);
    let mut linear = 10.0_f32.powf(clamped_db / 20.0);

    if let Some(p) = peak
        && p.is_finite()
        && p > 0.0
        && p * linear > 1.0
    {
        linear = 1.0 / p;
    }

    linear
}

/// Multiplies interleaved samples in-place by `linear_gain` cleanly when non-unity.
pub fn apply_gain_in_place(samples: &mut [f32], linear_gain: f32) {
    if !linear_gain.is_finite() || (linear_gain - 1.0).abs() < 1e-6 {
        return;
    }
    for s in samples {
        *s *= linear_gain;
    }
}

/// Zero-allocation coupled-channel peak limiter preventing post-EQ/ReplayGain clipping.
#[derive(Debug, Clone)]
pub struct PeakLimiter {
    gain: f32,
    release_coeff: f32,
}

impl PeakLimiter {
    /// Initializes the limiter calibrated for `sample_rate_hz`.
    #[must_use]
    pub fn new(sample_rate_hz: u32) -> Self {
        let sr = f64::from(sample_rate_hz.max(1)) as f32;
        let release_coeff = (-1.0_f32 / (0.05_f32 * sr)).exp();
        Self {
            gain: 1.0,
            release_coeff,
        }
    }

    /// Resets limiter gain envelope to unity on seek or track skip.
    pub fn reset(&mut self) {
        self.gain = 1.0;
    }

    /// Limits interleaved audio frames to `<= 1.0` without distorting signals `<= 0.99`.
    pub fn process_interleaved(&mut self, samples: &mut [f32], channels: usize) {
        if channels == 0 || samples.is_empty() {
            return;
        }
        for frame in samples.chunks_exact_mut(channels) {
            let mut peak = 0.0_f32;
            for &s in frame.iter() {
                let abs = if s.is_finite() { s.abs() } else { 1.0 };
                if abs > peak {
                    peak = abs;
                }
            }

            if peak > LIMITER_CEILING {
                let desired = LIMITER_CEILING / peak;
                if desired < self.gain {
                    self.gain = desired;
                } else {
                    self.gain =
                        self.release_coeff * self.gain + (1.0 - self.release_coeff) * desired;
                }
            } else if self.gain < 0.999_99 {
                self.gain = self.release_coeff * self.gain + (1.0 - self.release_coeff);
                if self.gain > 0.999_99 {
                    self.gain = 1.0;
                }
            } else {
                self.gain = 1.0;
            }

            let g = self.gain;
            if g < 0.999_99 {
                for s in frame {
                    *s = if s.is_finite() {
                        (*s * g).clamp(-1.0, 1.0)
                    } else {
                        0.0
                    };
                }
            } else {
                for s in frame {
                    if !s.is_finite() {
                        *s = 0.0;
                    }
                }
            }
        }
    }
}

/// Lock-free atomic audio parameter and playback-epoch state.
#[derive(Debug)]
pub struct DspControl {
    volume_bits: AtomicU32,
    muted: AtomicBool,
    paused: AtomicBool,
    /// Upper 16 bits: active `epoch`; lower 48 bits: frames consumed within that `epoch`.
    epoch_and_frames: AtomicU64,
}

impl Default for DspControl {
    fn default() -> Self {
        Self::new()
    }
}

impl DspControl {
    /// Initializes DSP state at unity volume (`1.0`), unmuted, paused, epoch `1`.
    #[must_use]
    pub fn new() -> Self {
        let initial_epoch = 1_u64 << EPOCH_SHIFT;
        Self {
            volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            muted: AtomicBool::new(false),
            paused: AtomicBool::new(true),
            epoch_and_frames: AtomicU64::new(initial_epoch),
        }
    }

    /// Sets user volume clamped to `0.0..=1.5` (NaN resets safely to `1.0`).
    pub fn set_volume(&self, volume: f32) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, MAX_VOLUME)
        } else {
            1.0
        };
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
    }

    /// Returns the stored user volume (`0.0..=1.5`).
    #[must_use]
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    /// Enables or disables mute.
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Release);
    }

    /// Returns `true` when audio output is muted.
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Acquire)
    }

    /// Pauses or unpauses RT sample consumption immediately without flushing buffered audio.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release);
    }

    /// Returns `true` when RT sample consumption is paused.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    /// Computes linear gain for the RT callback (`0.0` if muted or paused, perceptual curve in `0..=1`).
    #[inline]
    #[must_use]
    pub fn effective_gain(&self) -> f32 {
        if self.is_paused() || self.is_muted() {
            return 0.0;
        }
        let vol = self.volume();
        if vol <= 0.0 {
            0.0
        } else if vol <= 1.0 {
            vol * vol
        } else {
            vol
        }
    }

    /// Advances to a fresh playback epoch (used on seek/stop/skip) and zeroes its consumed frames.
    ///
    /// Returns the new 16-bit epoch identifier.
    pub fn bump_epoch(&self) -> u16 {
        let prev = self.epoch_and_frames.load(Ordering::Acquire);
        let prev_epoch = (prev >> EPOCH_SHIFT) as u16;
        let next_epoch = prev_epoch.wrapping_add(1);
        let packed = u64::from(next_epoch) << EPOCH_SHIFT;
        self.epoch_and_frames.store(packed, Ordering::Release);
        next_epoch
    }

    /// Returns `(active_epoch, frames_consumed_in_epoch)`.
    #[inline]
    #[must_use]
    pub fn epoch_and_frames(&self) -> (u16, u64) {
        let packed = self.epoch_and_frames.load(Ordering::Acquire);
        let epoch = (packed >> EPOCH_SHIFT) as u16;
        let frames = packed & FRAME_MASK_48;
        (epoch, frames)
    }

    /// Returns the active 16-bit playback epoch.
    #[inline]
    #[must_use]
    pub fn active_epoch(&self) -> u16 {
        self.epoch_and_frames().0
    }

    /// Atomically adds `frames` consumed on the RT thread only if `expected_epoch` is still active.
    ///
    /// Strictly wait-free/lock-free with at most two CAS attempts (single RT consumer, single worker epoch writer).
    #[inline]
    pub fn record_frames_consumed(&self, expected_epoch: u16, frames: u64) {
        if frames == 0 {
            return;
        }
        for _ in 0..2 {
            let cur = self.epoch_and_frames.load(Ordering::Acquire);
            let cur_epoch = (cur >> EPOCH_SHIFT) as u16;
            if cur_epoch != expected_epoch {
                return;
            }
            let cur_frames = cur & FRAME_MASK_48;
            let next_frames = cur_frames.saturating_add(frames) & FRAME_MASK_48;
            let next = (u64::from(cur_epoch) << EPOCH_SHIFT) | next_frames;
            if self
                .epoch_and_frames
                .compare_exchange(cur, next, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return;
            }
        }
    }
}
