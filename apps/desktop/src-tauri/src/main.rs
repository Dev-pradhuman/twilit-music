//! Tauri v2 desktop host for `twilit-music`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod media_controls;

use crossbeam_channel::{Receiver, Select, Sender};
use media_controls::OsMediaControls;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};
use twilit_audio::{AudioEngine, AudioError, queue_item_from_local_path};
use twilit_core::{
    AlbumId, AlbumSummary, AppError, AppPaths, ArtistId, ArtistSummary, CanonicalTrack,
    DomainEvent, HealthStatus, PlaybackSnapshot, PlaybackState, Playlist, PlaylistId, QueueItem,
    RepeatMode, TrackId,
};
use twilit_library::{
    DbHealth, LibraryDb, LibraryError, LibraryRoot, LibraryWatcher, ScanSummary, TrackSort,
    resolve_artwork_path, scan_library,
};
use twilit_providers::LocalProvider;

const DOMAIN_EVENT_CHANNEL: &str = "twilit://domain-event";

/// Managed Rust state shared across Tauri IPC commands.
pub struct AppState {
    paths: AppPaths,
    db: Arc<Mutex<LibraryDb>>,
    local_provider: LocalProvider,
    watcher: Mutex<Option<LibraryWatcher>>,
    audio: Option<Arc<AudioEngine>>,
    lib_event_tx: Sender<DomainEvent>,
    lib_event_rx: Mutex<Option<Receiver<DomainEvent>>>,
}

impl AppState {
    /// Initializes directories, opens SQLite WAL storage, runs migrations, and attaches audio/watcher.
    pub fn with_options(
        paths: AppPaths,
        audio: Option<AudioEngine>,
        enable_watcher: bool,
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
        let local_provider = LocalProvider::new(Arc::clone(&db_arc));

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
            local_provider,
            watcher: Mutex::new(watcher),
            audio: audio.map(Arc::new),
            lib_event_tx,
            lib_event_rx: Mutex::new(Some(lib_event_rx)),
        })
    }

    /// Initializes desktop state with hardware `cpal` audio and live folder watcher.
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
        Self::with_options(paths, audio, true)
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
        self.local_provider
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

/// Clears all items from the active playback queue and stops playback.
#[tauri::command]
fn audio_clear_queue(state: State<'_, AppState>) -> Result<(), AppError> {
    state.require_audio()?.clear_queue().map_err(AppError::from)
}

/// Registers a local music directory root and refreshes the background folder watcher.
#[tauri::command]
fn library_add_root(state: State<'_, AppState>, path: String) -> Result<LibraryRoot, AppError> {
    let root = state.with_db(|db| db.add_library_root(&PathBuf::from(path)))?;
    state.sync_watcher_roots();
    Ok(root)
}

/// Removes a local music directory root and updates the background folder watcher.
#[tauri::command]
fn library_remove_root(state: State<'_, AppState>, path: String) -> Result<bool, AppError> {
    let removed = state.with_db(|db| db.remove_library_root(&PathBuf::from(path)))?;
    if removed {
        state.sync_watcher_roots();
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
    let tx = state.lib_event_tx.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut scan_db = LibraryDb::open(&db_path)?;
        scan_library(&mut scan_db, &cache_dir, Some(&tx)).map_err(AppError::from)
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

fn spawn_event_forwarder(
    handle: tauri::AppHandle,
    audio_rx: Option<Receiver<DomainEvent>>,
    lib_rx: Option<Receiver<DomainEvent>>,
    mut media_controls: OsMediaControls,
) -> std::io::Result<()> {
    if audio_rx.is_none() && lib_rx.is_none() {
        return Ok(());
    }
    std::thread::Builder::new()
        .name("twilit-ipc-events".to_owned())
        .spawn(move || {
            let mut audio_open = audio_rx.is_some();
            let mut lib_open = lib_rx.is_some();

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
                            media_controls.apply_event(&ev);
                            let _ = handle.emit(DOMAIN_EVENT_CHANNEL, &ev);
                        }
                        Err(_) => audio_open = false,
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
    Ok(())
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

            spawn_event_forwarder(app.handle().clone(), audio_rx, lib_rx, media_controls)?;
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
            audio_snapshot,
            audio_queue,
            audio_jump_to,
            audio_remove_queue_item,
            audio_clear_queue,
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
            library_play_track_ids,
            library_enqueue_tracks,
            library_resolve_artwork_path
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
        assert_eq!(db_health.schema_version, 2);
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
}
