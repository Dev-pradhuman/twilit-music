//! Pure-Rust audio decoder built on `symphonia` supporting local media files and sample-accurate seeking.

use crate::AudioError;
use crate::http_source::HttpMediaSource;
use crate::stream_cache::StreamCache;
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::GenericAudioBufferRef;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, Track, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};
use twilit_core::{AudioFormat, StreamSource};

/// Audio stream properties extracted from the active container track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedStreamInfo {
    /// Source sample rate in Hz.
    pub sample_rate_hz: u32,
    /// Source channel count.
    pub channels: u16,
    /// Source bits per sample when advertised by container/codec.
    pub bit_depth: Option<u16>,
    /// Total duration in milliseconds (`0` if container does not advertise length).
    pub duration_ms: u64,
    /// Total playable frames if known by the container.
    pub total_frames: Option<u64>,
}

/// Metadata accompanying a single decoded packet written into the caller's reusable buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedPacketInfo {
    /// Sample rate of the decoded audio buffer in Hz.
    pub sample_rate_hz: u32,
    /// Channel count of the decoded audio buffer.
    pub channels: u16,
    /// Number of interleaved frames written into `out`.
    pub frames: usize,
}

/// Pure-Rust decoder reading local files via `symphonia`.
pub struct SymphoniaDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    info: DecodedStreamInfo,
    pending_seek_target_ms: Option<u64>,
}

impl SymphoniaDecoder {
    /// Opens a `StreamSource` and initializes container demuxer and audio codec decoder.
    pub fn open(source: &StreamSource) -> Result<Self, AudioError> {
        Self::open_with_options(source, None, None, None)
    }

    /// Opens a `StreamSource` with optional format hint fallback and bounded HTTP disk cache.
    pub fn open_with_options(
        source: &StreamSource,
        format_hint: Option<AudioFormat>,
        stream_cache: Option<&StreamCache>,
        cache_key: Option<&str>,
    ) -> Result<Self, AudioError> {
        match source {
            StreamSource::LocalFile(path) => Self::open_path(path),
            StreamSource::HttpStream { url, headers } => {
                let http_src = HttpMediaSource::open(url, headers, stream_cache, cache_key)?;
                let mut hint = Hint::new();
                if let Some(ext) = http_src.format_hint() {
                    hint.with_extension(ext);
                } else if let Some(fmt) = format_hint
                    && fmt != AudioFormat::Unknown
                {
                    hint.with_extension(fmt.as_str());
                }
                let mss =
                    MediaSourceStream::new(Box::new(http_src), MediaSourceStreamOptions::default());
                Self::init_from_stream(&hint, mss, url)
            }
        }
    }

    /// Opens a local audio file path using `symphonia`.
    pub fn open_path(path: &Path) -> Result<Self, AudioError> {
        let file = File::open(path)?;
        let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let label = path.display().to_string();
        Self::init_from_stream(&hint, mss, &label)
    }

    fn init_from_stream(
        hint: &Hint,
        mss: MediaSourceStream<'static>,
        source_label: &str,
    ) -> Result<Self, AudioError> {
        let format = symphonia::default::get_probe()
            .probe(
                hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|err| {
                AudioError::Decode(format!("failed to probe '{source_label}': {err}"))
            })?;

        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| AudioError::Decode("no playable audio track found".to_owned()))?;

        let track_id = track.id;
        let time_base = track.time_base;
        let audio_params = match track.codec_params.as_ref() {
            Some(CodecParameters::Audio(params)) => params.clone(),
            _ => {
                return Err(AudioError::Decode(
                    "selected track does not contain audio codec parameters".to_owned(),
                ));
            }
        };

        let sample_rate_hz = audio_params.sample_rate.ok_or_else(|| {
            AudioError::Decode("audio stream missing sample rate metadata".to_owned())
        })?;
        let channels_usize = audio_params.channels.as_ref().map_or(2, |c| c.count());
        let channels = u16::try_from(channels_usize).map_err(|_| {
            AudioError::Decode(format!("unsupported channel count: {channels_usize}"))
        })?;
        let bit_depth = audio_params
            .bits_per_sample
            .or(audio_params.bits_per_coded_sample)
            .and_then(|bits| u16::try_from(bits).ok())
            .filter(|&bits| bits > 0);

        let duration_ms = compute_duration_ms(track, sample_rate_hz);
        let total_frames = track.num_frames;

        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&audio_params, &AudioDecoderOptions::default())
            .map_err(|err| AudioError::Decode(format!("failed to initialize decoder: {err}")))?;

        Ok(Self {
            format,
            decoder,
            track_id,
            time_base,
            info: DecodedStreamInfo {
                sample_rate_hz,
                channels,
                bit_depth,
                duration_ms,
                total_frames,
            },
            pending_seek_target_ms: None,
        })
    }

    /// Returns static container/codec metadata for the opened audio stream.
    #[must_use]
    pub const fn info(&self) -> DecodedStreamInfo {
        self.info
    }

    /// Performs sample-accurate seeking to `target_ms` (clamped to track duration when known).
    ///
    /// Returns the actual clamped target timestamp in milliseconds.
    pub fn seek_ms(&mut self, target_ms: u64) -> Result<u64, AudioError> {
        let clamped_ms = if self.info.duration_ms > 0 {
            target_ms.min(self.info.duration_ms)
        } else {
            target_ms
        };

        let seek_time = Time::from_millis_u64(clamped_ms);
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: seek_time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|err| AudioError::Seek(format!("seek to {clamped_ms}ms failed: {err}")))?;

        self.decoder.reset();

        let actual_ms = self
            .time_base
            .and_then(|tb| tb.calc_time(seeked.actual_ts))
            .map_or(clamped_ms, |t| {
                u64::try_from(t.as_millis().max(0)).unwrap_or(0)
            });

        // Trim leading sub-packet frames if the container seek landed before `clamped_ms`.
        self.pending_seek_target_ms = if actual_ms < clamped_ms {
            Some(clamped_ms)
        } else {
            None
        };

        Ok(clamped_ms)
    }

    /// Decodes the next audio packet into `out` as interleaved `f32` samples.
    ///
    /// Returns `Ok(None)` cleanly on end-of-stream.
    pub fn decode_next_packet(
        &mut self,
        out: &mut Vec<f32>,
    ) -> Result<Option<DecodedPacketInfo>, AudioError> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => {
                    self.pending_seek_target_ms = None;
                    out.clear();
                    return Ok(None);
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(err) => {
                    return Err(AudioError::Decode(format!("demux packet failed: {err}")));
                }
            };

            if packet.track_id != self.track_id {
                continue;
            }

            let packet_ts = packet.pts;
            let decoded: GenericAudioBufferRef<'_> = match self.decoder.decode(&packet) {
                Ok(buf) => buf,
                Err(SymphoniaError::DecodeError(msg)) => {
                    tracing::warn!(error = msg, "skipping corrupt audio packet");
                    continue;
                }
                Err(SymphoniaError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(err) => {
                    return Err(AudioError::Decode(format!("decode failed: {err}")));
                }
            };

            let spec = decoded.spec();
            let sample_rate_hz = spec.rate();
            let channels = u16::try_from(spec.channels().count()).unwrap_or(self.info.channels);
            let mut frames = decoded.frames();
            if frames == 0 || channels == 0 {
                continue;
            }

            decoded.copy_to_vec_interleaved::<f32>(out);

            if let Some(target_ms) = self.pending_seek_target_ms {
                let pkt_ms = self
                    .time_base
                    .and_then(|tb| tb.calc_time(packet_ts))
                    .map_or(target_ms, |t| {
                        u64::try_from(t.as_millis().max(0)).unwrap_or(0)
                    });

                if pkt_ms < target_ms {
                    let skip_ms = target_ms - pkt_ms;
                    let skip_frames =
                        ((skip_ms.saturating_mul(u64::from(sample_rate_hz))) / 1_000) as usize;
                    if skip_frames >= frames {
                        // Entire packet lies before the seek target; decode the next packet.
                        continue;
                    }
                    if skip_frames > 0 {
                        let drop_samples = skip_frames * usize::from(channels);
                        out.drain(..drop_samples);
                        frames -= skip_frames;
                    }
                }
                self.pending_seek_target_ms = None;
            }

            return Ok(Some(DecodedPacketInfo {
                sample_rate_hz,
                channels,
                frames,
            }));
        }
    }
}

fn compute_duration_ms(track: &Track, sample_rate_hz: u32) -> u64 {
    if let (Some(tb), Some(dur)) = (track.time_base, track.duration)
        && let Some(time) = tb.calc_duration(dur)
    {
        return u64::try_from(time.as_millis().max(0)).unwrap_or(0);
    }

    if let Some(frames) = track.num_frames
        && sample_rate_hz > 0
    {
        return frames
            .saturating_mul(1_000)
            .checked_div(u64::from(sample_rate_hz))
            .unwrap_or(0);
    }

    0
}
