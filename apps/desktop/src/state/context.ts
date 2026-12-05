import { createContext, useContext, type RefObject } from "react";
import type {
  AlbumSummary,
  ArtistSummary,
  AudioDspSettings,
  CanonicalTrack,
  SmartPlaylistSpec,
  SubsonicConfigInput,
  TrackSort,
} from "../bindings";
import type { ContextPanelTab } from "../lib/ux";
import type { NavView, TwilitUiState } from "./reducer";

export interface TwilitActions {
  toggleSidebar: (collapsed?: boolean) => void;
  setNav: (nav: NavView) => void;
  setSort: (sort: TrackSort) => void;
  toggleQueue: (open?: boolean) => void;
  setContextPanel: (tab: ContextPanelTab, toggle?: boolean) => void;
  toggleDspModal: (open?: boolean) => void;
  toggleLyrics: (open?: boolean) => void;
  toggleSignalPathPopover: (open?: boolean) => void;
  openTrackInspector: (track: CanonicalTrack | null) => void;
  toggleTheatre: (open?: boolean) => void;
  toggleCompactMode: (compact?: boolean) => void;
  toggleSmartBuilder: (open?: boolean) => void;
  dismissToast: (id?: number) => void;
  playTracks: (trackIds: string[], startIndex: number) => Promise<void>;
  playShuffled: (trackIds: string[]) => Promise<void>;
  playAlbum: (albumId: string) => Promise<void>;
  enqueueTracks: (trackIds: string[], playNext: boolean) => Promise<void>;
  playOnlineTracks: (
    tracks: CanonicalTrack[],
    startIndex: number,
  ) => Promise<void>;
  playOnlineShuffled: (tracks: CanonicalTrack[]) => Promise<void>;
  enqueueOnlineTracks: (
    tracks: CanonicalTrack[],
    playNext: boolean,
  ) => Promise<void>;
  togglePlayPause: () => Promise<void>;
  nextTrack: () => Promise<void>;
  previousTrack: () => Promise<void>;
  seekMs: (positionMs: number) => Promise<void>;
  seekRelative: (deltaMs: number) => Promise<void>;
  jumpToQueueItem: (index: number) => Promise<void>;
  moveQueueItem: (fromIndex: number, toIndex: number) => Promise<void>;
  removeQueueItem: (index: number) => Promise<void>;
  clearQueue: () => Promise<void>;
  setAutoplayRadio: (enabled: boolean) => Promise<void>;
  startTrackRadio: (seedTrackId: string, limit?: number) => Promise<void>;
  exportPlaylistM3u8: (playlistId: string, playlistName: string) => Promise<void>;
  importPlaylistM3u8: () => Promise<void>;
  revealInFileManager: (path: string) => Promise<void>;
  setMinimizeToTray: (enabled: boolean) => Promise<void>;
  addTracksToPlaylist: (playlistId: string, trackIds: string[]) => Promise<void>;
  setTracksLiked: (trackIds: string[], liked: boolean) => Promise<void>;
  setVolume: (
    volume: number,
    options?: { unmuteIfNeeded?: boolean; immediate?: boolean },
  ) => Promise<void>;
  toggleMute: () => Promise<void>;
  cycleRepeat: () => Promise<void>;
  toggleShuffle: () => Promise<void>;
  toggleLiked: (trackId: string, currentlyLiked: boolean) => Promise<void>;
  openTrackAlbum: (trackId: string) => Promise<void>;
  openTrackArtist: (trackId: string) => Promise<void>;
  openAlbum: (album: AlbumSummary) => void;
  openArtist: (artist: ArtistSummary) => void;
  createPlaylist: (name: string) => Promise<string | null>;
  renamePlaylist: (playlistId: string, name: string) => Promise<void>;
  deletePlaylist: (playlistId: string) => Promise<void>;
  addTrackToPlaylist: (playlistId: string, trackId: string) => Promise<void>;
  removeTrackFromPlaylist: (
    playlistId: string,
    position: number,
  ) => Promise<void>;
  reorderPlaylistTrack: (
    playlistId: string,
    fromIndex: number,
    toIndex: number,
  ) => Promise<void>;
  pickAndAddMusicFolder: () => Promise<void>;
  removeMusicFolder: (path: string) => Promise<void>;
  rescanLibrary: () => Promise<void>;
  runSearch: (query: string, limitOverride?: number) => void;
  searchMore: () => void;
  clearSearch: () => void;
  setAudiusEnabled: (enabled: boolean) => Promise<void>;
  configureSubsonic: (config: SubsonicConfigInput) => Promise<boolean>;
  disableSubsonic: () => Promise<void>;
  testProviderConnection: (providerId: string) => Promise<void>;
  selectOnlineProvider: (providerId: string) => void;
  browseOnline: (providerId: string) => Promise<void>;
  searchOnline: (providerId: string, query: string) => Promise<void>;
  updateDspSettings: (
    settings: AudioDspSettings,
    options?: { immediate?: boolean },
  ) => Promise<void>;
  setLrclibEnabled: (enabled: boolean) => Promise<void>;
  refreshTrackLyrics: (trackId: string) => Promise<void>;
  setStatsWindowDays: (windowDays: number | null) => void;
  refreshStats: (windowDays: number | null) => Promise<void>;
  createSmartPlaylist: (
    name: string,
    spec: SmartPlaylistSpec,
  ) => Promise<string | null>;
  deleteSmartPlaylist: (id: string) => Promise<void>;
}

export interface TwilitContextValue {
  state: TwilitUiState;
  actions: TwilitActions;
  searchInputRef: RefObject<HTMLInputElement | null>;
}

export const TwilitContext = createContext<TwilitContextValue | null>(null);

/** Accesses authoritative Rust projection state and typed IPC dispatchers. */
export function useTwilitStore(): TwilitContextValue {
  const ctx = useContext(TwilitContext);
  if (ctx === null) {
    throw new Error("useTwilitStore must be used inside TwilitProvider");
  }
  return ctx;
}
