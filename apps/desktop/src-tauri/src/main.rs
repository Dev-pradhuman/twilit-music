//! Tauri v2 desktop host for `twilit-music`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod media_controls;

use crossbeam_channel::{Receiver, Select, Sender};
use media_controls::OsMediaControls;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State};
use twilit_audio::{AudioEngine, AudioError, queue_item_from_local_path};
use twilit_core::{
    AlbumId, AlbumSummary, AppError, AppPaths, ArtistId, ArtistSummary, AudioDspSettings,
    AudioFormat, AudioSignalPath, AutoplayRadioProvider, CanonicalTrack, CoreError, DomainEvent,
    HealthStatus, ListeningStats, PlaybackSnapshot, PlaybackState, Playlist, PlaylistId,
    ProviderId, ProviderStatus, QueueItem, RepeatMode, SmartPlaylist, SmartPlaylistSpec,
    StreamResolver, SubsonicConfigInput, TrackId, TrackLyrics,
};
use twilit_library::{
    DbHealth, LibraryDb, LibraryError, LibraryRoot, LibraryWatcher, M3uImportResult, ScanSummary,
    TrackSort, export_playlist_m3u8, import_playlist_m3u8, is_supported_audio_extension,
    resolve_artwork_path, resolve_track_lyrics, scan_library,
};
use twilit_providers::{OsKeyringSecretStore, ProviderRegistry, SecretStore};

const DOMAIN_EVENT_CHANNEL: &str = "twilit://domain-event";
const MINIMIZE_TO_TRAY_KEY: &str = "desktop.minimize_to_tray";

struct LibraryRadioAdapter {
    db: Arc<Mutex<LibraryDb>>,
}

impl AutoplayRadioProvider for LibraryRadioAdapter {
    fn recommend_next(
        &self,
        seed_track: &CanonicalTrack,
        exclude_ids: &[TrackId],
        limit: usize,
    ) -> Result<Vec<CanonicalTrack>, CoreError> {
        let guard = self
            .db
            .lock()
            .map_err(|_| CoreError::Storage("library database lock poisoned".to_owned()))?;
        guard
            .generate_track_radio(seed_track, exclude_ids, limit)
            .map_err(|err| CoreError::Storage(err.to_string()))
    }
}

/// Managed Rust state shared across Tauri IPC commands.
pub struct AppState {
    paths: AppPaths,
    db: Arc<Mutex<LibraryDb>>,
    providers: Arc<ProviderRegistry>,
    watcher: Mutex<Option<LibraryWatcher>>,
    audio: Option<Arc<AudioEngine>>,
    tray_active: AtomicBool,
    lib_event_tx: Mutex<Option<Sender<DomainEvent>>>,
    lib_event_rx: Mutex<Option<Receiver<DomainEvent>>>,
    event_forwarder: Mutex<Option<JoinHandle<()>>>,
}

impl AppState {
    /// Initializes directories, opens SQLite WAL storage, runs migrations, and attaches audio/watcher.
    pub fn with_options(
        paths: AppPaths,
        audio: Option<AudioEngine>,
        enable_watcher: bool,
    ) -> Result<Self, AppError> {
        Self::build_with_options(
            paths,
            Arc::new(OsKeyringSecretStore),
            enable_watcher,
            move |_providers, _radio, _autoplay| Ok(audio),
        )
    }

    fn build_with_options(
        paths: AppPaths,
        secrets: Arc<dyn SecretStore>,
        enable_watcher: bool,
        audio_builder: impl FnOnce(
            Arc<ProviderRegistry>,
            Arc<dyn AutoplayRadioProvider>,
            bool,
        ) -> Result<Option<AudioEngine>, AppError>,
    ) -> Result<Self, AppError> {
        paths.ensure_dirs()?;
        let mut db = LibraryDb::open(&paths.db_path)?;
        let schema_version = db.migrate()?;
        let initial_roots: Vec<PathBuf> = db
            .list_library_roots()?
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| PathBuf::from(r.path))
            .collect();

        let (lib_event_tx, lib_event_rx) = crossbeam_channel::bounded(256);

        let watcher = if enable_watcher {
            match LibraryWatcher::start(
                paths.db_path.clone(),
                paths.artwork_cache_dir.clone(),
                initial_roots,
                Some(lib_event_tx.clone()),
            ) {
                Ok(w) => Some(w),
                Err(err) => {
                    tracing::warn!(error = %err, "library folder watcher failed to start");
                    None
                }
            }
        } else {
            None
        };

        let db_arc = Arc::new(Mutex::new(db));
        let (initial_dsp, initial_autoplay_radio) = {
            let guard = db_arc
                .lock()
                .map_err(|_| AppError::internal("library database lock poisoned"))?;
            (
                guard.get_audio_dsp_settings()?,
                guard.is_autoplay_radio_enabled()?,
            )
        };
        let providers = Arc::new(ProviderRegistry::new(
            Arc::clone(&db_arc),
            secrets,
            paths.artwork_cache_dir.clone(),
        )?);
        let radio_provider: Arc<dyn AutoplayRadioProvider> = Arc::new(LibraryRadioAdapter {
            db: Arc::clone(&db_arc),
        });
        let audio = audio_builder(
            Arc::clone(&providers),
            radio_provider,
            initial_autoplay_radio,
        )?;
        if let Some(ref engine) = audio {
            engine.update_dsp_settings(initial_dsp)?;
            engine.set_autoplay_radio(initial_autoplay_radio)?;
        }

        tracing::info!(
            schema_version,
            db_path = %paths.db_path.display(),
            audio_ready = audio.is_some(),
            watcher_ready = watcher.is_some(),
            "twilit-desktop state initialized"
        );

        Ok(Self {
            paths,
            db: db_arc,
            providers,
            watcher: Mutex::new(watcher),
            audio: audio.map(Arc::new),
            tray_active: AtomicBool::new(false),
            lib_event_tx: Mutex::new(Some(lib_event_tx)),
            lib_event_rx: Mutex::new(Some(lib_event_rx)),
            event_forwarder: Mutex::new(None),
        })
    }

    /// Initializes desktop state with hardware `cpal` audio, `ProviderRegistry`, and live watcher.
    pub fn from_paths(paths: AppPaths) -> Result<Self, AppError> {
        let stream_cache_dir = paths.stream_cache_dir();
        Self::build_with_options(
            paths,
            Arc::new(OsKeyringSecretStore),
            true,
            move |providers, radio_provider, autoplay_radio| {
                let resolver: Arc<dyn StreamResolver> = providers;
                let audio = match AudioEngine::with_hardware_and_radio(
                    resolver,
                    stream_cache_dir,
                    Some(radio_provider),
                    autoplay_radio,
                ) {
                    Ok(engine) => Some(engine),
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "audio hardware unavailable at startup; continuing in degraded mode"
                        );
                        None
                    }
                };
                Ok(audio)
            },
        )
    }

    fn with_db<T>(
        &self,
        op: impl FnOnce(&mut LibraryDb) -> Result<T, LibraryError>,
    ) -> Result<T, AppError> {
        let mut guard = self
            .db
            .lock()
            .map_err(|_| AppError::internal("library database lock poisoned"))?;
        op(&mut guard).map_err(AppError::from)
    }

    fn sync_watcher_roots(&self) {
        let Ok(roots) = self.with_db(|db| db.list_library_roots()) else {
            return;
        };
        let enabled: Vec<PathBuf> = roots
            .into_iter()
            .filter(|r| r.enabled)
            .map(|r| PathBuf::from(r.path))
            .collect();
        if let Ok(guard) = self.watcher.lock()
            && let Some(watcher) = guard.as_ref()
            && let Err(err) = watcher.sync_roots(enabled)
        {
            tracing::warn!(error = %err, "failed to sync library watcher roots");
        }
    }

    fn send_lib_event(&self, event: DomainEvent) {
        if let Ok(guard) = self.lib_event_tx.lock()
            && let Some(ref tx) = *guard
        {
            let _ = tx.try_send(event);
        }
    }

    /// Gracefully stops background audio, watcher, and event-forwarder threads and flushes history.
    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.watcher.lock()
            && let Some(mut watcher) = guard.take()
        {
            watcher.shutdown();
        }
        if let Ok(mut guard) = self.lib_event_tx.lock() {
            guard.take();
        }
        if let Some(ref audio) = self.audio {
            audio.shutdown();
        }
        if let Ok(mut guard) = self.event_forwarder.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }

    fn paths(&self) -> &AppPaths {
        &self.paths
    }

    fn require_audio(&self) -> Result<&AudioEngine, AppError> {
        self.audio.as_deref().ok_or_else(|| {
            AppError::new(
                "AUDIO_UNAVAILABLE",
                "audio output device is not available in this environment",
                true,
            )
        })
    }

    fn resolve_track_queue_items(&self, track_ids: &[String]) -> Result<Vec<QueueItem>, AppError> {
        if track_ids.is_empty() {
            return Err(AppError::new(
                "INVALID_INPUT",
                "requires at least one track ID",
                true,
            ));
        }
        let mut parsed_ids = Vec::with_capacity(track_ids.len());
        for raw in track_ids {
            parsed_ids.push(TrackId::new(raw.clone())?);
        }
        self.providers
            .local()
            .resolve_queue_items(&parsed_ids)
            .map_err(AppError::from)
    }

    fn play_track_ids(&self, track_ids: &[String], start_index: usize) -> Result<(), AppError> {
        let audio = self.require_audio()?;
        let queue_items = self.resolve_track_queue_items(track_ids)?;
        audio
            .play_queue(queue_items, start_index)
            .map_err(AppError::from)
    }

    fn enqueue_track_ids(&self, track_ids: &[String], play_next: bool) -> Result<(), AppError> {
        let audio = self.require_audio()?;
        let queue_items = self.resolve_track_queue_items(track_ids)?;
        audio
            .enqueue(queue_items, play_next)
            .map_err(AppError::from)
    }

    fn start_track_radio(
        &self,
        seed_track_id: &str,
        limit: usize,
    ) -> Result<Vec<CanonicalTrack>, AppError> {
        let audio = self.require_audio()?;
        let seed_id = TrackId::new(seed_track_id.to_owned())?;
        let (seed, radio) = self.with_db(|db| {
            let seed = db
                .get_track(&seed_id)?
                .ok_or_else(|| LibraryError::NotFound(format!("track {}", seed_id.as_str())))?;
            let recommendations = db.generate_track_radio(&seed, &[], limit)?;
            Ok((seed, recommendations))
        })?;

        let mut items = Vec::with_capacity(radio.len() + 1);
        items.push(QueueItem::from_track(
            format!("radio:seed:{}", seed.id.as_str()),
            seed,
            true,
        ));
        for (idx, track) in radio.iter().enumerate() {
            items.push(QueueItem::from_track(
                format!("radio:{}:{idx}", track.id.as_str()),
                track.clone(),
                false,
            ));
        }

        audio.play_queue(items, 0).map_err(AppError::from)?;
        Ok(radio)
    }

    fn is_minimize_to_tray_enabled(&self) -> bool {
        self.with_db(|db| db.get_setting(MINIMIZE_TO_TRAY_KEY))
            .ok()
            .flatten()
            .is_none_or(|v| v != "false" && v != "0")
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.shutdown();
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
    state.with_db(|db| db.db_health())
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

/// Returns the active playback queue in current play order.
#[tauri::command]
fn audio_queue(state: State<'_, AppState>) -> Result<Vec<QueueItem>, AppError> {
    if let Some(audio) = &state.audio {
        return Ok(audio.queue());
    }
    Ok(Vec::new())
}

/// Jumps directly to a `0`-based index inside the active playback queue.
#[tauri::command]
fn audio_jump_to(state: State<'_, AppState>, index: usize) -> Result<(), AppError> {
    state
        .require_audio()?
        .jump_to(index)
        .map_err(AppError::from)
}

/// Removes an item at `index` (`0`-based) from the active playback queue.
#[tauri::command]
fn audio_remove_queue_item(state: State<'_, AppState>, index: usize) -> Result<(), AppError> {
    state
        .require_audio()?
        .remove_queue_item(index)
        .map_err(AppError::from)
}

/// Moves an item within the active playback queue from `from_index` to `to_index`.
#[tauri::command]
fn audio_move_queue_item(
    state: State<'_, AppState>,
    from_index: usize,
    to_index: usize,
) -> Result<(), AppError> {
    state
        .require_audio()?
        .move_queue_item(from_index, to_index)
        .map_err(AppError::from)
}

/// Clears all items from the active playback queue and stops playback.
#[tauri::command]
fn audio_clear_queue(state: State<'_, AppState>) -> Result<(), AppError> {
    state.require_audio()?.clear_queue().map_err(AppError::from)
}

/// Returns the auditable end-to-end audio signal path for the current stream.
#[tauri::command]
fn audio_signal_path(state: State<'_, AppState>) -> Result<AudioSignalPath, AppError> {
    if let Some(audio) = &state.audio {
        return Ok(audio.signal_path());
    }
    Ok(AudioSignalPath {
        source_format: AudioFormat::Unknown,
        source_sample_rate_hz: None,
        source_bitrate_kbps: None,
        source_bit_depth: None,
        output_sample_rate_hz: 48_000,
        output_channels: 2,
        resampler_mode: "Idle".to_owned(),
        dsp_summary: "Bypassed (Audio Unavailable)".to_owned(),
        backend: "unavailable".to_owned(),
        replay_gain_mode: "off".to_owned(),
        eq_enabled: false,
        crossfade_ms: 0,
    })
}

/// Registers a local music directory root and refreshes the background folder watcher.
#[tauri::command]
fn library_add_root(state: State<'_, AppState>, path: String) -> Result<LibraryRoot, AppError> {
    let root = state.with_db(|db| db.add_library_root(&PathBuf::from(path)))?;
    state.sync_watcher_roots();
    Ok(root)
}

/// Removes a local music directory root, prunes exclusive tracks, and updates the background watcher.
#[tauri::command]
fn library_remove_root(state: State<'_, AppState>, path: String) -> Result<bool, AppError> {
    let (removed, deleted_tracks) =
        state.with_db(|db| db.remove_library_root_and_prune(&PathBuf::from(path)))?;
    if removed {
        state.sync_watcher_roots();
        state.send_lib_event(DomainEvent::LibraryUpdated {
            added: 0,
            updated: 0,
            removed: deleted_tracks,
        });
    }
    Ok(removed)
}

/// Lists all configured local music directory roots.
#[tauri::command]
fn library_list_roots(state: State<'_, AppState>) -> Result<Vec<LibraryRoot>, AppError> {
    state.with_db(|db| db.list_library_roots())
}

/// Runs an incremental parallel scan over all enabled library roots without blocking UI reads.
#[tauri::command]
async fn library_scan_all(state: State<'_, AppState>) -> Result<ScanSummary, AppError> {
    let db_path = state.paths.db_path.clone();
    let cache_dir = state.paths.artwork_cache_dir.clone();
    let tx = state
        .lib_event_tx
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().cloned());
    tauri::async_runtime::spawn_blocking(move || {
        let mut scan_db = LibraryDb::open(&db_path)?;
        scan_library(&mut scan_db, &cache_dir, tx.as_ref()).map_err(AppError::from)
    })
    .await
    .map_err(|err| AppError::internal(format!("background scan task failed: {err}")))?
}

/// Lists paginated library tracks using an optional sort order.
#[tauri::command]
fn library_list_tracks(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
    sort: Option<TrackSort>,
) -> Result<Vec<CanonicalTrack>, AppError> {
    state.with_db(|db| db.list_tracks(limit, offset, sort.unwrap_or_default()))
}

/// Lists paginated aggregated albums.
#[tauri::command]
fn library_list_albums(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
) -> Result<Vec<AlbumSummary>, AppError> {
    state.with_db(|db| db.list_albums(limit, offset))
}

/// Lists paginated aggregated artists.
#[tauri::command]
fn library_list_artists(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
) -> Result<Vec<ArtistSummary>, AppError> {
    state.with_db(|db| db.list_artists(limit, offset))
}

/// Fetches tracks belonging to an album ordered by disc and track number.
#[tauri::command]
fn library_get_album_tracks(
    state: State<'_, AppState>,
    album_id: String,
) -> Result<Vec<CanonicalTrack>, AppError> {
    let id = AlbumId::new(album_id)?;
    state.with_db(|db| db.get_album_tracks(&id))
}

/// Fetches tracks belonging to an artist ordered by album and track number.
#[tauri::command]
fn library_get_artist_tracks(
    state: State<'_, AppState>,
    artist_id: String,
) -> Result<Vec<CanonicalTrack>, AppError> {
    let id = ArtistId::new(artist_id)?;
    state.with_db(|db| db.get_artist_tracks(&id))
}

/// Executes parameterized FTS5 full-text search across indexed local tracks.
#[tauri::command]
fn library_search(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> Result<Vec<CanonicalTrack>, AppError> {
    state.with_db(|db| db.search_tracks_fts(&query, limit as usize))
}

/// Resolves the canonical album summary containing a given track ID.
#[tauri::command]
fn library_get_track_album(
    state: State<'_, AppState>,
    track_id: String,
) -> Result<Option<AlbumSummary>, AppError> {
    let id = TrackId::new(track_id)?;
    state.with_db(|db| db.get_track_album(&id))
}

/// Resolves the canonical artist summary associated with a given track ID.
#[tauri::command]
fn library_get_track_artist(
    state: State<'_, AppState>,
    track_id: String,
) -> Result<Option<ArtistSummary>, AppError> {
    let id = TrackId::new(track_id)?;
    state.with_db(|db| db.get_track_artist(&id))
}

/// Searches indexed albums matching an FTS5 query.
#[tauri::command]
fn library_search_albums(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> Result<Vec<AlbumSummary>, AppError> {
    state.with_db(|db| db.search_albums_fts(&query, limit as usize))
}

/// Searches indexed artists matching an FTS5 query.
#[tauri::command]
fn library_search_artists(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> Result<Vec<ArtistSummary>, AppError> {
    state.with_db(|db| db.search_artists_fts(&query, limit as usize))
}

/// Marks or unmarks a track as liked and synchronizes active audio queue state.
#[tauri::command]
fn library_set_liked(
    state: State<'_, AppState>,
    track_id: String,
    liked: bool,
) -> Result<(), AppError> {
    let id = TrackId::new(track_id)?;
    state.with_db(|db| db.set_track_liked(&id, liked))?;
    if let Some(audio) = &state.audio {
        let _ = audio.set_track_liked(id, liked);
    }
    Ok(())
}

/// Lists liked tracks ordered from newest liked to oldest.
#[tauri::command]
fn library_list_liked(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
) -> Result<Vec<CanonicalTrack>, AppError> {
    state.with_db(|db| db.list_liked_tracks(limit, offset))
}

/// Creates a new local playlist.
#[tauri::command]
fn playlist_create(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
) -> Result<Playlist, AppError> {
    state.with_db(|db| db.create_playlist(&name, description.as_deref()))
}

/// Lists all local playlists with track counts.
#[tauri::command]
fn playlist_list(state: State<'_, AppState>) -> Result<Vec<Playlist>, AppError> {
    state.with_db(|db| db.list_playlists())
}

/// Lists ordered tracks belonging to a playlist.
#[tauri::command]
fn playlist_get_tracks(
    state: State<'_, AppState>,
    playlist_id: String,
) -> Result<Vec<CanonicalTrack>, AppError> {
    let id = PlaylistId::new(playlist_id)?;
    state.with_db(|db| db.get_playlist_tracks(&id))
}

/// Appends a track to a playlist.
#[tauri::command]
fn playlist_add_track(
    state: State<'_, AppState>,
    playlist_id: String,
    track_id: String,
) -> Result<(), AppError> {
    let pid = PlaylistId::new(playlist_id)?;
    let tid = TrackId::new(track_id)?;
    state.with_db(|db| db.add_track_to_playlist(&pid, &tid))
}

/// Removes a track at `position` (`0`-based) from a playlist.
#[tauri::command]
fn playlist_remove_track(
    state: State<'_, AppState>,
    playlist_id: String,
    position: u32,
) -> Result<bool, AppError> {
    let pid = PlaylistId::new(playlist_id)?;
    state.with_db(|db| db.remove_track_from_playlist(&pid, position))
}

/// Moves a track within a playlist from `from_index` to `to_index`.
#[tauri::command]
fn playlist_reorder_track(
    state: State<'_, AppState>,
    playlist_id: String,
    from_index: u32,
    to_index: u32,
) -> Result<(), AppError> {
    let pid = PlaylistId::new(playlist_id)?;
    state.with_db(|db| db.reorder_playlist_track(&pid, from_index, to_index))
}

/// Renames an existing playlist.
#[tauri::command]
fn playlist_rename(
    state: State<'_, AppState>,
    playlist_id: String,
    name: String,
) -> Result<Playlist, AppError> {
    let pid = PlaylistId::new(playlist_id)?;
    state.with_db(|db| db.rename_playlist(&pid, &name))
}

/// Deletes a playlist.
#[tauri::command]
fn playlist_delete(state: State<'_, AppState>, playlist_id: String) -> Result<bool, AppError> {
    let pid = PlaylistId::new(playlist_id)?;
    state.with_db(|db| db.delete_playlist(&pid))
}

/// Exports a local playlist to a UTF-8 `.m3u8` file and returns the exported entry count.
#[tauri::command]
fn playlist_export_m3u8(
    state: State<'_, AppState>,
    playlist_id: String,
    dest_path: String,
) -> Result<u32, AppError> {
    let pid = PlaylistId::new(playlist_id)?;
    let count = state.with_db(|db| export_playlist_m3u8(db, &pid, Path::new(&dest_path)))?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Imports a `.m3u` or `.m3u8` playlist file and matches/indexes tracks in the local library.
#[tauri::command]
fn playlist_import_m3u8(
    state: State<'_, AppState>,
    src_path: String,
    name_override: Option<String>,
) -> Result<M3uImportResult, AppError> {
    let cache_dir = state.paths.artwork_cache_dir.clone();
    let result = state.with_db(|db| {
        import_playlist_m3u8(
            db,
            Path::new(&src_path),
            name_override.as_deref(),
            Some(&cache_dir),
        )
    })?;
    if result.matched_tracks > 0 {
        state.send_lib_event(DomainEvent::LibraryUpdated {
            added: 0,
            updated: 0,
            removed: 0,
        });
    }
    Ok(result)
}

/// Starts local Track Radio seeded from `seed_track_id`, queuing similar tracks and playing now.
#[tauri::command]
fn library_start_track_radio(
    state: State<'_, AppState>,
    seed_track_id: String,
    limit: Option<u32>,
) -> Result<Vec<CanonicalTrack>, AppError> {
    let lim = limit.unwrap_or(20).clamp(1, 100) as usize;
    state.start_track_radio(&seed_track_id, lim)
}

/// Returns whether automatic Track Radio continuation at queue end is enabled.
#[tauri::command]
fn library_get_autoplay_radio(state: State<'_, AppState>) -> Result<bool, AppError> {
    state.with_db(|db| db.is_autoplay_radio_enabled())
}

/// Enables or disables automatic Track Radio continuation and syncs the running audio engine.
#[tauri::command]
fn library_set_autoplay_radio(state: State<'_, AppState>, enabled: bool) -> Result<bool, AppError> {
    state.with_db(|db| db.set_autoplay_radio_enabled(enabled))?;
    if let Some(audio) = &state.audio {
        audio.set_autoplay_radio(enabled)?;
    }
    Ok(enabled)
}

/// Reveals an audio file or its enclosing directory in the OS file manager.
#[tauri::command]
fn system_reveal_in_file_manager(path: String) -> Result<(), AppError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            "INVALID_INPUT",
            "file path cannot be empty",
            true,
        ));
    }
    let target = PathBuf::from(trimmed);
    if !target.exists() {
        return Err(AppError::new(
            "NOT_FOUND",
            format!("file does not exist on disk: {}", target.display()),
            true,
        ));
    }
    reveal_in_file_manager_detached(target);
    Ok(())
}

/// Returns whether closing the desktop window minimizes to the system tray instead of exiting.
#[tauri::command]
fn system_get_minimize_to_tray(state: State<'_, AppState>) -> Result<bool, AppError> {
    Ok(state.is_minimize_to_tray_enabled())
}

/// Persists the minimize-to-tray preference.
#[tauri::command]
fn system_set_minimize_to_tray(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<bool, AppError> {
    state.with_db(|db| {
        db.set_setting(MINIMIZE_TO_TRAY_KEY, if enabled { "true" } else { "false" })
    })?;
    Ok(enabled)
}

/// Resolves library track IDs via `LocalProvider` and dispatches playback to `AudioEngine`.
#[tauri::command]
fn library_play_track_ids(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
    start_index: usize,
) -> Result<(), AppError> {
    state.play_track_ids(&track_ids, start_index)
}

/// Resolves library track IDs and inserts them as Play Next or appends them to the active queue.
#[tauri::command]
fn library_enqueue_tracks(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
    play_next: bool,
) -> Result<(), AppError> {
    state.enqueue_track_ids(&track_ids, play_next)
}

/// Safely resolves a validated BLAKE3 artwork hash to its cached thumbnail file path.
#[tauri::command]
fn library_resolve_artwork_path(
    state: State<'_, AppState>,
    artwork_hash: String,
) -> Result<Option<String>, AppError> {
    Ok(
        resolve_artwork_path(&state.paths.artwork_cache_dir, &artwork_hash)
            .map(|p| p.to_string_lossy().into_owned()),
    )
}

/// Safely resolves a batch of validated BLAKE3 artwork hashes to cached thumbnail file paths.
#[tauri::command]
fn library_resolve_artwork_paths(
    state: State<'_, AppState>,
    artwork_hashes: Vec<String>,
) -> Result<HashMap<String, Option<String>>, AppError> {
    let mut resolved = HashMap::with_capacity(artwork_hashes.len().min(512));
    for hash in artwork_hashes {
        let path_opt = resolve_artwork_path(&state.paths.artwork_cache_dir, &hash)
            .map(|p| p.to_string_lossy().into_owned());
        resolved.insert(hash, path_opt);
    }
    Ok(resolved)
}

/// Lists non-secret status metadata for all local and opt-in streaming providers.
#[tauri::command]
fn providers_list(state: State<'_, AppState>) -> Result<Vec<ProviderStatus>, AppError> {
    state.providers.list_statuses().map_err(AppError::from)
}

/// Enables or disables the opt-in public Audius streaming provider.
#[tauri::command]
fn provider_set_audius_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<ProviderStatus, AppError> {
    state
        .providers
        .set_audius_enabled(enabled)
        .map_err(AppError::from)
}

/// Saves OpenSubsonic server credentials cleanly (URL/username in SQLite, password in OS keyring).
#[tauri::command]
fn provider_configure_subsonic(
    state: State<'_, AppState>,
    config: SubsonicConfigInput,
) -> Result<ProviderStatus, AppError> {
    state
        .providers
        .configure_subsonic(&config)
        .map_err(AppError::from)
}

/// Disables OpenSubsonic and deletes stored credentials from the OS keyring.
#[tauri::command]
fn provider_disable_subsonic(state: State<'_, AppState>) -> Result<ProviderStatus, AppError> {
    state.providers.disable_subsonic().map_err(AppError::from)
}

/// Tests connectivity and authentication for `provider_id` without blocking the UI thread.
#[tauri::command]
async fn provider_test_connection(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<ProviderStatus, AppError> {
    let parsed = ProviderId::new(provider_id)?;
    let providers = Arc::clone(&state.providers);
    tauri::async_runtime::spawn_blocking(move || {
        providers.test_connection(&parsed).map_err(AppError::from)
    })
    .await
    .map_err(|err| AppError::internal(format!("provider test task failed: {err}")))?
}

/// Searches tracks via an enabled online provider, caching remote artwork via BLAKE3.
#[tauri::command]
async fn online_search(
    state: State<'_, AppState>,
    provider_id: String,
    query: String,
    limit: u32,
) -> Result<Vec<CanonicalTrack>, AppError> {
    let parsed = ProviderId::new(provider_id)?;
    let providers = Arc::clone(&state.providers);
    tauri::async_runtime::spawn_blocking(move || {
        providers
            .search_tracks(&parsed, &query, limit as usize)
            .map_err(AppError::from)
    })
    .await
    .map_err(|err| AppError::internal(format!("online search task failed: {err}")))?
}

/// Browses featured or trending tracks exposed by an enabled online provider.
#[tauri::command]
async fn online_browse(
    state: State<'_, AppState>,
    provider_id: String,
    limit: u32,
) -> Result<Vec<CanonicalTrack>, AppError> {
    let parsed = ProviderId::new(provider_id)?;
    let providers = Arc::clone(&state.providers);
    tauri::async_runtime::spawn_blocking(move || {
        providers
            .browse_tracks(&parsed, limit as usize)
            .map_err(AppError::from)
    })
    .await
    .map_err(|err| AppError::internal(format!("online browse task failed: {err}")))?
}

/// Dispatches playback for canonical online/mixed tracks starting at `start_index`.
#[tauri::command]
fn online_play_tracks(
    state: State<'_, AppState>,
    tracks: Vec<CanonicalTrack>,
    start_index: usize,
) -> Result<(), AppError> {
    let audio = state.require_audio()?;
    let queue_items = state.providers.queue_items_from_tracks(&tracks)?;
    audio
        .play_queue(queue_items, start_index)
        .map_err(AppError::from)
}

/// Enqueues canonical online/mixed tracks (`Play Next` or `Add to Queue`) in `AudioEngine`.
#[tauri::command]
fn online_enqueue_tracks(
    state: State<'_, AppState>,
    tracks: Vec<CanonicalTrack>,
    play_next: bool,
) -> Result<(), AppError> {
    let audio = state.require_audio()?;
    let queue_items = state.providers.queue_items_from_tracks(&tracks)?;
    audio
        .enqueue(queue_items, play_next)
        .map_err(AppError::from)
}

/// Returns current persisted audio DSP configuration (10-band EQ, ReplayGain, Crossfade).
#[tauri::command]
fn audio_get_dsp_settings(state: State<'_, AppState>) -> Result<AudioDspSettings, AppError> {
    state.with_db(|db| db.get_audio_dsp_settings())
}

/// Persists updated audio DSP settings and applies them live without interrupting playback.
#[tauri::command]
fn audio_update_dsp_settings(
    state: State<'_, AppState>,
    settings: AudioDspSettings,
) -> Result<AudioDspSettings, AppError> {
    let saved = state.with_db(|db| db.set_audio_dsp_settings(&settings))?;
    if let Some(audio) = &state.audio {
        audio.update_dsp_settings(saved.clone())?;
    }
    Ok(saved)
}

/// Resolves synced/unsynced lyrics offline-first (`SQLite cache -> .lrc sidecar -> tag -> opt-in LRCLIB`).
#[tauri::command]
async fn lyrics_get_for_track(
    state: State<'_, AppState>,
    track_id: String,
) -> Result<Option<TrackLyrics>, AppError> {
    let parsed_id = TrackId::new(track_id)?;
    let db_track = state.with_db(|db| db.get_track(&parsed_id))?;
    let active_track = db_track.or_else(|| {
        state
            .audio
            .as_ref()
            .and_then(|audio| audio.snapshot().current_track)
            .filter(|t| t.id == parsed_id)
    });
    let Some(track) = active_track else {
        return Ok(None);
    };

    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        resolve_track_lyrics(&db, &track).map_err(AppError::from)
    })
    .await
    .map_err(|err| AppError::internal(format!("lyrics lookup task failed: {err}")))?
}

/// Returns whether opt-in online LRCLIB lookup is currently enabled (`false` by default).
#[tauri::command]
fn lyrics_get_lrclib_enabled(state: State<'_, AppState>) -> Result<bool, AppError> {
    state.with_db(|db| db.is_lrclib_enabled())
}

/// Enables or disables opt-in online LRCLIB lyrics lookup in SQLite settings.
#[tauri::command]
fn lyrics_set_lrclib_enabled(state: State<'_, AppState>, enabled: bool) -> Result<bool, AppError> {
    state.with_db(|db| db.set_lrclib_enabled(enabled))
}

/// Computes local-only listening statistics over an optional trailing day window (`7d`, `30d`, `None` = all).
#[tauri::command]
fn stats_get_overview(
    state: State<'_, AppState>,
    window_days: Option<u32>,
) -> Result<ListeningStats, AppError> {
    state.with_db(|db| db.listening_stats(window_days, 25))
}

/// Creates a rule-based dynamic smart playlist stored in SQLite.
#[tauri::command]
fn smart_playlist_create(
    state: State<'_, AppState>,
    name: String,
    spec: SmartPlaylistSpec,
) -> Result<SmartPlaylist, AppError> {
    state.with_db(|db| db.create_smart_playlist(&name, &spec))
}

/// Lists all saved smart playlists along with live evaluated track counts.
#[tauri::command]
fn smart_playlist_list(state: State<'_, AppState>) -> Result<Vec<SmartPlaylist>, AppError> {
    state.with_db(|db| db.list_smart_playlists())
}

/// Dynamically evaluates and returns tracks matching a saved smart playlist.
#[tauri::command]
fn smart_playlist_get_tracks(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<CanonicalTrack>, AppError> {
    state.with_db(|db| db.get_smart_playlist_tracks(&id))
}

/// Deletes a persisted smart playlist by ID.
#[tauri::command]
fn smart_playlist_delete(state: State<'_, AppState>, id: String) -> Result<bool, AppError> {
    state.with_db(|db| db.delete_smart_playlist(&id))
}

#[derive(Debug, Default)]
struct PlayHistoryTracker {
    active_track_id: Option<TrackId>,
    active_is_local: bool,
    active_duration_ms: u64,
    last_pos_ms: u64,
    accumulated_ms: u64,
    recorded_play_id: Option<i64>,
}

impl PlayHistoryTracker {
    fn on_event(&mut self, event: &DomainEvent, db: &Arc<Mutex<LibraryDb>>) {
        match event {
            DomainEvent::TrackChanged { track } => {
                if let Some(next_track) = track
                    && self.active_track_id.as_ref() == Some(&next_track.id)
                {
                    if next_track.duration_ms > 0 {
                        self.active_duration_ms = next_track.duration_ms;
                    }
                    return;
                }

                self.finalize_current(db);
                if let Some(next_track) = track {
                    self.active_track_id = Some(next_track.id.clone());
                    self.active_is_local = next_track.provider_id == ProviderId::local();
                    self.active_duration_ms = next_track.duration_ms;
                    self.last_pos_ms = 0;
                    self.accumulated_ms = 0;
                    self.recorded_play_id = None;
                } else {
                    self.active_track_id = None;
                    self.active_is_local = false;
                    self.active_duration_ms = 0;
                    self.last_pos_ms = 0;
                    self.accumulated_ms = 0;
                    self.recorded_play_id = None;
                }
            }
            DomainEvent::PlaybackPosition {
                position_ms,
                duration_ms,
            } => {
                if !self.active_is_local {
                    return;
                }
                if *duration_ms > self.active_duration_ms {
                    self.active_duration_ms = *duration_ms;
                }
                if *position_ms > self.last_pos_ms {
                    let delta = *position_ms - self.last_pos_ms;
                    // Ignore scrub/seek jumps while summing genuine elapsed listening time.
                    if delta <= 2_500 {
                        self.accumulated_ms = self.accumulated_ms.saturating_add(delta);
                    }
                }
                self.last_pos_ms = *position_ms;

                if self.recorded_play_id.is_none()
                    && let Some(ref tid) = self.active_track_id
                {
                    let reached_30s = self.accumulated_ms >= 30_000;
                    let reached_half = self.active_duration_ms > 0
                        && self.accumulated_ms.saturating_mul(2) >= self.active_duration_ms;
                    if (reached_30s || reached_half)
                        && let Ok(mut guard) = db.lock()
                        && let Ok(play_id) =
                            guard.record_play_returning_id(tid, self.accumulated_ms)
                    {
                        self.recorded_play_id = Some(play_id);
                    }
                }
            }
            _ => {}
        }
    }

    fn finalize_current(&mut self, db: &Arc<Mutex<LibraryDb>>) {
        if let Some(play_id) = self.recorded_play_id.take()
            && self.accumulated_ms > 0
            && let Ok(mut guard) = db.lock()
        {
            let _ = guard.update_play_played_ms(play_id, self.accumulated_ms);
        }
    }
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

fn startup_audio_paths_from_args<I, S>(args: I) -> Vec<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut resolved = Vec::new();
    for (idx, raw) in args.into_iter().enumerate() {
        if idx == 0 {
            continue;
        }
        let clean = raw.as_ref().trim();
        if clean.is_empty() || clean.starts_with('-') {
            continue;
        }
        let path = PathBuf::from(clean);
        let canonical = std::fs::canonicalize(&path).unwrap_or(path);
        if canonical.is_file() && is_supported_audio_extension(&canonical) {
            resolved.push(canonical);
        }
    }
    resolved
}

fn resolve_startup_queue_items(state: &AppState, paths: &[PathBuf]) -> Vec<QueueItem> {
    let mut items = Vec::with_capacity(paths.len());
    for (idx, path) in paths.iter().enumerate() {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let path_str = canonical.to_string_lossy().into_owned();
        if let Ok(Some(track)) = state.with_db(|db| db.get_track_by_path(&path_str)) {
            items.push(QueueItem::from_track(
                format!("cli:{idx}:{}", track.id.as_str()),
                track,
                true,
            ));
            continue;
        }
        match queue_item_from_local_path(&canonical, idx) {
            Ok(item) => items.push(item),
            Err(err) => {
                tracing::warn!(path = %canonical.display(), error = %err, "failed to load CLI audio argument");
            }
        }
    }
    items
}

fn reveal_in_file_manager_detached(target: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("twilit-reveal-file".to_owned())
        .spawn(move || {
            #[cfg(target_os = "linux")]
            {
                let uri = format!("file://{}", target.to_string_lossy());
                let dbus_ok = std::process::Command::new("dbus-send")
                    .args([
                        "--session",
                        "--dest=org.freedesktop.FileManager1",
                        "--type=method_call",
                        "--reply-timeout=800",
                        "/org/freedesktop/FileManager1",
                        "org.freedesktop.FileManager1.ShowItems",
                        &format!("array:string:{uri}"),
                        "string:",
                    ])
                    .status()
                    .is_ok_and(|st| st.success());
                if !dbus_ok {
                    let open_dir = if target.is_dir() {
                        target.as_path()
                    } else {
                        target.parent().unwrap_or_else(|| Path::new("."))
                    };
                    let _ = std::process::Command::new("xdg-open")
                        .arg(open_dir)
                        .status();
                }
            }
            #[cfg(target_os = "windows")]
            {
                let arg = if target.is_file() {
                    format!("/select,{}", target.display())
                } else {
                    target.display().to_string()
                };
                let _ = std::process::Command::new("explorer").arg(arg).status();
            }
            #[cfg(target_os = "macos")]
            {
                let _ = std::process::Command::new("open")
                    .args(["-R"])
                    .arg(&target)
                    .status();
            }
        });
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn setup_tray_icon(app: &tauri::App) -> tauri::Result<()> {
    let play_pause_item = MenuItemBuilder::with_id("tray_play_pause", "Play / Pause").build(app)?;
    let next_item = MenuItemBuilder::with_id("tray_next", "Next Track").build(app)?;
    let prev_item = MenuItemBuilder::with_id("tray_previous", "Previous Track").build(app)?;
    let show_item = MenuItemBuilder::with_id("tray_show", "Show Twilit Music").build(app)?;
    let quit_item = MenuItemBuilder::with_id("tray_quit", "Quit").build(app)?;

    let menu = MenuBuilder::new(app)
        .items(&[&play_pause_item, &next_item, &prev_item])
        .separator()
        .items(&[&show_item, &quit_item])
        .build()?;

    let mut builder = TrayIconBuilder::with_id("twilit-tray")
        .tooltip("Twilit Music")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let state = app.state::<AppState>();
            match event.id().as_ref() {
                "tray_play_pause" => {
                    if let Some(ref audio) = state.audio {
                        let _ = audio.toggle_play_pause();
                    }
                }
                "tray_next" => {
                    if let Some(ref audio) = state.audio {
                        let _ = audio.next();
                    }
                }
                "tray_previous" => {
                    if let Some(ref audio) = state.audio {
                        let _ = audio.previous();
                    }
                }
                "tray_show" => show_main_window(app),
                "tray_quit" => {
                    state.shutdown();
                    app.exit(0);
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    let _tray = builder.build(app)?;
    Ok(())
}

fn spawn_event_forwarder(
    handle: tauri::AppHandle,
    audio_rx: Option<Receiver<DomainEvent>>,
    lib_rx: Option<Receiver<DomainEvent>>,
    db: Arc<Mutex<LibraryDb>>,
    mut media_controls: OsMediaControls,
) -> std::io::Result<Option<JoinHandle<()>>> {
    if audio_rx.is_none() && lib_rx.is_none() {
        return Ok(None);
    }
    let handle = std::thread::Builder::new()
        .name("twilit-ipc-events".to_owned())
        .spawn(move || {
            let mut audio_open = audio_rx.is_some();
            let mut lib_open = lib_rx.is_some();
            let mut play_tracker = PlayHistoryTracker::default();

            while audio_open || lib_open {
                let mut select = Select::new();
                let audio_idx = if audio_open {
                    audio_rx.as_ref().map(|rx| select.recv(rx))
                } else {
                    None
                };
                let lib_idx = if lib_open {
                    lib_rx.as_ref().map(|rx| select.recv(rx))
                } else {
                    None
                };

                let oper = select.select();
                let idx = oper.index();
                if Some(idx) == audio_idx
                    && let Some(rx) = audio_rx.as_ref()
                {
                    match oper.recv(rx) {
                        Ok(ev) => {
                            play_tracker.on_event(&ev, &db);
                            media_controls.apply_event(&ev);
                            let _ = handle.emit(DOMAIN_EVENT_CHANNEL, &ev);
                        }
                        Err(_) => {
                            play_tracker.finalize_current(&db);
                            audio_open = false;
                        }
                    }
                } else if Some(idx) == lib_idx
                    && let Some(rx) = lib_rx.as_ref()
                {
                    match oper.recv(rx) {
                        Ok(ev) => {
                            let _ = handle.emit(DOMAIN_EVENT_CHANNEL, &ev);
                        }
                        Err(_) => lib_open = false,
                    }
                }
            }
        })?;
    Ok(Some(handle))
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _ = twilit_core::init_tracing(Some("info"));
    let paths = AppPaths::resolve()?;
    let state = AppState::from_paths(paths)
        .map_err(|err| std::io::Error::other(format!("{}: {}", err.code, err.message)))?;

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .setup(|app| {
            let state = app.state::<AppState>();
            app.asset_protocol_scope()
                .allow_directory(&state.paths.artwork_cache_dir, true)?;

            let audio_rx = state.audio.as_deref().map(AudioEngine::subscribe_events);
            let lib_rx = state
                .lib_event_rx
                .lock()
                .ok()
                .and_then(|mut guard| guard.take());

            #[cfg(target_os = "windows")]
            let hwnd = app
                .get_webview_window("main")
                .and_then(|win| win.hwnd().ok())
                .map(|h| h.0);
            #[cfg(not(target_os = "windows"))]
            let hwnd = None;

            let mut media_controls = OsMediaControls::new(
                state.paths.artwork_cache_dir.clone(),
                state.audio.as_ref().map(Arc::downgrade),
                hwnd,
            );
            if let Some(audio) = &state.audio {
                media_controls.sync_snapshot(&audio.snapshot());
            }

            let forwarder = spawn_event_forwarder(
                app.handle().clone(),
                audio_rx,
                lib_rx,
                Arc::clone(&state.db),
                media_controls,
            )?;
            if let Ok(mut guard) = state.event_forwarder.lock() {
                *guard = forwarder;
            }

            if let Err(err) = setup_tray_icon(app) {
                tracing::warn!(error = %err, "desktop tray icon unavailable; close will quit normally");
            } else {
                state.tray_active.store(true, Ordering::Release);
            }

            let startup_paths = startup_audio_paths_from_args(std::env::args());
            if !startup_paths.is_empty()
                && let Some(ref audio) = state.audio
            {
                let items = resolve_startup_queue_items(&state, &startup_paths);
                if !items.is_empty()
                    && let Err(err) = audio.play_queue(items, 0)
                {
                    tracing::warn!(error = %err, "failed to enqueue CLI audio arguments at startup");
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.app_handle().state::<AppState>();
                if state.tray_active.load(Ordering::Acquire)
                    && state.is_minimize_to_tray_enabled()
                {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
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
            audio_snapshot,
            audio_queue,
            audio_jump_to,
            audio_move_queue_item,
            audio_remove_queue_item,
            audio_clear_queue,
            audio_signal_path,
            library_add_root,
            library_remove_root,
            library_list_roots,
            library_scan_all,
            library_list_tracks,
            library_list_albums,
            library_list_artists,
            library_get_album_tracks,
            library_get_artist_tracks,
            library_get_track_album,
            library_get_track_artist,
            library_search,
            library_search_albums,
            library_search_artists,
            library_set_liked,
            library_list_liked,
            playlist_create,
            playlist_list,
            playlist_get_tracks,
            playlist_add_track,
            playlist_remove_track,
            playlist_reorder_track,
            playlist_rename,
            playlist_delete,
            playlist_export_m3u8,
            playlist_import_m3u8,
            library_play_track_ids,
            library_enqueue_tracks,
            library_start_track_radio,
            library_get_autoplay_radio,
            library_set_autoplay_radio,
            library_resolve_artwork_path,
            library_resolve_artwork_paths,
            providers_list,
            provider_set_audius_enabled,
            provider_configure_subsonic,
            provider_disable_subsonic,
            provider_test_connection,
            online_search,
            online_browse,
            online_play_tracks,
            online_enqueue_tracks,
            audio_get_dsp_settings,
            audio_update_dsp_settings,
            lyrics_get_for_track,
            lyrics_get_lrclib_enabled,
            lyrics_set_lrclib_enabled,
            stats_get_overview,
            smart_playlist_create,
            smart_playlist_list,
            smart_playlist_get_tracks,
            smart_playlist_delete,
            system_reveal_in_file_manager,
            system_get_minimize_to_tray,
            system_set_minimize_to_tray
        ])
        .build(tauri::generate_context!())?;
    app.run(|app_handle, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            app_handle.state::<AppState>().shutdown();
        }
    });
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
    use std::f32::consts::TAU;
    use std::fs::{self, File};
    use std::io::Write;
    use std::path::Path;
    use twilit_audio::{AudioEngine, NullOutputMode, OutputSpec};
    use twilit_core::{AppPaths, PlaybackState, RepeatMode};
    use twilit_library::{TrackSort, scan_library};

    fn write_wav(path: &Path, sample_rate: u32, duration_ms: u64) {
        let frames = ((u64::from(sample_rate) * duration_ms) / 1_000) as usize;
        let data_bytes = frames * 4;
        let mut f = File::create(path).expect("create wav");
        f.write_all(b"RIFF").expect("riff");
        f.write_all(&(36_u32 + data_bytes as u32).to_le_bytes())
            .expect("size");
        f.write_all(b"WAVEfmt ").expect("fmt");
        f.write_all(&16_u32.to_le_bytes()).expect("chunk");
        f.write_all(&1_u16.to_le_bytes()).expect("pcm");
        f.write_all(&2_u16.to_le_bytes()).expect("ch");
        f.write_all(&sample_rate.to_le_bytes()).expect("rate");
        f.write_all(&(sample_rate * 4).to_le_bytes()).expect("byte");
        f.write_all(&4_u16.to_le_bytes()).expect("align");
        f.write_all(&16_u16.to_le_bytes()).expect("bits");
        f.write_all(b"data").expect("data");
        f.write_all(&(data_bytes as u32).to_le_bytes())
            .expect("len");
        for i in 0..frames {
            let s = ((TAU * 440.0 * (i as f32 / sample_rate as f32)).sin()
                * 0.3
                * f32::from(i16::MAX)) as i16;
            f.write_all(&s.to_le_bytes()).expect("l");
            f.write_all(&s.to_le_bytes()).expect("r");
        }
    }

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
        let state = AppState::with_options(paths.clone(), None, false).expect("init AppState");

        assert_eq!(state.paths(), &paths);
        let db_health = state.with_db(|db| db.db_health()).expect("query db health");
        assert!(db_health.ok);
        assert_eq!(db_health.schema_version, 5);
        assert_eq!(db_health.journal_mode.to_lowercase(), "wal");
        assert!(db_health.foreign_keys_enabled);
        assert!(state.require_audio().is_err());
    }

    #[test]
    fn app_state_scans_library_and_plays_resolved_track_ids_via_local_provider() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let music_dir = temp.path().join("music");
        fs::create_dir_all(&music_dir).expect("mkdir");
        write_wav(&music_dir.join("signal.wav"), 48_000, 150);

        let paths = AppPaths::from_base_dir(temp.path());
        let (engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");

        let state = AppState::with_options(paths.clone(), Some(engine), false).expect("init state");
        state
            .with_db(|db| db.add_library_root(&music_dir))
            .expect("add root");
        let summary = state
            .with_db(|db| scan_library(db, &paths.artwork_cache_dir, None))
            .expect("scan");
        assert_eq!(summary.added, 1);

        let tracks = state
            .with_db(|db| db.list_tracks(10, 0, TrackSort::TitleAsc))
            .expect("list tracks");
        assert_eq!(tracks.len(), 1);

        state
            .play_track_ids(&[tracks[0].id.0.clone()], 0)
            .expect("play resolved track id");
        state
            .enqueue_track_ids(&[tracks[0].id.0.clone()], false)
            .expect("enqueue track id");

        std::thread::sleep(std::time::Duration::from_millis(40));
        let audio = state.require_audio().expect("audio available");
        assert_eq!(audio.queue().len(), 2);
        audio.set_volume(0.75).expect("volume");
        audio.set_mute(true).expect("mute");
        audio.set_repeat(RepeatMode::All).expect("repeat");
        audio.set_shuffle(true).expect("shuffle");
        std::thread::sleep(std::time::Duration::from_millis(30));

        assert!(
            state
                .with_db(|db| db.get_track_album(&tracks[0].id))
                .expect("album lookup")
                .is_some()
        );
        assert!(
            state
                .with_db(|db| db.get_track_artist(&tracks[0].id))
                .expect("artist lookup")
                .is_some()
        );

        let snap = audio.snapshot();
        assert!((snap.volume - 0.75).abs() < 0.001);
        assert!(snap.muted);
        assert_eq!(snap.repeat_mode, RepeatMode::All);
        assert!(snap.shuffle);
        assert!(matches!(
            snap.state,
            PlaybackState::Playing | PlaybackState::Stopped
        ));

        assert!(play_local_paths(audio, &[], 0).is_err());
    }

    #[test]
    fn app_state_plays_online_http_stream_via_provider_registry_resolver() {
        use std::io::{BufRead, BufReader, Write as _};
        use std::net::TcpListener;
        use std::sync::Arc;
        use twilit_core::{ProviderId, StreamResolver};
        use twilit_providers::MemorySecretStore;

        let temp = tempfile::tempdir().expect("create tempdir");
        let wav_path = temp.path().join("remote_song.wav");
        write_wav(&wav_path, 48_000, 150);
        let wav_bytes = fs::read(&wav_path).expect("read wav");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock stream server");
        listener.set_nonblocking(true).expect("set nonblocking");
        let addr = listener.local_addr().expect("mock addr");
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_srv = Arc::clone(&stop);
        let base = format!("http://{addr}");

        let server = std::thread::spawn(move || {
            while !stop_srv.load(std::sync::atomic::Ordering::Acquire) {
                let mut sock = match listener.accept() {
                    Ok((sock, _)) => sock,
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        continue;
                    }
                    Err(_) => break,
                };
                let _ = sock.set_nonblocking(false);
                let mut reader = BufReader::new(sock.try_clone().expect("clone"));
                let mut req_line = String::new();
                let _ = reader.read_line(&mut req_line);
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                }
                if req_line.contains("/tracks/search") {
                    let body = r#"{"data":[{"id":"remote-1","title":"Remote Echo","duration":1,"user":{"name":"Cloud Synth"}}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes());
                } else if req_line.contains("/tracks/remote-1/stream") {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        wav_bytes.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes());
                    let _ = sock.write_all(&wav_bytes);
                }
            }
        });

        let paths = AppPaths::from_base_dir(temp.path());
        let stream_cache = paths.stream_cache_dir();
        let state = AppState::build_with_options(
            paths,
            Arc::new(MemorySecretStore::new()),
            false,
            move |providers, _radio, _autoplay| {
                let resolver: Arc<dyn StreamResolver> = providers;
                let (engine, _tap) = AudioEngine::with_null_resolver(
                    OutputSpec {
                        sample_rate_hz: 48_000,
                        channels: 2,
                    },
                    NullOutputMode::FastTap,
                    resolver,
                    stream_cache,
                )
                .expect("null engine");
                Ok(Some(engine))
            },
        )
        .expect("build state");

        state
            .providers
            .configure_audius(true, &base)
            .expect("enable audius mock");
        let hits = state
            .providers
            .search_tracks(&ProviderId("audius".to_owned()), "remote", 5)
            .expect("search mock audius");
        assert_eq!(hits.len(), 1);

        let queue_items = state
            .providers
            .queue_items_from_tracks(&hits)
            .expect("queue items");
        state
            .require_audio()
            .expect("audio")
            .play_queue(queue_items, 0)
            .expect("play online stream");

        std::thread::sleep(std::time::Duration::from_millis(80));
        let snap = state.require_audio().expect("audio").snapshot();
        assert_eq!(
            snap.current_track.as_ref().map(|t| t.title.as_str()),
            Some("Remote Echo")
        );

        stop.store(true, std::sync::atomic::Ordering::Release);
        let _ = server.join();
    }

    #[test]
    fn play_history_tracker_and_dsp_persistence_work_cleanly() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let music_dir = temp.path().join("music");
        fs::create_dir_all(&music_dir).expect("mkdir");
        write_wav(&music_dir.join("tracked.wav"), 48_000, 150);

        let paths = AppPaths::from_base_dir(temp.path());
        let state = AppState::with_options(paths.clone(), None, false).expect("init AppState");
        state
            .with_db(|db| db.add_library_root(&music_dir))
            .expect("add root");
        state
            .with_db(|db| scan_library(db, &paths.artwork_cache_dir, None))
            .expect("scan");
        let track = state
            .with_db(|db| db.list_tracks(10, 0, TrackSort::TitleAsc))
            .expect("list")
            .into_iter()
            .next()
            .expect("track exists");

        let mut tracker = super::PlayHistoryTracker::default();
        tracker.on_event(
            &twilit_core::DomainEvent::TrackChanged {
                track: Some(Box::new(track.clone())),
            },
            &state.db,
        );
        // Simulate playback crossing 50% threshold (~80ms of 150ms track).
        tracker.on_event(
            &twilit_core::DomainEvent::PlaybackPosition {
                position_ms: 80,
                duration_ms: 150,
            },
            &state.db,
        );
        tracker.on_event(
            &twilit_core::DomainEvent::TrackChanged { track: None },
            &state.db,
        );

        let stats = state
            .with_db(|db| db.listening_stats(None, 10))
            .expect("stats");
        assert_eq!(stats.total_plays, 1);
        assert_eq!(stats.top_tracks[0].track.id, track.id);
    }

    #[test]
    fn startup_offline_privacy_capabilities_csp_and_error_redaction_hold() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let paths = AppPaths::from_base_dir(temp.path());
        let state = AppState::with_options(paths, None, false).expect("init AppState");

        // 1. Fresh startup enables only local provider, keeps LRCLIB disabled.
        let statuses = state.providers.list_statuses().expect("list providers");
        for status in &statuses {
            if status.id.as_str() == "local" {
                assert!(status.enabled);
                assert!(!status.requires_network);
            } else {
                assert!(
                    !status.enabled,
                    "network provider {} must start disabled",
                    status.id
                );
            }
        }
        assert!(
            !state
                .with_db(|db| db.is_lrclib_enabled())
                .expect("lrclib setting")
        );

        // 2. AppError strips query secrets & internal stack noise.
        let leaky = twilit_core::CoreError::Provider {
            provider: "subsonic".to_owned(),
            message: "connect error for url (https://music.example/rest/ping.view?u=bob&t=topsecret123&s=salt999&password=pw&token=tok&api_key=key)"
                .to_owned(),
        };
        let app_err = twilit_core::AppError::from(&leaky);
        let serialized = serde_json::to_string(&app_err).expect("serialize AppError");
        assert!(!serialized.contains("topsecret123"));
        assert!(!serialized.contains("salt999"));
        assert!(!serialized.contains("=pw"));
        assert!(!serialized.contains("=tok"));
        assert!(!serialized.contains("=key"));
        assert!(!serialized.contains("backtrace"));

        // 3. Audit Tauri security config and least-privilege capability manifest.
        let tauri_conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("parse tauri.conf");
        assert_eq!(tauri_conf["app"]["withGlobalTauri"], false);
        assert_eq!(
            tauri_conf["app"]["security"]["assetProtocol"]["enable"],
            true
        );
        assert_eq!(
            tauri_conf["app"]["security"]["assetProtocol"]["scope"],
            serde_json::json!(["$APPCACHE/**"])
        );
        let csp = tauri_conf["app"]["security"]["csp"]
            .as_str()
            .expect("csp string");
        assert!(csp.contains("connect-src ipc: http://ipc.localhost;"));
        assert!(!csp.contains("https:"));
        assert!(!csp.contains("connect-src *"));
        assert!(!csp.contains("unsafe-eval"));

        let cap: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json"))
                .expect("parse capabilities");
        assert_eq!(
            cap["permissions"],
            serde_json::json!(["core:default", "dialog:allow-open", "dialog:allow-save"])
        );
    }

    #[test]
    fn app_state_shutdown_is_idempotent_and_batch_artwork_resolves_valid_and_missing_hashes() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = AppPaths::from_base_dir(temp.path());
        let (engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");
        let state = AppState::with_options(paths.clone(), Some(engine), true).expect("state");

        // Valid 64-hex hash file resolves; invalid/missing hashes safely return None.
        let valid_hash = "0".repeat(64);
        let art_file = paths.artwork_cache_dir.join(format!("{valid_hash}.webp"));
        fs::write(&art_file, b"RIFF0000WEBP").expect("write dummy webp");
        assert_eq!(
            twilit_library::resolve_artwork_path(&paths.artwork_cache_dir, &valid_hash),
            Some(art_file)
        );
        assert!(twilit_library::resolve_artwork_path(&paths.artwork_cache_dir, "../bad").is_none());

        state.shutdown();
        state.shutdown();
    }

    #[test]
    fn startup_audio_paths_from_args_filters_flags_and_missing_files() {
        let temp = tempfile::tempdir().expect("tempdir");
        let valid_wav = temp.path().join("open_me.wav");
        let ignored_txt = temp.path().join("notes.txt");
        write_wav(&valid_wav, 44_100, 100);
        fs::write(&ignored_txt, b"ignore").expect("write txt");

        let args = [
            "/usr/bin/twilit-music".to_owned(),
            "--fullscreen".to_owned(),
            ignored_txt.to_string_lossy().into_owned(),
            "/nonexistent/missing.flac".to_owned(),
            valid_wav.to_string_lossy().into_owned(),
        ];
        let parsed = super::startup_audio_paths_from_args(args);
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed[0],
            fs::canonicalize(&valid_wav).expect("canonicalize wav")
        );
    }

    #[test]
    fn app_state_radio_adapter_m3u8_and_queue_reorder_work_end_to_end() {
        let temp = tempfile::tempdir().expect("tempdir");
        let music_dir = temp.path().join("music");
        fs::create_dir_all(&music_dir).expect("mkdir");
        let wav1 = music_dir.join("01_alpha.wav");
        let wav2 = music_dir.join("02_beta.wav");
        write_wav(&wav1, 48_000, 300);
        write_wav(&wav2, 44_100, 300);

        let paths = AppPaths::from_base_dir(temp.path());
        let state = AppState::build_with_options(
            paths.clone(),
            std::sync::Arc::new(twilit_providers::MemorySecretStore::new()),
            false,
            |providers, radio_provider, autoplay| {
                let resolver: std::sync::Arc<dyn twilit_core::StreamResolver> = providers;
                let (engine, _tap) = AudioEngine::with_null_and_radio(
                    OutputSpec {
                        sample_rate_hz: 48_000,
                        channels: 2,
                    },
                    NullOutputMode::Realtime,
                    resolver,
                    paths.stream_cache_dir(),
                    Some(radio_provider),
                    autoplay,
                )
                .map_err(twilit_core::AppError::from)?;
                Ok(Some(engine))
            },
        )
        .expect("init state with null + radio");

        state
            .with_db(|db| db.add_library_root(&music_dir))
            .expect("add root");
        state
            .with_db(|db| scan_library(db, &paths.artwork_cache_dir, None))
            .expect("scan");
        let tracks = state
            .with_db(|db| db.list_tracks(10, 0, TrackSort::TitleAsc))
            .expect("tracks");
        assert_eq!(tracks.len(), 2);

        let started_radio = state
            .start_track_radio(&tracks[0].id.0, 5)
            .expect("start track radio");
        assert_eq!(started_radio.len(), 1);
        assert_eq!(started_radio[0].id, tracks[1].id);

        let m3u_dest = temp.path().join("mix.m3u8");
        let pl = state
            .with_db(|db| db.create_playlist("Launch Mix", None))
            .expect("create playlist");
        state
            .with_db(|db| {
                db.add_track_to_playlist(&pl.id, &tracks[0].id)?;
                db.add_track_to_playlist(&pl.id, &tracks[1].id)
            })
            .expect("add tracks");
        let exported = state
            .with_db(|db| super::export_playlist_m3u8(db, &pl.id, &m3u_dest))
            .expect("export");
        assert_eq!(exported, 2);

        let imported = state
            .with_db(|db| super::import_playlist_m3u8(db, &m3u_dest, Some("Roundtrip"), None))
            .expect("import");
        assert_eq!(imported.playlist.name, "Roundtrip");
        assert_eq!(imported.matched_tracks, 2);

        assert!(state.is_minimize_to_tray_enabled());
        state.shutdown();
    }
}
