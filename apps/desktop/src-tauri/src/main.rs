//! Tauri v2 desktop host for `twilit-music`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Mutex;
use tauri::{Emitter, Manager, State};
use twilit_audio::{AudioEngine, AudioError, queue_item_from_local_path};
use twilit_core::{AppError, AppPaths, HealthStatus, PlaybackSnapshot, PlaybackState, RepeatMode};
use twilit_library::{DbHealth, LibraryDb};

const DOMAIN_EVENT_CHANNEL: &str = "twilit://domain-event";

/// Managed Rust state shared across Tauri IPC commands.
pub struct AppState {
    paths: AppPaths,
    db: Mutex<LibraryDb>,
    audio: Option<AudioEngine>,
}

impl AppState {
    /// Initializes directories, opens SQLite WAL storage, runs migrations, and attaches audio.
    pub fn with_audio(paths: AppPaths, audio: Option<AudioEngine>) -> Result<Self, AppError> {
        paths.ensure_dirs()?;
        let mut db = LibraryDb::open(&paths.db_path)?;
        let schema_version = db.migrate()?;
        tracing::info!(
            schema_version,
            db_path = %paths.db_path.display(),
            audio_ready = audio.is_some(),
            "twilit-desktop state initialized"
        );
        Ok(Self {
            paths,
            db: Mutex::new(db),
            audio,
        })
    }

    /// Initializes desktop state with hardware `cpal` audio, degrading gracefully if unavailable.
    pub fn from_paths(paths: AppPaths) -> Result<Self, AppError> {
        let audio = match AudioEngine::new_hardware() {
            Ok(engine) => Some(engine),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "audio hardware unavailable at startup; continuing in degraded mode"
                );
                None
            }
        };
        Self::with_audio(paths, audio)
    }

    fn db_health(&self) -> Result<DbHealth, AppError> {
        let guard = self
            .db
            .lock()
            .map_err(|_| AppError::internal("library database lock poisoned"))?;
        guard.db_health().map_err(AppError::from)
    }

    fn paths(&self) -> &AppPaths {
        &self.paths
    }

    fn require_audio(&self) -> Result<&AudioEngine, AppError> {
        self.audio.as_ref().ok_or_else(|| {
            AppError::new(
                "AUDIO_UNAVAILABLE",
                "audio output device is not available in this environment",
                true,
            )
        })
    }
}

/// Returns baseline core health metadata to the thin desktop UI over Tauri IPC.
#[tauri::command]
fn health_check() -> Result<HealthStatus, AppError> {
    Ok(HealthStatus::healthy())
}

/// Queries SQLite WAL, foreign key, schema migration, and entity count health.
#[tauri::command]
fn db_health_check(state: State<'_, AppState>) -> Result<DbHealth, AppError> {
    state.db_health()
}

/// Returns resolved OS-native application paths.
#[tauri::command]
fn get_app_paths(state: State<'_, AppState>) -> Result<AppPaths, AppError> {
    Ok(state.paths().clone())
}

/// Loads local audio file paths into the playback queue and starts playback at `start_index`.
#[tauri::command]
fn audio_play_files(
    state: State<'_, AppState>,
    paths: Vec<String>,
    start_index: usize,
) -> Result<(), AppError> {
    let audio = state.require_audio()?;
    play_local_paths(audio, &paths, start_index).map_err(AppError::from)
}

/// Toggles playback between playing and paused states.
#[tauri::command]
fn audio_toggle_play_pause(state: State<'_, AppState>) -> Result<(), AppError> {
    state
        .require_audio()?
        .toggle_play_pause()
        .map_err(AppError::from)
}

/// Stops playback and resets elapsed position.
#[tauri::command]
fn audio_stop(state: State<'_, AppState>) -> Result<(), AppError> {
    state.require_audio()?.stop().map_err(AppError::from)
}

/// Seeks the active track to `position_ms`.
#[tauri::command]
fn audio_seek(state: State<'_, AppState>, position_ms: u64) -> Result<(), AppError> {
    state
        .require_audio()?
        .seek_ms(position_ms)
        .map_err(AppError::from)
}

/// Skips to the next track in the queue.
#[tauri::command]
fn audio_next(state: State<'_, AppState>) -> Result<(), AppError> {
    state.require_audio()?.next().map_err(AppError::from)
}

/// Restarts the active track (>3s elapsed) or skips to the previous track.
#[tauri::command]
fn audio_previous(state: State<'_, AppState>) -> Result<(), AppError> {
    state.require_audio()?.previous().map_err(AppError::from)
}

/// Sets playback volume (`0.0..=1.5`).
#[tauri::command]
fn audio_set_volume(state: State<'_, AppState>, volume: f32) -> Result<(), AppError> {
    state
        .require_audio()?
        .set_volume(volume)
        .map_err(AppError::from)
}

/// Sets playback mute flag.
#[tauri::command]
fn audio_set_mute(state: State<'_, AppState>, muted: bool) -> Result<(), AppError> {
    state
        .require_audio()?
        .set_mute(muted)
        .map_err(AppError::from)
}

/// Sets queue repeat mode (`Off`, `All`, `One`).
#[tauri::command]
fn audio_set_repeat(state: State<'_, AppState>, mode: RepeatMode) -> Result<(), AppError> {
    state
        .require_audio()?
        .set_repeat(mode)
        .map_err(AppError::from)
}

/// Enables or disables reversible queue shuffle.
#[tauri::command]
fn audio_set_shuffle(state: State<'_, AppState>, enabled: bool) -> Result<(), AppError> {
    state
        .require_audio()?
        .set_shuffle(enabled)
        .map_err(AppError::from)
}

/// Returns the authoritative `PlaybackSnapshot` from Rust state.
#[tauri::command]
fn audio_snapshot(state: State<'_, AppState>) -> Result<PlaybackSnapshot, AppError> {
    if let Some(audio) = &state.audio {
        return Ok(audio.snapshot());
    }
    Ok(PlaybackSnapshot {
        state: PlaybackState::Stopped,
        current_track: None,
        position_ms: 0,
        duration_ms: 0,
        volume: 1.0,
        muted: false,
        shuffle: false,
        repeat_mode: RepeatMode::Off,
        queue_len: 0,
        current_index: None,
    })
}

fn play_local_paths(
    audio: &AudioEngine,
    paths: &[String],
    start_index: usize,
) -> Result<(), AudioError> {
    if paths.is_empty() {
        return Err(AudioError::InvalidInput(
            "audio_play_files requires at least one path".to_owned(),
        ));
    }
    let mut items = Vec::with_capacity(paths.len());
    for (idx, raw) in paths.iter().enumerate() {
        items.push(queue_item_from_local_path(&PathBuf::from(raw), idx)?);
    }
    audio.play_queue(items, start_index)
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _ = twilit_core::init_tracing(Some("info"));
    let paths = AppPaths::resolve()?;
    let state = AppState::from_paths(paths)
        .map_err(|err| std::io::Error::other(format!("{}: {}", err.code, err.message)))?;

    let app = tauri::Builder::default()
        .manage(state)
        .setup(|app| {
            let state = app.state::<AppState>();
            if let Some(audio) = &state.audio {
                let events_rx = audio.subscribe_events();
                let handle = app.handle().clone();
                std::thread::Builder::new()
                    .name("twilit-ipc-events".to_owned())
                    .spawn(move || {
                        while let Ok(event) = events_rx.recv() {
                            let _ = handle.emit(DOMAIN_EVENT_CHANNEL, &event);
                        }
                    })?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            health_check,
            db_health_check,
            get_app_paths,
            audio_play_files,
            audio_toggle_play_pause,
            audio_stop,
            audio_seek,
            audio_next,
            audio_previous,
            audio_set_volume,
            audio_set_mute,
            audio_set_repeat,
            audio_set_shuffle,
            audio_snapshot
        ])
        .build(tauri::generate_context!())?;
    app.run(|_, _| {});
    Ok(())
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("failed to initialize twilit-desktop: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{AppState, health_check, play_local_paths};
    use twilit_audio::{AudioEngine, NullOutputMode, OutputSpec};
    use twilit_core::{AppPaths, PlaybackState, RepeatMode};

    #[test]
    fn health_check_command_reports_ok() {
        let status = health_check().expect("health_check returns ok");
        assert_eq!(status.app, "twilit-music");
        assert_eq!(status.status, "ok");
    }

    #[test]
    fn app_state_initializes_sqlite_and_degrades_gracefully_without_audio() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let paths = AppPaths::from_base_dir(temp.path());
        let state = AppState::with_audio(paths.clone(), None).expect("init AppState");

        assert_eq!(state.paths(), &paths);
        let db_health = state.db_health().expect("query db health");
        assert!(db_health.ok);
        assert_eq!(db_health.schema_version, 1);
        assert_eq!(db_health.journal_mode.to_lowercase(), "wal");
        assert!(db_health.foreign_keys_enabled);
        assert!(state.require_audio().is_err());
    }

    #[test]
    fn app_state_audio_controls_update_snapshot_via_null_engine() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let paths = AppPaths::from_base_dir(temp.path());
        let (engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");

        let state = AppState::with_audio(paths, Some(engine)).expect("init AppState");
        let audio = state.require_audio().expect("audio available");
        audio.set_volume(0.75).expect("volume");
        audio.set_mute(true).expect("mute");
        audio.set_repeat(RepeatMode::All).expect("repeat");
        audio.set_shuffle(true).expect("shuffle");

        // Give worker thread a moment to process lock-free commands.
        std::thread::sleep(std::time::Duration::from_millis(30));
        let snap = audio.snapshot();
        assert_eq!(snap.state, PlaybackState::Stopped);
        assert!((snap.volume - 0.75).abs() < 0.001);
        assert!(snap.muted);
        assert_eq!(snap.repeat_mode, RepeatMode::All);
        assert!(snap.shuffle);

        assert!(play_local_paths(audio, &[], 0).is_err());
    }
}
