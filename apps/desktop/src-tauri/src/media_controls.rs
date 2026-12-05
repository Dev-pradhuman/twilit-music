//! Cross-platform OS media controls integration via `souvlaki` (MPRIS / SMTC / NowPlaying).

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::ffi::c_void;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::Duration;
use twilit_audio::AudioEngine;
use twilit_core::{CanonicalTrack, DomainEvent, PlaybackSnapshot, PlaybackState};
use twilit_library::resolve_artwork_path;

const DEFAULT_MEDIA_SEEK_MS: u64 = 5_000;
const POSITION_SYNC_THRESHOLD_MS: u64 = 2_000;

/// Resilient wrapper around `Option<souvlaki::MediaControls>` so headless sessions never fail.
pub struct OsMediaControls {
    controls: Option<MediaControls>,
    artwork_cache_dir: PathBuf,
    current_track: Option<CanonicalTrack>,
    last_state: PlaybackState,
    last_position_ms: u64,
}

impl OsMediaControls {
    /// Initializes OS media controls if supported by the current session, degrading gracefully on failure.
    pub fn new(
        artwork_cache_dir: PathBuf,
        audio: Option<Weak<AudioEngine>>,
        hwnd: Option<*mut c_void>,
    ) -> Self {
        let controls = init_controls(audio, hwnd);
        Self {
            controls,
            artwork_cache_dir,
            current_track: None,
            last_state: PlaybackState::Stopped,
            last_position_ms: 0,
        }
    }

    /// Synchronizes an initial `PlaybackSnapshot` once attached.
    pub fn sync_snapshot(&mut self, snapshot: &PlaybackSnapshot) {
        self.last_position_ms = snapshot.position_ms;
        self.last_state = snapshot.state;
        self.current_track = snapshot.current_track.clone();
        self.push_metadata();
        self.push_playback();
    }

    /// Applies an incoming Rust `DomainEvent` to update OS media metadata and playback state.
    pub fn apply_event(&mut self, event: &DomainEvent) {
        match event {
            DomainEvent::TrackChanged { track } => {
                let same_track = self
                    .current_track
                    .as_ref()
                    .zip(track.as_deref())
                    .is_some_and(|(prev, next)| prev.id == next.id);
                self.current_track = track.as_deref().cloned();
                if !same_track {
                    self.last_position_ms = 0;
                    self.push_metadata();
                    self.push_playback();
                }
            }
            DomainEvent::PlaybackStateChanged { state } => {
                self.last_state = *state;
                self.push_playback();
            }
            DomainEvent::PlaybackPosition { position_ms, .. } => {
                let sync_needed =
                    should_sync_position(self.last_position_ms, *position_ms, self.last_state);
                self.last_position_ms = *position_ms;
                if sync_needed {
                    self.push_playback();
                }
            }
            DomainEvent::PlaybackControlsChanged { .. }
            | DomainEvent::QueueUpdated { .. }
            | DomainEvent::LibraryScanProgress { .. }
            | DomainEvent::LibraryUpdated { .. }
            | DomainEvent::DspSettingsUpdated { .. }
            | DomainEvent::ErrorOccurred { .. } => {}
        }
    }

    fn push_metadata(&mut self) {
        let Some(controls) = self.controls.as_mut() else {
            return;
        };

        let Some(track) = self.current_track.as_ref() else {
            if let Err(err) = controls.set_metadata(MediaMetadata::default()) {
                tracing::debug!(error = %err, "failed to clear OS media metadata");
            }
            return;
        };

        let cover_url = track
            .artwork_hash
            .as_deref()
            .and_then(|hash| resolve_artwork_path(&self.artwork_cache_dir, hash))
            .map(|path| file_path_to_uri(&path));

        let duration = (track.duration_ms > 0).then(|| Duration::from_millis(track.duration_ms));
        let metadata = MediaMetadata {
            title: Some(track.title.as_str()),
            artist: Some(track.artist.as_str()),
            album: Some(track.album.as_str()),
            cover_url: cover_url.as_deref(),
            duration,
        };

        if let Err(err) = controls.set_metadata(metadata) {
            tracing::debug!(error = %err, "failed to update OS media metadata");
        }
    }

    fn push_playback(&mut self) {
        let Some(controls) = self.controls.as_mut() else {
            return;
        };

        let progress = Some(MediaPosition(Duration::from_millis(self.last_position_ms)));
        let playback = match self.last_state {
            PlaybackState::Playing | PlaybackState::Buffering => {
                MediaPlayback::Playing { progress }
            }
            PlaybackState::Paused => MediaPlayback::Paused { progress },
            PlaybackState::Stopped => MediaPlayback::Stopped,
        };

        if let Err(err) = controls.set_playback(playback) {
            tracing::debug!(error = %err, "failed to update OS playback status");
        }
    }
}

fn init_controls(
    audio: Option<Weak<AudioEngine>>,
    hwnd: Option<*mut c_void>,
) -> Option<MediaControls> {
    #[cfg(target_os = "windows")]
    if hwnd.is_none() {
        tracing::warn!("Windows HWND unavailable; skipping SMTC media controls initialization");
        return None;
    }

    let config = PlatformConfig {
        dbus_name: "twilit_music",
        display_name: "twilit-music",
        hwnd,
    };

    let mut controls = match MediaControls::new(config) {
        Ok(c) => c,
        Err(err) => {
            tracing::warn!(error = %err, "OS media controls unavailable; continuing without MPRIS/SMTC");
            return None;
        }
    };

    let attach_res = controls.attach(move |event| {
        handle_media_event(event, audio.as_ref());
    });

    if let Err(err) = attach_res {
        tracing::warn!(error = %err, "OS media controls attach failed; continuing without MPRIS/SMTC");
        return None;
    }

    tracing::info!("OS media controls initialized");
    Some(controls)
}

fn handle_media_event(event: MediaControlEvent, audio_weak: Option<&Weak<AudioEngine>>) {
    let Some(engine) = audio_weak.and_then(Weak::upgrade) else {
        return;
    };

    match event {
        MediaControlEvent::Play => {
            let _ = engine.play();
        }
        MediaControlEvent::Pause => {
            let _ = engine.pause();
        }
        MediaControlEvent::Toggle => {
            let _ = engine.toggle_play_pause();
        }
        MediaControlEvent::Next => {
            let _ = engine.next();
        }
        MediaControlEvent::Previous => {
            let _ = engine.previous();
        }
        MediaControlEvent::Stop => {
            let _ = engine.stop();
        }
        MediaControlEvent::Seek(dir) => {
            let snap = engine.snapshot();
            let target = compute_seek_target(
                snap.position_ms,
                snap.duration_ms,
                dir,
                DEFAULT_MEDIA_SEEK_MS,
            );
            let _ = engine.seek_ms(target);
        }
        MediaControlEvent::SeekBy(dir, dur) => {
            let snap = engine.snapshot();
            let delta = u64::try_from(dur.as_millis()).unwrap_or(u64::MAX);
            let target = compute_seek_target(snap.position_ms, snap.duration_ms, dir, delta);
            let _ = engine.seek_ms(target);
        }
        MediaControlEvent::SetPosition(MediaPosition(dur)) => {
            let target = u64::try_from(dur.as_millis()).unwrap_or(u64::MAX);
            let _ = engine.seek_ms(target);
        }
        MediaControlEvent::SetVolume(vol) => {
            if vol.is_finite() {
                let clamped = vol.clamp(0.0, 1.5);
                let _ = engine.set_volume(clamped as f32);
            }
        }
        MediaControlEvent::SetShuffle(enabled) => {
            let _ = engine.set_shuffle(enabled);
        }
        MediaControlEvent::OpenUri(_) | MediaControlEvent::Raise | MediaControlEvent::Quit | _ => {}
    }
}

/// Returns `true` when MPRIS/SMTC position should push immediately (jump >=2s, seek backward, or paused seek).
#[must_use]
pub fn should_sync_position(prev_ms: u64, next_ms: u64, state: PlaybackState) -> bool {
    let jumped = next_ms.abs_diff(prev_ms) >= POSITION_SYNC_THRESHOLD_MS;
    let backward = next_ms < prev_ms;
    let paused_seek = state != PlaybackState::Playing && next_ms != prev_ms;
    jumped || backward || paused_seek
}

/// Computes bounded seek target in milliseconds for relative OS media seek events.
#[must_use]
pub fn compute_seek_target(
    current_ms: u64,
    duration_ms: u64,
    dir: SeekDirection,
    step_ms: u64,
) -> u64 {
    let raw = match dir {
        SeekDirection::Forward => current_ms.saturating_add(step_ms),
        SeekDirection::Backward => current_ms.saturating_sub(step_ms),
    };
    if duration_ms > 0 {
        raw.min(duration_ms)
    } else {
        raw
    }
}

/// Encodes a local filesystem path as a UTF-8 `file://` URI suitable for MPRIS/SMTC artwork URLs.
#[must_use]
pub fn file_path_to_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut uri = String::from("file://");
    #[cfg(target_os = "windows")]
    if !raw.starts_with('/') {
        uri.push('/');
    }
    for byte in raw.as_bytes() {
        let ch = *byte as char;
        if matches!(
            ch,
            'a'..='z' | 'A'..='Z' | '0'..='9' | '/' | ':' | '-' | '_' | '.' | '~'
        ) {
            uri.push(ch);
        } else if ch == '\\' {
            uri.push('/');
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::{OsMediaControls, compute_seek_target, file_path_to_uri, should_sync_position};
    use souvlaki::SeekDirection;
    use std::path::Path;
    use twilit_core::{
        AudioFormat, CanonicalTrack, DomainEvent, PlaybackState, ProviderId, TrackId,
    };

    fn sample_track(id: &str, liked: bool) -> CanonicalTrack {
        CanonicalTrack {
            id: TrackId(id.to_owned()),
            provider_id: ProviderId::local(),
            external_id: format!("/music/{id}.flac"),
            title: "Signal".to_owned(),
            artist: "Synth".to_owned(),
            album: "Midnight".to_owned(),
            album_artist: None,
            track_number: Some(1),
            disc_number: Some(1),
            duration_ms: 120_000,
            genre: None,
            year: Some(2026),
            file_path: format!("/music/{id}.flac"),
            file_size: 1024,
            bitrate_kbps: None,
            sample_rate_hz: Some(48_000),
            format: AudioFormat::Flac,
            artwork_hash: None,
            dominant_color_hex: None,
            secondary_color_hex: None,
            is_liked: liked,
            added_at_unix: 100,
            updated_at_unix: 100,
            replay_gain: None,
        }
    }

    #[test]
    fn compute_seek_target_clamps_bounds() {
        assert_eq!(
            compute_seek_target(10_000, 30_000, SeekDirection::Forward, 5_000),
            15_000
        );
        assert_eq!(
            compute_seek_target(28_000, 30_000, SeekDirection::Forward, 5_000),
            30_000
        );
        assert_eq!(
            compute_seek_target(2_000, 30_000, SeekDirection::Backward, 5_000),
            0
        );
    }

    #[test]
    fn file_path_to_uri_escapes_spaces() {
        let uri = file_path_to_uri(Path::new("/tmp/cover art/ab#1.webp"));
        assert_eq!(uri, "file:///tmp/cover%20art/ab%231.webp");
    }

    #[test]
    fn os_media_controls_degrades_gracefully_without_hwnd_or_audio() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut mc = OsMediaControls::new(temp.path().to_path_buf(), None, None);
        mc.apply_event(&DomainEvent::PlaybackStateChanged {
            state: PlaybackState::Paused,
        });
        mc.apply_event(&DomainEvent::TrackChanged { track: None });
    }

    #[test]
    fn os_media_controls_preserves_position_on_same_track_like_update_and_syncs_paused_seeks() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut mc = OsMediaControls::new(temp.path().to_path_buf(), None, None);

        mc.apply_event(&DomainEvent::TrackChanged {
            track: Some(Box::new(sample_track("trk-1", false))),
        });
        mc.apply_event(&DomainEvent::PlaybackStateChanged {
            state: PlaybackState::Paused,
        });
        mc.apply_event(&DomainEvent::PlaybackPosition {
            position_ms: 45_000,
            duration_ms: 120_000,
        });
        assert_eq!(mc.last_position_ms, 45_000);

        // Toggling like emits TrackChanged for the same track ID and must NOT reset progress to 0.
        mc.apply_event(&DomainEvent::TrackChanged {
            track: Some(Box::new(sample_track("trk-1", true))),
        });
        assert_eq!(mc.last_position_ms, 45_000);
        assert_eq!(mc.current_track.as_ref().map(|t| t.is_liked), Some(true));

        // Normal forward playback tick stays throttled below threshold, while paused or backward seeks sync immediately.
        assert!(!should_sync_position(
            10_000,
            10_150,
            PlaybackState::Playing
        ));
        assert!(should_sync_position(10_000, 10_250, PlaybackState::Paused));
        assert!(should_sync_position(10_000, 9_500, PlaybackState::Playing));
        assert!(should_sync_position(10_000, 12_500, PlaybackState::Playing));
    }
}
