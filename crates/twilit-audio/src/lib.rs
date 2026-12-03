//! Pure-Rust real-time audio engine (`symphonia` -> `rubato` -> DSP -> `rtrb` -> `cpal`).

pub mod decoder;
pub mod dsp;
pub mod engine;
pub mod error;
pub mod output;
pub mod queue;
pub mod resampler;

pub use decoder::{DecodedPacketInfo, DecodedStreamInfo, SymphoniaDecoder};
pub use dsp::DspControl;
pub use engine::{AudioEngine, queue_item_from_local_path};
pub use error::AudioError;
pub use output::{
    AudioOutput, CpalOutput, NullAudioTap, NullOutput, NullOutputMode, OutputSpec, TaggedSample,
};
pub use queue::{PlaybackQueue, PreviousAction};
pub use resampler::{AudioResampler, mix_interleaved_channels};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use std::fs::File;
    use std::io::Write;
    use std::path::Path;
    use std::time::Duration;
    use twilit_core::{
        AudioFormat, CanonicalTrack, DomainEvent, PlaybackState, ProviderId, QueueItem, RepeatMode,
        StreamSource, TrackId,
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
        QueueItem {
            queue_item_id: format!("qi:{id}"),
            track: CanonicalTrack {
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
                is_liked: false,
                added_at_unix: 0,
                updated_at_unix: 0,
            },
            added_by_user: true,
        }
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

        let http_err = SymphoniaDecoder::open(&StreamSource::HttpStream {
            url: "https://example.invalid/stream.flac".to_owned(),
            headers: Vec::new(),
        });
        assert!(matches!(http_err, Err(AudioError::UnsupportedSource(_))));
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
        let (mut engine, tap) =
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

        let (mut engine, _tap) = AudioEngine::new_null(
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
}
