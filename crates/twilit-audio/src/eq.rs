//! Pure-Rust 10-band RBJ biquad equalizer filter bank operating in `f64` internal precision.
//!
//! Zero external DSP dependencies and zero heap allocations after construction.

use std::f64::consts::{PI, SQRT_2};
use twilit_core::{EQ_BAND_COUNT, EQ_CENTER_FREQS_HZ, EqSettings};

/// Fixed per-band channel state ceiling (`<= 8` channels fits 7.1 surround with zero heap allocation).
pub const MAX_EQ_CHANNELS: usize = 8;

const SHELVE_SLOPE: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BandFilterKind {
    LowShelf,
    Peaking,
    HighShelf,
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

#[derive(Debug, Clone, Copy)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    bypass: bool,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self::identity()
    }
}

impl BiquadCoeffs {
    const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            bypass: true,
        }
    }

    fn design(kind: BandFilterKind, center_hz: f64, sample_rate_hz: f64, db_gain: f64) -> Self {
        if !db_gain.is_finite() || db_gain.abs() < 1e-6 || sample_rate_hz <= 0.0 {
            return Self::identity();
        }

        // Guard against Nyquist instability on lower hardware sample rates (e.g. 22.05 / 32 kHz).
        let clamped_freq = center_hz.clamp(10.0, sample_rate_hz * 0.45);
        let w0 = 2.0 * PI * clamped_freq / sample_rate_hz;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let a = 10.0_f64.powf(db_gain / 40.0);

        let (b0, b1, b2, a0, a1, a2) = match kind {
            BandFilterKind::Peaking => {
                let alpha = sin_w0 / (2.0 * SQRT_2);
                (
                    1.0 + alpha * a,
                    -2.0 * cos_w0,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cos_w0,
                    1.0 - alpha / a,
                )
            }
            BandFilterKind::LowShelf => {
                let alpha =
                    (sin_w0 / 2.0) * ((a + 1.0 / a) * (1.0 / SHELVE_SLOPE - 1.0) + 2.0).sqrt();
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0),
                    a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha),
                    (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0),
                    (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha,
                )
            }
            BandFilterKind::HighShelf => {
                let alpha =
                    (sin_w0 / 2.0) * ((a + 1.0 / a) * (1.0 / SHELVE_SLOPE - 1.0) + 2.0).sqrt();
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0),
                    a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha),
                    (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos_w0),
                    (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha,
                )
            }
        };

        if !a0.is_finite() || a0.abs() < 1e-12 {
            return Self::identity();
        }

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            bypass: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct EqBand {
    kind: BandFilterKind,
    center_hz: f64,
    coeffs: BiquadCoeffs,
    states: [BiquadState; MAX_EQ_CHANNELS],
}

impl EqBand {
    fn new(kind: BandFilterKind, center_hz: f64) -> Self {
        Self {
            kind,
            center_hz,
            coeffs: BiquadCoeffs::identity(),
            states: [BiquadState::default(); MAX_EQ_CHANNELS],
        }
    }

    fn update(&mut self, sample_rate_hz: f64, db_gain: f64) {
        self.coeffs = BiquadCoeffs::design(self.kind, self.center_hz, sample_rate_hz, db_gain);
    }

    fn reset(&mut self) {
        self.states = [BiquadState::default(); MAX_EQ_CHANNELS];
    }

    #[inline]
    fn process_sample(&mut self, channel: usize, x: f64) -> f64 {
        if self.coeffs.bypass {
            return x;
        }
        let Some(st) = self.states.get_mut(channel) else {
            return x;
        };
        let c = self.coeffs;
        let y = c.b0 * x + st.z1;
        st.z1 = c.b1 * x - c.a1 * y + st.z2;
        st.z2 = c.b2 * x - c.a2 * y;
        if y.is_finite() { y } else { 0.0 }
    }
}

/// Pre-allocated 10-band cascaded biquad equalizer + preamp in `f64` precision.
#[derive(Debug, Clone)]
pub struct EqFilterBank {
    sample_rate_hz: u32,
    enabled: bool,
    preamp_linear: f64,
    bands: [EqBand; EQ_BAND_COUNT],
}

impl EqFilterBank {
    /// Pre-allocates the 10-band RBJ filter bank for `sample_rate_hz` (`Flat` / bypassed).
    #[must_use]
    pub fn new(sample_rate_hz: u32) -> Self {
        let bands = std::array::from_fn(|idx| {
            let kind = match idx {
                0 => BandFilterKind::LowShelf,
                i if i == EQ_BAND_COUNT - 1 => BandFilterKind::HighShelf,
                _ => BandFilterKind::Peaking,
            };
            EqBand::new(kind, f64::from(EQ_CENTER_FREQS_HZ[idx]))
        });

        Self {
            sample_rate_hz: sample_rate_hz.max(1),
            enabled: false,
            preamp_linear: 1.0,
            bands,
        }
    }

    /// Updates filter coefficients and preamp gain cleanly without resetting delay lines.
    pub fn update_settings(&mut self, settings: &EqSettings) {
        let clean = settings.sanitized();
        self.enabled = clean.enabled;
        self.preamp_linear = if clean.preamp_db.abs() < 1e-6 {
            1.0
        } else {
            10.0_f64.powf(f64::from(clean.preamp_db) / 20.0)
        };

        let fs = f64::from(self.sample_rate_hz);
        for (band, &db) in self.bands.iter_mut().zip(clean.bands_db.iter()) {
            band.update(fs, f64::from(db));
        }
    }

    /// Clears internal IIR filter delay states (`z1`, `z2`) on seek or discontinuous track jumps.
    pub fn reset(&mut self) {
        for band in &mut self.bands {
            band.reset();
        }
    }

    /// Processes interleaved `f32` audio frames in-place with zero heap allocations.
    pub fn process_interleaved(&mut self, samples: &mut [f32], channels: usize) {
        if !self.enabled || channels == 0 || samples.is_empty() {
            return;
        }
        let active_channels = channels.min(MAX_EQ_CHANNELS);
        let preamp = self.preamp_linear;

        for frame in samples.chunks_exact_mut(channels) {
            for (ch, sample) in frame.iter_mut().take(active_channels).enumerate() {
                let mut x = f64::from(*sample) * preamp;
                for band in &mut self.bands {
                    x = band.process_sample(ch, x);
                }
                *sample = if x.is_finite() { x as f32 } else { 0.0 };
            }
        }
    }
}
