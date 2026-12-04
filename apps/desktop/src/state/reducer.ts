import type {
  AlbumSummary,
  ArtistSummary,
  AudioDspSettings,
  CanonicalTrack,
  DbHealth,
  DomainEvent,
  LibraryRoot,
  ListeningStats,
  PlaybackSnapshot,
  Playlist,
  ProviderStatus,
  QueueItem,
  ScanSummary,
  SmartPlaylist,
  TrackLyrics,
  TrackSort,
} from "../bindings";
import { formatIpcError } from "../lib/format";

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
}

export interface ToastMessage {
  id: number;
  tone: "error" | "info";
  text: string;
}

export interface TwilitUiState {
  initialized: boolean;
  audioAvailable: boolean;
  nav: NavView;
  sort: TrackSort;
  snapshot: PlaybackSnapshot;
  queue: QueueItem[];
  tracks: CanonicalTrack[];
  albums: AlbumSummary[];
  artists: ArtistSummary[];
  likedTracks: CanonicalTrack[];
  playlists: Playlist[];
  playlistTracks: CanonicalTrack[];
  albumTracks: CanonicalTrack[];
  artistTracks: CanonicalTrack[];
  roots: LibraryRoot[];
  scanProgress: ScanProgressState;
  lastScanSummary: ScanSummary | null;
  searchResults: SearchResultsState;
  queueOpen: boolean;
  dspSettings: AudioDspSettings;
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

export function createInitialUiState(): TwilitUiState {
  return {
    initialized: false,
    audioAvailable: true,
    nav: { kind: "songs" },
    sort: "titleAsc",
    snapshot: INITIAL_SNAPSHOT,
    queue: [],
    tracks: [],
    albums: [],
    artists: [],
    likedTracks: [],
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
    },
    queueOpen: false,
    dspSettings: INITIAL_DSP_SETTINGS,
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
    toast: null,
    nextToastId: 1,
    dbHealth: null,
  };
}

export type UiAction =
  | { type: "bootstrap"; snapshot: PlaybackSnapshot; queue: QueueItem[]; dbHealth: DbHealth }
  | { type: "setNav"; nav: NavView }
  | { type: "setSort"; sort: TrackSort }
  | { type: "setSnapshot"; snapshot: PlaybackSnapshot }
  | { type: "setTracks"; tracks: CanonicalTrack[] }
  | { type: "setAlbums"; albums: AlbumSummary[] }
  | { type: "setArtists"; artists: ArtistSummary[] }
  | { type: "setLikedTracks"; tracks: CanonicalTrack[] }
  | { type: "setPlaylists"; playlists: Playlist[] }
  | { type: "setPlaylistTracks"; tracks: CanonicalTrack[] }
  | { type: "setAlbumTracks"; tracks: CanonicalTrack[] }
  | { type: "setArtistTracks"; tracks: CanonicalTrack[] }
  | { type: "setRoots"; roots: LibraryRoot[] }
  | { type: "scanStarted" }
  | { type: "scanCompleted"; summary: ScanSummary }
  | { type: "setSearchLoading"; query: string }
  | {
      type: "setSearchResults";
      query: string;
      tracks: CanonicalTrack[];
      albums: AlbumSummary[];
      artists: ArtistSummary[];
    }
  | { type: "toggleQueue"; open?: boolean }
  | { type: "toggleDspModal"; open?: boolean }
  | { type: "toggleLyrics"; open?: boolean }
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
  | { type: "bumpLibraryRevision" }
  | { type: "setProviders"; providers: ProviderStatus[] }
  | { type: "upsertProvider"; provider: ProviderStatus }
  | { type: "setOnlineProviderId"; providerId: string | null }
  | { type: "setOnlineLoading"; loading: boolean }
  | { type: "setOnlineTracks"; tracks: CanonicalTrack[]; query: string }
  | { type: "setAudioAvailable"; available: boolean }
  | { type: "pushToast"; tone: "error" | "info"; text: string }
  | { type: "clearToast" }
  | { type: "domainEvent"; event: DomainEvent };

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

    case "trackChanged":
      return {
        ...state,
        audioAvailable: true,
        snapshot: {
          ...state.snapshot,
          currentTrack: event.payload.track,
          positionMs: 0,
          durationMs: event.payload.track?.durationMs ?? 0,
        },
      };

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

    case "errorOccurred": {
      const toastId = state.nextToastId;
      return {
        ...state,
        toast: {
          id: toastId,
          tone: "error",
          text: formatIpcError(event.payload.error),
        },
        nextToastId: toastId + 1,
      };
    }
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
    case "setNav":
      return { ...state, nav: action.nav };
    case "setSort":
      return { ...state, sort: action.sort };
    case "setSnapshot":
      return { ...state, snapshot: action.snapshot };
    case "setTracks":
      return { ...state, tracks: action.tracks };
    case "setAlbums":
      return { ...state, albums: action.albums };
    case "setArtists":
      return { ...state, artists: action.artists };
    case "setLikedTracks":
      return { ...state, likedTracks: action.tracks };
    case "setPlaylists":
      return { ...state, playlists: action.playlists };
    case "setPlaylistTracks":
      return { ...state, playlistTracks: action.tracks };
    case "setAlbumTracks":
      return { ...state, albumTracks: action.tracks };
    case "setArtistTracks":
      return { ...state, artistTracks: action.tracks };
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
        },
      };
    case "setSearchResults":
      if (action.query !== state.searchResults.query && action.query !== "") {
        return state;
      }
      return {
        ...state,
        searchResults: {
          query: action.query,
          tracks: action.tracks,
          albums: action.albums,
          artists: action.artists,
          loading: false,
        },
      };
    case "toggleQueue": {
      const nextOpen = action.open ?? !state.queueOpen;
      return {
        ...state,
        queueOpen: nextOpen,
        lyricsOpen: nextOpen ? false : state.lyricsOpen,
      };
    }
    case "toggleDspModal":
      return {
        ...state,
        dspModalOpen: action.open ?? !state.dspModalOpen,
      };
    case "toggleLyrics": {
      const nextOpen = action.open ?? !state.lyricsOpen;
      return {
        ...state,
        lyricsOpen: nextOpen,
        queueOpen: nextOpen ? false : state.queueOpen,
      };
    }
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
      return { ...state, smartPlaylistTracks: action.tracks };
    case "toggleSmartBuilder":
      return {
        ...state,
        smartBuilderOpen: action.open ?? !state.smartBuilderOpen,
      };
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
        toast: {
          id: state.nextToastId,
          tone: action.tone,
          text: action.text,
        },
        nextToastId: state.nextToastId + 1,
      };
    case "clearToast":
      return { ...state, toast: null };
    case "domainEvent":
      return applyDomainEvent(state, action.event);
  }
}

/** Optimistically mirrors a confirmed like-toggle across visible list projections after Rust persists it. */
export function applyConfirmedLikeToLists(
  state: TwilitUiState,
  trackId: string,
  liked: boolean,
): TwilitUiState {
  const tracks = updateLikedFlag(state.tracks, trackId, liked);
  const albumTracks = updateLikedFlag(state.albumTracks, trackId, liked);
  const artistTracks = updateLikedFlag(state.artistTracks, trackId, liked);
  const playlistTracks = updateLikedFlag(state.playlistTracks, trackId, liked);
  const searchTracks = updateLikedFlag(
    state.searchResults.tracks,
    trackId,
    liked,
  );
  const currentTrack =
    state.snapshot.currentTrack?.id === trackId
      ? { ...state.snapshot.currentTrack, isLiked: liked }
      : state.snapshot.currentTrack;

  return {
    ...state,
    tracks,
    albumTracks,
    artistTracks,
    playlistTracks,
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
