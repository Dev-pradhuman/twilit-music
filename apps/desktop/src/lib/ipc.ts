import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AlbumSummary,
  AppPaths,
  ArtistSummary,
  AudioDspSettings,
  AudioSignalPath,
  CanonicalTrack,
  DbHealth,
  DomainEvent,
  HealthStatus,
  LibraryRoot,
  ListeningStats,
  M3uImportResult,
  PlaybackSnapshot,
  Playlist,
  ProviderStatus,
  QueueItem,
  RepeatMode,
  ScanSummary,
  SmartPlaylist,
  SmartPlaylistSpec,
  SubsonicConfigInput,
  TrackLyrics,
  TrackSort,
} from "../bindings";

const DOMAIN_EVENT_CHANNEL = "twilit://domain-event";

async function invokeVoid(
  cmd: string,
  args?: Record<string, unknown>,
): Promise<void> {
  await invoke(cmd, args);
}

/** Strongly typed Tauri v2 IPC boundary mapped 1:1 to Rust commands and `ts-rs` DTOs. */
export const twilitIpc = {
  healthCheck(): Promise<HealthStatus> {
    return invoke<HealthStatus>("health_check");
  },
  dbHealthCheck(): Promise<DbHealth> {
    return invoke<DbHealth>("db_health_check");
  },
  getAppPaths(): Promise<AppPaths> {
    return invoke<AppPaths>("get_app_paths");
  },
  audioSnapshot(): Promise<PlaybackSnapshot> {
    return invoke<PlaybackSnapshot>("audio_snapshot");
  },
  audioQueue(): Promise<QueueItem[]> {
    return invoke<QueueItem[]>("audio_queue");
  },
  audioTogglePlayPause(): Promise<void> {
    return invokeVoid("audio_toggle_play_pause");
  },
  audioStop(): Promise<void> {
    return invokeVoid("audio_stop");
  },
  audioSeek(positionMs: number): Promise<void> {
    return invokeVoid("audio_seek", {
      positionMs: Math.max(0, Math.round(positionMs)),
    });
  },
  audioNext(): Promise<void> {
    return invokeVoid("audio_next");
  },
  audioPrevious(): Promise<void> {
    return invokeVoid("audio_previous");
  },
  audioJumpTo(index: number): Promise<void> {
    return invokeVoid("audio_jump_to", { index });
  },
  audioMoveQueueItem(fromIndex: number, toIndex: number): Promise<void> {
    return invokeVoid("audio_move_queue_item", { fromIndex, toIndex });
  },
  audioRemoveQueueItem(index: number): Promise<void> {
    return invokeVoid("audio_remove_queue_item", { index });
  },
  audioClearQueue(): Promise<void> {
    return invokeVoid("audio_clear_queue");
  },
  audioSignalPath(): Promise<AudioSignalPath> {
    return invoke<AudioSignalPath>("audio_signal_path");
  },
  audioSetVolume(volume: number): Promise<void> {
    return invokeVoid("audio_set_volume", { volume });
  },
  audioSetMute(muted: boolean): Promise<void> {
    return invokeVoid("audio_set_mute", { muted });
  },
  audioSetRepeat(mode: RepeatMode): Promise<void> {
    return invokeVoid("audio_set_repeat", { mode });
  },
  audioSetShuffle(enabled: boolean): Promise<void> {
    return invokeVoid("audio_set_shuffle", { enabled });
  },
  libraryAddRoot(path: string): Promise<LibraryRoot> {
    return invoke<LibraryRoot>("library_add_root", { path });
  },
  libraryRemoveRoot(path: string): Promise<boolean> {
    return invoke<boolean>("library_remove_root", { path });
  },
  libraryListRoots(): Promise<LibraryRoot[]> {
    return invoke<LibraryRoot[]>("library_list_roots");
  },
  libraryScanAll(): Promise<ScanSummary> {
    return invoke<ScanSummary>("library_scan_all");
  },
  libraryListTracks(
    limit: number,
    offset: number,
    sort?: TrackSort,
  ): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("library_list_tracks", {
      limit,
      offset,
      sort: sort ?? null,
    });
  },
  libraryListAlbums(limit: number, offset: number): Promise<AlbumSummary[]> {
    return invoke<AlbumSummary[]>("library_list_albums", { limit, offset });
  },
  libraryListArtists(limit: number, offset: number): Promise<ArtistSummary[]> {
    return invoke<ArtistSummary[]>("library_list_artists", { limit, offset });
  },
  libraryGetAlbumTracks(albumId: string): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("library_get_album_tracks", { albumId });
  },
  libraryGetArtistTracks(artistId: string): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("library_get_artist_tracks", { artistId });
  },
  libraryGetTrackAlbum(trackId: string): Promise<AlbumSummary | null> {
    return invoke<AlbumSummary | null>("library_get_track_album", { trackId });
  },
  libraryGetTrackArtist(trackId: string): Promise<ArtistSummary | null> {
    return invoke<ArtistSummary | null>("library_get_track_artist", {
      trackId,
    });
  },
  librarySearch(query: string, limit: number): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("library_search", { query, limit });
  },
  librarySearchAlbums(query: string, limit: number): Promise<AlbumSummary[]> {
    return invoke<AlbumSummary[]>("library_search_albums", { query, limit });
  },
  librarySearchArtists(query: string, limit: number): Promise<ArtistSummary[]> {
    return invoke<ArtistSummary[]>("library_search_artists", { query, limit });
  },
  librarySetLiked(trackId: string, liked: boolean): Promise<void> {
    return invokeVoid("library_set_liked", { trackId, liked });
  },
  libraryListLiked(limit: number, offset: number): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("library_list_liked", { limit, offset });
  },
  libraryPlayTrackIds(
    trackIds: string[],
    startIndex: number,
  ): Promise<void> {
    return invokeVoid("library_play_track_ids", { trackIds, startIndex });
  },
  libraryEnqueueTracks(trackIds: string[], playNext: boolean): Promise<void> {
    return invokeVoid("library_enqueue_tracks", { trackIds, playNext });
  },
  libraryResolveArtworkPath(artworkHash: string): Promise<string | null> {
    return invoke<string | null>("library_resolve_artwork_path", {
      artworkHash,
    });
  },
  libraryResolveArtworkPaths(
    artworkHashes: string[],
  ): Promise<Record<string, string | null>> {
    return invoke<Record<string, string | null>>(
      "library_resolve_artwork_paths",
      { artworkHashes },
    );
  },
  playlistList(): Promise<Playlist[]> {
    return invoke<Playlist[]>("playlist_list");
  },
  playlistCreate(name: string, description?: string): Promise<Playlist> {
    return invoke<Playlist>("playlist_create", {
      name,
      description: description ?? null,
    });
  },
  playlistGetTracks(playlistId: string): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("playlist_get_tracks", { playlistId });
  },
  playlistAddTrack(playlistId: string, trackId: string): Promise<void> {
    return invokeVoid("playlist_add_track", { playlistId, trackId });
  },
  playlistRemoveTrack(playlistId: string, position: number): Promise<boolean> {
    return invoke<boolean>("playlist_remove_track", { playlistId, position });
  },
  playlistReorderTrack(
    playlistId: string,
    fromIndex: number,
    toIndex: number,
  ): Promise<void> {
    return invokeVoid("playlist_reorder_track", {
      playlistId,
      fromIndex,
      toIndex,
    });
  },
  playlistRename(playlistId: string, name: string): Promise<Playlist> {
    return invoke<Playlist>("playlist_rename", { playlistId, name });
  },
  playlistDelete(playlistId: string): Promise<boolean> {
    return invoke<boolean>("playlist_delete", { playlistId });
  },
  playlistExportM3u8(playlistId: string, destPath: string): Promise<number> {
    return invoke<number>("playlist_export_m3u8", { playlistId, destPath });
  },
  playlistImportM3u8(
    srcPath: string,
    nameOverride?: string,
  ): Promise<M3uImportResult> {
    return invoke<M3uImportResult>("playlist_import_m3u8", {
      srcPath,
      nameOverride: nameOverride ?? null,
    });
  },
  libraryStartTrackRadio(
    seedTrackId: string,
    limit?: number,
  ): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("library_start_track_radio", {
      seedTrackId,
      limit: limit ?? null,
    });
  },
  libraryGetAutoplayRadio(): Promise<boolean> {
    return invoke<boolean>("library_get_autoplay_radio");
  },
  librarySetAutoplayRadio(enabled: boolean): Promise<boolean> {
    return invoke<boolean>("library_set_autoplay_radio", { enabled });
  },
  systemRevealInFileManager(path: string): Promise<void> {
    return invokeVoid("system_reveal_in_file_manager", { path });
  },
  systemGetMinimizeToTray(): Promise<boolean> {
    return invoke<boolean>("system_get_minimize_to_tray");
  },
  systemSetMinimizeToTray(enabled: boolean): Promise<boolean> {
    return invoke<boolean>("system_set_minimize_to_tray", { enabled });
  },
  providersList(): Promise<ProviderStatus[]> {
    return invoke<ProviderStatus[]>("providers_list");
  },
  providerSetAudiusEnabled(enabled: boolean): Promise<ProviderStatus> {
    return invoke<ProviderStatus>("provider_set_audius_enabled", { enabled });
  },
  providerConfigureSubsonic(
    config: SubsonicConfigInput,
  ): Promise<ProviderStatus> {
    return invoke<ProviderStatus>("provider_configure_subsonic", { config });
  },
  providerDisableSubsonic(): Promise<ProviderStatus> {
    return invoke<ProviderStatus>("provider_disable_subsonic");
  },
  providerTestConnection(providerId: string): Promise<ProviderStatus> {
    return invoke<ProviderStatus>("provider_test_connection", { providerId });
  },
  onlineSearch(
    providerId: string,
    query: string,
    limit: number,
  ): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("online_search", {
      providerId,
      query,
      limit,
    });
  },
  onlineBrowse(
    providerId: string,
    limit: number,
  ): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("online_browse", { providerId, limit });
  },
  onlinePlayTracks(
    tracks: CanonicalTrack[],
    startIndex: number,
  ): Promise<void> {
    return invokeVoid("online_play_tracks", { tracks, startIndex });
  },
  onlineEnqueueTracks(
    tracks: CanonicalTrack[],
    playNext: boolean,
  ): Promise<void> {
    return invokeVoid("online_enqueue_tracks", { tracks, playNext });
  },
  audioGetDspSettings(): Promise<AudioDspSettings> {
    return invoke<AudioDspSettings>("audio_get_dsp_settings");
  },
  audioUpdateDspSettings(settings: AudioDspSettings): Promise<AudioDspSettings> {
    return invoke<AudioDspSettings>("audio_update_dsp_settings", { settings });
  },
  lyricsGetForTrack(trackId: string): Promise<TrackLyrics | null> {
    return invoke<TrackLyrics | null>("lyrics_get_for_track", { trackId });
  },
  lyricsGetLrclibEnabled(): Promise<boolean> {
    return invoke<boolean>("lyrics_get_lrclib_enabled");
  },
  lyricsSetLrclibEnabled(enabled: boolean): Promise<boolean> {
    return invoke<boolean>("lyrics_set_lrclib_enabled", { enabled });
  },
  statsGetOverview(windowDays?: number | null): Promise<ListeningStats> {
    return invoke<ListeningStats>("stats_get_overview", {
      windowDays: windowDays ?? null,
    });
  },
  smartPlaylistCreate(
    name: string,
    spec: SmartPlaylistSpec,
  ): Promise<SmartPlaylist> {
    return invoke<SmartPlaylist>("smart_playlist_create", { name, spec });
  },
  smartPlaylistList(): Promise<SmartPlaylist[]> {
    return invoke<SmartPlaylist[]>("smart_playlist_list");
  },
  smartPlaylistGetTracks(id: string): Promise<CanonicalTrack[]> {
    return invoke<CanonicalTrack[]>("smart_playlist_get_tracks", { id });
  },
  smartPlaylistDelete(id: string): Promise<boolean> {
    return invoke<boolean>("smart_playlist_delete", { id });
  },
  subscribeDomainEvents(
    handler: (event: DomainEvent) => void,
  ): Promise<UnlistenFn> {
    return listen<DomainEvent>(DOMAIN_EVENT_CHANNEL, (ev) => {
      handler(ev.payload);
    });
  },
};
