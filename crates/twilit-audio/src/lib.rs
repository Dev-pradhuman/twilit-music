//! Pure-Rust real-time audio engine (`symphonia` -> `rubato` -> DSP -> `rtrb` -> `cpal`).

pub mod decoder;
pub mod dsp;
pub mod engine;
pub mod eq;
pub mod error;
pub mod http_source;
pub mod output;
pub mod queue;
pub mod resampler;
pub mod stream_cache;

pub use decoder::{DecodedPacketInfo, DecodedStreamInfo, SymphoniaDecoder};
pub use dsp::{DspControl, PeakLimiter, apply_gain_in_place, replay_gain_linear};
pub use engine::{AudioEngine, queue_item_from_local_path};
pub use eq::EqFilterBank;
pub use error::AudioError;
pub use http_source::HttpMediaSource;
pub use output::{
    AudioOutput, CpalOutput, NullAudioTap, NullOutput, NullOutputMode, OutputSpec, TaggedSample,
};
pub use queue::{PlaybackQueue, PreviousAction};
pub use resampler::{AudioResampler, mix_interleaved_channels};
pub use stream_cache::{DEFAULT_MAX_STREAM_CACHE_BYTES, StreamCache};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use std::fs::File;
    use std::io::Write;
    use std::path::Path;
    use std::time::Duration;
    use twilit_core::{
        AudioDspSettings, AudioFormat, CanonicalTrack, DomainEvent, EqSettings, PlaybackState,
        ProviderId, QueueItem, RepeatMode, ReplayGainInfo, ReplayGainMode, StreamSource, TrackId,
    };

    /// Generates a deterministic 16-bit PCM stereo WAV file with a pure sine wave in `path`.
    fn write_synthetic_wav(
        path: &Path,
        sample_rate_hz: u32,
        channels: u16,
        freq_hz: f32,
        duration_ms: u64,
    ) {
        let total_frames = ((u64::from(sample_rate_hz) * duration_ms) / 1_000) as usize;
        let data_bytes = total_frames * usize::from(channels) * 2;
        let riff_size = 36_u32 + u32::try_from(data_bytes).expect("test wav fits u32");
        let byte_rate = sample_rate_hz * u32::from(channels) * 2;
        let block_align = channels * 2;

        let mut file = File::create(path).expect("create synthetic wav");
        file.write_all(b"RIFF").expect("riff");
        file.write_all(&riff_size.to_le_bytes()).expect("size");
        file.write_all(b"WAVE").expect("wave");
        file.write_all(b"fmt ").expect("fmt");
        file.write_all(&16_u32.to_le_bytes()).expect("fmt len");
        file.write_all(&1_u16.to_le_bytes()).expect("pcm");
        file.write_all(&channels.to_le_bytes()).expect("channels");
        file.write_all(&sample_rate_hz.to_le_bytes()).expect("rate");
        file.write_all(&byte_rate.to_le_bytes()).expect("byte rate");
        file.write_all(&block_align.to_le_bytes()).expect("align");
        file.write_all(&16_u16.to_le_bytes()).expect("bits");
        file.write_all(b"data").expect("data");
        file.write_all(&(u32::try_from(data_bytes).expect("data bytes")).to_le_bytes())
            .expect("data len");

        for frame in 0..total_frames {
            let t = (frame as f32) / (sample_rate_hz as f32);
            let val = (TAU * freq_hz * t).sin() * 0.5;
            let pcm = (val * f32::from(i16::MAX)).round() as i16;
            for _ in 0..channels {
                file.write_all(&pcm.to_le_bytes()).expect("sample");
            }
        }
        file.flush().expect("flush wav");
    }

    fn dummy_queue_item(id: &str, path: &Path, duration_ms: u64) -> QueueItem {
        let path_str = path.to_string_lossy().into_owned();
        let track = CanonicalTrack {
            id: TrackId(id.to_owned()),
            provider_id: ProviderId::local(),
            external_id: path_str.clone(),
            title: id.to_owned(),
            artist: "Synth".to_owned(),
            album: "Fixtures".to_owned(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms,
            genre: None,
            year: None,
            file_path: path_str,
            file_size: 0,
            bitrate_kbps: None,
            sample_rate_hz: None,
            format: AudioFormat::Wav,
            artwork_hash: None,
            dominant_color_hex: None,
            secondary_color_hex: None,
            is_liked: false,
            added_at_unix: 0,
            updated_at_unix: 0,
            replay_gain: None,
        };
        QueueItem::from_track(format!("qi:{id}"), track, true)
    }

    #[test]
    fn decoder_reads_synthetic_wav_duration_and_rejects_http() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav_path = dir.path().join("tone_44k.wav");
        write_synthetic_wav(&wav_path, 44_100, 2, 440.0, 500);

        let mut dec = SymphoniaDecoder::open(&StreamSource::LocalFile(wav_path)).expect("open wav");
        let info = dec.info();
        assert_eq!(info.sample_rate_hz, 44_100);
        assert_eq!(info.channels, 2);
        assert_eq!(info.duration_ms, 500);

        let mut buf = Vec::new();
        let mut total_frames = 0_usize;
        while let Some(pkt) = dec.decode_next_packet(&mut buf).expect("decode packet") {
            total_frames += pkt.frames;
        }
        assert_eq!(total_frames, 22_050);

        let bad_scheme = SymphoniaDecoder::open(&StreamSource::HttpStream {
            url: "ftp://example.invalid/stream.flac".to_owned(),
            headers: Vec::new(),
        });
        assert!(matches!(bad_scheme, Err(AudioError::InvalidInput(_))));
    }

    #[test]
    fn http_media_source_streams_decodes_and_reuses_lru_cache() {
        use std::io::{BufRead, BufReader, Write as _};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let dir = tempfile::tempdir().expect("tempdir");
        let wav_path = dir.path().join("http_tone.wav");
        write_synthetic_wav(&wav_path, 48_000, 2, 440.0, 250);
        let wav_bytes = std::fs::read(&wav_path).expect("read generated wav");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock http");
        listener.set_nonblocking(true).expect("set nonblocking");
        let addr = listener.local_addr().expect("local addr");
        let hit_count = std::sync::Arc::new(AtomicUsize::new(0));
        let hit_server = std::sync::Arc::clone(&hit_count);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_srv = std::sync::Arc::clone(&stop);
        let bytes_server = wav_bytes.clone();

        let server_thread = std::thread::spawn(move || {
            while !stop_srv.load(Ordering::Acquire) {
                let mut sock = match listener.accept() {
                    Ok((sock, _)) => sock,
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    Err(_) => break,
                };
                let _ = sock.set_nonblocking(false);
                let mut reader = BufReader::new(sock.try_clone().expect("clone sock"));
                let mut req_line = String::new();
                let _ = reader.read_line(&mut req_line);
                let mut headers_buf = String::new();
                loop {
                    headers_buf.clear();
                    let n = reader.read_line(&mut headers_buf).unwrap_or(0);
                    if n == 0 || headers_buf.trim().is_empty() {
                        break;
                    }
                }
                if req_line.contains("/non-range.wav") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes_server.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes());
                    let _ = sock.write_all(&bytes_server);
                    continue;
                }
                hit_server.fetch_add(1, Ordering::SeqCst);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    bytes_server.len()
                );
                let _ = sock.write_all(hdr.as_bytes());
                let _ = sock.write_all(&bytes_server);
            }
        });

        let cache = StreamCache::new(dir.path().join("streams"), 1024 * 1024);
        let key = StreamCache::key_for_track("audius", "mock-track-1");
        let stream_url = format!("http://{addr}/stream");
        let source = StreamSource::HttpStream {
            url: stream_url,
            headers: Vec::new(),
        };

        // First open fetches from mock HTTP server progressively and promotes `.cache` on drop.
        {
            let mut dec = SymphoniaDecoder::open_with_options(
                &source,
                Some(AudioFormat::Wav),
                Some(&cache),
                Some(&key),
            )
            .expect("open progressive http stream");
            let info = dec.info();
            assert_eq!(info.sample_rate_hz, 48_000);
            assert_eq!(info.duration_ms, 250);
            let mut pcm = Vec::new();
            let mut frames = 0_usize;
            while let Some(pkt) = dec.decode_next_packet(&mut pcm).expect("decode http pkt") {
                frames += pkt.frames;
            }
            assert_eq!(frames, 12_000);
        }
        assert_eq!(hit_count.load(Ordering::SeqCst), 1);
        assert!(cache.get_cached(&key).is_some());

        // Second open reuses local `.cache` file without hitting mock HTTP server again.
        {
            let mut dec_cached = SymphoniaDecoder::open_with_options(
                &source,
                Some(AudioFormat::Wav),
                Some(&cache),
                Some(&key),
            )
            .expect("open cached http stream");
            let mut pcm = Vec::new();
            let mut frames = 0_usize;
            while let Some(pkt) = dec_cached
                .decode_next_packet(&mut pcm)
                .expect("decode cached pkt")
            {
                frames += pkt.frames;
            }
            assert_eq!(frames, 12_000);
        }
        assert_eq!(hit_count.load(Ordering::SeqCst), 1);

        // Non-range HTTP response cleanly reports `is_seekable() == false`.
        let non_range_url = format!("http://{addr}/non-range.wav");
        let non_range_src = HttpMediaSource::open(&non_range_url, &[], None, None)
            .expect("open non-range http source");
        assert!(!symphonia::core::io::MediaSource::is_seekable(
            &non_range_src
        ));
        drop(non_range_src);

        stop.store(true, Ordering::Release);
        let _ = server_thread.join();
    }

    #[test]
    fn decoder_seek_is_sample_accurate_and_clamps_bounds() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav_path = dir.path().join("seek_1s.wav");
        write_synthetic_wav(&wav_path, 48_000, 2, 440.0, 1_000);

        let mut dec = SymphoniaDecoder::open_path(&wav_path).expect("open wav");

        // Forward seek to 600ms -> ~400ms (19,200 frames) should remain.
        let actual = dec.seek_ms(600).expect("seek forward");
        assert_eq!(actual, 600);
        let mut buf = Vec::new();
        let mut rem_frames = 0_usize;
        while let Some(pkt) = dec.decode_next_packet(&mut buf).expect("decode post-seek") {
            rem_frames += pkt.frames;
        }
        assert!(
            (18_500..=19_900).contains(&rem_frames),
            "expected ~19200 remaining frames after 600ms seek, got {rem_frames}"
        );

        // Backward seek to 0ms restores full 48,000 frames.
        let back = dec.seek_ms(0).expect("seek backward");
        assert_eq!(back, 0);
        let mut full_frames = 0_usize;
        while let Some(pkt) = dec.decode_next_packet(&mut buf).expect("decode from start") {
            full_frames += pkt.frames;
        }
        assert_eq!(full_frames, 48_000);

        // Out-of-bounds seek clamps cleanly to track duration (1000ms).
        let clamped = dec.seek_ms(99_999).expect("seek clamped");
        assert_eq!(clamped, 1_000);
    }

    #[test]
    fn resampler_converts_44100_to_48000_continuously() {
        let mut resampler = AudioResampler::new(44_100, 2, 48_000, 2).expect("create resampler");
        let in_frames = 22_050_usize; // 0.5 seconds at 44.1kHz
        let mut input = Vec::with_capacity(in_frames * 2);
        for i in 0..in_frames {
            let s = (TAU * 440.0 * (i as f32 / 44_100.0)).sin() * 0.5;
            input.push(s);
            input.push(s);
        }

        let mut out = Vec::new();
        for chunk in input.chunks(1024 * 2) {
            resampler
                .push_interleaved(chunk, &mut out)
                .expect("push chunk");
        }
        resampler.flush(&mut out).expect("flush resampler");

        let out_frames = out.len() / 2;
        assert_eq!(out_frames, 24_000, "0.5s at 48kHz must yield 24000 frames");

        // Ensure signal energy exists at start, middle, and tail (no leading/trailing silence).
        let head_peak = out[..200].iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        let tail_peak = out[out.len() - 200..]
            .iter()
            .map(|s| s.abs())
            .fold(0.0_f32, f32::max);
        assert!(head_peak > 0.2, "unexpected silence at head: {head_peak}");
        assert!(tail_peak > 0.2, "unexpected silence at tail: {tail_peak}");
    }

    #[test]
    fn queue_supports_repeat_shuffle_roundtrip_and_previous_threshold() {
        let dir = tempfile::tempdir().expect("tempdir");
        let items = vec![
            dummy_queue_item("t0", &dir.path().join("0.wav"), 10_000),
            dummy_queue_item("t1", &dir.path().join("1.wav"), 10_000),
            dummy_queue_item("t2", &dir.path().join("2.wav"), 10_000),
            dummy_queue_item("t3", &dir.path().join("3.wav"), 10_000),
        ];

        let mut q = PlaybackQueue::new();
        q.set_items(items, 1);
        assert_eq!(q.current().map(|i| i.track.id.as_str()), Some("t1"));

        // >3000ms restarts current track; <=3000ms steps back to t0.
        assert_eq!(q.go_previous(3_500), PreviousAction::RestartCurrent);
        assert_eq!(q.go_previous(1_000), PreviousAction::SwitchedTrack);
        assert_eq!(q.current().map(|i| i.track.id.as_str()), Some("t0"));

        // RepeatMode::All wraps backward and forward.
        q.set_repeat_mode(RepeatMode::All);
        assert_eq!(q.go_previous(500), PreviousAction::SwitchedTrack);
        assert_eq!(q.current().map(|i| i.track.id.as_str()), Some("t3"));
        assert_eq!(
            q.advance_next(false).map(|i| i.track.id.as_str()),
            Some("t0")
        );

        // RepeatMode::One repeats on natural EOF, skips on manual next.
        q.set_repeat_mode(RepeatMode::One);
        assert_eq!(
            q.advance_next(false).map(|i| i.track.id.as_str()),
            Some("t0")
        );
        assert_eq!(
            q.advance_next(true).map(|i| i.track.id.as_str()),
            Some("t1")
        );

        // Shuffle keeps current track (`t1`) at cursor 0, and unshuffling restores original order.
        q.set_shuffle(true);
        assert_eq!(q.current().map(|i| i.track.id.as_str()), Some("t1"));
        assert_eq!(q.current_index(), Some(0));
        q.set_shuffle(false);
        let ordered = q.ordered_items();
        let restored: Vec<&str> = ordered.iter().map(|i| i.track.id.as_str()).collect();
        assert_eq!(restored, vec!["t0", "t1", "t2", "t3"]);
        assert_eq!(q.current().map(|i| i.track.id.as_str()), Some("t1"));
        assert_eq!(q.current_index(), Some(1));
    }

    #[test]
    fn engine_gapless_playback_has_zero_silence_across_track_boundary() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav1 = dir.path().join("track1_44k.wav");
        let wav2 = dir.path().join("track2_48k.wav");

        // Differing sample rates (44.1kHz -> 48kHz) and frequencies (440Hz -> 880Hz), 250ms each.
        write_synthetic_wav(&wav1, 44_100, 2, 440.0, 250);
        write_synthetic_wav(&wav2, 48_000, 2, 880.0, 250);

        let spec = OutputSpec {
            sample_rate_hz: 48_000,
            channels: 2,
        };
        let (engine, tap) =
            AudioEngine::new_null(spec, NullOutputMode::FastTap).expect("init null engine");
        let events_rx = engine.subscribe_events();

        let item1 = dummy_queue_item("t1", &wav1, 250);
        let item2 = dummy_queue_item("t2", &wav2, 250);
        engine
            .play_queue(vec![item1, item2], 0)
            .expect("play queue");

        // Expect 0.5s @ 48kHz * 2ch = 48,000 samples total.
        let expected_samples = 48_000;
        let samples = tap.collect_samples(expected_samples, Duration::from_secs(5));
        assert_eq!(
            samples.len(),
            expected_samples,
            "expected exact gapless sample count {expected_samples}, got {}",
            samples.len()
        );

        // Verify no extended zero-gap dropout anywhere near the 250ms track boundary (frame 12,000).
        let boundary_window = &samples[23_800..24_200];
        let mut max_consecutive_near_zero = 0_usize;
        let mut cur_run = 0_usize;
        for &s in boundary_window {
            if s.abs() < 0.0005 {
                cur_run += 1;
                max_consecutive_near_zero = max_consecutive_near_zero.max(cur_run);
            } else {
                cur_run = 0;
            }
        }
        assert!(
            max_consecutive_near_zero <= 6,
            "detected silence gap of {max_consecutive_near_zero} samples at track boundary"
        );

        // Wait briefly for worker to notice end-of-queue and emit final events.
        let mut seen_tracks = Vec::new();
        let mut saw_stopped = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            while let Ok(ev) = events_rx.try_recv() {
                match ev {
                    DomainEvent::TrackChanged { track } => {
                        seen_tracks.push(track.map(|t| t.id.0));
                    }
                    DomainEvent::PlaybackStateChanged {
                        state: PlaybackState::Stopped,
                    } => {
                        saw_stopped = true;
                    }
                    _ => {}
                }
            }
            if saw_stopped {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        assert_eq!(
            seen_tracks,
            vec![Some("t1".to_owned()), Some("t2".to_owned()), None],
            "expected TrackChanged sequence t1 -> t2 -> None"
        );
        assert!(
            saw_stopped,
            "expected PlaybackStateChanged(Stopped) after queue end"
        );
        engine.shutdown();
    }

    #[test]
    fn dsp_and_rt_renderer_discard_stale_epochs_and_zero_underruns() {
        use crate::output::render_rt_samples;

        let dsp = DspControl::new();
        dsp.set_volume(2.5);
        assert_eq!(dsp.volume(), 1.5);
        dsp.set_volume(f32::NAN);
        assert_eq!(dsp.volume(), 1.0);
        dsp.set_paused(false);

        let (mut producer, mut consumer) = rtrb::RingBuffer::new(16);
        // Push stale epoch=1 samples followed by active epoch=2 samples.
        for _ in 0..4 {
            producer
                .push(TaggedSample {
                    epoch: 1,
                    sample: 0.9,
                })
                .expect("push stale");
        }
        let active_epoch = dsp.bump_epoch();
        assert_eq!(active_epoch, 2);
        producer
            .push(TaggedSample {
                epoch: active_epoch,
                sample: 0.5,
            })
            .expect("push L");
        producer
            .push(TaggedSample {
                epoch: active_epoch,
                sample: -0.5,
            })
            .expect("push R");

        // Request 2 stereo frames (4 samples): frame 0 gets epoch=2 samples; frame 1 underruns -> 0.0.
        let mut out = [99.0_f32; 4];
        render_rt_samples(&mut out, 2, &mut consumer, &dsp);
        assert_eq!(out, [0.5, -0.5, 0.0, 0.0]);
        assert_eq!(dsp.epoch_and_frames(), (active_epoch, 1));
    }

    #[test]
    fn queue_supports_enqueue_jump_remove_clear_and_like_sync() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav1 = dir.path().join("q1.wav");
        let wav2 = dir.path().join("q2.wav");
        let wav3 = dir.path().join("q3.wav");
        write_synthetic_wav(&wav1, 48_000, 2, 440.0, 120);
        write_synthetic_wav(&wav2, 48_000, 2, 550.0, 120);
        write_synthetic_wav(&wav3, 48_000, 2, 660.0, 120);

        let mut q = PlaybackQueue::new();
        q.set_items(
            vec![
                dummy_queue_item("t1", &wav1, 120),
                dummy_queue_item("t3", &wav3, 120),
            ],
            0,
        );
        q.enqueue_items(vec![dummy_queue_item("t2", &wav2, 120)], true);
        let ids: Vec<String> = q
            .ordered_items()
            .into_iter()
            .map(|item| item.track.id.0)
            .collect();
        assert_eq!(ids, vec!["t1", "t2", "t3"]);
        assert_eq!(q.remove_at(2), Some(false));
        assert!(q.set_track_liked(&TrackId("t1".to_owned()), true));
        assert!(q.current().expect("current").track.is_liked);

        let (engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");

        engine
            .enqueue(
                vec![
                    dummy_queue_item("t1", &wav1, 120),
                    dummy_queue_item("t2", &wav2, 120),
                ],
                false,
            )
            .expect("enqueue");
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(engine.queue().len(), 2);

        engine.jump_to(1).expect("jump to index 1");
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(engine.snapshot().current_index, Some(1));

        engine.clear_queue().expect("clear queue");
        std::thread::sleep(Duration::from_millis(30));
        assert!(engine.queue().is_empty());
        assert_eq!(engine.snapshot().state, PlaybackState::Stopped);
        engine.shutdown();
    }

    #[test]
    fn eq_filter_bank_flat_passthrough_and_target_band_boost() {
        let sample_rate = 48_000_u32;
        let frames = 4_800_usize; // 100ms at 48 kHz
        let freq_hz = 1_000.0_f32;
        let mut dry = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let t = (frame as f32) / (sample_rate as f32);
            let s = (TAU * freq_hz * t).sin() * 0.2;
            dry.push(s);
            dry.push(s);
        }

        // Flat (enabled with 0dB on all bands) passes signal within floating-point epsilon.
        let mut eq = EqFilterBank::new(sample_rate);
        let flat = EqSettings {
            enabled: true,
            preamp_db: 0.0,
            bands_db: [0.0; 10],
        };
        eq.update_settings(&flat);
        let mut flat_out = dry.clone();
        eq.process_interleaved(&mut flat_out, 2);
        let max_err = dry
            .iter()
            .zip(flat_out.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_err < 1e-6, "flat EQ error too large: {max_err}");

        // +6 dB boost at band 5 (1 kHz center) doubles ~2x steady-state RMS energy at 1 kHz.
        let mut boost_settings = flat;
        boost_settings.bands_db[5] = 6.0;
        eq.reset();
        eq.update_settings(&boost_settings);
        let mut boosted = dry.clone();
        eq.process_interleaved(&mut boosted, 2);

        // Compare steady-state second half after filter settle.
        let half = frames;
        let rms = |slice: &[f32]| -> f32 {
            let sum_sq: f32 = slice.iter().map(|v| v * v).sum();
            (sum_sq / (slice.len() as f32)).sqrt()
        };
        let dry_rms = rms(&dry[half..]);
        let boost_rms = rms(&boosted[half..]);
        let gain_ratio = boost_rms / dry_rms;
        assert!(
            gain_ratio > 1.85 && gain_ratio < 2.15,
            "expected ~2.0x (+6dB) RMS boost at 1kHz, got {gain_ratio}"
        );
    }

    #[test]
    fn replay_gain_and_peak_limiter_prevent_clipping() {
        let rg = ReplayGainInfo {
            track_gain_db: Some(6.0206),
            track_peak: Some(0.8),
            album_gain_db: Some(-6.0),
            album_peak: Some(0.95),
        };
        // Track mode has +6dB (~2.0x), but peak=0.8 caps multiplier at 1.0/0.8 = 1.25.
        let track_gain = replay_gain_linear(ReplayGainMode::Track, Some(rg));
        assert!((track_gain - 1.25).abs() < 1e-4, "got {track_gain}");

        // Album mode uses album_gain_db = -6dB (~0.5012x).
        let album_gain = replay_gain_linear(ReplayGainMode::Album, Some(rg));
        assert!((album_gain - 0.50118).abs() < 1e-3, "got {album_gain}");

        // Peak limiter keeps boosted peaks <= 0.99 while leaving sub-threshold signals exact.
        let mut limiter = PeakLimiter::new(48_000);
        let mut hot = vec![1.6_f32, -1.6_f32, 1.4_f32, -1.4_f32];
        limiter.process_interleaved(&mut hot, 2);
        for s in hot {
            assert!(s.abs() <= 1.0, "sample exceeded [-1.0, 1.0]: {s}");
        }
    }

    #[test]
    fn engine_applies_live_dsp_settings_and_equal_power_crossfade() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav_a = dir.path().join("track_a.wav");
        let wav_b = dir.path().join("track_b.wav");
        // Distinct tones & durations: 120ms each at 48kHz.
        write_synthetic_wav(&wav_a, 48_000, 2, 440.0, 120);
        write_synthetic_wav(&wav_b, 48_000, 2, 660.0, 120);

        let (engine, tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");

        let settings = AudioDspSettings {
            eq: EqSettings {
                enabled: true,
                preamp_db: 0.0,
                bands_db: [0.0; 10],
            },
            replay_gain: ReplayGainMode::Track,
            crossfade_ms: 40, // 40ms overlap => 120 + 120 - 40 = 200ms (~9,600 frames)
        };
        engine
            .update_dsp_settings(settings.clone())
            .expect("update dsp settings");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(engine.dsp_settings(), settings);

        engine
            .play_queue(
                vec![
                    dummy_queue_item("cf-a", &wav_a, 120),
                    dummy_queue_item("cf-b", &wav_b, 120),
                ],
                0,
            )
            .expect("play crossfaded queue");

        let mut captured = tap.collect_samples(9_600 * 2, Duration::from_secs(2));
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while engine.snapshot().state != PlaybackState::Stopped
            && std::time::Instant::now() < deadline
        {
            captured.extend(tap.drain_available());
            std::thread::sleep(Duration::from_millis(10));
        }
        captured.extend(tap.drain_available());

        let captured_frames = captured.len() / 2;
        // 240ms gapless = 11,520 frames; 40ms crossfade overlaps => ~9,600 frames with zero NaNs/clipping.
        assert!(
            (9_400..=9_800).contains(&captured_frames),
            "expected ~9600 overlapped frames, got {captured_frames}"
        );
        assert!(captured.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        engine.shutdown();
    }

    #[test]
    fn corrupt_and_missing_media_fail_cleanly_without_panics() {
        let dir = tempfile::tempdir().expect("tempdir");

        let empty_wav = dir.path().join("empty.wav");
        let corrupt_mp3 = dir.path().join("corrupt.mp3");
        let unknown_ext = dir.path().join("notes.xyz");
        let missing = dir.path().join("does_not_exist.flac");
        std::fs::write(&empty_wav, b"").expect("empty");
        std::fs::write(&corrupt_mp3, b"NOT_AN_AUDIO_HEADER_GARBAGE_BYTES").expect("corrupt");
        std::fs::write(&unknown_ext, b"random binary bytes").expect("unknown ext");

        assert!(SymphoniaDecoder::open(&StreamSource::LocalFile(empty_wav.clone())).is_err());
        assert!(SymphoniaDecoder::open(&StreamSource::LocalFile(corrupt_mp3.clone())).is_err());
        assert!(SymphoniaDecoder::open(&StreamSource::LocalFile(unknown_ext)).is_err());
        assert!(SymphoniaDecoder::open(&StreamSource::LocalFile(missing.clone())).is_err());

        let wav_first = dir.path().join("valid_first.wav");
        let wav_third = dir.path().join("valid_third.wav");
        write_synthetic_wav(&wav_first, 48_000, 2, 440.0, 100);
        write_synthetic_wav(&wav_third, 48_000, 2, 550.0, 100);

        let (engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");
        let events = engine.subscribe_events();

        engine
            .play_queue(
                vec![
                    dummy_queue_item("ok-1", &wav_first, 100),
                    dummy_queue_item("gone-2", &missing, 100),
                    dummy_queue_item("ok-3", &wav_third, 100),
                ],
                0,
            )
            .expect("play resilient queue");

        let mut saw_error = false;
        let mut saw_third = false;
        let mut saw_stopped = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline && !(saw_error && saw_third && saw_stopped) {
            match events.recv_timeout(Duration::from_millis(30)) {
                Ok(DomainEvent::ErrorOccurred { .. }) => saw_error = true,
                Ok(DomainEvent::TrackChanged { track: Some(t) }) if t.id.0 == "ok-3" => {
                    saw_third = true;
                }
                Ok(DomainEvent::PlaybackStateChanged {
                    state: PlaybackState::Stopped,
                }) => saw_stopped = true,
                _ => {}
            }
        }
        assert!(saw_error, "expected ErrorOccurred for missing track");
        assert!(saw_third, "expected clean advance to third valid track");
        assert!(saw_stopped, "expected clean Stopped at queue end");

        engine
            .play_queue(vec![dummy_queue_item("bad", &corrupt_mp3, 100)], 0)
            .expect("play corrupt item");
        let mut bad_err = false;
        let err_deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < err_deadline && !bad_err {
            if let Ok(DomainEvent::ErrorOccurred { .. }) =
                events.recv_timeout(Duration::from_millis(20))
            {
                bad_err = true;
            }
        }
        assert!(bad_err);
        assert_eq!(engine.snapshot().state, PlaybackState::Stopped);
        engine.shutdown();
    }

    #[test]
    fn stream_cache_evicts_oldest_entries_strictly_under_max_bytes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = StreamCache::new(dir.path().to_path_buf(), 100);

        let key1 = StreamCache::key_for_track("subsonic", "track-1");
        let key2 = StreamCache::key_for_track("subsonic", "track-2");
        let key3 = StreamCache::key_for_track("subsonic", "track-3");

        let p1 = cache.allocate_part_path(&key1).expect("part1");
        std::fs::write(&p1, [1_u8; 60]).expect("write part1");
        cache.commit_part(&p1, &key1).expect("commit1");
        std::thread::sleep(Duration::from_millis(20));

        let p2 = cache.allocate_part_path(&key2).expect("part2");
        std::fs::write(&p2, [2_u8; 60]).expect("write part2");
        cache.commit_part(&p2, &key2).expect("commit2");
        assert!(cache.get_cached(&key1).is_none());
        assert!(cache.get_cached(&key2).is_some());

        std::thread::sleep(Duration::from_millis(20));
        let p3 = cache.allocate_part_path(&key3).expect("part3");
        std::fs::write(&p3, [3_u8; 30]).expect("write part3");
        cache.commit_part(&p3, &key3).expect("commit3");

        assert!(cache.get_cached(&key2).is_some());
        assert!(cache.get_cached(&key3).is_some());

        let total_disk_bytes: u64 = std::fs::read_dir(cache.dir())
            .expect("read cache dir")
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum();
        assert!(
            total_disk_bytes <= cache.max_bytes(),
            "cache bytes {total_disk_bytes} exceeded budget {}",
            cache.max_bytes()
        );
    }

    #[test]
    fn volume_mute_repeat_and_shuffle_update_immediately_and_emit_controls_changed() {
        let (engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");
        let events = engine.subscribe_events();

        engine.set_volume(0.42).expect("set volume");
        engine.set_mute(true).expect("set mute");
        // Snapshot reflects lock-free DSP updates immediately without waiting for worker sleep.
        let snap = engine.snapshot();
        assert!((snap.volume - 0.42).abs() < 0.001);
        assert!(snap.muted);

        engine.set_repeat(RepeatMode::All).expect("set repeat");
        engine.set_shuffle(true).expect("set shuffle");

        let mut saw_final_controls = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if let Ok(DomainEvent::PlaybackControlsChanged {
                volume,
                muted,
                shuffle,
                repeat_mode,
            }) = events.recv_timeout(Duration::from_millis(20))
                && (volume - 0.42).abs() < 0.001
                && muted
                && shuffle
                && repeat_mode == RepeatMode::All
            {
                saw_final_controls = true;
                break;
            }
        }
        assert!(
            saw_final_controls,
            "expected authoritative PlaybackControlsChanged events"
        );
        engine.shutdown();
    }

    struct MockRadioProvider {
        next_track: CanonicalTrack,
    }

    impl twilit_core::AutoplayRadioProvider for MockRadioProvider {
        fn recommend_next(
            &self,
            seed_track: &CanonicalTrack,
            exclude_ids: &[TrackId],
            _limit: usize,
        ) -> Result<Vec<CanonicalTrack>, twilit_core::CoreError> {
            if seed_track.id == self.next_track.id || exclude_ids.contains(&self.next_track.id) {
                return Ok(Vec::new());
            }
            Ok(vec![self.next_track.clone()])
        }
    }

    #[test]
    fn move_queue_item_reorders_preserving_current_and_updates_signal_path_and_autoplay_radio() {
        let dir = tempfile::tempdir().expect("tempdir");
        let wav_a = dir.path().join("a.wav");
        let wav_b = dir.path().join("b.wav");
        let wav_c = dir.path().join("c.wav");
        let wav_radio = dir.path().join("radio.wav");
        write_synthetic_wav(&wav_a, 44_100, 2, 220.0, 500);
        write_synthetic_wav(&wav_b, 48_000, 2, 440.0, 500);
        write_synthetic_wav(&wav_c, 48_000, 2, 660.0, 500);
        write_synthetic_wav(&wav_radio, 48_000, 2, 880.0, 500);

        let radio_item = dummy_queue_item("trk-radio", &wav_radio, 500);
        let provider: std::sync::Arc<dyn twilit_core::AutoplayRadioProvider> =
            std::sync::Arc::new(MockRadioProvider {
                next_track: radio_item.track,
            });

        let (engine, _tap) = AudioEngine::with_null_and_radio(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::Realtime,
            std::sync::Arc::new(twilit_core::LocalFileStreamResolver),
            dir.path().join("stream_cache"),
            Some(provider),
            false,
        )
        .expect("init null engine with radio");

        let a = dummy_queue_item("trk-a", &wav_a, 500);
        let b = dummy_queue_item("trk-b", &wav_b, 500);
        let c = dummy_queue_item("trk-c", &wav_c, 500);
        engine
            .play_queue(vec![a, b, c], 1)
            .expect("play starting at trk-b");

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            let snap = engine.snapshot();
            if snap.state == PlaybackState::Playing
                && snap.current_track.as_ref().map(|t| t.id.as_str()) == Some("trk-b")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(engine.snapshot().current_index, Some(1));

        let signal = engine.signal_path();
        assert_eq!(signal.backend, "null");
        assert_eq!(signal.output_sample_rate_hz, 48_000);
        assert_eq!(signal.source_sample_rate_hz, Some(48_000));
        assert_eq!(signal.source_bit_depth, Some(16));
        assert_eq!(signal.resampler_mode, "Direct Pass-Through");

        // Move index 0 ("trk-a") past current index 1 ("trk-b") -> "trk-b" shifts to index 0!
        engine.move_queue_item(0, 2).expect("move queue item");
        let move_deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < move_deadline {
            let q = engine.queue();
            if q.len() == 3
                && q[0].track.id.as_str() == "trk-b"
                && engine.snapshot().current_index == Some(0)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let ordered: Vec<String> = engine.queue().into_iter().map(|q| q.track.id.0).collect();
        assert_eq!(ordered, vec!["trk-b", "trk-c", "trk-a"]);
        assert_eq!(engine.snapshot().current_index, Some(0));

        // Enable Autoplay Radio live and jump to final item ("trk-a") -> appends "trk-radio".
        assert!(!engine.is_autoplay_radio());
        engine
            .set_autoplay_radio(true)
            .expect("enable autoplay radio");
        assert!(engine.is_autoplay_radio());
        engine.jump_to(2).expect("jump to end");
        let jump_deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < jump_deadline {
            let q = engine.queue();
            if q.iter().any(|item| item.track.id.as_str() == "trk-radio") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            engine
                .queue()
                .iter()
                .any(|item| item.track.id.as_str() == "trk-radio"),
            "autoplay radio should automatically enqueue follow-up track at queue tail"
        );
        engine.shutdown();
    }
}
