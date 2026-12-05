//! Multi-threaded lock-free audio playback engine with sample-accurate gapless transitions.

use crate::AudioError;
use crate::decoder::SymphoniaDecoder;
use crate::dsp::{DspControl, PeakLimiter, apply_gain_in_place, replay_gain_linear};
use crate::eq::EqFilterBank;
use crate::output::{
    AudioOutput, CpalOutput, NullAudioTap, NullOutput, NullOutputMode, OutputSpec, TaggedSample,
};
use crate::queue::{PlaybackQueue, PreviousAction};
use crate::resampler::AudioResampler;
use crate::stream_cache::{DEFAULT_MAX_STREAM_CACHE_BYTES, StreamCache};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use std::collections::VecDeque;
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use twilit_core::{
    AppError, AudioDspSettings, AudioFormat, AudioSignalPath, AutoplayRadioProvider,
    CanonicalTrack, DomainEvent, LocalFileStreamResolver, MAX_CROSSFADE_MS, PlaybackSnapshot,
    PlaybackState, ProviderId, QueueItem, RepeatMode, ReplayGainMode, StreamResolver, TrackId,
    redact_sensitive_url,
};

/// 131,072 tagged sample slots (~1 MB; ~1.36s at 48kHz stereo).
const RING_BUFFER_SAMPLES: usize = 131_072;
const COMMAND_CHANNEL_CAPACITY: usize = 64;
const EVENT_CHANNEL_CAPACITY: usize = 512;
const DSP_SCRATCH_FRAMES: usize = 4096;
const POSITION_EMIT_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Debug)]
enum EngineCommand {
    PlayQueue {
        items: Vec<QueueItem>,
        start_index: usize,
    },
    Enqueue {
        items: Vec<QueueItem>,
        play_next: bool,
    },
    JumpTo(usize),
    MoveItem {
        from_index: usize,
        to_index: usize,
    },
    RemoveAt(usize),
    ClearQueue,
    UpdateTrackLiked {
        track_id: TrackId,
        liked: bool,
    },
    Play,
    Pause,
    TogglePlayPause,
    Stop,
    Seek(u64),
    Next,
    Previous,
    SetVolume(f32),
    SetMute(bool),
    SetRepeat(RepeatMode),
    SetShuffle(bool),
    SetAutoplayRadio(bool),
    SetDspSettings(AudioDspSettings),
    Shutdown,
}

struct ActiveDecoder {
    queue_pos: usize,
    track: CanonicalTrack,
    source_sample_rate_hz: u32,
    source_bit_depth: Option<u16>,
    decoder: SymphoniaDecoder,
    resampler: AudioResampler,
    decoded_scratch: Vec<f32>,
    resampled_scratch: Vec<f32>,
    pending_out: Vec<f32>,
    pending_offset: usize,
    eof_reached: bool,
    flushed: bool,
}

#[derive(Debug, Clone)]
struct ActiveSpan {
    queue_pos: usize,
    track: CanonicalTrack,
    source_sample_rate_hz: Option<u32>,
    source_bit_depth: Option<u16>,
    start_frame: u64,
    end_frame: Option<u64>,
    seek_offset_ms: u64,
    duration_ms: u64,
}

/// Public handle to the headless `twilit-audio` playback engine.
pub struct AudioEngine {
    cmd_tx: Sender<EngineCommand>,
    event_rx: Receiver<DomainEvent>,
    dsp: Arc<DspControl>,
    snapshot: Arc<Mutex<PlaybackSnapshot>>,
    queue_items: Arc<Mutex<Vec<QueueItem>>>,
    dsp_settings: Arc<Mutex<AudioDspSettings>>,
    signal_path: Arc<Mutex<AudioSignalPath>>,
    autoplay_radio: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AudioEngine {
    /// Initializes the audio engine backed by the system default `cpal` hardware device
    /// and a standalone local filesystem `StreamResolver`.
    pub fn new_hardware() -> Result<Self, AudioError> {
        Self::with_hardware_resolver(
            Arc::new(LocalFileStreamResolver),
            StreamCache::default_ephemeral().dir().to_path_buf(),
        )
    }

    /// Initializes the hardware audio engine with an explicit lazy `StreamResolver` and cache path.
    pub fn with_hardware_resolver(
        resolver: Arc<dyn StreamResolver>,
        stream_cache_dir: PathBuf,
    ) -> Result<Self, AudioError> {
        Self::with_hardware_and_radio(resolver, stream_cache_dir, None, false)
    }

    /// Initializes the hardware audio engine with a lazy `StreamResolver` and optional Track Radio provider.
    pub fn with_hardware_and_radio(
        resolver: Arc<dyn StreamResolver>,
        stream_cache_dir: PathBuf,
        radio_provider: Option<Arc<dyn AutoplayRadioProvider>>,
        autoplay_radio_enabled: bool,
    ) -> Result<Self, AudioError> {
        let (producer, consumer) = rtrb::RingBuffer::new(RING_BUFFER_SAMPLES);
        let dsp = Arc::new(DspControl::new());
        let output = CpalOutput::open_default(consumer, Arc::clone(&dsp))?;
        let cache = StreamCache::new(stream_cache_dir, DEFAULT_MAX_STREAM_CACHE_BYTES);
        Self::spawn(
            producer,
            Box::new(output),
            dsp,
            resolver,
            cache,
            radio_provider,
            autoplay_radio_enabled,
        )
    }

    /// Initializes the audio engine backed by a deterministic headless `NullOutput` sink
    /// using the standalone local filesystem `StreamResolver`.
    pub fn new_null(
        spec: OutputSpec,
        mode: NullOutputMode,
    ) -> Result<(Self, NullAudioTap), AudioError> {
        Self::with_null_resolver(
            spec,
            mode,
            Arc::new(LocalFileStreamResolver),
            StreamCache::default_ephemeral().dir().to_path_buf(),
        )
    }

    /// Initializes a deterministic `NullOutput` engine with a custom `StreamResolver` and cache dir.
    pub fn with_null_resolver(
        spec: OutputSpec,
        mode: NullOutputMode,
        resolver: Arc<dyn StreamResolver>,
        stream_cache_dir: PathBuf,
    ) -> Result<(Self, NullAudioTap), AudioError> {
        Self::with_null_and_radio(spec, mode, resolver, stream_cache_dir, None, false)
    }

    /// Initializes a deterministic `NullOutput` engine with a `StreamResolver` and optional Track Radio provider.
    pub fn with_null_and_radio(
        spec: OutputSpec,
        mode: NullOutputMode,
        resolver: Arc<dyn StreamResolver>,
        stream_cache_dir: PathBuf,
        radio_provider: Option<Arc<dyn AutoplayRadioProvider>>,
        autoplay_radio_enabled: bool,
    ) -> Result<(Self, NullAudioTap), AudioError> {
        let (producer, consumer) = rtrb::RingBuffer::new(RING_BUFFER_SAMPLES);
        let dsp = Arc::new(DspControl::new());
        let (output, tap) = NullOutput::open(spec, consumer, Arc::clone(&dsp), mode)?;
        let cache = StreamCache::new(stream_cache_dir, DEFAULT_MAX_STREAM_CACHE_BYTES);
        let engine = Self::spawn(
            producer,
            Box::new(output),
            dsp,
            resolver,
            cache,
            radio_provider,
            autoplay_radio_enabled,
        )?;
        Ok((engine, tap))
    }

    fn spawn(
        producer: rtrb::Producer<TaggedSample>,
        output: Box<dyn AudioOutput>,
        dsp: Arc<DspControl>,
        resolver: Arc<dyn StreamResolver>,
        stream_cache: StreamCache,
        radio_provider: Option<Arc<dyn AutoplayRadioProvider>>,
        autoplay_radio_enabled: bool,
    ) -> Result<Self, AudioError> {
        let (cmd_tx, cmd_rx) = crossbeam_channel::bounded(COMMAND_CHANNEL_CAPACITY);
        let (event_tx, event_rx) = crossbeam_channel::bounded(EVENT_CHANNEL_CAPACITY);

        let initial_snapshot = PlaybackSnapshot {
            state: PlaybackState::Stopped,
            current_track: None,
            position_ms: 0,
            duration_ms: 0,
            volume: dsp.volume(),
            muted: dsp.is_muted(),
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            queue_len: 0,
            current_index: None,
        };
        let out_spec = output.spec();
        let backend_name = output.backend_name().to_owned();
        let initial_signal_path = AudioSignalPath {
            source_format: AudioFormat::Unknown,
            source_sample_rate_hz: None,
            source_bitrate_kbps: None,
            source_bit_depth: None,
            output_sample_rate_hz: out_spec.sample_rate_hz,
            output_channels: out_spec.channels,
            resampler_mode: "Idle".to_owned(),
            dsp_summary: format_dsp_summary(&AudioDspSettings::default()),
            backend: backend_name,
            replay_gain_mode: "off".to_owned(),
            eq_enabled: false,
            crossfade_ms: 0,
        };

        let snapshot = Arc::new(Mutex::new(initial_snapshot));
        let snapshot_worker = Arc::clone(&snapshot);
        let queue_items = Arc::new(Mutex::new(Vec::new()));
        let queue_worker = Arc::clone(&queue_items);
        let dsp_settings = Arc::new(Mutex::new(AudioDspSettings::default()));
        let dsp_settings_worker = Arc::clone(&dsp_settings);
        let signal_path = Arc::new(Mutex::new(initial_signal_path));
        let signal_path_worker = Arc::clone(&signal_path);
        let autoplay_radio = Arc::new(AtomicBool::new(autoplay_radio_enabled));
        let autoplay_radio_worker = Arc::clone(&autoplay_radio);

        let dsp_shared = Arc::clone(&dsp);
        let worker = thread::Builder::new()
            .name("twilit-audio-worker".to_owned())
            .spawn(move || {
                let mut runner = AudioWorker::new(
                    producer,
                    output,
                    dsp,
                    cmd_rx,
                    event_tx,
                    snapshot_worker,
                    queue_worker,
                    dsp_settings_worker,
                    signal_path_worker,
                    resolver,
                    stream_cache,
                    radio_provider,
                    autoplay_radio_worker,
                );
                runner.run();
            })?;

        Ok(Self {
            cmd_tx,
            event_rx,
            dsp: dsp_shared,
            snapshot,
            queue_items,
            dsp_settings,
            signal_path,
            autoplay_radio,
            worker: Mutex::new(Some(worker)),
        })
    }

    /// Returns a cloned receiver handle for subscribing to `DomainEvent` updates.
    #[must_use]
    pub fn subscribe_events(&self) -> Receiver<DomainEvent> {
        self.event_rx.clone()
    }

    /// Returns the most recent authoritative `PlaybackSnapshot`.
    #[must_use]
    pub fn snapshot(&self) -> PlaybackSnapshot {
        match self.snapshot.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Returns the active playback queue in current play order.
    #[must_use]
    pub fn queue(&self) -> Vec<QueueItem> {
        match self.queue_items.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Replaces the playback queue and starts playing from `start_index`.
    pub fn play_queue(&self, items: Vec<QueueItem>, start_index: usize) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::PlayQueue { items, start_index })
    }

    /// Enqueues items either immediately after the current track or at the end of the queue.
    pub fn enqueue(&self, items: Vec<QueueItem>, play_next: bool) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::Enqueue { items, play_next })
    }

    /// Jumps directly to a `0`-based index in the active playback queue.
    pub fn jump_to(&self, index: usize) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::JumpTo(index))
    }

    /// Removes the `0`-based item from the active playback queue.
    pub fn remove_queue_item(&self, index: usize) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::RemoveAt(index))
    }

    /// Clears all items from the active playback queue and stops playback.
    pub fn clear_queue(&self) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::ClearQueue)
    }

    /// Synchronizes liked state for any matching track inside the active queue/track metadata.
    pub fn set_track_liked(&self, track_id: TrackId, liked: bool) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::UpdateTrackLiked { track_id, liked })
    }

    /// Convenience helper for playing local filesystem audio paths sequentially.
    pub fn play_local_files(&self, paths: &[&Path], start_index: usize) -> Result<(), AudioError> {
        let mut items = Vec::with_capacity(paths.len());
        for (idx, path) in paths.iter().enumerate() {
            items.push(queue_item_from_local_path(path, idx)?);
        }
        self.play_queue(items, start_index)
    }

    /// Starts or resumes playback of the current queue item.
    pub fn play(&self) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::Play)
    }

    /// Pauses playback cleanly while preserving buffered samples.
    pub fn pause(&self) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::Pause)
    }

    /// Toggles between playing and paused states.
    pub fn toggle_play_pause(&self) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::TogglePlayPause)
    }

    /// Stops playback and resets elapsed position to zero.
    pub fn stop(&self) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::Stop)
    }

    /// Seeks sample-accurately within the active track.
    pub fn seek_ms(&self, position_ms: u64) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::Seek(position_ms))
    }

    /// Advances to the next queued track.
    pub fn next(&self) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::Next)
    }

    /// Restarts current track if elapsed > 3s, otherwise moves to previous track.
    pub fn previous(&self) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::Previous)
    }

    /// Sets playback volume (`0.0..=1.5`).
    pub fn set_volume(&self, volume: f32) -> Result<(), AudioError> {
        self.dsp.set_volume(volume);
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.volume = self.dsp.volume();
        }
        self.send_cmd(EngineCommand::SetVolume(volume))
    }

    /// Enables or disables mute.
    pub fn set_mute(&self, muted: bool) -> Result<(), AudioError> {
        self.dsp.set_muted(muted);
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.muted = self.dsp.is_muted();
        }
        self.send_cmd(EngineCommand::SetMute(muted))
    }

    /// Sets queue repeat mode (`Off`, `All`, `One`).
    pub fn set_repeat(&self, mode: RepeatMode) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::SetRepeat(mode))
    }

    /// Enables or disables reversible queue shuffle.
    pub fn set_shuffle(&self, enabled: bool) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::SetShuffle(enabled))
    }

    /// Moves a queued item from `from_index` to `to_index` in the active play order.
    pub fn move_queue_item(&self, from_index: usize, to_index: usize) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::MoveItem {
            from_index,
            to_index,
        })
    }

    /// Enables or disables local Track Radio autoplay when the queue ends.
    pub fn set_autoplay_radio(&self, enabled: bool) -> Result<(), AudioError> {
        self.autoplay_radio.store(enabled, Ordering::Release);
        self.send_cmd(EngineCommand::SetAutoplayRadio(enabled))
    }

    /// Returns whether local Track Radio autoplay is currently enabled.
    #[must_use]
    pub fn is_autoplay_radio(&self) -> bool {
        self.autoplay_radio.load(Ordering::Acquire)
    }

    /// Returns an auditable snapshot of the active end-to-end audio signal path.
    #[must_use]
    pub fn signal_path(&self) -> AudioSignalPath {
        match self.signal_path.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Returns the most recent authoritative `AudioDspSettings`.
    #[must_use]
    pub fn dsp_settings(&self) -> AudioDspSettings {
        match self.dsp_settings.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Applies updated 10-band EQ, ReplayGain, and crossfade settings live without stopping playback.
    pub fn update_dsp_settings(&self, settings: AudioDspSettings) -> Result<(), AudioError> {
        self.send_cmd(EngineCommand::SetDspSettings(settings.sanitized()))
    }

    /// Requests orderly shutdown and joins the audio worker thread.
    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(EngineCommand::Shutdown);
        if let Ok(mut guard) = self.worker.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }

    fn send_cmd(&self, cmd: EngineCommand) -> Result<(), AudioError> {
        self.cmd_tx.send(cmd).map_err(|_| AudioError::ChannelClosed)
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Builds a canonical `QueueItem` from a local filesystem audio path by probing its stream header.
pub fn queue_item_from_local_path(path: &Path, idx: usize) -> Result<QueueItem, AudioError> {
    if !path.exists() {
        return Err(AudioError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("audio file not found: {}", path.display()),
        )));
    }
    let decoder = SymphoniaDecoder::open_path(path)?;
    let info = decoder.info();
    let path_str = path.to_string_lossy().into_owned();
    let title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Track")
        .to_owned();
    let format = path
        .extension()
        .and_then(|e| e.to_str())
        .and_then(|ext| ext.parse::<AudioFormat>().ok())
        .unwrap_or(AudioFormat::Unknown);
    let file_size = std::fs::metadata(path).map_or(0, |m| m.len());

    let track = CanonicalTrack {
        id: TrackId::new(format!("local:{idx}:{path_str}"))?,
        provider_id: ProviderId::local(),
        external_id: path_str.clone(),
        title,
        artist: "Local File".to_owned(),
        album: "Local Playback".to_owned(),
        album_artist: None,
        track_number: None,
        disc_number: None,
        duration_ms: info.duration_ms,
        genre: None,
        year: None,
        file_path: path_str,
        file_size,
        bitrate_kbps: None,
        sample_rate_hz: Some(info.sample_rate_hz),
        format,
        artwork_hash: None,
        dominant_color_hex: None,
        secondary_color_hex: None,
        is_liked: false,
        added_at_unix: 0,
        updated_at_unix: 0,
        replay_gain: None,
    };

    Ok(QueueItem::from_track(format!("qi:{idx}"), track, true))
}

/// Pre-allocated fixed-capacity circular sample buffer holding outgoing track tail frames for crossfade.
struct CrossfadeTailBuffer {
    channels: usize,
    capacity_frames: usize,
    buffer: Vec<f32>,
    head_frame: usize,
    len_frames: usize,
}

impl CrossfadeTailBuffer {
    fn new(capacity_frames: usize, channels: usize) -> Self {
        let ch = channels.max(1);
        let cap = capacity_frames.max(1);
        Self {
            channels: ch,
            capacity_frames: cap,
            buffer: vec![0.0; cap * ch],
            head_frame: 0,
            len_frames: 0,
        }
    }

    const fn len_frames(&self) -> usize {
        self.len_frames
    }

    const fn capacity_frames(&self) -> usize {
        self.capacity_frames
    }

    fn clear(&mut self) {
        self.head_frame = 0;
        self.len_frames = 0;
    }

    fn push_frames(&mut self, interleaved: &[f32]) -> usize {
        let avail_frames = interleaved.len() / self.channels;
        let room_frames = self.capacity_frames.saturating_sub(self.len_frames);
        let frames = avail_frames.min(room_frames);
        if frames == 0 {
            return 0;
        }
        let write_frame = (self.head_frame + self.len_frames) % self.capacity_frames;
        let first_frames = frames.min(self.capacity_frames - write_frame);
        let first_samples = first_frames * self.channels;
        let write_idx = write_frame * self.channels;
        self.buffer[write_idx..write_idx + first_samples]
            .copy_from_slice(&interleaved[..first_samples]);

        let rem_frames = frames - first_frames;
        if rem_frames > 0 {
            let rem_samples = rem_frames * self.channels;
            self.buffer[..rem_samples]
                .copy_from_slice(&interleaved[first_samples..first_samples + rem_samples]);
        }
        self.len_frames += frames;
        frames
    }

    fn pop_frames(&mut self, dst: &mut [f32]) -> usize {
        let req_frames = dst.len() / self.channels;
        let frames = req_frames.min(self.len_frames);
        if frames == 0 {
            return 0;
        }
        let first_frames = frames.min(self.capacity_frames - self.head_frame);
        let first_samples = first_frames * self.channels;
        let read_idx = self.head_frame * self.channels;
        dst[..first_samples].copy_from_slice(&self.buffer[read_idx..read_idx + first_samples]);

        let rem_frames = frames - first_frames;
        if rem_frames > 0 {
            let rem_samples = rem_frames * self.channels;
            dst[first_samples..first_samples + rem_samples]
                .copy_from_slice(&self.buffer[..rem_samples]);
        }
        self.head_frame = (self.head_frame + frames) % self.capacity_frames;
        self.len_frames -= frames;
        frames
    }
}

struct ActiveCrossfade {
    incoming: ActiveDecoder,
    total_frames: usize,
    done_frames: usize,
}

struct AudioWorker {
    producer: rtrb::Producer<TaggedSample>,
    output: Box<dyn AudioOutput>,
    out_spec: OutputSpec,
    dsp: Arc<DspControl>,
    cmd_rx: Receiver<EngineCommand>,
    event_tx: Sender<DomainEvent>,
    shared_snapshot: Arc<Mutex<PlaybackSnapshot>>,
    shared_queue: Arc<Mutex<Vec<QueueItem>>>,
    shared_dsp_settings: Arc<Mutex<AudioDspSettings>>,
    shared_signal_path: Arc<Mutex<AudioSignalPath>>,
    resolver: Arc<dyn StreamResolver>,
    stream_cache: StreamCache,
    radio_provider: Option<Arc<dyn AutoplayRadioProvider>>,
    autoplay_radio: Arc<AtomicBool>,
    radio_exhausted_for_track: Option<TrackId>,
    queue: PlaybackQueue,
    state: PlaybackState,
    active_epoch: u16,
    pushed_frames_in_epoch: u64,
    spans: VecDeque<ActiveSpan>,
    current_decoder: Option<ActiveDecoder>,
    prefetched_next: Option<ActiveDecoder>,
    active_crossfade: Option<ActiveCrossfade>,
    dsp_settings: AudioDspSettings,
    eq_bank: EqFilterBank,
    peak_limiter: PeakLimiter,
    crossfade_tail: CrossfadeTailBuffer,
    dsp_scratch: Vec<f32>,
    fade_in_scratch: Vec<f32>,
    last_position_emit: Instant,
    current_position_ms: u64,
}

impl AudioWorker {
    #[allow(clippy::too_many_arguments)]
    fn new(
        producer: rtrb::Producer<TaggedSample>,
        output: Box<dyn AudioOutput>,
        dsp: Arc<DspControl>,
        cmd_rx: Receiver<EngineCommand>,
        event_tx: Sender<DomainEvent>,
        shared_snapshot: Arc<Mutex<PlaybackSnapshot>>,
        shared_queue: Arc<Mutex<Vec<QueueItem>>>,
        shared_dsp_settings: Arc<Mutex<AudioDspSettings>>,
        shared_signal_path: Arc<Mutex<AudioSignalPath>>,
        resolver: Arc<dyn StreamResolver>,
        stream_cache: StreamCache,
        radio_provider: Option<Arc<dyn AutoplayRadioProvider>>,
        autoplay_radio: Arc<AtomicBool>,
    ) -> Self {
        let out_spec = output.spec();
        let active_epoch = dsp.active_epoch();
        let ch = usize::from(out_spec.channels.max(1));
        let max_tail_frames = ((u64::from(out_spec.sample_rate_hz.max(1))
            * u64::from(MAX_CROSSFADE_MS))
            / 1_000) as usize;
        Self {
            producer,
            output,
            out_spec,
            dsp,
            cmd_rx,
            event_tx,
            shared_snapshot,
            shared_queue,
            shared_dsp_settings,
            shared_signal_path,
            resolver,
            stream_cache,
            radio_provider,
            autoplay_radio,
            radio_exhausted_for_track: None,
            queue: PlaybackQueue::new(),
            state: PlaybackState::Stopped,
            active_epoch,
            pushed_frames_in_epoch: 0,
            spans: VecDeque::new(),
            current_decoder: None,
            prefetched_next: None,
            active_crossfade: None,
            dsp_settings: AudioDspSettings::default(),
            eq_bank: EqFilterBank::new(out_spec.sample_rate_hz),
            peak_limiter: PeakLimiter::new(out_spec.sample_rate_hz),
            crossfade_tail: CrossfadeTailBuffer::new(max_tail_frames, ch),
            dsp_scratch: vec![0.0; DSP_SCRATCH_FRAMES * ch],
            fade_in_scratch: vec![0.0; DSP_SCRATCH_FRAMES * ch],
            last_position_emit: Instant::now(),
            current_position_ms: 0,
        }
    }

    fn run(&mut self) {
        loop {
            let timeout = if self.state == PlaybackState::Playing {
                if self.current_decoder.is_some()
                    && self.producer.slots() >= usize::from(self.out_spec.channels)
                {
                    Duration::ZERO
                } else {
                    Duration::from_millis(5)
                }
            } else {
                Duration::from_millis(50)
            };

            let cmd_opt = if timeout.is_zero() {
                self.cmd_rx.try_recv().ok()
            } else {
                match self.cmd_rx.recv_timeout(timeout) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            };

            if let Some(cmd) = cmd_opt {
                if matches!(cmd, EngineCommand::Shutdown) {
                    self.stop_playback(false);
                    break;
                }
                self.handle_command(cmd);
            }

            // Drain any additional queued commands promptly before pushing audio frames.
            while let Ok(cmd) = self.cmd_rx.try_recv() {
                if matches!(cmd, EngineCommand::Shutdown) {
                    self.stop_playback(false);
                    return;
                }
                self.handle_command(cmd);
            }

            if self.state == PlaybackState::Playing {
                self.fill_ring_buffer();
                self.sync_playback_progress();
            }
        }
    }

    fn handle_command(&mut self, cmd: EngineCommand) {
        match cmd {
            EngineCommand::PlayQueue { items, start_index } => {
                self.radio_exhausted_for_track = None;
                self.queue.set_items(items, start_index);
                self.emit_queue_updated();
                self.start_current_queue_item();
            }
            EngineCommand::Enqueue { items, play_next } => {
                self.radio_exhausted_for_track = None;
                let was_idle = self.queue.is_empty() && self.current_decoder.is_none();
                self.queue.enqueue_items(items, play_next);
                if was_idle && !self.queue.is_empty() {
                    self.emit_queue_updated();
                    self.start_current_queue_item();
                } else {
                    self.prefetched_next = None;
                    self.ensure_prefetched_next();
                    self.emit_queue_updated();
                    self.refresh_snapshot();
                }
            }
            EngineCommand::JumpTo(index) => {
                self.radio_exhausted_for_track = None;
                if self.queue.set_current_index(index).is_some() {
                    self.emit_queue_updated();
                    self.start_current_queue_item();
                }
            }
            EngineCommand::MoveItem {
                from_index,
                to_index,
            } => {
                if self.queue.move_item(from_index, to_index) {
                    self.radio_exhausted_for_track = None;
                    self.sync_active_queue_pos_from_queue();
                    if self.active_crossfade.is_none() {
                        self.prefetched_next = None;
                        self.ensure_prefetched_next();
                    }
                    self.emit_queue_updated();
                    self.refresh_snapshot();
                }
            }
            EngineCommand::RemoveAt(index) => {
                if let Some(current_affected) = self.queue.remove_at(index) {
                    self.radio_exhausted_for_track = None;
                    if self.queue.is_empty() {
                        self.emit_queue_updated();
                        self.stop_playback(true);
                    } else if current_affected {
                        self.emit_queue_updated();
                        self.start_current_queue_item();
                    } else {
                        self.sync_active_queue_pos_from_queue();
                        if self.active_crossfade.is_none() {
                            self.prefetched_next = None;
                            self.ensure_prefetched_next();
                        }
                        self.emit_queue_updated();
                        self.refresh_snapshot();
                    }
                }
            }
            EngineCommand::ClearQueue => {
                self.radio_exhausted_for_track = None;
                self.queue.clear();
                self.emit_queue_updated();
                self.stop_playback(true);
            }
            EngineCommand::UpdateTrackLiked { track_id, liked } => {
                self.update_track_liked_state(&track_id, liked);
            }
            EngineCommand::Play => self.resume_or_start(),
            EngineCommand::Pause => self.pause_playback(),
            EngineCommand::TogglePlayPause => match self.state {
                PlaybackState::Playing | PlaybackState::Buffering => self.pause_playback(),
                PlaybackState::Paused | PlaybackState::Stopped => self.resume_or_start(),
            },
            EngineCommand::Stop => self.stop_playback(true),
            EngineCommand::Seek(target_ms) => self.seek_current(target_ms),
            EngineCommand::Next => {
                if self.queue.advance_next(true).is_some()
                    || (self.try_extend_queue_with_radio()
                        && self.queue.advance_next(true).is_some())
                {
                    self.emit_queue_updated();
                    self.start_current_queue_item();
                } else {
                    self.stop_playback(true);
                }
            }
            EngineCommand::Previous => match self.queue.go_previous(self.current_position_ms) {
                PreviousAction::RestartCurrent => {
                    if self.current_decoder.is_some() {
                        self.seek_current(0);
                    } else {
                        self.start_current_queue_item();
                    }
                }
                PreviousAction::SwitchedTrack => {
                    self.emit_queue_updated();
                    self.start_current_queue_item();
                }
                PreviousAction::Empty => self.stop_playback(true),
            },
            EngineCommand::SetVolume(vol) => {
                self.dsp.set_volume(vol);
                self.refresh_snapshot();
                self.emit_controls_changed();
            }
            EngineCommand::SetMute(muted) => {
                self.dsp.set_muted(muted);
                self.refresh_snapshot();
                self.emit_controls_changed();
            }
            EngineCommand::SetRepeat(mode) => {
                self.queue.set_repeat_mode(mode);
                self.prefetched_next = None;
                self.ensure_prefetched_next();
                self.refresh_snapshot();
                self.emit_controls_changed();
            }
            EngineCommand::SetShuffle(enabled) => {
                self.queue.set_shuffle(enabled);
                self.prefetched_next = None;
                self.ensure_prefetched_next();
                self.emit_queue_updated();
                self.refresh_snapshot();
                self.emit_controls_changed();
            }
            EngineCommand::SetAutoplayRadio(enabled) => {
                self.autoplay_radio.store(enabled, Ordering::Release);
                self.radio_exhausted_for_track = None;
                if enabled {
                    self.ensure_prefetched_next();
                }
            }
            EngineCommand::SetDspSettings(settings) => {
                let clean = settings.sanitized();
                let rg_changed = self.dsp_settings.replay_gain != clean.replay_gain;
                self.dsp_settings = clean.clone();
                self.eq_bank.update_settings(&clean.eq);
                if let Ok(mut guard) = self.shared_dsp_settings.lock() {
                    *guard = clean.clone();
                }
                if rg_changed {
                    self.prefetched_next = None;
                    self.ensure_prefetched_next();
                }
                self.refresh_signal_path();
                self.emit(DomainEvent::DspSettingsUpdated { settings: clean });
            }
            EngineCommand::Shutdown => {}
        }
    }

    fn resume_or_start(&mut self) {
        if self.state == PlaybackState::Paused && self.current_decoder.is_some() {
            self.dsp.set_paused(false);
            if let Err(err) = self.output.start() {
                self.emit_error(&err);
                return;
            }
            self.set_state(PlaybackState::Playing);
        } else if !self.queue.is_empty() {
            if self.queue.current_index().is_none() {
                let _ = self.queue.set_current_index(0);
            }
            self.start_current_queue_item();
        }
    }

    fn pause_playback(&mut self) {
        if self.state != PlaybackState::Playing {
            return;
        }
        self.dsp.set_paused(true);
        if let Err(err) = self.output.pause() {
            self.emit_error(&err);
        }
        self.set_state(PlaybackState::Paused);
    }

    fn stop_playback(&mut self, emit_events: bool) {
        self.dsp.set_paused(true);
        let _ = self.output.pause();
        self.active_epoch = self.dsp.bump_epoch();
        self.pushed_frames_in_epoch = 0;
        self.current_decoder = None;
        self.prefetched_next = None;
        self.active_crossfade = None;
        self.crossfade_tail.clear();
        self.eq_bank.reset();
        self.peak_limiter.reset();
        self.spans.clear();
        self.current_position_ms = 0;

        if emit_events {
            self.set_state(PlaybackState::Stopped);
            self.refresh_signal_path();
            self.emit(DomainEvent::TrackChanged { track: None });
            self.emit(DomainEvent::PlaybackPosition {
                position_ms: 0,
                duration_ms: 0,
            });
        } else {
            self.state = PlaybackState::Stopped;
            self.refresh_snapshot();
            self.refresh_signal_path();
        }
    }

    fn start_current_queue_item(&mut self) {
        let Some(pos) = self.queue.current_index() else {
            self.stop_playback(true);
            return;
        };
        let Some(item) = self.queue.get_at(pos).cloned() else {
            self.stop_playback(true);
            return;
        };

        let mut active = match open_active_decoder(
            pos,
            &item,
            self.out_spec,
            self.resolver.as_ref(),
            &self.stream_cache,
        ) {
            Ok(dec) => dec,
            Err(err) => {
                self.emit_error(&err);
                self.stop_playback(true);
                return;
            }
        };
        // Pre-decode first packet so audio frames enter `rtrb` immediately on start.
        if let Err(err) = fill_pending_packet(&mut active, self.dsp_settings.replay_gain) {
            self.emit_error(&err);
            self.stop_playback(true);
            return;
        }

        self.active_epoch = self.dsp.bump_epoch();
        self.pushed_frames_in_epoch = 0;
        self.spans.clear();
        self.prefetched_next = None;
        self.active_crossfade = None;
        self.crossfade_tail.clear();
        self.eq_bank.reset();
        self.peak_limiter.reset();
        self.current_position_ms = 0;

        let duration_ms = active.track.duration_ms;
        let track_clone = active.track.clone();
        self.spans.push_back(ActiveSpan {
            queue_pos: pos,
            track: track_clone.clone(),
            source_sample_rate_hz: Some(active.source_sample_rate_hz),
            source_bit_depth: active.source_bit_depth,
            start_frame: 0,
            end_frame: None,
            seek_offset_ms: 0,
            duration_ms,
        });

        self.current_decoder = Some(active);
        self.refresh_signal_path();
        self.ensure_prefetched_next();
        self.fill_ring_buffer();

        self.dsp.set_paused(false);
        if let Err(err) = self.output.start() {
            self.emit_error(&err);
            self.stop_playback(true);
            return;
        }

        self.set_state(PlaybackState::Playing);
        self.refresh_signal_path();
        self.emit(DomainEvent::TrackChanged {
            track: Some(Box::new(track_clone)),
        });
        self.emit(DomainEvent::PlaybackPosition {
            position_ms: 0,
            duration_ms,
        });
    }

    fn seek_current(&mut self, target_ms: u64) {
        let Some(active) = self.current_decoder.as_mut() else {
            return;
        };
        let actual_ms = match active.decoder.seek_ms(target_ms) {
            Ok(ms) => ms,
            Err(err) => {
                self.emit_error(&err);
                return;
            }
        };

        active.resampler.reset();
        active.pending_out.clear();
        active.pending_offset = 0;
        active.eof_reached = false;
        active.flushed = false;

        self.active_epoch = self.dsp.bump_epoch();
        self.pushed_frames_in_epoch = 0;
        self.active_crossfade = None;
        self.crossfade_tail.clear();
        self.eq_bank.reset();
        self.peak_limiter.reset();
        self.current_position_ms = actual_ms;

        let duration_ms = active.track.duration_ms;
        let source_sample_rate_hz = Some(active.source_sample_rate_hz);
        let source_bit_depth = active.source_bit_depth;
        let span = ActiveSpan {
            queue_pos: active.queue_pos,
            track: active.track.clone(),
            source_sample_rate_hz,
            source_bit_depth,
            start_frame: 0,
            end_frame: None,
            seek_offset_ms: actual_ms,
            duration_ms,
        };
        self.spans.clear();
        self.spans.push_back(span);

        if self.state == PlaybackState::Playing {
            self.fill_ring_buffer();
        }
        self.refresh_snapshot();
        self.emit(DomainEvent::PlaybackPosition {
            position_ms: actual_ms,
            duration_ms,
        });
    }

    fn ensure_prefetched_next(&mut self) {
        if self.prefetched_next.is_some() {
            return;
        }
        let Some(cur_queue_pos) = self.current_decoder.as_ref().map(|c| c.queue_pos) else {
            return;
        };
        let next_pos = match self.queue.peek_next_index(cur_queue_pos, false) {
            Some(pos) => pos,
            None => {
                if self.try_extend_queue_with_radio() {
                    let updated_cur_pos = self
                        .current_decoder
                        .as_ref()
                        .map_or(cur_queue_pos, |d| d.queue_pos);
                    match self.queue.peek_next_index(updated_cur_pos, false) {
                        Some(pos) => pos,
                        None => return,
                    }
                } else {
                    return;
                }
            }
        };
        let Some(next_item) = self.queue.get_at(next_pos).cloned() else {
            return;
        };

        match open_active_decoder(
            next_pos,
            &next_item,
            self.out_spec,
            self.resolver.as_ref(),
            &self.stream_cache,
        ) {
            Ok(mut next_dec) => {
                if let Err(err) = fill_pending_packet(&mut next_dec, self.dsp_settings.replay_gain)
                {
                    self.emit_error(&err);
                } else {
                    self.prefetched_next = Some(next_dec);
                }
            }
            Err(err) => {
                self.emit_error(&err);
            }
        }
    }

    fn target_crossfade_frames(&self) -> usize {
        if self.dsp_settings.crossfade_ms == 0 {
            return 0;
        }
        let frames = (u64::from(self.out_spec.sample_rate_hz)
            * u64::from(self.dsp_settings.crossfade_ms))
            / 1_000;
        let max_cap = self.crossfade_tail.capacity_frames();
        if frames as usize > max_cap {
            max_cap
        } else {
            frames as usize
        }
    }

    fn process_and_push_dsp_scratch(
        &mut self,
        sample_count: usize,
        frames: usize,
        channels: usize,
    ) {
        if let Some(buf) = self.dsp_scratch.get_mut(..sample_count) {
            self.eq_bank.process_interleaved(buf, channels);
            self.peak_limiter.process_interleaved(buf, channels);
            for &sample in buf.iter() {
                if self
                    .producer
                    .push(TaggedSample {
                        epoch: self.active_epoch,
                        sample,
                    })
                    .is_err()
                {
                    break;
                }
            }
            self.pushed_frames_in_epoch += frames as u64;
        }
    }

    fn flush_crossfade_tail(&mut self, max_frames: usize, channels: usize) -> usize {
        let frames = max_frames.min(self.crossfade_tail.len_frames());
        if frames == 0 {
            return 0;
        }
        let count = frames * channels;
        if let Some(buf) = self.dsp_scratch.get_mut(..count) {
            self.crossfade_tail.pop_frames(buf);
        }
        self.process_and_push_dsp_scratch(count, frames, channels);
        frames
    }

    fn take_or_open_next_decoder(&mut self, cur_pos: usize) -> Option<ActiveDecoder> {
        let queue_len = self.queue.len();
        if queue_len == 0 {
            return None;
        }
        let mut search_pos = cur_pos;
        for _ in 0..queue_len {
            let next_pos = self.queue.peek_next_index(search_pos, false)?;
            if let Some(prefetched) = self.prefetched_next.take()
                && prefetched.queue_pos == next_pos
            {
                return Some(prefetched);
            }
            let next_item = self.queue.get_at(next_pos)?.clone();
            match open_active_decoder(
                next_pos,
                &next_item,
                self.out_spec,
                self.resolver.as_ref(),
                &self.stream_cache,
            ) {
                Ok(mut dec) => {
                    if let Err(err) = fill_pending_packet(&mut dec, self.dsp_settings.replay_gain) {
                        self.emit_error(&err);
                    } else {
                        return Some(dec);
                    }
                }
                Err(err) => {
                    self.emit_error(&err);
                }
            }
            if next_pos == search_pos || next_pos == cur_pos {
                return None;
            }
            search_pos = next_pos;
        }
        None
    }

    fn pull_incoming_frames(&mut self, frames: usize, channels: usize) -> bool {
        let target_samples = frames * channels;
        let mut written_samples = 0;
        let replay_gain = self.dsp_settings.replay_gain;

        while written_samples < target_samples {
            let Some(fade) = self.active_crossfade.as_mut() else {
                break;
            };
            let inc = &mut fade.incoming;
            if inc.pending_offset < inc.pending_out.len() {
                let take = (target_samples - written_samples)
                    .min(inc.pending_out.len() - inc.pending_offset);
                let end = inc.pending_offset + take;
                if let (Some(src), Some(dst)) = (
                    inc.pending_out.get(inc.pending_offset..end),
                    self.fade_in_scratch
                        .get_mut(written_samples..written_samples + take),
                ) {
                    dst.copy_from_slice(src);
                    inc.pending_offset = end;
                    written_samples += take;
                } else {
                    break;
                }
                continue;
            }
            if !inc.eof_reached || !inc.flushed {
                if let Err(err) = fill_pending_packet(inc, replay_gain) {
                    inc.eof_reached = true;
                    inc.flushed = true;
                    self.emit_error(&err);
                }
                continue;
            }
            break;
        }

        if written_samples < target_samples
            && let Some(tail) = self
                .fade_in_scratch
                .get_mut(written_samples..target_samples)
        {
            tail.fill(0.0);
        }
        true
    }

    fn pump_active_crossfade(&mut self, max_frames: usize, channels: usize) -> bool {
        let Some((total_frames, done_frames)) = self
            .active_crossfade
            .as_ref()
            .map(|f| (f.total_frames, f.done_frames))
        else {
            return false;
        };
        let remaining = total_frames.saturating_sub(done_frames);
        let frames = max_frames
            .min(remaining)
            .min(self.crossfade_tail.len_frames());
        if frames == 0 {
            if let Some(fade) = self.active_crossfade.take() {
                self.current_decoder = Some(fade.incoming);
                self.ensure_prefetched_next();
            }
            return true;
        }

        self.pull_incoming_frames(frames, channels);
        let sample_count = frames * channels;
        if let Some(dst) = self.dsp_scratch.get_mut(..sample_count) {
            self.crossfade_tail.pop_frames(dst);
            let denom = total_frames.max(1) as f32;
            for k in 0..frames {
                let t = ((done_frames + k) as f32 + 0.5) / denom;
                let gain_a = (t * FRAC_PI_2).cos();
                let gain_b = (t * FRAC_PI_2).sin();
                let base = k * channels;
                for c in 0..channels {
                    let idx = base + c;
                    let a_sample = dst[idx];
                    let b_sample = self.fade_in_scratch.get(idx).copied().unwrap_or(0.0);
                    dst[idx] = a_sample * gain_a + b_sample * gain_b;
                }
            }
        }
        self.process_and_push_dsp_scratch(sample_count, frames, channels);

        let completed = if let Some(fade) = self.active_crossfade.as_mut() {
            fade.done_frames += frames;
            fade.done_frames >= fade.total_frames
        } else {
            false
        };
        if completed && let Some(fade) = self.active_crossfade.take() {
            self.current_decoder = Some(fade.incoming);
            self.ensure_prefetched_next();
        }
        true
    }

    fn fill_ring_buffer(&mut self) {
        let channels = usize::from(self.out_spec.channels);
        if channels == 0 {
            return;
        }
        let chunk_cap = self.dsp_scratch.len() / channels;
        if chunk_cap == 0 {
            return;
        }

        loop {
            let free_frames = self.producer.slots() / channels;
            if free_frames == 0 {
                break;
            }
            let batch_max = free_frames.min(chunk_cap);
            let target_tail_frames = self.target_crossfade_frames();

            if self.active_crossfade.is_some() {
                if !self.pump_active_crossfade(batch_max, channels) {
                    break;
                }
                continue;
            }

            if self.current_decoder.is_none() {
                if self.crossfade_tail.len_frames() > 0 {
                    let drained = self.flush_crossfade_tail(batch_max, channels);
                    if drained == 0 {
                        break;
                    }
                    continue;
                }
                break;
            }

            if target_tail_frames == 0 && self.crossfade_tail.len_frames() == 0 {
                let mut pushed_any = false;
                if let Some(active) = self.current_decoder.as_mut()
                    && active.pending_offset < active.pending_out.len()
                {
                    let avail_frames =
                        (active.pending_out.len() - active.pending_offset) / channels;
                    let frames = avail_frames.min(batch_max);
                    if frames > 0 {
                        let count = frames * channels;
                        let end = active.pending_offset + count;
                        if let (Some(src), Some(dst)) = (
                            active.pending_out.get(active.pending_offset..end),
                            self.dsp_scratch.get_mut(..count),
                        ) {
                            dst.copy_from_slice(src);
                            active.pending_offset = end;
                            self.process_and_push_dsp_scratch(count, frames, channels);
                            pushed_any = true;
                        }
                    }
                }
                if pushed_any {
                    continue;
                }
            } else {
                if self.crossfade_tail.len_frames() > target_tail_frames {
                    let excess =
                        (self.crossfade_tail.len_frames() - target_tail_frames).min(batch_max);
                    if excess > 0 && self.flush_crossfade_tail(excess, channels) > 0 {
                        continue;
                    }
                }

                let pending_frames = self.current_decoder.as_ref().map_or(0, |a| {
                    a.pending_out.len().saturating_sub(a.pending_offset) / channels
                });
                if pending_frames > 0 {
                    let cur_tail = self.crossfade_tail.len_frames();
                    if cur_tail < target_tail_frames {
                        let room = target_tail_frames - cur_tail;
                        let move_frames = pending_frames.min(room);
                        let count = move_frames * channels;
                        if let Some(active) = self.current_decoder.as_mut() {
                            let end = active.pending_offset + count;
                            if let Some(slice) = active.pending_out.get(active.pending_offset..end)
                            {
                                let pushed = self.crossfade_tail.push_frames(slice);
                                active.pending_offset += pushed * channels;
                            }
                        }
                        continue;
                    } else if target_tail_frames > 0 {
                        let step = pending_frames
                            .min(batch_max)
                            .min(target_tail_frames)
                            .min(self.crossfade_tail.capacity_frames());
                        if step > 0 {
                            self.flush_crossfade_tail(step, channels);
                            let count = step * channels;
                            if let Some(active) = self.current_decoder.as_mut() {
                                let end = active.pending_offset + count;
                                if let Some(slice) =
                                    active.pending_out.get(active.pending_offset..end)
                                {
                                    let pushed = self.crossfade_tail.push_frames(slice);
                                    active.pending_offset += pushed * channels;
                                }
                            }
                            continue;
                        }
                    }
                }
            }

            let need_decode = self
                .current_decoder
                .as_ref()
                .is_some_and(|a| !a.eof_reached || !a.flushed);
            if need_decode {
                let replay_gain = self.dsp_settings.replay_gain;
                if let Some(active) = self.current_decoder.as_mut()
                    && let Err(err) = fill_pending_packet(active, replay_gain)
                {
                    active.eof_reached = true;
                    active.flushed = true;
                    self.emit_error(&err);
                }
                continue;
            }

            let cur_pos = self.current_decoder.as_ref().map_or(0, |a| a.queue_pos);
            let tail_frames = self.crossfade_tail.len_frames();
            let next_decoder = self.take_or_open_next_decoder(cur_pos);

            if let Some(next_dec) = next_decoder {
                if target_tail_frames > 0 && tail_frames > 0 {
                    if tail_frames > target_tail_frames {
                        let excess = (tail_frames - target_tail_frames).min(batch_max);
                        if excess > 0 {
                            self.flush_crossfade_tail(excess, channels);
                        }
                        self.prefetched_next = Some(next_dec);
                        continue;
                    }

                    let fade_frames = tail_frames;
                    let fade_start_frame = self.pushed_frames_in_epoch;
                    let midpoint_frame =
                        fade_start_frame + u64::try_from(fade_frames / 2).unwrap_or(0);
                    if let Some(last_span) = self.spans.back_mut()
                        && last_span.end_frame.is_none()
                    {
                        last_span.end_frame = Some(midpoint_frame);
                    }
                    self.spans.push_back(ActiveSpan {
                        queue_pos: next_dec.queue_pos,
                        track: next_dec.track.clone(),
                        source_sample_rate_hz: Some(next_dec.source_sample_rate_hz),
                        source_bit_depth: next_dec.source_bit_depth,
                        start_frame: fade_start_frame,
                        end_frame: None,
                        seek_offset_ms: 0,
                        duration_ms: next_dec.track.duration_ms,
                    });
                    self.current_decoder = None;
                    self.active_crossfade = Some(ActiveCrossfade {
                        incoming: next_dec,
                        total_frames: fade_frames,
                        done_frames: 0,
                    });
                    continue;
                }

                if tail_frames > 0 {
                    let flush_n = tail_frames.min(batch_max);
                    self.flush_crossfade_tail(flush_n, channels);
                    self.prefetched_next = Some(next_dec);
                    continue;
                }

                let boundary_frame = self.pushed_frames_in_epoch;
                if let Some(last_span) = self.spans.back_mut()
                    && last_span.end_frame.is_none()
                {
                    last_span.end_frame = Some(boundary_frame);
                }
                self.spans.push_back(ActiveSpan {
                    queue_pos: next_dec.queue_pos,
                    track: next_dec.track.clone(),
                    source_sample_rate_hz: Some(next_dec.source_sample_rate_hz),
                    source_bit_depth: next_dec.source_bit_depth,
                    start_frame: boundary_frame,
                    end_frame: None,
                    seek_offset_ms: 0,
                    duration_ms: next_dec.track.duration_ms,
                });
                self.current_decoder = Some(next_dec);
                self.ensure_prefetched_next();
            } else {
                if tail_frames > 0 {
                    let flush_n = tail_frames.min(batch_max);
                    self.flush_crossfade_tail(flush_n, channels);
                    continue;
                }
                let boundary_frame = self.pushed_frames_in_epoch;
                if let Some(last_span) = self.spans.back_mut()
                    && last_span.end_frame.is_none()
                {
                    last_span.end_frame = Some(boundary_frame);
                }
                self.current_decoder = None;
                break;
            }
        }
    }

    fn sync_playback_progress(&mut self) {
        let (cur_epoch, played_frames) = self.dsp.epoch_and_frames();
        if cur_epoch != self.active_epoch {
            return;
        }

        while self.spans.len() > 1 {
            let finished = self
                .spans
                .front()
                .and_then(|s| s.end_frame)
                .is_some_and(|end| played_frames >= end);
            if !finished {
                break;
            }
            let _ = self.spans.pop_front();
            if let Some(now_playing) = self.spans.front() {
                let _ = self.queue.set_current_index(now_playing.queue_pos);
                let track = now_playing.track.clone();
                let dur = now_playing.duration_ms;
                self.current_position_ms = now_playing.seek_offset_ms;
                self.refresh_snapshot();
                self.refresh_signal_path();
                self.emit_queue_updated();
                self.emit(DomainEvent::TrackChanged {
                    track: Some(Box::new(track)),
                });
                self.emit(DomainEvent::PlaybackPosition {
                    position_ms: self.current_position_ms,
                    duration_ms: dur,
                });
                self.last_position_emit = Instant::now();
            }
        }

        if self.spans.len() == 1
            && self.current_decoder.is_none()
            && self
                .spans
                .front()
                .and_then(|s| s.end_frame)
                .is_some_and(|end| played_frames >= end)
        {
            self.stop_playback(true);
            return;
        }

        if let Some(front) = self.spans.front() {
            let frames_into = played_frames.saturating_sub(front.start_frame);
            let delta_ms = (frames_into.saturating_mul(1_000))
                / u64::from(self.out_spec.sample_rate_hz.max(1));
            let mut pos_ms = front.seek_offset_ms.saturating_add(delta_ms);
            if front.duration_ms > 0 {
                pos_ms = pos_ms.min(front.duration_ms);
            }
            self.current_position_ms = pos_ms;
            self.refresh_snapshot();

            if self.last_position_emit.elapsed() >= POSITION_EMIT_INTERVAL {
                self.last_position_emit = Instant::now();
                self.emit(DomainEvent::PlaybackPosition {
                    position_ms: pos_ms,
                    duration_ms: front.duration_ms,
                });
            }
        }
    }

    fn set_state(&mut self, next_state: PlaybackState) {
        if self.state != next_state {
            self.state = next_state;
            self.refresh_snapshot();
            self.emit(DomainEvent::PlaybackStateChanged { state: next_state });
        } else {
            self.refresh_snapshot();
        }
    }

    fn refresh_snapshot(&self) {
        let current_track = self
            .spans
            .front()
            .map(|s| s.track.clone())
            .or_else(|| self.queue.current().map(|item| item.track.clone()));
        let duration_ms = current_track.as_ref().map_or(0, |t| t.duration_ms);
        let snap = PlaybackSnapshot {
            state: self.state,
            current_track,
            position_ms: self.current_position_ms,
            duration_ms,
            volume: self.dsp.volume(),
            muted: self.dsp.is_muted(),
            shuffle: self.queue.is_shuffle(),
            repeat_mode: self.queue.repeat_mode(),
            queue_len: u32::try_from(self.queue.len()).unwrap_or(u32::MAX),
            current_index: self
                .queue
                .current_index()
                .and_then(|idx| u32::try_from(idx).ok()),
        };

        if let Ok(mut guard) = self.shared_snapshot.lock() {
            *guard = snap;
        }
    }

    fn update_track_liked_state(&mut self, track_id: &TrackId, liked: bool) {
        let queue_changed = self.queue.set_track_liked(track_id, liked);
        if let Some(active) = self.current_decoder.as_mut()
            && &active.track.id == track_id
        {
            active.track.is_liked = liked;
        }
        if let Some(prefetched) = self.prefetched_next.as_mut()
            && &prefetched.track.id == track_id
        {
            prefetched.track.is_liked = liked;
        }
        if let Some(fade) = self.active_crossfade.as_mut()
            && &fade.incoming.track.id == track_id
        {
            fade.incoming.track.is_liked = liked;
        }

        let mut active_updated: Option<CanonicalTrack> = None;
        for span in &mut self.spans {
            if &span.track.id == track_id {
                span.track.is_liked = liked;
                active_updated = Some(span.track.clone());
            }
        }

        if queue_changed || active_updated.is_some() {
            self.emit_queue_updated();
            self.refresh_snapshot();
            if let Some(track) = self.spans.front().map(|s| s.track.clone())
                && &track.id == track_id
            {
                self.emit(DomainEvent::TrackChanged {
                    track: Some(Box::new(track)),
                });
            }
        }
    }

    fn emit_controls_changed(&self) {
        self.emit(DomainEvent::PlaybackControlsChanged {
            volume: self.dsp.volume(),
            muted: self.dsp.is_muted(),
            shuffle: self.queue.is_shuffle(),
            repeat_mode: self.queue.repeat_mode(),
        });
    }

    fn emit_queue_updated(&self) {
        let items = self.queue.ordered_items();
        if let Ok(mut guard) = self.shared_queue.lock() {
            *guard = items.clone();
        }
        self.emit(DomainEvent::QueueUpdated {
            items,
            current_index: self
                .queue
                .current_index()
                .and_then(|idx| u32::try_from(idx).ok()),
        });
    }

    fn emit_error(&self, err: &AudioError) {
        let redacted = redact_sensitive_url(&err.to_string());
        tracing::warn!(error = %redacted, "twilit-audio worker error");
        self.emit(DomainEvent::ErrorOccurred {
            error: AppError::from(err),
        });
    }

    fn sync_active_queue_pos_from_queue(&mut self) {
        let Some(pos) = self.queue.current_index() else {
            return;
        };
        if let Some(active) = self.current_decoder.as_mut() {
            active.queue_pos = pos;
        }
        if let Some(last) = self.spans.back_mut()
            && last.end_frame.is_none()
        {
            last.queue_pos = pos;
        }
    }

    fn try_extend_queue_with_radio(&mut self) -> bool {
        if !self.autoplay_radio.load(Ordering::Acquire)
            || self.queue.repeat_mode() != RepeatMode::Off
        {
            return false;
        }
        let Some(provider) = self.radio_provider.as_ref() else {
            return false;
        };
        let Some(seed) = self
            .current_decoder
            .as_ref()
            .map(|d| d.track.clone())
            .or_else(|| self.queue.current().map(|q| q.track.clone()))
        else {
            return false;
        };
        if self.radio_exhausted_for_track.as_ref() == Some(&seed.id) {
            return false;
        }

        let exclude_ids: Vec<TrackId> = self
            .queue
            .ordered_items()
            .into_iter()
            .map(|item| item.track.id)
            .collect();
        match provider.recommend_next(&seed, &exclude_ids, 5) {
            Ok(tracks) if !tracks.is_empty() => {
                let items: Vec<QueueItem> = tracks
                    .into_iter()
                    .enumerate()
                    .map(|(idx, track)| {
                        QueueItem::from_track(
                            format!("radio:{}:{idx}", track.id.as_str()),
                            track,
                            false,
                        )
                    })
                    .collect();
                self.queue.enqueue_items(items, false);
                self.radio_exhausted_for_track = None;
                self.emit_queue_updated();
                self.refresh_snapshot();
                true
            }
            Ok(_) => {
                self.radio_exhausted_for_track = Some(seed.id);
                false
            }
            Err(err) => {
                tracing::warn!(error = %redact_sensitive_url(&err.to_string()), "track radio recommendation failed");
                self.radio_exhausted_for_track = Some(seed.id);
                false
            }
        }
    }

    fn refresh_signal_path(&self) {
        let active_span = self.spans.front();
        let active_track = active_span
            .map(|s| &s.track)
            .or_else(|| self.queue.current().map(|q| &q.track));
        let source_sample_rate_hz = active_span
            .and_then(|s| s.source_sample_rate_hz)
            .or_else(|| active_track.and_then(|t| t.sample_rate_hz));
        let source_bit_depth = active_span.and_then(|s| s.source_bit_depth);
        let source_format = active_track.map_or(AudioFormat::Unknown, |t| t.format);
        let source_bitrate_kbps = active_track.and_then(|t| t.bitrate_kbps);

        let resampler_mode = if active_span.is_none() {
            "Idle".to_owned()
        } else if source_sample_rate_hz == Some(self.out_spec.sample_rate_hz) {
            "Direct Pass-Through".to_owned()
        } else if let Some(src_hz) = source_sample_rate_hz {
            format!(
                "Rubato Sinc ({src_hz} Hz -> {} Hz)",
                self.out_spec.sample_rate_hz
            )
        } else {
            "Rubato Async Sinc".to_owned()
        };

        let replay_gain_mode = match self.dsp_settings.replay_gain {
            ReplayGainMode::Off => "off",
            ReplayGainMode::Track => "track",
            ReplayGainMode::Album => "album",
        }
        .to_owned();

        let signal = AudioSignalPath {
            source_format,
            source_sample_rate_hz,
            source_bitrate_kbps,
            source_bit_depth,
            output_sample_rate_hz: self.out_spec.sample_rate_hz,
            output_channels: self.out_spec.channels,
            resampler_mode,
            dsp_summary: format_dsp_summary(&self.dsp_settings),
            backend: self.output.backend_name().to_owned(),
            replay_gain_mode,
            eq_enabled: self.dsp_settings.eq.enabled,
            crossfade_ms: self.dsp_settings.crossfade_ms,
        };

        if let Ok(mut guard) = self.shared_signal_path.lock() {
            *guard = signal;
        }
    }

    fn emit(&self, event: DomainEvent) {
        let _ = self.event_tx.try_send(event);
    }
}

fn format_dsp_summary(settings: &AudioDspSettings) -> String {
    let mut parts: Vec<String> = Vec::new();
    if settings.eq.enabled && settings.eq.bands_db.iter().any(|&db| db.abs() > 0.05) {
        parts.push("10-Band EQ".to_owned());
    }
    match settings.replay_gain {
        ReplayGainMode::Off => {}
        ReplayGainMode::Track => parts.push("ReplayGain (Track)".to_owned()),
        ReplayGainMode::Album => parts.push("ReplayGain (Album)".to_owned()),
    }
    if settings.crossfade_ms > 0 {
        parts.push(format!("Crossfade {}ms", settings.crossfade_ms));
    }
    if parts.is_empty() {
        "Bypassed (Float Pass-Through)".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn open_active_decoder(
    queue_pos: usize,
    item: &QueueItem,
    out_spec: OutputSpec,
    resolver: &dyn StreamResolver,
    stream_cache: &StreamCache,
) -> Result<ActiveDecoder, AudioError> {
    let source = resolver.resolve_stream(&item.provider_id, &item.external_id)?;
    let cache_key = StreamCache::key_for_track(item.provider_id.as_str(), &item.external_id);
    let decoder = SymphoniaDecoder::open_with_options(
        &source,
        Some(item.track.format),
        Some(stream_cache),
        Some(&cache_key),
    )?;
    let info = decoder.info();
    let resampler = AudioResampler::new(
        info.sample_rate_hz,
        usize::from(info.channels),
        out_spec.sample_rate_hz,
        usize::from(out_spec.channels),
    )?;

    let mut track = item.track.clone();
    if track.duration_ms == 0 && info.duration_ms > 0 {
        track.duration_ms = info.duration_ms;
    }

    Ok(ActiveDecoder {
        queue_pos,
        track,
        source_sample_rate_hz: info.sample_rate_hz,
        source_bit_depth: info.bit_depth,
        decoder,
        resampler,
        decoded_scratch: Vec::with_capacity(4096),
        resampled_scratch: Vec::with_capacity(4096),
        pending_out: Vec::with_capacity(8192),
        pending_offset: 0,
        eof_reached: false,
        flushed: false,
    })
}

fn fill_pending_packet(
    active: &mut ActiveDecoder,
    replay_gain_mode: twilit_core::ReplayGainMode,
) -> Result<(), AudioError> {
    active.pending_out.clear();
    active.pending_offset = 0;
    let rg_linear = replay_gain_linear(replay_gain_mode, active.track.replay_gain);

    while active.pending_out.is_empty() {
        if !active.eof_reached {
            match active
                .decoder
                .decode_next_packet(&mut active.decoded_scratch)?
            {
                Some(pkt_info) => {
                    let pkt_ch = usize::from(pkt_info.channels);
                    if pkt_info.sample_rate_hz != active.resampler.in_rate()
                        || pkt_ch != active.resampler.in_channels()
                    {
                        active.resampler.flush(&mut active.pending_out)?;
                        active.resampler = AudioResampler::new(
                            pkt_info.sample_rate_hz,
                            pkt_ch,
                            active.resampler.out_rate(),
                            active.resampler.out_channels(),
                        )?;
                    }
                    active.resampled_scratch.clear();
                    active
                        .resampler
                        .push_interleaved(&active.decoded_scratch, &mut active.resampled_scratch)?;
                    active
                        .pending_out
                        .extend_from_slice(&active.resampled_scratch);
                }
                None => {
                    active.eof_reached = true;
                }
            }
        } else if !active.flushed {
            active.resampler.flush(&mut active.pending_out)?;
            active.flushed = true;
            break;
        } else {
            break;
        }
    }

    apply_gain_in_place(&mut active.pending_out, rg_linear);
    Ok(())
}
