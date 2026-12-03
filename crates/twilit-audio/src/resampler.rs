//! Sample-rate and channel-layout normalization built on `rubato`.

use crate::AudioError;
use rubato::audioadapter::Adapter;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction, calculate_cutoff,
};

const RESAMPLER_CHUNK_FRAMES: usize = 1024;
const SINC_LEN: usize = 128;
const OVERSAMPLING_FACTOR: usize = 128;

/// Converts arbitrary input sample rate and channel counts into a unified output layout.
pub struct AudioResampler {
    in_rate: u32,
    in_channels: usize,
    out_rate: u32,
    out_channels: usize,
    resampler: Option<Async<f32>>,
    channel_scratch: Vec<f32>,
    pending_input: Vec<f32>,
    output_scratch: Vec<f32>,
    output_cap_frames: usize,
    frames_to_trim: usize,
    total_input_frames: usize,
    total_output_frames: usize,
}

impl AudioResampler {
    /// Creates a resampler/channel-adapter converting `(in_rate, in_channels)` -> `(out_rate, out_channels)`.
    pub fn new(
        in_rate: u32,
        in_channels: usize,
        out_rate: u32,
        out_channels: usize,
    ) -> Result<Self, AudioError> {
        if in_rate == 0 || out_rate == 0 || in_channels == 0 || out_channels == 0 {
            return Err(AudioError::Resample(format!(
                "invalid audio format rates/channels: {in_rate}Hz/{in_channels}ch -> {out_rate}Hz/{out_channels}ch"
            )));
        }

        if in_rate == out_rate {
            return Ok(Self {
                in_rate,
                in_channels,
                out_rate,
                out_channels,
                resampler: None,
                channel_scratch: Vec::new(),
                pending_input: Vec::new(),
                output_scratch: Vec::new(),
                output_cap_frames: 0,
                frames_to_trim: 0,
                total_input_frames: 0,
                total_output_frames: 0,
            });
        }

        let ratio = f64::from(out_rate) / f64::from(in_rate);
        let window = WindowFunction::BlackmanHarris2;
        let params = SincInterpolationParameters {
            sinc_len: SINC_LEN,
            f_cutoff: Some(calculate_cutoff::<f32>(SINC_LEN, window)),
            interpolation: SincInterpolationType::Cubic,
            oversampling_factor: OVERSAMPLING_FACTOR,
            window,
        };

        let resampler = Async::<f32>::new_sinc(
            ratio,
            1.0,
            &params,
            RESAMPLER_CHUNK_FRAMES,
            out_channels,
            FixedAsync::Input,
        )
        .map_err(|err| AudioError::Resample(format!("failed to create sinc resampler: {err}")))?;

        let frames_to_trim = resampler.output_delay();
        let output_cap = resampler.output_frames_max();

        Ok(Self {
            in_rate,
            in_channels,
            out_rate,
            out_channels,
            resampler: Some(resampler),
            channel_scratch: Vec::with_capacity(RESAMPLER_CHUNK_FRAMES * out_channels),
            pending_input: Vec::with_capacity(RESAMPLER_CHUNK_FRAMES * out_channels * 2),
            output_scratch: vec![0.0_f32; output_cap * out_channels],
            output_cap_frames: output_cap,
            frames_to_trim,
            total_input_frames: 0,
            total_output_frames: 0,
        })
    }

    /// Returns source sample rate in Hz.
    #[must_use]
    pub const fn in_rate(&self) -> u32 {
        self.in_rate
    }

    /// Returns source channel count.
    #[must_use]
    pub const fn in_channels(&self) -> usize {
        self.in_channels
    }

    /// Returns target output sample rate in Hz.
    #[must_use]
    pub const fn out_rate(&self) -> u32 {
        self.out_rate
    }

    /// Returns target output channel count.
    #[must_use]
    pub const fn out_channels(&self) -> usize {
        self.out_channels
    }

    /// Clears buffered input and resets internal sinc filter state (e.g., after seeking).
    pub fn reset(&mut self) {
        self.pending_input.clear();
        self.total_input_frames = 0;
        self.total_output_frames = 0;
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
            self.frames_to_trim = resampler.output_delay();
        }
    }

    /// Processes interleaved input samples at `(in_rate, in_channels)` and appends resampled
    /// interleaved samples at `(out_rate, out_channels)` into `out`.
    pub fn push_interleaved(
        &mut self,
        input: &[f32],
        out: &mut Vec<f32>,
    ) -> Result<(), AudioError> {
        if input.is_empty() {
            return Ok(());
        }

        if self.resampler.is_none() {
            if self.in_channels == self.out_channels {
                out.extend_from_slice(input);
            } else {
                self.channel_scratch.clear();
                mix_interleaved_channels(
                    input,
                    self.in_channels,
                    &mut self.channel_scratch,
                    self.out_channels,
                );
                out.extend_from_slice(&self.channel_scratch);
            }
            return Ok(());
        }

        if self.in_channels == self.out_channels {
            self.pending_input.extend_from_slice(input);
        } else {
            self.channel_scratch.clear();
            mix_interleaved_channels(
                input,
                self.in_channels,
                &mut self.channel_scratch,
                self.out_channels,
            );
            self.pending_input.extend_from_slice(&self.channel_scratch);
        }

        self.process_full_chunks(out)
    }

    /// Flushes remaining partial input frames and drains the resampler's filter tail into `out`.
    pub fn flush(&mut self, out: &mut Vec<f32>) -> Result<(), AudioError> {
        if self.resampler.is_none() {
            return Ok(());
        }

        self.process_full_chunks(out)?;

        let Some(resampler) = self.resampler.as_mut() else {
            return Ok(());
        };

        let rem_frames = self.pending_input.len() / self.out_channels;
        let final_total_input = self.total_input_frames + rem_frames;
        if final_total_input == 0 {
            return Ok(());
        }

        let expected_total_out =
            (resampler.resample_ratio() * final_total_input as f64).round() as usize;

        if rem_frames > 0 {
            let needed = resampler.input_frames_next();
            let valid_frames = rem_frames.min(needed);
            let adapter_in =
                InterleavedSlice::new(&self.pending_input, self.out_channels, valid_frames)
                    .map_err(|err| AudioError::Resample(format!("invalid flush slice: {err}")))?;
            let indexing = Indexing::new().partial_len(valid_frames);
            let (_, nbr_out) = run_resampler_step(
                resampler,
                &adapter_in,
                &mut self.output_scratch,
                self.out_channels,
                self.output_cap_frames,
                Some(&indexing),
            )?;

            self.total_input_frames += valid_frames;
            self.pending_input.clear();
            let remaining_cap = expected_total_out.saturating_sub(self.total_output_frames);
            append_trimmed_frames(
                &self.output_scratch,
                self.out_channels,
                nbr_out,
                &mut self.frames_to_trim,
                &mut self.total_output_frames,
                Some(remaining_cap),
                out,
            );
        }

        if self.total_output_frames < expected_total_out {
            // Feed zero-length tail chunks to flush buffered delay frames up to exact expected length.
            let empty_in = InterleavedSlice::<&[f32]>::new(&[], self.out_channels, 0)
                .map_err(|err| AudioError::Resample(format!("empty tail slice error: {err}")))?;
            let tail_indexing = Indexing::new().partial_len(0);

            while self.total_output_frames < expected_total_out {
                let (_, nbr_out) = run_resampler_step(
                    resampler,
                    &empty_in,
                    &mut self.output_scratch,
                    self.out_channels,
                    self.output_cap_frames,
                    Some(&tail_indexing),
                )?;

                if nbr_out == 0 {
                    break;
                }
                let remaining_cap = expected_total_out.saturating_sub(self.total_output_frames);
                append_trimmed_frames(
                    &self.output_scratch,
                    self.out_channels,
                    nbr_out,
                    &mut self.frames_to_trim,
                    &mut self.total_output_frames,
                    Some(remaining_cap),
                    out,
                );
            }
        }

        Ok(())
    }

    fn process_full_chunks(&mut self, out: &mut Vec<f32>) -> Result<(), AudioError> {
        let Some(resampler) = self.resampler.as_mut() else {
            return Ok(());
        };

        let mut offset_frames = 0_usize;
        let total_pending_frames = self.pending_input.len() / self.out_channels;

        loop {
            let needed = resampler.input_frames_next();
            if total_pending_frames.saturating_sub(offset_frames) < needed {
                break;
            }
            let start_sample = offset_frames * self.out_channels;
            let slice =
                &self.pending_input[start_sample..start_sample + needed * self.out_channels];
            let adapter_in = InterleavedSlice::new(slice, self.out_channels, needed)
                .map_err(|err| AudioError::Resample(format!("input slice error: {err}")))?;

            let (nbr_in, nbr_out) = run_resampler_step(
                resampler,
                &adapter_in,
                &mut self.output_scratch,
                self.out_channels,
                self.output_cap_frames,
                None,
            )?;

            offset_frames += nbr_in;
            self.total_input_frames += nbr_in;

            append_trimmed_frames(
                &self.output_scratch,
                self.out_channels,
                nbr_out,
                &mut self.frames_to_trim,
                &mut self.total_output_frames,
                None,
                out,
            );
        }

        if offset_frames > 0 {
            self.pending_input
                .drain(..offset_frames * self.out_channels);
        }

        Ok(())
    }
}

fn run_resampler_step(
    resampler: &mut Async<f32>,
    adapter_in: &dyn Adapter<f32>,
    output_scratch: &mut [f32],
    out_channels: usize,
    output_cap_frames: usize,
    indexing: Option<&Indexing>,
) -> Result<(usize, usize), AudioError> {
    let mut adapter_out =
        InterleavedSlice::new_mut(output_scratch, out_channels, output_cap_frames)
            .map_err(|err| AudioError::Resample(format!("output slice error: {err}")))?;
    resampler
        .process_into_buffer(adapter_in, &mut adapter_out, indexing)
        .map_err(|err| AudioError::Resample(format!("resampler process error: {err}")))
}

fn append_trimmed_frames(
    src: &[f32],
    channels: usize,
    produced_frames: usize,
    frames_to_trim: &mut usize,
    total_output_frames: &mut usize,
    max_keep_frames: Option<usize>,
    out: &mut Vec<f32>,
) {
    let skipped = produced_frames.min(*frames_to_trim);
    *frames_to_trim -= skipped;
    let available = produced_frames.saturating_sub(skipped);
    let kept = match max_keep_frames {
        Some(limit) => available.min(limit),
        None => available,
    };
    if kept > 0 {
        let start = skipped * channels;
        let end = start + kept * channels;
        if let Some(slice) = src.get(start..end) {
            out.extend_from_slice(slice);
            *total_output_frames += kept;
        }
    }
}

/// Converts interleaved channel layout (`in_ch` -> `out_ch`) while appending to `out`.
pub fn mix_interleaved_channels(input: &[f32], in_ch: usize, out: &mut Vec<f32>, out_ch: usize) {
    if in_ch == 0 || out_ch == 0 {
        return;
    }
    let frames = input.len() / in_ch;
    out.reserve(frames * out_ch);

    for frame in input.chunks_exact(in_ch) {
        if in_ch == out_ch {
            out.extend_from_slice(frame);
        } else if in_ch == 1 && out_ch == 2 {
            let s = frame[0];
            out.push(s);
            out.push(s);
        } else if out_ch == 1 {
            let sum: f32 = frame.iter().copied().sum();
            out.push(sum / (in_ch as f32));
        } else if in_ch > 2 && out_ch == 2 {
            let center = frame.get(2).copied().unwrap_or(0.0) * 0.707_106_77;
            let left = (frame[0] + center).clamp(-1.0, 1.0);
            let right = (frame[1] + center).clamp(-1.0, 1.0);
            out.push(left);
            out.push(right);
        } else {
            for ch in 0..out_ch {
                out.push(frame[ch % in_ch]);
            }
        }
    }
}
