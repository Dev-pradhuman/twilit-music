import type {
  AlbumSummary,
  ArtistSummary,
  AudioDspSettings,
  AudioSignalPath,
  CanonicalTrack,
  DbHealth,
  DomainEvent,
  LibraryRoot,
  ListeningStats,
  PlaybackSnapshot,
  Playlist,
  ProviderStatus,
  QueueItem,
  RepeatMode,
  ScanSummary,
  SmartPlaylist,
  TrackLyrics,
  TrackSort,
} from "../bindings";
import { formatIpcError } from "../lib/format";
import {
  resolveContextPanelTransition,
  type ContextPanelTab,
} from "../lib/ux";

export type NavView =
  | { kind: "songs" }
  | { kind: "albums" }
  | { kind: "albumDetail"; album: AlbumSummary }
  | { kind: "artists" }
  | { kind: "artistDetail"; artist: ArtistSummary }
  | { kind: "liked" }
  | { kind: "playlist"; playlistId: string }
  | { kind: "smartPlaylist"; smartPlaylistId: string }
  | { kind: "stats" }
  | { kind: "folders" }
  | { kind: "explore" }
  | { kind: "settings" }
  | { kind: "search"; query: string };

export interface ScanProgressState {
  active: boolean;
  scanned: number;
  total: number | null;
  currentPath: string | null;
}

export interface SearchResultsState {
  query: string;
  tracks: CanonicalTrack[];
  albums: AlbumSummary[];
  artists: ArtistSummary[];
  loading: boolean;
  hasMoreTracks: boolean;
  searchLimit: number;
}

export interface ToastMessage {
  id: number;
  tone: "error" | "info";
  text: string;
}

export interface TwilitUiState {
  initialized: boolean;
  audioAvailable: boolean;
  sidebarCollapsed: boolean;
  searchQuery: string;
  nav: NavView;
  sort: TrackSort;
  snapshot: PlaybackSnapshot;
  queue: QueueItem[];
  tracks: CanonicalTrack[];
  albums: AlbumSummary[];
  artists: ArtistSummary[];
  likedTracks: CanonicalTrack[];
  libraryLoadingMore: boolean;
  detailLoading: boolean;
  playlists: Playlist[];
  playlistTracks: CanonicalTrack[];
  albumTracks: CanonicalTrack[];
  artistTracks: CanonicalTrack[];
  roots: LibraryRoot[];
  scanProgress: ScanProgressState;
  lastScanSummary: ScanSummary | null;
  searchResults: SearchResultsState;
  contextPanel: ContextPanelTab;
  queueOpen: boolean;
  dspSettings: AudioDspSettings;
  signalPath: AudioSignalPath | null;
  signalPathOpen: boolean;
  inspectorTrack: CanonicalTrack | null;
  theatreOpen: boolean;
  compactMode: boolean;
  autoplayRadio: boolean;
  minimizeToTray: boolean;
  playlistCovers: Record<string, string[]>;
  dspModalOpen: boolean;
  lyricsOpen: boolean;
  lyricsTrackId: string | null;
  lyricsLoading: boolean;
  lyrics: TrackLyrics | null;
  lrclibEnabled: boolean;
  statsWindowDays: number | null;
  statsLoading: boolean;
  stats: ListeningStats | null;
  smartPlaylists: SmartPlaylist[];
  smartPlaylistTracks: CanonicalTrack[];
  smartBuilderOpen: boolean;
  libraryRevision: number;
  providers: ProviderStatus[];
  onlineProviderId: string | null;
  onlineTracks: CanonicalTrack[];
  onlineLoading: boolean;
  onlineQuery: string;
  toasts: ToastMessage[];
  toast: ToastMessage | null;
  nextToastId: number;
  dbHealth: DbHealth | null;
}

export const INITIAL_DSP_SETTINGS: AudioDspSettings = {
  eq: {
    enabled: false,
    preampDb: 0,
    bandsDb: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  },
  replayGain: "off",
  crossfadeMs: 0,
};

export const INITIAL_SNAPSHOT: PlaybackSnapshot = {
  state: "stopped",
  currentTrack: null,
  positionMs: 0,
  durationMs: 0,
  volume: 1.0,
  muted: false,
  shuffle: false,
  repeatMode: "off",
  queueLen: 0,
  currentIndex: null,
};

const MAX_TOAST_STACK = 3;

export function createInitialUiState(): TwilitUiState {
  return {
    initialized: false,
    audioAvailable: true,
    sidebarCollapsed: false,
    searchQuery: "",
    nav: { kind: "songs" },
    sort: "titleAsc",
    snapshot: INITIAL_SNAPSHOT,
    queue: [],
    tracks: [],
    albums: [],
    artists: [],
    likedTracks: [],
    libraryLoadingMore: false,
    detailLoading: false,
    playlists: [],
    playlistTracks: [],
    albumTracks: [],
    artistTracks: [],
    roots: [],
    scanProgress: {
      active: false,
      scanned: 0,
      total: null,
      currentPath: null,
    },
    lastScanSummary: null,
    searchResults: {
      query: "",
      tracks: [],
      albums: [],
      artists: [],
      loading: false,
      hasMoreTracks: false,
      searchLimit: 200,
    },
    contextPanel: "closed",
    queueOpen: false,
    dspSettings: INITIAL_DSP_SETTINGS,
    signalPath: null,
    signalPathOpen: false,
    inspectorTrack: null,
    theatreOpen: false,
    compactMode: false,
    autoplayRadio: false,
    minimizeToTray: true,
    playlistCovers: {},
    dspModalOpen: false,
    lyricsOpen: false,
    lyricsTrackId: null,
    lyricsLoading: false,
    lyrics: null,
    lrclibEnabled: false,
    statsWindowDays: 30,
    statsLoading: false,
    stats: null,
    smartPlaylists: [],
    smartPlaylistTracks: [],
    smartBuilderOpen: false,
    libraryRevision: 0,
    providers: [],
    onlineProviderId: null,
    onlineTracks: [],
    onlineLoading: false,
    onlineQuery: "",
    toasts: [],
    toast: null,
    nextToastId: 1,
    dbHealth: null,
  };
}

export type UiAction =
  | { type: "bootstrap"; snapshot: PlaybackSnapshot; queue: QueueItem[]; dbHealth: DbHealth }
  | { type: "toggleSidebar"; collapsed?: boolean }
  | { type: "setSearchQuery"; query: string }
  | { type: "setNav"; nav: NavView }
  | { type: "setSort"; sort: TrackSort }
  | { type: "setSnapshot"; snapshot: PlaybackSnapshot }
  | { type: "setOptimisticSeek"; positionMs: number }
  | {
      type: "setOptimisticControls";
      volume?: number;
      muted?: boolean;
      shuffle?: boolean;
      repeatMode?: RepeatMode;
    }
  | { type: "setTracks"; tracks: CanonicalTrack[] }
  | { type: "appendTracks"; tracks: CanonicalTrack[] }
  | { type: "setAlbums"; albums: AlbumSummary[] }
  | { type: "appendAlbums"; albums: AlbumSummary[] }
  | { type: "setArtists"; artists: ArtistSummary[] }
  | { type: "appendArtists"; artists: ArtistSummary[] }
  | { type: "setLikedTracks"; tracks: CanonicalTrack[] }
  | { type: "appendLikedTracks"; tracks: CanonicalTrack[] }
  | { type: "setLibraryLoadingMore"; loading: boolean }
  | { type: "setDetailLoading"; loading: boolean }
  | { type: "setPlaylists"; playlists: Playlist[] }
  | { type: "setPlaylistTracks"; tracks: CanonicalTrack[] }
  | { type: "setAlbumTracks"; tracks: CanonicalTrack[] }
  | { type: "setArtistTracks"; tracks: CanonicalTrack[] }
  | { type: "setRoots"; roots: LibraryRoot[] }
  | { type: "scanStarted" }
  | { type: "scanCompleted"; summary: ScanSummary }
  | { type: "setSearchLoading"; query: string; limit?: number }
  | {
      type: "setSearchResults";
      query: string;
      tracks: CanonicalTrack[];
      albums: AlbumSummary[];
      artists: ArtistSummary[];
      searchLimit?: number;
    }
  | { type: "toggleQueue"; open?: boolean }
  | { type: "toggleDspModal"; open?: boolean }
  | { type: "toggleLyrics"; open?: boolean }
  | { type: "setContextPanel"; tab: ContextPanelTab; toggle?: boolean }
  | { type: "setSignalPath"; signalPath: AudioSignalPath }
  | { type: "toggleSignalPathPopover"; open?: boolean }
  | { type: "openTrackInspector"; track: CanonicalTrack | null }
  | { type: "toggleTheatre"; open?: boolean }
  | { type: "toggleCompactMode"; compact?: boolean }
  | { type: "setAutoplayRadio"; enabled: boolean }
  | { type: "setMinimizeToTray"; enabled: boolean }
  | { type: "setPlaylistCovers"; covers: Record<string, string[]> }
  | { type: "setDspSettings"; settings: AudioDspSettings }
  | { type: "setLrclibEnabled"; enabled: boolean }
  | { type: "setLyricsLoading"; trackId: string | null }
  | { type: "setLyrics"; trackId: string | null; lyrics: TrackLyrics | null }
  | { type: "setStatsWindowDays"; windowDays: number | null }
  | { type: "setStatsLoading"; loading: boolean }
  | { type: "setStats"; stats: ListeningStats }
  | { type: "setSmartPlaylists"; playlists: SmartPlaylist[] }
  | { type: "setSmartPlaylistTracks"; tracks: CanonicalTrack[] }
  | { type: "toggleSmartBuilder"; open?: boolean }
  | { type: "trackLikedUpdated"; trackId: string; liked: boolean }
  | { type: "bumpLibraryRevision" }
  | { type: "setProviders"; providers: ProviderStatus[] }
  | { type: "upsertProvider"; provider: ProviderStatus }
  | { type: "setOnlineProviderId"; providerId: string | null }
  | { type: "setOnlineLoading"; loading: boolean }
  | { type: "setOnlineTracks"; tracks: CanonicalTrack[]; query: string }
  | { type: "setAudioAvailable"; available: boolean }
  | { type: "pushToast"; tone: "error" | "info"; text: string }
  | { type: "dismissToast"; id?: number }
  | { type: "clearToast" }
  | { type: "domainEvent"; event: DomainEvent };

function pushToastEntry(
  state: TwilitUiState,
  tone: "error" | "info",
  text: string,
): { toasts: ToastMessage[]; toast: ToastMessage; nextToastId: number } {
  const entry: ToastMessage = { id: state.nextToastId, tone, text };
  const toasts = [...state.toasts.slice(-(MAX_TOAST_STACK - 1)), entry];
  return {
    toasts,
    toast: entry,
    nextToastId: state.nextToastId + 1,
  };
}

function appendUniqueById<T extends { id: string }>(
  existing: T[],
  incoming: T[],
): T[] {
  if (incoming.length === 0) {
    return existing;
  }
  const seen = new Set(existing.map((item) => item.id));
  const merged = [...existing];
  for (const item of incoming) {
    if (!seen.has(item.id)) {
      seen.add(item.id);
      merged.push(item);
    }
  }
  return merged;
}

function updateLikedFlag(
  tracks: CanonicalTrack[],
  trackId: string,
  liked: boolean,
): CanonicalTrack[] {
  let changed = false;
  const next: CanonicalTrack[] = [];
  for (const t of tracks) {
    if (t.id === trackId && t.isLiked !== liked) {
      changed = true;
      next.push({ ...t, isLiked: liked });
    } else {
      next.push(t);
    }
  }
  return changed ? next : tracks;
}

function updateQueueLikedFlag(
  queue: QueueItem[],
  trackId: string,
  liked: boolean,
): QueueItem[] {
  let changed = false;
  const next: QueueItem[] = [];
  for (const item of queue) {
    if (item.track.id === trackId && item.track.isLiked !== liked) {
      changed = true;
      next.push({ ...item, track: { ...item.track, isLiked: liked } });
    } else {
      next.push(item);
    }
  }
  return changed ? next : queue;
}

/** Applies canonical Rust `DomainEvent` updates to the UI projection state. */
export function applyDomainEvent(
  state: TwilitUiState,
  event: DomainEvent,
): TwilitUiState {
  switch (event.type) {
    case "playbackStateChanged":
      return {
        ...state,
        audioAvailable: true,
        snapshot: {
          ...state.snapshot,
          state: event.payload.state,
        },
      };

    case "playbackPosition":
      return {
        ...state,
        snapshot: {
          ...state.snapshot,
          positionMs: event.payload.positionMs,
          durationMs: event.payload.durationMs,
        },
      };

    case "playbackControlsChanged":
      return {
        ...state,
        snapshot: {
          ...state.snapshot,
          volume: event.payload.volume,
          muted: event.payload.muted,
          shuffle: event.payload.shuffle,
          repeatMode: event.payload.repeatMode,
        },
      };

    case "trackChanged": {
      const nextTrack = event.payload.track;
      const sameTrack =
        nextTrack !== null &&
        state.snapshot.currentTrack !== null &&
        state.snapshot.currentTrack.id === nextTrack.id;
      return {
        ...state,
        audioAvailable: true,
        snapshot: {
          ...state.snapshot,
          currentTrack: nextTrack,
          positionMs: sameTrack ? state.snapshot.positionMs : 0,
          durationMs: nextTrack?.durationMs ?? 0,
        },
      };
    }

    case "queueUpdated":
      return {
        ...state,
        queue: event.payload.items,
        snapshot: {
          ...state.snapshot,
          queueLen: event.payload.items.length,
          currentIndex: event.payload.currentIndex,
        },
      };

    case "libraryScanProgress": {
      const done =
        event.payload.total !== null &&
        event.payload.scanned >= event.payload.total &&
        event.payload.currentPath === null;
      return {
        ...state,
        scanProgress: {
          active: !done,
          scanned: event.payload.scanned,
          total: event.payload.total,
          currentPath: event.payload.currentPath,
        },
      };
    }

    case "libraryUpdated":
      return {
        ...state,
        scanProgress: {
          ...state.scanProgress,
          active: false,
          currentPath: null,
        },
        libraryRevision: state.libraryRevision + 1,
      };

    case "dspSettingsUpdated":
      return {
        ...state,
        dspSettings: event.payload.settings,
      };

    case "errorOccurred":
      return {
        ...state,
        ...pushToastEntry(state, "error", formatIpcError(event.payload.error)),
      };
  }
}

export function twilitUiReducer(
  state: TwilitUiState,
  action: UiAction,
): TwilitUiState {
  switch (action.type) {
    case "bootstrap":
      return {
        ...state,
        initialized: true,
        snapshot: action.snapshot,
        queue: action.queue,
        dbHealth: action.dbHealth,
      };
    case "toggleSidebar":
      return {
        ...state,
        sidebarCollapsed: action.collapsed ?? !state.sidebarCollapsed,
      };
    case "setSearchQuery":
      return {
        ...state,
        searchQuery: action.query,
      };
    case "setNav": {
      const next = action.nav;
      let albumTracks = state.albumTracks;
      let artistTracks = state.artistTracks;
      let playlistTracks = state.playlistTracks;
      let smartPlaylistTracks = state.smartPlaylistTracks;
      let detailLoading = false;

      if (
        next.kind === "albumDetail" &&
        (state.nav.kind !== "albumDetail" ||
          state.nav.album.id !== next.album.id)
      ) {
        albumTracks = [];
        detailLoading = true;
      } else if (
        next.kind === "artistDetail" &&
        (state.nav.kind !== "artistDetail" ||
          state.nav.artist.id !== next.artist.id)
      ) {
        artistTracks = [];
        detailLoading = true;
      } else if (
        next.kind === "playlist" &&
        (state.nav.kind !== "playlist" ||
          state.nav.playlistId !== next.playlistId)
      ) {
        playlistTracks = [];
        detailLoading = true;
      } else if (
        next.kind === "smartPlaylist" &&
        (state.nav.kind !== "smartPlaylist" ||
          state.nav.smartPlaylistId !== next.smartPlaylistId)
      ) {
        smartPlaylistTracks = [];
        detailLoading = true;
      }

      return {
        ...state,
        nav: next,
        albumTracks,
        artistTracks,
        playlistTracks,
        smartPlaylistTracks,
        detailLoading,
      };
    }
    case "setSort":
      return { ...state, sort: action.sort };
    case "setSnapshot":
      return { ...state, snapshot: action.snapshot };
    case "setOptimisticSeek": {
      const bounded =
        state.snapshot.durationMs > 0
          ? Math.min(state.snapshot.durationMs, Math.max(0, action.positionMs))
          : Math.max(0, action.positionMs);
      return {
        ...state,
        snapshot: {
          ...state.snapshot,
          positionMs: bounded,
        },
      };
    }
    case "setOptimisticControls":
      return {
        ...state,
        snapshot: {
          ...state.snapshot,
          volume: action.volume ?? state.snapshot.volume,
          muted: action.muted ?? state.snapshot.muted,
          shuffle: action.shuffle ?? state.snapshot.shuffle,
          repeatMode: action.repeatMode ?? state.snapshot.repeatMode,
        },
      };
    case "setTracks":
      return { ...state, tracks: action.tracks };
    case "appendTracks":
      return {
        ...state,
        tracks: appendUniqueById(state.tracks, action.tracks),
      };
    case "setAlbums":
      return { ...state, albums: action.albums };
    case "appendAlbums":
      return {
        ...state,
        albums: appendUniqueById(state.albums, action.albums),
      };
    case "setArtists":
      return { ...state, artists: action.artists };
    case "appendArtists":
      return {
        ...state,
        artists: appendUniqueById(state.artists, action.artists),
      };
    case "setLikedTracks":
      return { ...state, likedTracks: action.tracks };
    case "appendLikedTracks":
      return {
        ...state,
        likedTracks: appendUniqueById(state.likedTracks, action.tracks),
      };
    case "setLibraryLoadingMore":
      return { ...state, libraryLoadingMore: action.loading };
    case "setDetailLoading":
      return { ...state, detailLoading: action.loading };
    case "setPlaylists":
      return { ...state, playlists: action.playlists };
    case "setPlaylistTracks":
      return {
        ...state,
        playlistTracks: action.tracks,
        detailLoading: false,
      };
    case "setAlbumTracks":
      return { ...state, albumTracks: action.tracks, detailLoading: false };
    case "setArtistTracks":
      return { ...state, artistTracks: action.tracks, detailLoading: false };
    case "setRoots":
      return { ...state, roots: action.roots };
    case "scanStarted":
      return {
        ...state,
        scanProgress: {
          active: true,
          scanned: 0,
          total: null,
          currentPath: null,
        },
      };
    case "scanCompleted":
      return {
        ...state,
        lastScanSummary: action.summary,
        scanProgress: {
          active: false,
          scanned: action.summary.scannedFiles,
          total: action.summary.scannedFiles,
          currentPath: null,
        },
        libraryRevision: state.libraryRevision + 1,
      };
    case "setSearchLoading":
      return {
        ...state,
        searchResults: {
          ...state.searchResults,
          query: action.query,
          loading: true,
          ...(action.limit !== undefined ? { searchLimit: action.limit } : {}),
        },
      };
    case "setSearchResults": {
      if (action.query !== state.searchResults.query && action.query !== "") {
        return state;
      }
      const nextLimit = action.searchLimit ?? state.searchResults.searchLimit;
      return {
        ...state,
        searchResults: {
          query: action.query,
          tracks: action.tracks,
          albums: action.albums,
          artists: action.artists,
          loading: false,
          searchLimit: nextLimit,
          hasMoreTracks: action.tracks.length >= nextLimit,
        },
      };
    }
    case "toggleQueue": {
      const nextPanel: ContextPanelTab =
        action.open === true
          ? "queue"
          : action.open === false
            ? state.contextPanel === "queue"
              ? "closed"
              : state.contextPanel
            : resolveContextPanelTransition(state.contextPanel, "queue");
      return {
        ...state,
        contextPanel: nextPanel,
        queueOpen: nextPanel === "queue",
        lyricsOpen: nextPanel === "lyrics",
      };
    }
    case "toggleDspModal":
      return {
        ...state,
        dspModalOpen: action.open ?? !state.dspModalOpen,
      };
    case "toggleLyrics": {
      const nextPanel: ContextPanelTab =
        action.open === true
          ? "lyrics"
          : action.open === false
            ? state.contextPanel === "lyrics"
              ? "closed"
              : state.contextPanel
            : resolveContextPanelTransition(state.contextPanel, "lyrics");
      return {
        ...state,
        contextPanel: nextPanel,
        queueOpen: nextPanel === "queue",
        lyricsOpen: nextPanel === "lyrics",
      };
    }
    case "setContextPanel": {
      const nextPanel: ContextPanelTab =
        action.toggle && action.tab !== "closed"
          ? resolveContextPanelTransition(state.contextPanel, action.tab)
          : action.tab;
      return {
        ...state,
        contextPanel: nextPanel,
        queueOpen: nextPanel === "queue",
        lyricsOpen: nextPanel === "lyrics",
      };
    }
    case "setSignalPath":
      return { ...state, signalPath: action.signalPath };
    case "toggleSignalPathPopover":
      return {
        ...state,
        signalPathOpen: action.open ?? !state.signalPathOpen,
      };
    case "openTrackInspector":
      return { ...state, inspectorTrack: action.track };
    case "toggleTheatre":
      return { ...state, theatreOpen: action.open ?? !state.theatreOpen };
    case "toggleCompactMode":
      return { ...state, compactMode: action.compact ?? !state.compactMode };
    case "setAutoplayRadio":
      return { ...state, autoplayRadio: action.enabled };
    case "setMinimizeToTray":
      return { ...state, minimizeToTray: action.enabled };
    case "setPlaylistCovers":
      return { ...state, playlistCovers: action.covers };
    case "setDspSettings":
      return { ...state, dspSettings: action.settings };
    case "setLrclibEnabled":
      return { ...state, lrclibEnabled: action.enabled };
    case "setLyricsLoading":
      return {
        ...state,
        lyricsTrackId: action.trackId,
        lyricsLoading: action.trackId !== null,
        lyrics: action.trackId === null ? null : state.lyrics,
      };
    case "setLyrics":
      if (action.trackId !== state.lyricsTrackId && action.trackId !== null) {
        return state;
      }
      return {
        ...state,
        lyricsTrackId: action.trackId,
        lyrics: action.lyrics,
        lyricsLoading: false,
      };
    case "setStatsWindowDays":
      return { ...state, statsWindowDays: action.windowDays };
    case "setStatsLoading":
      return { ...state, statsLoading: action.loading };
    case "setStats":
      return { ...state, stats: action.stats, statsLoading: false };
    case "setSmartPlaylists":
      return { ...state, smartPlaylists: action.playlists };
    case "setSmartPlaylistTracks":
      return {
        ...state,
        smartPlaylistTracks: action.tracks,
        detailLoading: false,
      };
    case "toggleSmartBuilder":
      return {
        ...state,
        smartBuilderOpen: action.open ?? !state.smartBuilderOpen,
      };
    case "trackLikedUpdated":
      return applyConfirmedLikeToLists(state, action.trackId, action.liked);
    case "bumpLibraryRevision":
      return {
        ...state,
        libraryRevision: state.libraryRevision + 1,
      };
    case "setProviders": {
      const enabledOnline = action.providers.filter(
        (p) => p.requiresNetwork && p.enabled,
      );
      const keepCurrent =
        state.onlineProviderId !== null &&
        enabledOnline.some((p) => p.id === state.onlineProviderId);
      const nextOnlineId = keepCurrent
        ? state.onlineProviderId
        : (enabledOnline[0]?.id ?? null);
      return {
        ...state,
        providers: action.providers,
        onlineProviderId: nextOnlineId,
      };
    }
    case "upsertProvider": {
      const exists = state.providers.some((p) => p.id === action.provider.id);
      const providers = exists
        ? state.providers.map((p) =>
            p.id === action.provider.id ? action.provider : p,
          )
        : [...state.providers, action.provider];
      const enabledOnline = providers.filter(
        (p) => p.requiresNetwork && p.enabled,
      );
      const keepCurrent =
        state.onlineProviderId !== null &&
        enabledOnline.some((p) => p.id === state.onlineProviderId);
      const nextOnlineId = keepCurrent
        ? state.onlineProviderId
        : (enabledOnline[0]?.id ?? null);
      return {
        ...state,
        providers,
        onlineProviderId: nextOnlineId,
      };
    }
    case "setOnlineProviderId":
      return {
        ...state,
        onlineProviderId: action.providerId,
        onlineTracks: [],
        onlineQuery: "",
      };
    case "setOnlineLoading":
      return { ...state, onlineLoading: action.loading };
    case "setOnlineTracks":
      return {
        ...state,
        onlineTracks: action.tracks,
        onlineQuery: action.query,
        onlineLoading: false,
      };
    case "setAudioAvailable":
      return {
        ...state,
        audioAvailable: action.available,
      };
    case "pushToast":
      return {
        ...state,
        ...pushToastEntry(state, action.tone, action.text),
      };
    case "dismissToast": {
      if (action.id === undefined) {
        return { ...state, toasts: [], toast: null };
      }
      const nextToasts = state.toasts.filter((t) => t.id !== action.id);
      return {
        ...state,
        toasts: nextToasts,
        toast: nextToasts[nextToasts.length - 1] ?? null,
      };
    }
    case "clearToast":
      return { ...state, toasts: [], toast: null };
    case "domainEvent":
      return applyDomainEvent(state, action.event);
  }
}

/** Synchronizes a confirmed like-toggle across all track projections, Liked Songs, queue, and active track. */
export function applyConfirmedLikeToLists(
  state: TwilitUiState,
  trackId: string,
  liked: boolean,
): TwilitUiState {
  const tracks = updateLikedFlag(state.tracks, trackId, liked);
  const albumTracks = updateLikedFlag(state.albumTracks, trackId, liked);
  const artistTracks = updateLikedFlag(state.artistTracks, trackId, liked);
  const playlistTracks = updateLikedFlag(state.playlistTracks, trackId, liked);
  const smartPlaylistTracks = updateLikedFlag(
    state.smartPlaylistTracks,
    trackId,
    liked,
  );
  const searchTracks = updateLikedFlag(
    state.searchResults.tracks,
    trackId,
    liked,
  );
  const onlineTracks = updateLikedFlag(state.onlineTracks, trackId, liked);
  const queue = updateQueueLikedFlag(state.queue, trackId, liked);
  const currentTrack =
    state.snapshot.currentTrack?.id === trackId
      ? { ...state.snapshot.currentTrack, isLiked: liked }
      : state.snapshot.currentTrack;

  let likedTracks: CanonicalTrack[];
  if (!liked) {
    likedTracks = state.likedTracks.filter((t) => t.id !== trackId);
  } else {
    const alreadyInLiked = state.likedTracks.some((t) => t.id === trackId);
    if (alreadyInLiked) {
      likedTracks = updateLikedFlag(state.likedTracks, trackId, true);
    } else {
      const candidate =
        tracks.find((t) => t.id === trackId) ??
        albumTracks.find((t) => t.id === trackId) ??
        artistTracks.find((t) => t.id === trackId) ??
        playlistTracks.find((t) => t.id === trackId) ??
        smartPlaylistTracks.find((t) => t.id === trackId) ??
        searchTracks.find((t) => t.id === trackId) ??
        queue.find((q) => q.track.id === trackId)?.track ??
        (currentTrack?.id === trackId ? currentTrack : undefined);
      likedTracks =
        candidate !== undefined
          ? [{ ...candidate, isLiked: true }, ...state.likedTracks]
          : state.likedTracks;
    }
  }

  return {
    ...state,
    tracks,
    likedTracks,
    albumTracks,
    artistTracks,
    playlistTracks,
    smartPlaylistTracks,
    queue,
    onlineTracks,
    searchResults: {
      ...state.searchResults,
      tracks: searchTracks,
    },
    snapshot: {
      ...state.snapshot,
      currentTrack,
    },
  };
}
