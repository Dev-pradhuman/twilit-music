import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  type ReactNode,
} from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  formatIpcError,
  nextRepeatMode,
  normalizeSearchQuery,
} from "../lib/format";
import { twilitIpc } from "../lib/ipc";
import {
  TwilitContext,
  type TwilitActions,
  type TwilitContextValue,
} from "./context";
import { createInitialUiState, twilitUiReducer } from "./reducer";

const LIBRARY_PAGE_LIMIT = 50_000;
const SEARCH_LIMIT = 200;

export function TwilitProvider({ children }: { children: ReactNode }) {
  const [state, dispatch] = useReducer(
    twilitUiReducer,
    undefined,
    createInitialUiState,
  );
  const stateRef = useRef(state);

  useEffect(() => {
    stateRef.current = state;
  }, [state]);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const searchTimerRef = useRef<number | null>(null);

  const reportError = useCallback((err: unknown) => {
    const formatted = formatIpcError(err);
    if (formatted.includes("AUDIO_UNAVAILABLE")) {
      dispatch({ type: "setAudioAvailable", available: false });
    }
    dispatch({ type: "pushToast", tone: "error", text: formatted });
  }, []);

  const refreshPrimaryLists = useCallback(async () => {
    const current = stateRef.current;
    try {
      const [
        tracks,
        albums,
        artists,
        liked,
        playlists,
        smartPlaylists,
        roots,
        dbHealth,
        providers,
        dspSettings,
        lrclibEnabled,
      ] = await Promise.all([
        twilitIpc.libraryListTracks(LIBRARY_PAGE_LIMIT, 0, current.sort),
        twilitIpc.libraryListAlbums(LIBRARY_PAGE_LIMIT, 0),
        twilitIpc.libraryListArtists(LIBRARY_PAGE_LIMIT, 0),
        twilitIpc.libraryListLiked(LIBRARY_PAGE_LIMIT, 0),
        twilitIpc.playlistList(),
        twilitIpc.smartPlaylistList(),
        twilitIpc.libraryListRoots(),
        twilitIpc.dbHealthCheck(),
        twilitIpc.providersList(),
        twilitIpc.audioGetDspSettings(),
        twilitIpc.lyricsGetLrclibEnabled(),
      ]);

      dispatch({ type: "setTracks", tracks });
      dispatch({ type: "setAlbums", albums });
      dispatch({ type: "setArtists", artists });
      dispatch({ type: "setLikedTracks", tracks: liked });
      dispatch({ type: "setPlaylists", playlists });
      dispatch({ type: "setSmartPlaylists", playlists: smartPlaylists });
      dispatch({ type: "setRoots", roots });
      dispatch({ type: "setProviders", providers });
      dispatch({ type: "setDspSettings", settings: dspSettings });
      dispatch({ type: "setLrclibEnabled", enabled: lrclibEnabled });

      const snap = await twilitIpc.audioSnapshot();
      const queue = await twilitIpc.audioQueue();
      dispatch({ type: "bootstrap", snapshot: snap, queue, dbHealth });

      if (current.nav.kind === "playlist") {
        const pTracks = await twilitIpc.playlistGetTracks(
          current.nav.playlistId,
        );
        dispatch({ type: "setPlaylistTracks", tracks: pTracks });
      } else if (current.nav.kind === "albumDetail") {
        const aTracks = await twilitIpc.libraryGetAlbumTracks(
          current.nav.album.id,
        );
        dispatch({ type: "setAlbumTracks", tracks: aTracks });
      } else if (current.nav.kind === "artistDetail") {
        const arTracks = await twilitIpc.libraryGetArtistTracks(
          current.nav.artist.id,
        );
        dispatch({ type: "setArtistTracks", tracks: arTracks });
      } else if (current.nav.kind === "smartPlaylist") {
        const spTracks = await twilitIpc.smartPlaylistGetTracks(
          current.nav.smartPlaylistId,
        );
        dispatch({ type: "setSmartPlaylistTracks", tracks: spTracks });
      }
    } catch (err: unknown) {
      reportError(err);
    }
  }, [reportError]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;

    async function init() {
      try {
        unlisten = await twilitIpc.subscribeDomainEvents((ev) => {
          if (active) {
            dispatch({ type: "domainEvent", event: ev });
          }
        });
        await refreshPrimaryLists();
      } catch (err: unknown) {
        if (active) {
          reportError(err);
        }
      }
    }

    void init();

    return () => {
      active = false;
      if (unlisten !== null) {
        unlisten();
      }
      if (searchTimerRef.current !== null) {
        window.clearTimeout(searchTimerRef.current);
      }
    };
  }, [refreshPrimaryLists, reportError]);

  useEffect(() => {
    if (!state.initialized) {
      return;
    }
    void refreshPrimaryLists();
  }, [state.libraryRevision, state.sort, refreshPrimaryLists, state.initialized]);

  useEffect(() => {
    const nav = state.nav;
    let cancelled = false;

    async function loadDetail() {
      try {
        if (nav.kind === "albumDetail") {
          const tracks = await twilitIpc.libraryGetAlbumTracks(nav.album.id);
          if (!cancelled) {
            dispatch({ type: "setAlbumTracks", tracks });
          }
        } else if (nav.kind === "artistDetail") {
          const tracks = await twilitIpc.libraryGetArtistTracks(nav.artist.id);
          if (!cancelled) {
            dispatch({ type: "setArtistTracks", tracks });
          }
        } else if (nav.kind === "playlist") {
          const tracks = await twilitIpc.playlistGetTracks(nav.playlistId);
          if (!cancelled) {
            dispatch({ type: "setPlaylistTracks", tracks });
          }
        } else if (nav.kind === "smartPlaylist") {
          const tracks = await twilitIpc.smartPlaylistGetTracks(
            nav.smartPlaylistId,
          );
          if (!cancelled) {
            dispatch({ type: "setSmartPlaylistTracks", tracks });
          }
        } else if (nav.kind === "stats") {
          dispatch({ type: "setStatsLoading", loading: true });
          const overview = await twilitIpc.statsGetOverview(
            stateRef.current.statsWindowDays,
          );
          if (!cancelled) {
            dispatch({ type: "setStats", stats: overview });
          }
        }
      } catch (err: unknown) {
        if (!cancelled) {
          dispatch({ type: "setStatsLoading", loading: false });
          reportError(err);
        }
      }
    }

    void loadDetail();
    return () => {
      cancelled = true;
    };
  }, [
    state.nav,
    state.libraryRevision,
    state.statsWindowDays,
    reportError,
  ]);

  const currentTrackId = state.snapshot.currentTrack?.id ?? null;

  useEffect(() => {
    if (!state.lyricsOpen) {
      return;
    }
    let cancelled = false;

    async function loadLyrics() {
      if (currentTrackId === null) {
        dispatch({ type: "setLyrics", trackId: null, lyrics: null });
        return;
      }
      dispatch({ type: "setLyricsLoading", trackId: currentTrackId });
      try {
        const res = await twilitIpc.lyricsGetForTrack(currentTrackId);
        if (!cancelled) {
          dispatch({ type: "setLyrics", trackId: currentTrackId, lyrics: res });
        }
      } catch (err: unknown) {
        if (!cancelled) {
          dispatch({ type: "setLyrics", trackId: currentTrackId, lyrics: null });
          reportError(err);
        }
      }
    }

    void loadLyrics();
    return () => {
      cancelled = true;
    };
  }, [state.lyricsOpen, currentTrackId, state.lrclibEnabled, reportError]);

  useEffect(() => {
    if (state.toast === null) {
      return;
    }
    const timer = window.setTimeout(() => {
      dispatch({ type: "clearToast" });
    }, 5000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [state.toast]);

  const runSearch = useCallback(
    (rawQuery: string) => {
      const normalized = normalizeSearchQuery(rawQuery);
      if (searchTimerRef.current !== null) {
        window.clearTimeout(searchTimerRef.current);
      }

      if (normalized.length === 0) {
        dispatch({
          type: "setSearchResults",
          query: "",
          tracks: [],
          albums: [],
          artists: [],
        });
        return;
      }

      dispatch({ type: "setSearchLoading", query: normalized });
      dispatch({ type: "setNav", nav: { kind: "search", query: normalized } });

      searchTimerRef.current = window.setTimeout(() => {
        void Promise.all([
          twilitIpc.librarySearch(normalized, SEARCH_LIMIT),
          twilitIpc.librarySearchAlbums(normalized, 36),
          twilitIpc.librarySearchArtists(normalized, 36),
        ])
          .then(([tracks, albums, artists]) => {
            dispatch({
              type: "setSearchResults",
              query: normalized,
              tracks,
              albums,
              artists,
            });
          })
          .catch(reportError);
      }, 90);
    },
    [reportError],
  );

  const actions = useMemo<TwilitActions>(
    () => ({
      setNav(nav) {
        dispatch({ type: "setNav", nav });
      },
      setSort(sort) {
        dispatch({ type: "setSort", sort });
      },
      toggleQueue(openFlag) {
        dispatch({
          type: "toggleQueue",
          ...(openFlag !== undefined ? { open: openFlag } : {}),
        });
      },
      toggleDspModal(openFlag) {
        dispatch({
          type: "toggleDspModal",
          ...(openFlag !== undefined ? { open: openFlag } : {}),
        });
      },
      toggleLyrics(openFlag) {
        dispatch({
          type: "toggleLyrics",
          ...(openFlag !== undefined ? { open: openFlag } : {}),
        });
      },
      toggleSmartBuilder(openFlag) {
        dispatch({
          type: "toggleSmartBuilder",
          ...(openFlag !== undefined ? { open: openFlag } : {}),
        });
      },
      dismissToast() {
        dispatch({ type: "clearToast" });
      },
      async playTracks(trackIds, startIndex) {
        if (trackIds.length === 0) {
          return;
        }
        try {
          await twilitIpc.libraryPlayTrackIds(trackIds, startIndex);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async playShuffled(trackIds) {
        if (trackIds.length === 0) {
          return;
        }
        try {
          await twilitIpc.audioSetShuffle(true);
          const snap = await twilitIpc.audioSnapshot();
          dispatch({ type: "setSnapshot", snapshot: snap });
          const randomStart = Math.floor(Math.random() * trackIds.length);
          await twilitIpc.libraryPlayTrackIds(trackIds, randomStart);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async enqueueTracks(trackIds, playNext) {
        if (trackIds.length === 0) {
          return;
        }
        try {
          await twilitIpc.libraryEnqueueTracks(trackIds, playNext);
          dispatch({
            type: "pushToast",
            tone: "info",
            text: playNext ? "Added to Play Next" : "Added to Queue",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async playOnlineTracks(tracks, startIndex) {
        if (tracks.length === 0) {
          return;
        }
        try {
          await twilitIpc.onlinePlayTracks(tracks, startIndex);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async playOnlineShuffled(tracks) {
        if (tracks.length === 0) {
          return;
        }
        try {
          await twilitIpc.audioSetShuffle(true);
          const snap = await twilitIpc.audioSnapshot();
          dispatch({ type: "setSnapshot", snapshot: snap });
          const randomStart = Math.floor(Math.random() * tracks.length);
          await twilitIpc.onlinePlayTracks(tracks, randomStart);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async enqueueOnlineTracks(tracks, playNext) {
        if (tracks.length === 0) {
          return;
        }
        try {
          await twilitIpc.onlineEnqueueTracks(tracks, playNext);
          dispatch({
            type: "pushToast",
            tone: "info",
            text: playNext ? "Added to Play Next" : "Added to Queue",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async togglePlayPause() {
        try {
          await twilitIpc.audioTogglePlayPause();
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async nextTrack() {
        try {
          await twilitIpc.audioNext();
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async previousTrack() {
        try {
          await twilitIpc.audioPrevious();
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async seekMs(positionMs) {
        try {
          await twilitIpc.audioSeek(positionMs);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async jumpToQueueItem(index) {
        try {
          await twilitIpc.audioJumpTo(index);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async removeQueueItem(index) {
        try {
          await twilitIpc.audioRemoveQueueItem(index);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async clearQueue() {
        try {
          await twilitIpc.audioClearQueue();
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async setVolume(volume) {
        try {
          await twilitIpc.audioSetVolume(volume);
          const snap = await twilitIpc.audioSnapshot();
          dispatch({ type: "setSnapshot", snapshot: snap });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async toggleMute() {
        try {
          const next = !stateRef.current.snapshot.muted;
          await twilitIpc.audioSetMute(next);
          const snap = await twilitIpc.audioSnapshot();
          dispatch({ type: "setSnapshot", snapshot: snap });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async cycleRepeat() {
        try {
          const next = nextRepeatMode(stateRef.current.snapshot.repeatMode);
          await twilitIpc.audioSetRepeat(next);
          const snap = await twilitIpc.audioSnapshot();
          dispatch({ type: "setSnapshot", snapshot: snap });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async toggleShuffle() {
        try {
          const next = !stateRef.current.snapshot.shuffle;
          await twilitIpc.audioSetShuffle(next);
          const snap = await twilitIpc.audioSnapshot();
          dispatch({ type: "setSnapshot", snapshot: snap });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async toggleLiked(trackId, currentlyLiked) {
        try {
          await twilitIpc.librarySetLiked(trackId, !currentlyLiked);
          dispatch({ type: "bumpLibraryRevision" });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async openTrackAlbum(trackId) {
        try {
          const album = await twilitIpc.libraryGetTrackAlbum(trackId);
          if (album !== null) {
            dispatch({ type: "setNav", nav: { kind: "albumDetail", album } });
          }
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async openTrackArtist(trackId) {
        try {
          const artist = await twilitIpc.libraryGetTrackArtist(trackId);
          if (artist !== null) {
            dispatch({
              type: "setNav",
              nav: { kind: "artistDetail", artist },
            });
          }
        } catch (err: unknown) {
          reportError(err);
        }
      },
      openAlbum(album) {
        dispatch({ type: "setNav", nav: { kind: "albumDetail", album } });
      },
      openArtist(artist) {
        dispatch({ type: "setNav", nav: { kind: "artistDetail", artist } });
      },
      async createPlaylist(name) {
        const clean = name.trim();
        if (clean.length === 0) {
          return null;
        }
        try {
          const created = await twilitIpc.playlistCreate(clean);
          dispatch({ type: "bumpLibraryRevision" });
          dispatch({
            type: "setNav",
            nav: { kind: "playlist", playlistId: created.id },
          });
          return created.id;
        } catch (err: unknown) {
          reportError(err);
          return null;
        }
      },
      async renamePlaylist(playlistId, name) {
        try {
          await twilitIpc.playlistRename(playlistId, name);
          dispatch({ type: "bumpLibraryRevision" });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async deletePlaylist(playlistId) {
        try {
          await twilitIpc.playlistDelete(playlistId);
          if (
            stateRef.current.nav.kind === "playlist" &&
            stateRef.current.nav.playlistId === playlistId
          ) {
            dispatch({ type: "setNav", nav: { kind: "songs" } });
          }
          dispatch({ type: "bumpLibraryRevision" });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async addTrackToPlaylist(playlistId, trackId) {
        try {
          await twilitIpc.playlistAddTrack(playlistId, trackId);
          dispatch({ type: "bumpLibraryRevision" });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: "Added track to playlist",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async removeTrackFromPlaylist(playlistId, position) {
        try {
          await twilitIpc.playlistRemoveTrack(playlistId, position);
          dispatch({ type: "bumpLibraryRevision" });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async reorderPlaylistTrack(playlistId, fromIndex, toIndex) {
        try {
          await twilitIpc.playlistReorderTrack(playlistId, fromIndex, toIndex);
          dispatch({ type: "bumpLibraryRevision" });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async pickAndAddMusicFolder() {
        try {
          const selected = await open({
            directory: true,
            multiple: false,
            title: "Select Music Folder",
          });
          if (typeof selected !== "string" || selected.trim().length === 0) {
            return;
          }
          await twilitIpc.libraryAddRoot(selected);
          dispatch({ type: "scanStarted" });
          const summary = await twilitIpc.libraryScanAll();
          dispatch({ type: "scanCompleted", summary });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async removeMusicFolder(path) {
        try {
          await twilitIpc.libraryRemoveRoot(path);
          dispatch({ type: "bumpLibraryRevision" });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async rescanLibrary() {
        try {
          dispatch({ type: "scanStarted" });
          const summary = await twilitIpc.libraryScanAll();
          dispatch({ type: "scanCompleted", summary });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      runSearch,
      async setAudiusEnabled(enabled) {
        try {
          const updated = await twilitIpc.providerSetAudiusEnabled(enabled);
          dispatch({ type: "upsertProvider", provider: updated });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: enabled
              ? "Audius streaming enabled"
              : "Audius streaming disabled",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async configureSubsonic(config) {
        try {
          const updated = await twilitIpc.providerConfigureSubsonic(config);
          dispatch({ type: "upsertProvider", provider: updated });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: "OpenSubsonic server saved (password stored in OS keyring)",
          });
          return true;
        } catch (err: unknown) {
          reportError(err);
          return false;
        }
      },
      async disableSubsonic() {
        try {
          const updated = await twilitIpc.providerDisableSubsonic();
          dispatch({ type: "upsertProvider", provider: updated });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: "OpenSubsonic disabled and password removed from OS keyring",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async testProviderConnection(providerId) {
        try {
          const updated = await twilitIpc.providerTestConnection(providerId);
          dispatch({ type: "upsertProvider", provider: updated });
          dispatch({
            type: "pushToast",
            tone: updated.connected ? "info" : "error",
            text: updated.connected
              ? `${updated.displayName} connection verified`
              : `${updated.displayName}: ${updated.lastError ?? "connection failed"}`,
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      selectOnlineProvider(providerId) {
        dispatch({ type: "setOnlineProviderId", providerId });
      },
      async browseOnline(providerId) {
        dispatch({ type: "setOnlineLoading", loading: true });
        try {
          const tracks = await twilitIpc.onlineBrowse(providerId, 50);
          dispatch({ type: "setOnlineTracks", tracks, query: "" });
        } catch (err: unknown) {
          dispatch({ type: "setOnlineLoading", loading: false });
          reportError(err);
        }
      },
      async searchOnline(providerId, query) {
        const clean = query.trim();
        if (clean.length === 0) {
          return;
        }
        dispatch({ type: "setOnlineLoading", loading: true });
        try {
          const tracks = await twilitIpc.onlineSearch(providerId, clean, 50);
          dispatch({ type: "setOnlineTracks", tracks, query: clean });
        } catch (err: unknown) {
          dispatch({ type: "setOnlineLoading", loading: false });
          reportError(err);
        }
      },
      async updateDspSettings(settings) {
        dispatch({ type: "setDspSettings", settings });
        try {
          const saved = await twilitIpc.audioUpdateDspSettings(settings);
          dispatch({ type: "setDspSettings", settings: saved });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async setLrclibEnabled(enabled) {
        try {
          const saved = await twilitIpc.lyricsSetLrclibEnabled(enabled);
          dispatch({ type: "setLrclibEnabled", enabled: saved });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: saved
              ? "Online LRCLIB lyrics lookup enabled (cached locally)"
              : "Online LRCLIB lyrics lookup disabled (100% offline)",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async refreshTrackLyrics(trackId) {
        dispatch({ type: "setLyricsLoading", trackId });
        try {
          const res = await twilitIpc.lyricsGetForTrack(trackId);
          dispatch({ type: "setLyrics", trackId, lyrics: res });
        } catch (err: unknown) {
          dispatch({ type: "setLyrics", trackId, lyrics: null });
          reportError(err);
        }
      },
      setStatsWindowDays(windowDays) {
        dispatch({ type: "setStatsWindowDays", windowDays });
      },
      async refreshStats(windowDays) {
        dispatch({ type: "setStatsLoading", loading: true });
        try {
          const overview = await twilitIpc.statsGetOverview(windowDays);
          dispatch({ type: "setStats", stats: overview });
        } catch (err: unknown) {
          dispatch({ type: "setStatsLoading", loading: false });
          reportError(err);
        }
      },
      async createSmartPlaylist(name, spec) {
        const clean = name.trim();
        if (clean.length === 0) {
          return null;
        }
        try {
          const created = await twilitIpc.smartPlaylistCreate(clean, spec);
          dispatch({ type: "bumpLibraryRevision" });
          dispatch({ type: "toggleSmartBuilder", open: false });
          dispatch({
            type: "setNav",
            nav: { kind: "smartPlaylist", smartPlaylistId: created.id },
          });
          return created.id;
        } catch (err: unknown) {
          reportError(err);
          return null;
        }
      },
      async deleteSmartPlaylist(id) {
        try {
          await twilitIpc.smartPlaylistDelete(id);
          if (
            stateRef.current.nav.kind === "smartPlaylist" &&
            stateRef.current.nav.smartPlaylistId === id
          ) {
            dispatch({ type: "setNav", nav: { kind: "songs" } });
          }
          dispatch({ type: "bumpLibraryRevision" });
        } catch (err: unknown) {
          reportError(err);
        }
      },
    }),
    [reportError, runSearch],
  );

  const value = useMemo<TwilitContextValue>(
    () => ({ state, actions, searchInputRef }),
    [state, actions],
  );

  return (
    <TwilitContext.Provider value={value}>{children}</TwilitContext.Provider>
  );
}
