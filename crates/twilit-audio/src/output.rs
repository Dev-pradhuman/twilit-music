//! Real-time audio output backends (`CpalOutput` and deterministic `NullOutput`).
//!
//! # Real-Time Safety
//! `render_rt_samples` runs inside hardware audio callbacks and strictly obeys RT invariants:
//! zero heap allocations, zero locks/mutexes, zero blocking I/O, and zero panics.

use crate::AudioError;
use crate::dsp::DspControl;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Interleaved sample tagged with its playback epoch for lock-free seek flushing.
#[derive(Debug, Clone, Copy, Default)]
pub struct TaggedSample {
    /// Playback epoch identifier at the time this sample was produced.
    pub epoch: u16,
    /// Normalized PCM sample value in `[-1.0, 1.0]`.
    pub sample: f32,
}

/// Output stream format advertised by an `AudioOutput` backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputSpec {
    /// Device sample rate in Hz.
    pub sample_rate_hz: u32,
    /// Device channel count.
    pub channels: u16,
}

/// Abstract audio sink trait decoupling `AudioEngine` from hardware drivers.
pub trait AudioOutput: Send {
    /// Returns the active output sample rate and channel configuration.
    fn spec(&self) -> OutputSpec;
    /// Identifies the underlying output driver backend (`"cpal"` or `"null"`).
    fn backend_name(&self) -> &'static str;
    /// Starts or resumes hardware/sink audio consumption.
    fn start(&mut self) -> Result<(), AudioError>;
    /// Pauses hardware/sink audio consumption.
    fn pause(&mut self) -> Result<(), AudioError>;
}

/// Strictly real-time-safe audio callback core shared by `CpalOutput` and `NullOutput`.
///
/// Discards stale pre-seek samples (`epoch != active_epoch`), silences output cleanly when paused
/// without draining buffered samples, fills underruns with `S::EQUILIBRIUM`, and updates consumed
/// frame counters atomically.
pub fn render_rt_samples<S>(
    out: &mut [S],
    channels: usize,
    consumer: &mut rtrb::Consumer<TaggedSample>,
    dsp: &DspControl,
) where
    S: SizedSample + FromSample<f32>,
{
    if out.is_empty() || channels == 0 {
        out.fill(S::EQUILIBRIUM);
        return;
    }

    let epoch = dsp.active_epoch();

    // Flush any leading stale samples from prior seek/skip epochs without leaving the RT thread.
    let mut flush_budget = consumer.slots();
    while flush_budget > 0 {
        match consumer.peek() {
            Ok(tagged) if tagged.epoch != epoch => {
                let _ = consumer.pop();
                flush_budget -= 1;
            }
            _ => break,
        }
    }

    if dsp.is_paused() {
        out.fill(S::EQUILIBRIUM);
        return;
    }

    let gain = dsp.effective_gain();
    let mut frames_consumed: u64 = 0;

    for frame_slice in out.chunks_exact_mut(channels) {
        if consumer.slots() < channels {
            frame_slice.fill(S::EQUILIBRIUM);
            continue;
        }
        match consumer.peek() {
            Ok(tagged) if tagged.epoch == epoch => {}
            _ => {
                frame_slice.fill(S::EQUILIBRIUM);
                continue;
            }
        }

        let mut frame_valid = true;
        for out_sample in frame_slice.iter_mut() {
            match consumer.pop() {
                Ok(tagged) => {
                    let scaled = (tagged.sample * gain).clamp(-1.0, 1.0);
                    *out_sample = S::from_sample(scaled);
                }
                Err(_) => {
                    *out_sample = S::EQUILIBRIUM;
                    frame_valid = false;
                }
            }
        }
        if frame_valid {
            frames_consumed += 1;
        }
    }

    // Zero any trailing partial remainder if `out.len()` is not divisible by `channels`.
    let remainder_start = (out.len() / channels) * channels;
    if let Some(tail) = out.get_mut(remainder_start..) {
        tail.fill(S::EQUILIBRIUM);
    }

    dsp.record_frames_consumed(epoch, frames_consumed);
}

/// Hardware audio output backed by `cpal`.
pub struct CpalOutput {
    spec: OutputSpec,
    stream: cpal::Stream,
}

impl CpalOutput {
    /// Opens the system default output device and creates a paused RT audio stream.
    pub fn open_default(
        consumer: rtrb::Consumer<TaggedSample>,
        dsp: Arc<DspControl>,
    ) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| AudioError::Device("no default audio output device found".to_owned()))?;

        let supported = device
            .default_output_config()
            .map_err(|err| AudioError::Device(format!("failed to query output config: {err}")))?;

        let channels = supported.channels();
        let sample_rate_hz = supported.sample_rate();
        let sample_format = supported.sample_format();
        let stream_config = supported.config();

        let stream = match sample_format {
            SampleFormat::F32 => build_typed_stream::<f32>(&device, stream_config, consumer, dsp)?,
            SampleFormat::I16 => build_typed_stream::<i16>(&device, stream_config, consumer, dsp)?,
            SampleFormat::U16 => build_typed_stream::<u16>(&device, stream_config, consumer, dsp)?,
            SampleFormat::I32 => build_typed_stream::<i32>(&device, stream_config, consumer, dsp)?,
            other => {
                return Err(AudioError::Device(format!(
                    "unsupported hardware sample format: {other}"
                )));
            }
        };

        Ok(Self {
            spec: OutputSpec {
                sample_rate_hz,
                channels,
            },
            stream,
        })
    }
}

impl AudioOutput for CpalOutput {
    fn spec(&self) -> OutputSpec {
        self.spec
    }

    fn backend_name(&self) -> &'static str {
        "cpal"
    }

    fn start(&mut self) -> Result<(), AudioError> {
        self.stream
            .play()
            .map_err(|err| AudioError::Device(format!("failed to start audio stream: {err}")))
    }

    fn pause(&mut self) -> Result<(), AudioError> {
        self.stream
            .pause()
            .map_err(|err| AudioError::Device(format!("failed to pause audio stream: {err}")))
    }
}

fn build_typed_stream<S>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut consumer: rtrb::Consumer<TaggedSample>,
    dsp: Arc<DspControl>,
) -> Result<cpal::Stream, AudioError>
where
    S: SizedSample + FromSample<f32> + Send + 'static,
{
    let channels = usize::from(config.channels);
    device
        .build_output_stream(
            config,
            move |data: &mut [S], _info: &cpal::OutputCallbackInfo| {
                render_rt_samples(data, channels, &mut consumer, &dsp);
            },
            move |_err| {
                // Deliberately avoid allocations/locks/I/O inside error callback.
            },
            None,
        )
        .map_err(|err| AudioError::Device(format!("failed to build output stream: {err}")))
}

/// Pacing mode for headless `NullOutput`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NullOutputMode {
    /// Simulates real-time wall-clock consumption cadence.
    Realtime,
    /// Drains rapidly for fast deterministic unit and gapless integration tests.
    FastTap,
}

/// Test handle receiving rendered `f32` audio chunks emitted by `NullOutput`.
#[derive(Debug)]
pub struct NullAudioTap {
    rx: crossbeam_channel::Receiver<Vec<f32>>,
}

impl NullAudioTap {
    /// Drains all currently rendered samples without blocking.
    #[must_use]
    pub fn drain_available(&self) -> Vec<f32> {
        let mut out = Vec::new();
        while let Ok(chunk) = self.rx.try_recv() {
            out.extend_from_slice(&chunk);
        }
        out
    }

    /// Collects samples until `min_samples` are captured or `timeout` elapses.
    #[must_use]
    pub fn collect_samples(&self, min_samples: usize, timeout: Duration) -> Vec<f32> {
        let mut out = Vec::new();
        let deadline = std::time::Instant::now() + timeout;
        while out.len() < min_samples {
            let now = std::time::Instant::now();
            if now >= deadline {
                break;
            }
            let rem = deadline.saturating_duration_since(now);
            match self.rx.recv_timeout(rem.min(Duration::from_millis(20))) {
                Ok(chunk) => out.extend_from_slice(&chunk),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            }
        }
        out.extend(self.drain_available());
        out
    }
}

/// Deterministic headless sink simulating hardware consumption for tests and CI.
pub struct NullOutput {
    spec: OutputSpec,
    active: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl NullOutput {
    /// Creates a paused `NullOutput` along with a `NullAudioTap` capturing rendered samples.
    pub fn open(
        spec: OutputSpec,
        mut consumer: rtrb::Consumer<TaggedSample>,
        dsp: Arc<DspControl>,
        mode: NullOutputMode,
    ) -> Result<(Self, NullAudioTap), AudioError> {
        if spec.sample_rate_hz == 0 || spec.channels == 0 {
            return Err(AudioError::InvalidInput(
                "NullOutput requires non-zero sample rate and channels".to_owned(),
            ));
        }

        let active = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::new(AtomicBool::new(false));
        let active_clone = Arc::clone(&active);
        let shutdown_clone = Arc::clone(&shutdown);

        let (tap_tx, tap_rx) = crossbeam_channel::bounded::<Vec<f32>>(512);
        let channels = usize::from(spec.channels);
        let block_frames = match mode {
            NullOutputMode::Realtime => ((spec.sample_rate_hz / 100) as usize).max(64),
            NullOutputMode::FastTap => 512,
        };
        let sleep_dur = match mode {
            NullOutputMode::Realtime => Duration::from_millis(10),
            NullOutputMode::FastTap => Duration::from_millis(1),
        };

        let worker = thread::Builder::new()
            .name("twilit-null-output".to_owned())
            .spawn(move || {
                let mut block = vec![0.0_f32; block_frames * channels];
                while !shutdown_clone.load(Ordering::Acquire) {
                    if active_clone.load(Ordering::Acquire) {
                        let (_, before_frames) = dsp.epoch_and_frames();
                        render_rt_samples(&mut block, channels, &mut consumer, &dsp);
                        let (_, after_frames) = dsp.epoch_and_frames();
                        let produced_frames =
                            usize::try_from(after_frames.saturating_sub(before_frames))
                                .unwrap_or(0)
                                .min(block_frames);
                        if produced_frames > 0 {
                            let sample_count = produced_frames * channels;
                            if let Some(valid) = block.get(..sample_count) {
                                let _ = tap_tx.try_send(valid.to_vec());
                            }
                        }
                    }
                    thread::sleep(sleep_dur);
                }
            })?;

        Ok((
            Self {
                spec,
                active,
                shutdown,
                worker: Some(worker),
            },
            NullAudioTap { rx: tap_rx },
        ))
    }
}

impl AudioOutput for NullOutput {
    fn spec(&self) -> OutputSpec {
        self.spec
    }

    fn backend_name(&self) -> &'static str {
        "null"
    }

    fn start(&mut self) -> Result<(), AudioError> {
        self.active.store(true, Ordering::Release);
        Ok(())
    }

    fn pause(&mut self) -> Result<(), AudioError> {
        self.active.store(false, Ordering::Release);
        Ok(())
    }
}

impl Drop for NullOutput {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
