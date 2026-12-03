//! Multi-threaded lock-free audio playback engine with sample-accurate gapless transitions.

use crate::AudioError;
use crate::decoder::SymphoniaDecoder;
use crate::dsp::DspControl;
use crate::output::{
    AudioOutput, CpalOutput, NullAudioTap, NullOutput, NullOutputMode, OutputSpec, TaggedSample,
};
use crate::queue::{PlaybackQueue, PreviousAction};
use crate::resampler::AudioResampler;
use crate::stream_cache::{DEFAULT_MAX_STREAM_CACHE_BYTES, StreamCache};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use twilit_core::{
    AppError, AudioFormat, CanonicalTrack, DomainEvent, LocalFileStreamResolver, PlaybackSnapshot,
    PlaybackState, ProviderId, QueueItem, RepeatMode, StreamResolver, TrackId,
};

/// 131,072 tagged sample slots (~1 MB; ~1.36s at 48kHz stereo).
const RING_BUFFER_SAMPLES: usize = 131_072;
const COMMAND_CHANNEL_CAPACITY: usize = 64;
const EVENT_CHANNEL_CAPACITY: usize = 512;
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
    Shutdown,
}

struct ActiveDecoder {
    queue_pos: usize,
    track: CanonicalTrack,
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
    start_frame: u64,
    end_frame: Option<u64>,
    seek_offset_ms: u64,
    duration_ms: u64,
}

/// Public handle to the headless `twilit-audio` playback engine.
pub struct AudioEngine {
    cmd_tx: Sender<EngineCommand>,
    event_rx: Receiver<DomainEvent>,
    snapshot: Arc<Mutex<PlaybackSnapshot>>,
    queue_items: Arc<Mutex<Vec<QueueItem>>>,
    worker: Option<JoinHandle<()>>,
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
        let (producer, consumer) = rtrb::RingBuffer::new(RING_BUFFER_SAMPLES);
        let dsp = Arc::new(DspControl::new());
        let output = CpalOutput::open_default(consumer, Arc::clone(&dsp))?;
        let cache = StreamCache::new(stream_cache_dir, DEFAULT_MAX_STREAM_CACHE_BYTES);
        Self::spawn(producer, Box::new(output), dsp, resolver, cache)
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
        let (producer, consumer) = rtrb::RingBuffer::new(RING_BUFFER_SAMPLES);
        let dsp = Arc::new(DspControl::new());
        let (output, tap) = NullOutput::open(spec, consumer, Arc::clone(&dsp), mode)?;
        let cache = StreamCache::new(stream_cache_dir, DEFAULT_MAX_STREAM_CACHE_BYTES);
        let engine = Self::spawn(producer, Box::new(output), dsp, resolver, cache)?;
        Ok((engine, tap))
    }

    fn spawn(
        producer: rtrb::Producer<TaggedSample>,
        output: Box<dyn AudioOutput>,
        dsp: Arc<DspControl>,
        resolver: Arc<dyn StreamResolver>,
        stream_cache: StreamCache,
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
        let snapshot = Arc::new(Mutex::new(initial_snapshot));
        let snapshot_worker = Arc::clone(&snapshot);
        let queue_items = Arc::new(Mutex::new(Vec::new()));
        let queue_worker = Arc::clone(&queue_items);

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
                    resolver,
                    stream_cache,
                );
                runner.run();
            })?;

        Ok(Self {
            cmd_tx,
            event_rx,
            snapshot,
            queue_items,
            worker: Some(worker),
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
        self.send_cmd(EngineCommand::SetVolume(volume))
    }

    /// Enables or disables mute.
    pub fn set_mute(&self, muted: bool) -> Result<(), AudioError> {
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

    /// Requests orderly shutdown and joins the audio worker thread.
    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(EngineCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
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
        is_liked: false,
        added_at_unix: 0,
        updated_at_unix: 0,
    };

    Ok(QueueItem::from_track(format!("qi:{idx}"), track, true))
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
    resolver: Arc<dyn StreamResolver>,
    stream_cache: StreamCache,
    queue: PlaybackQueue,
    state: PlaybackState,
    active_epoch: u16,
    pushed_frames_in_epoch: u64,
    spans: VecDeque<ActiveSpan>,
    current_decoder: Option<ActiveDecoder>,
    prefetched_next: Option<ActiveDecoder>,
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
        resolver: Arc<dyn StreamResolver>,
        stream_cache: StreamCache,
    ) -> Self {
        let out_spec = output.spec();
        let active_epoch = dsp.active_epoch();
        Self {
            producer,
            output,
            out_spec,
            dsp,
            cmd_rx,
            event_tx,
            shared_snapshot,
            shared_queue,
            resolver,
            stream_cache,
            queue: PlaybackQueue::new(),
            state: PlaybackState::Stopped,
            active_epoch,
            pushed_frames_in_epoch: 0,
            spans: VecDeque::new(),
            current_decoder: None,
            prefetched_next: None,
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
                self.queue.set_items(items, start_index);
                self.emit_queue_updated();
                self.start_current_queue_item();
            }
            EngineCommand::Enqueue { items, play_next } => {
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
                if self.queue.set_current_index(index).is_some() {
                    self.emit_queue_updated();
                    self.start_current_queue_item();
                }
            }
            EngineCommand::RemoveAt(index) => {
                if let Some(current_affected) = self.queue.remove_at(index) {
                    if self.queue.is_empty() {
                        self.emit_queue_updated();
                        self.stop_playback(true);
                    } else if current_affected {
                        self.emit_queue_updated();
                        self.start_current_queue_item();
                    } else {
                        self.prefetched_next = None;
                        self.ensure_prefetched_next();
                        self.emit_queue_updated();
                        self.refresh_snapshot();
                    }
                }
            }
            EngineCommand::ClearQueue => {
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
                if self.queue.advance_next(true).is_some() {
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
            }
            EngineCommand::SetMute(muted) => {
                self.dsp.set_muted(muted);
                self.refresh_snapshot();
            }
            EngineCommand::SetRepeat(mode) => {
                self.queue.set_repeat_mode(mode);
                self.prefetched_next = None;
                self.ensure_prefetched_next();
                self.refresh_snapshot();
            }
            EngineCommand::SetShuffle(enabled) => {
                self.queue.set_shuffle(enabled);
                self.prefetched_next = None;
                self.ensure_prefetched_next();
                self.emit_queue_updated();
                self.refresh_snapshot();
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
        self.spans.clear();
        self.current_position_ms = 0;

        if emit_events {
            self.set_state(PlaybackState::Stopped);
            self.emit(DomainEvent::TrackChanged { track: None });
            self.emit(DomainEvent::PlaybackPosition {
                position_ms: 0,
                duration_ms: 0,
            });
        } else {
            self.state = PlaybackState::Stopped;
            self.refresh_snapshot();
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
        if let Err(err) = fill_pending_packet(&mut active) {
            self.emit_error(&err);
            self.stop_playback(true);
            return;
        }

        self.active_epoch = self.dsp.bump_epoch();
        self.pushed_frames_in_epoch = 0;
        self.spans.clear();
        self.prefetched_next = None;
        self.current_position_ms = 0;

        let duration_ms = active.track.duration_ms;
        let track_clone = active.track.clone();
        self.spans.push_back(ActiveSpan {
            queue_pos: pos,
            track: track_clone.clone(),
            start_frame: 0,
            end_frame: None,
            seek_offset_ms: 0,
            duration_ms,
        });

        self.current_decoder = Some(active);
        self.ensure_prefetched_next();
        self.fill_ring_buffer();

        self.dsp.set_paused(false);
        if let Err(err) = self.output.start() {
            self.emit_error(&err);
            self.stop_playback(true);
            return;
        }

        self.set_state(PlaybackState::Playing);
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
        self.current_position_ms = actual_ms;

        let duration_ms = active.track.duration_ms;
        let span = ActiveSpan {
            queue_pos: active.queue_pos,
            track: active.track.clone(),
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
        let Some(cur) = self.current_decoder.as_ref() else {
            return;
        };
        let Some(next_pos) = self.queue.peek_next_index(cur.queue_pos, false) else {
            return;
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
                if let Err(err) = fill_pending_packet(&mut next_dec) {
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

    fn fill_ring_buffer(&mut self) {
        let channels = usize::from(self.out_spec.channels);
        if channels == 0 {
            return;
        }

        loop {
            if self.producer.slots() < channels {
                break;
            }

            let Some(active) = self.current_decoder.as_mut() else {
                break;
            };

            if active.pending_offset < active.pending_out.len() {
                let avail_samples = active.pending_out.len() - active.pending_offset;
                let avail_frames = avail_samples / channels;
                let free_frames = self.producer.slots() / channels;
                let frames_to_push = avail_frames.min(free_frames);

                if frames_to_push == 0 {
                    break;
                }

                let sample_count = frames_to_push * channels;
                let end_idx = active.pending_offset + sample_count;
                if let Some(slice) = active.pending_out.get(active.pending_offset..end_idx) {
                    for &sample in slice {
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
                    active.pending_offset = end_idx;
                    self.pushed_frames_in_epoch += frames_to_push as u64;
                }
                continue;
            }

            if !active.eof_reached || !active.flushed {
                let fill_res = fill_pending_packet(active);
                if let Err(err) = fill_res {
                    active.eof_reached = true;
                    active.flushed = true;
                    self.emit_error(&err);
                }
                continue;
            }

            // Current track wrote its final sample into `rtrb`; seal its span and splice next track.
            let boundary_frame = self.pushed_frames_in_epoch;
            if let Some(last_span) = self.spans.back_mut()
                && last_span.end_frame.is_none()
            {
                last_span.end_frame = Some(boundary_frame);
            }

            let cur_pos = active.queue_pos;
            let next_pos_opt = self.queue.peek_next_index(cur_pos, false);

            let next_decoder = match next_pos_opt {
                Some(next_pos) => {
                    if let Some(prefetched) = self.prefetched_next.take()
                        && prefetched.queue_pos == next_pos
                    {
                        Some(prefetched)
                    } else if let Some(next_item) = self.queue.get_at(next_pos).cloned() {
                        match open_active_decoder(
                            next_pos,
                            &next_item,
                            self.out_spec,
                            self.resolver.as_ref(),
                            &self.stream_cache,
                        ) {
                            Ok(mut dec) => {
                                if let Err(err) = fill_pending_packet(&mut dec) {
                                    self.emit_error(&err);
                                    None
                                } else {
                                    Some(dec)
                                }
                            }
                            Err(err) => {
                                self.emit_error(&err);
                                None
                            }
                        }
                    } else {
                        None
                    }
                }
                None => None,
            };

            if let Some(next_dec) = next_decoder {
                let next_span = ActiveSpan {
                    queue_pos: next_dec.queue_pos,
                    track: next_dec.track.clone(),
                    start_frame: boundary_frame,
                    end_frame: None,
                    seek_offset_ms: 0,
                    duration_ms: next_dec.track.duration_ms,
                };
                self.spans.push_back(next_span);
                self.current_decoder = Some(next_dec);
                self.ensure_prefetched_next();
            } else {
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
        tracing::warn!(error = %err, "twilit-audio worker error");
        self.emit(DomainEvent::ErrorOccurred {
            error: AppError::from(err),
        });
    }

    fn emit(&self, event: DomainEvent) {
        let _ = self.event_tx.try_send(event);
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

fn fill_pending_packet(active: &mut ActiveDecoder) -> Result<(), AudioError> {
    active.pending_out.clear();
    active.pending_offset = 0;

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

    Ok(())
}
