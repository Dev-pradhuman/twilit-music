//! Lock-free atomic DSP controls and epoch/frame tracking shared with the RT audio thread.
//!
//! All methods called on the real-time audio callback perform strictly wait-free/lock-free
//! atomic operations with zero allocations, zero mutexes, and zero blocking.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

const MAX_VOLUME: f32 = 1.5;
const FRAME_MASK_48: u64 = (1_u64 << 48) - 1;
const EPOCH_SHIFT: u32 = 48;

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
