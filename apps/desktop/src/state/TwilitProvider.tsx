import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  type ReactNode,
} from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { PlaybackState, Playlist, ScanSummary } from "../bindings";
import { clearNegativeArtworkCache } from "../lib/artwork";
import {
  formatIpcError,
  nextRepeatMode,
  normalizeSearchQuery,
} from "../lib/format";
import { twilitIpc } from "../lib/ipc";
import { extractUniquePlaylistArtworkHashes } from "../lib/ux";
import {
  TwilitContext,
  type TwilitActions,
  type TwilitContextValue,
} from "./context";
import { createInitialUiState, twilitUiReducer } from "./reducer";

const LIBRARY_CHUNK_SIZE = 2_000;
const INITIAL_SEARCH_LIMIT = 200;
const VOLUME_THROTTLE_MS = 45;
const TOAST_TTL_MS = 4_500;

function formatScanSummaryToast(summary: ScanSummary): string {
  const parts: string[] = [];
  if (summary.added > 0) parts.push(`+${summary.added.toLocaleString()} added`);
  if (summary.updated > 0)
    parts.push(`${summary.updated.toLocaleString()} updated`);
  if (summary.removed > 0)
    parts.push(`${summary.removed.toLocaleString()} removed`);
  if (parts.length === 0) {
    return `Scan complete: ${summary.scannedFiles.toLocaleString()} files up to date`;
  }
  return `Scan complete (${String(summary.durationMs)} ms): ${parts.join(", ")}`;
}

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
  const primaryFetchEpochRef = useRef(0);
  const sortFetchEpochRef = useRef(0);
  const prevLibraryRevisionRef = useRef(0);
  const prevSortRef = useRef(state.sort);

  const posTrackerRef = useRef<{
    posMs: number;
    durMs: number;
    playbackState: PlaybackState;
    trackId: string | null;
    updatedAtPerfMs: number;
  }>({
    posMs: 0,
    durMs: 0,
    playbackState: "stopped",
    trackId: null,
    updatedAtPerfMs: 0,
  });

  const pendingSeekRef = useRef<{
    targetMs: number;
    expiresAtMs: number;
  } | null>(null);

  const volumePendingRef = useRef<{
    volume: number;
    unmute: boolean;
    timer: number | null;
  }>({
    volume: 1.0,
    unmute: false,
    timer: null,
  });
  const volumeChainRef = useRef<Promise<void>>(Promise.resolve());
  const dspPendingRef = useRef<{
    settings: TwilitContextValue["state"]["dspSettings"] | null;
    timer: number | null;
  }>({ settings: null, timer: null });
  const dspChainRef = useRef<Promise<void>>(Promise.resolve());
  const toastTimersRef = useRef<Map<number, number>>(new Map());

  const reportError = useCallback((err: unknown) => {
    const formatted = formatIpcError(err);
    if (formatted.includes("AUDIO_UNAVAILABLE")) {
      dispatch({ type: "setAudioAvailable", available: false });
    }
    dispatch({ type: "pushToast", tone: "error", text: formatted });
  }, []);

  const drainPaginated = useCallback(
    async <T,>(
      pageSize: number,
      initialOffset: number,
      fetchPage: (limit: number, offset: number) => Promise<T[]>,
      onPage: (items: T[]) => void,
      isStillCurrent: () => boolean,
    ) => {
      let offset = initialOffset;
      while (isStillCurrent()) {
        const chunk = await fetchPage(pageSize, offset);
        if (!isStillCurrent() || chunk.length === 0) {
          break;
        }
        onPage(chunk);
        if (chunk.length < pageSize) {
          break;
        }
        offset += chunk.length;
      }
    },
    [],
  );

  const refreshPrimaryLists = useCallback(async () => {
    const myEpoch = ++primaryFetchEpochRef.current;
    const sortEpoch = ++sortFetchEpochRef.current;
    const isCurrent = () =>
      primaryFetchEpochRef.current === myEpoch &&
      sortFetchEpochRef.current === sortEpoch;
    const isPrimaryCurrent = () => primaryFetchEpochRef.current === myEpoch;
    const current = stateRef.current;
    const activeSort = current.sort;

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
        snap,
        queue,
        signalPath,
        autoplayRadio,
        minimizeToTray,
      ] = await Promise.all([
        twilitIpc.libraryListTracks(LIBRARY_CHUNK_SIZE, 0, activeSort),
        twilitIpc.libraryListAlbums(LIBRARY_CHUNK_SIZE, 0),
        twilitIpc.libraryListArtists(LIBRARY_CHUNK_SIZE, 0),
        twilitIpc.libraryListLiked(LIBRARY_CHUNK_SIZE, 0),
        twilitIpc.playlistList(),
        twilitIpc.smartPlaylistList(),
        twilitIpc.libraryListRoots(),
        twilitIpc.dbHealthCheck(),
        twilitIpc.providersList(),
        twilitIpc.audioGetDspSettings(),
        twilitIpc.lyricsGetLrclibEnabled(),
        twilitIpc.audioSnapshot(),
        twilitIpc.audioQueue(),
        twilitIpc.audioSignalPath(),
        twilitIpc.libraryGetAutoplayRadio(),
        twilitIpc.systemGetMinimizeToTray(),
      ]);

      if (!isPrimaryCurrent()) {
        return;
      }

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
      dispatch({ type: "setSignalPath", signalPath });
      dispatch({ type: "setAutoplayRadio", enabled: autoplayRadio });
      dispatch({ type: "setMinimizeToTray", enabled: minimizeToTray });
      dispatch({ type: "bootstrap", snapshot: snap, queue, dbHealth });

      void loadPlaylistCoverMap(playlists).then((covers) => {
        if (isPrimaryCurrent()) {
          dispatch({ type: "setPlaylistCovers", covers });
        }
      });

      posTrackerRef.current = {
        posMs: snap.positionMs,
        durMs: snap.durationMs,
        playbackState: snap.state,
        trackId: snap.currentTrack?.id ?? null,
        updatedAtPerfMs: performance.now(),
      };

      const needsTailTracks = tracks.length === LIBRARY_CHUNK_SIZE;
      const needsTailAlbums = albums.length === LIBRARY_CHUNK_SIZE;
      const needsTailArtists = artists.length === LIBRARY_CHUNK_SIZE;
      const needsTailLiked = liked.length === LIBRARY_CHUNK_SIZE;

      if (
        needsTailTracks ||
        needsTailAlbums ||
        needsTailArtists ||
        needsTailLiked
      ) {
        dispatch({ type: "setLibraryLoadingMore", loading: true });
        await Promise.all([
          needsTailTracks
            ? drainPaginated(
                LIBRARY_CHUNK_SIZE,
                tracks.length,
                (lim, off) => twilitIpc.libraryListTracks(lim, off, activeSort),
                (page) => {
                  dispatch({ type: "appendTracks", tracks: page });
                },
                isCurrent,
              )
            : Promise.resolve(),
          needsTailAlbums
            ? drainPaginated(
                LIBRARY_CHUNK_SIZE,
                albums.length,
                (lim, off) => twilitIpc.libraryListAlbums(lim, off),
                (page) => {
                  dispatch({ type: "appendAlbums", albums: page });
                },
                isPrimaryCurrent,
              )
            : Promise.resolve(),
          needsTailArtists
            ? drainPaginated(
                LIBRARY_CHUNK_SIZE,
                artists.length,
                (lim, off) => twilitIpc.libraryListArtists(lim, off),
                (page) => {
                  dispatch({ type: "appendArtists", artists: page });
                },
                isPrimaryCurrent,
              )
            : Promise.resolve(),
          needsTailLiked
            ? drainPaginated(
                LIBRARY_CHUNK_SIZE,
                liked.length,
                (lim, off) => twilitIpc.libraryListLiked(lim, off),
                (page) => {
                  dispatch({ type: "appendLikedTracks", tracks: page });
                },
                isPrimaryCurrent,
              )
            : Promise.resolve(),
        ]);
        if (isPrimaryCurrent()) {
          dispatch({ type: "setLibraryLoadingMore", loading: false });
        }
      }
    } catch (err: unknown) {
      dispatch({ type: "setLibraryLoadingMore", loading: false });
      reportError(err);
    }
  }, [drainPaginated, reportError]);

  const refreshSortedTracks = useCallback(
    async (sort: TwilitUiStateSort) => {
      const sortEpoch = ++sortFetchEpochRef.current;
      const isStillCurrent = () => sortFetchEpochRef.current === sortEpoch;

      try {
        const firstPage = await twilitIpc.libraryListTracks(
          LIBRARY_CHUNK_SIZE,
          0,
          sort,
        );
        if (!isStillCurrent()) {
          return;
        }
        dispatch({ type: "setTracks", tracks: firstPage });
        if (firstPage.length === LIBRARY_CHUNK_SIZE) {
          dispatch({ type: "setLibraryLoadingMore", loading: true });
          await drainPaginated(
            LIBRARY_CHUNK_SIZE,
            firstPage.length,
            (lim, off) => twilitIpc.libraryListTracks(lim, off, sort),
            (page) => {
              dispatch({ type: "appendTracks", tracks: page });
            },
            isStillCurrent,
          );
          if (isStillCurrent()) {
            dispatch({ type: "setLibraryLoadingMore", loading: false });
          }
        }
      } catch (err: unknown) {
        dispatch({ type: "setLibraryLoadingMore", loading: false });
        reportError(err);
      }
    },
    [drainPaginated, reportError],
  );

  const refreshPlaylistsOnly = useCallback(async () => {
    try {
      const playlists = await twilitIpc.playlistList();
      dispatch({ type: "setPlaylists", playlists });
      const covers = await loadPlaylistCoverMap(playlists);
      dispatch({ type: "setPlaylistCovers", covers });
      const currentNav = stateRef.current.nav;
      if (currentNav.kind === "playlist") {
        const pTracks = await twilitIpc.playlistGetTracks(
          currentNav.playlistId,
        );
        dispatch({ type: "setPlaylistTracks", tracks: pTracks });
      }
    } catch (err: unknown) {
      reportError(err);
    }
  }, [reportError]);

  const refreshSmartPlaylistsOnly = useCallback(async () => {
    try {
      const smartPlaylists = await twilitIpc.smartPlaylistList();
      dispatch({ type: "setSmartPlaylists", playlists: smartPlaylists });
      const currentNav = stateRef.current.nav;
      if (currentNav.kind === "smartPlaylist") {
        const spTracks = await twilitIpc.smartPlaylistGetTracks(
          currentNav.smartPlaylistId,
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
    const toastTimers = toastTimersRef.current;
    const volumePending = volumePendingRef.current;
    const dspPending = dspPendingRef.current;

    async function init() {
      try {
        unlisten = await twilitIpc.subscribeDomainEvents((ev) => {
          if (!active) {
            return;
          }
          if (ev.type === "libraryUpdated") {
            clearNegativeArtworkCache();
          } else if (ev.type === "playbackPosition") {
            const pending = pendingSeekRef.current;
            if (pending !== null && Date.now() < pending.expiresAtMs) {
              if (Math.abs(ev.payload.positionMs - pending.targetMs) <= 1_500) {
                pendingSeekRef.current = null;
              } else {
                return;
              }
            } else {
              pendingSeekRef.current = null;
            }
            posTrackerRef.current = {
              ...posTrackerRef.current,
              posMs: ev.payload.positionMs,
              durMs: ev.payload.durationMs,
              updatedAtPerfMs: performance.now(),
            };
          } else if (ev.type === "playbackStateChanged") {
            posTrackerRef.current = {
              ...posTrackerRef.current,
              playbackState: ev.payload.state,
              updatedAtPerfMs: performance.now(),
            };
          } else if (ev.type === "trackChanged") {
            const nextId = ev.payload.track?.id ?? null;
            const sameTrack =
              nextId !== null && nextId === posTrackerRef.current.trackId;
            if (!sameTrack) {
              pendingSeekRef.current = null;
              posTrackerRef.current = {
                ...posTrackerRef.current,
                posMs: 0,
                durMs: ev.payload.track?.durationMs ?? 0,
                trackId: nextId,
                updatedAtPerfMs: performance.now(),
              };
            }
          }
          dispatch({ type: "domainEvent", event: ev });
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
      if (volumePending.timer !== null) {
        window.clearTimeout(volumePending.timer);
      }
      if (dspPending.timer !== null) {
        window.clearTimeout(dspPending.timer);
      }
      for (const timer of toastTimers.values()) {
        window.clearTimeout(timer);
      }
      toastTimers.clear();
    };
  }, [refreshPrimaryLists, reportError]);

  useEffect(() => {
    if (!state.initialized) {
      return;
    }
    if (prevLibraryRevisionRef.current === state.libraryRevision) {
      return;
    }
    prevLibraryRevisionRef.current = state.libraryRevision;
    void refreshPrimaryLists();
  }, [state.libraryRevision, refreshPrimaryLists, state.initialized]);

  useEffect(() => {
    if (!state.initialized) {
      return;
    }
    if (prevSortRef.current === state.sort) {
      return;
    }
    prevSortRef.current = state.sort;
    void refreshSortedTracks(state.sort);
  }, [state.sort, refreshSortedTracks, state.initialized]);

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
          dispatch({ type: "setDetailLoading", loading: false });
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
    if (!state.initialized) {
      return;
    }
    let cancelled = false;
    void twilitIpc
      .audioSignalPath()
      .then((signal) => {
        if (!cancelled) {
          dispatch({ type: "setSignalPath", signalPath: signal });
        }
      })
      .catch(() => {
        // Degraded or transient audio error handled elsewhere.
      });
    return () => {
      cancelled = true;
    };
  }, [
    state.initialized,
    currentTrackId,
    state.snapshot.state,
    state.dspSettings,
  ]);

  const shouldLoadLyrics = state.lyricsOpen || state.theatreOpen;

  useEffect(() => {
    if (!shouldLoadLyrics) {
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
  }, [shouldLoadLyrics, currentTrackId, state.lrclibEnabled, reportError]);

  useEffect(() => {
    const activeIds = new Set(state.toasts.map((t) => t.id));
    for (const [id, timer] of toastTimersRef.current.entries()) {
      if (!activeIds.has(id)) {
        window.clearTimeout(timer);
        toastTimersRef.current.delete(id);
      }
    }
    for (const item of state.toasts) {
      if (!toastTimersRef.current.has(item.id)) {
        const timer = window.setTimeout(() => {
          toastTimersRef.current.delete(item.id);
          dispatch({ type: "dismissToast", id: item.id });
        }, TOAST_TTL_MS);
        toastTimersRef.current.set(item.id, timer);
      }
    }
  }, [state.toasts]);

  const runSearch = useCallback(
    (rawQuery: string, limitOverride?: number) => {
      dispatch({ type: "setSearchQuery", query: rawQuery });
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
          searchLimit: INITIAL_SEARCH_LIMIT,
        });
        if (stateRef.current.nav.kind === "search") {
          dispatch({ type: "setNav", nav: { kind: "songs" } });
        }
        return;
      }

      const limit = limitOverride ?? INITIAL_SEARCH_LIMIT;
      dispatch({ type: "setSearchLoading", query: normalized, limit });
      dispatch({ type: "setNav", nav: { kind: "search", query: normalized } });

      searchTimerRef.current = window.setTimeout(() => {
        void Promise.all([
          twilitIpc.librarySearch(normalized, limit),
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
              searchLimit: limit,
            });
          })
          .catch(reportError);
      }, 90);
    },
    [reportError],
  );

  const flushVolumeIpc = useCallback(() => {
    const pending = volumePendingRef.current;
    if (pending.timer !== null) {
      window.clearTimeout(pending.timer);
      pending.timer = null;
    }
    const targetVol = pending.volume;
    const unmute = pending.unmute;
    pending.unmute = false;

    volumeChainRef.current = volumeChainRef.current
      .then(async () => {
        if (unmute) {
          await twilitIpc.audioSetMute(false);
        }
        await twilitIpc.audioSetVolume(targetVol);
      })
      .catch(async (err: unknown) => {
        reportError(err);
        try {
          const snap = await twilitIpc.audioSnapshot();
          dispatch({ type: "setSnapshot", snapshot: snap });
        } catch {
          // Already reported above.
        }
      });
  }, [reportError]);

  const actions = useMemo<TwilitActions>(
    () => ({
      toggleSidebar(collapsed) {
        dispatch({
          type: "toggleSidebar",
          ...(collapsed !== undefined ? { collapsed } : {}),
        });
      },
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
      setContextPanel(tab, toggle) {
        dispatch({
          type: "setContextPanel",
          tab,
          ...(toggle !== undefined ? { toggle } : {}),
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
      toggleSignalPathPopover(openFlag) {
        dispatch({
          type: "toggleSignalPathPopover",
          ...(openFlag !== undefined ? { open: openFlag } : {}),
        });
      },
      openTrackInspector(track) {
        dispatch({ type: "openTrackInspector", track });
      },
      toggleTheatre(openFlag) {
        dispatch({
          type: "toggleTheatre",
          ...(openFlag !== undefined ? { open: openFlag } : {}),
        });
      },
      toggleCompactMode(compact) {
        dispatch({
          type: "toggleCompactMode",
          ...(compact !== undefined ? { compact } : {}),
        });
      },
      toggleSmartBuilder(openFlag) {
        dispatch({
          type: "toggleSmartBuilder",
          ...(openFlag !== undefined ? { open: openFlag } : {}),
        });
      },
      dismissToast(id) {
        dispatch({ type: "dismissToast", ...(id !== undefined ? { id } : {}) });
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
          dispatch({ type: "setOptimisticControls", shuffle: true });
          await twilitIpc.audioSetShuffle(true);
          const randomStart = Math.floor(Math.random() * trackIds.length);
          await twilitIpc.libraryPlayTrackIds(trackIds, randomStart);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async playAlbum(albumId) {
        try {
          const tracks = await twilitIpc.libraryGetAlbumTracks(albumId);
          if (tracks.length > 0) {
            await twilitIpc.libraryPlayTrackIds(
              tracks.map((t) => t.id),
              0,
            );
          }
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
          dispatch({ type: "setOptimisticControls", shuffle: true });
          await twilitIpc.audioSetShuffle(true);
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
        const dur = stateRef.current.snapshot.durationMs;
        const clamped =
          dur > 0
            ? Math.min(dur, Math.max(0, Math.round(positionMs)))
            : Math.max(0, Math.round(positionMs));
        pendingSeekRef.current = {
          targetMs: clamped,
          expiresAtMs: Date.now() + 750,
        };
        posTrackerRef.current = {
          ...posTrackerRef.current,
          posMs: clamped,
          updatedAtPerfMs: performance.now(),
        };
        dispatch({ type: "setOptimisticSeek", positionMs: clamped });
        try {
          await twilitIpc.audioSeek(clamped);
        } catch (err: unknown) {
          pendingSeekRef.current = null;
          reportError(err);
        }
      },
      async seekRelative(deltaMs) {
        const tracker = posTrackerRef.current;
        const basePos =
          tracker.playbackState === "playing"
            ? tracker.posMs + Math.max(0, performance.now() - tracker.updatedAtPerfMs)
            : tracker.posMs;
        const target =
          tracker.durMs > 0
            ? Math.min(tracker.durMs, Math.max(0, basePos + deltaMs))
            : Math.max(0, basePos + deltaMs);
        const clamped = Math.round(target);
        pendingSeekRef.current = {
          targetMs: clamped,
          expiresAtMs: Date.now() + 750,
        };
        posTrackerRef.current = {
          ...posTrackerRef.current,
          posMs: clamped,
          updatedAtPerfMs: performance.now(),
        };
        dispatch({ type: "setOptimisticSeek", positionMs: clamped });
        try {
          await twilitIpc.audioSeek(clamped);
        } catch (err: unknown) {
          pendingSeekRef.current = null;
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
      async moveQueueItem(fromIndex, toIndex) {
        if (fromIndex === toIndex) {
          return;
        }
        try {
          await twilitIpc.audioMoveQueueItem(fromIndex, toIndex);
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
      async setAutoplayRadio(enabled) {
        try {
          const saved = await twilitIpc.librarySetAutoplayRadio(enabled);
          dispatch({ type: "setAutoplayRadio", enabled: saved });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: saved
              ? "Autoplay Radio enabled — queue continues with similar local tracks"
              : "Autoplay Radio paused",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async startTrackRadio(seedTrackId, limit = 25) {
        try {
          const radioTracks = await twilitIpc.libraryStartTrackRadio(
            seedTrackId,
            limit,
          );
          dispatch({
            type: "pushToast",
            tone: "info",
            text:
              radioTracks.length > 0
                ? `Started Local Radio with ${String(radioTracks.length)} curated tracks`
                : "Playing track (no additional local tracks available for radio)",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async exportPlaylistM3u8(playlistId, playlistName) {
        try {
          const sanitized = playlistName
            .replace(/[\\/:*?"<>|]/g, "_")
            .trim() || "playlist";
          const destPath = await save({
            title: "Export Playlist (.m3u8)",
            defaultPath: `${sanitized}.m3u8`,
            filters: [{ name: "M3U8 Playlist", extensions: ["m3u8", "m3u"] }],
          });
          if (typeof destPath !== "string" || destPath.trim().length === 0) {
            return;
          }
          const exported = await twilitIpc.playlistExportM3u8(
            playlistId,
            destPath,
          );
          dispatch({
            type: "pushToast",
            tone: "info",
            text: `Exported ${String(exported)} tracks to M3U8 playlist`,
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async importPlaylistM3u8() {
        try {
          const srcPath = await open({
            directory: false,
            multiple: false,
            title: "Import M3U / M3U8 Playlist",
            filters: [{ name: "M3U Playlists", extensions: ["m3u8", "m3u"] }],
          });
          if (typeof srcPath !== "string" || srcPath.trim().length === 0) {
            return;
          }
          const result = await twilitIpc.playlistImportM3u8(srcPath);
          await refreshPlaylistsOnly();
          dispatch({
            type: "setNav",
            nav: { kind: "playlist", playlistId: result.playlist.id },
          });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: `Imported "${result.playlist.name}" (${String(result.matchedTracks)} tracks matched${result.skippedEntries > 0 ? `, ${String(result.skippedEntries)} skipped` : ""})`,
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async revealInFileManager(path) {
        try {
          await twilitIpc.systemRevealInFileManager(path);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async setMinimizeToTray(enabled) {
        try {
          const saved = await twilitIpc.systemSetMinimizeToTray(enabled);
          dispatch({ type: "setMinimizeToTray", enabled: saved });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: saved
              ? "Closing window will minimize Twilit Music to tray"
              : "Closing window will quit Twilit Music",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async addTracksToPlaylist(playlistId, trackIds) {
        if (trackIds.length === 0) {
          return;
        }
        try {
          for (const tid of trackIds) {
            await twilitIpc.playlistAddTrack(playlistId, tid);
          }
          await refreshPlaylistsOnly();
          dispatch({
            type: "pushToast",
            tone: "info",
            text: `Added ${String(trackIds.length)} ${trackIds.length === 1 ? "track" : "tracks"} to playlist`,
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async setTracksLiked(trackIds, liked) {
        if (trackIds.length === 0) {
          return;
        }
        try {
          for (const tid of trackIds) {
            await twilitIpc.librarySetLiked(tid, liked);
            dispatch({ type: "trackLikedUpdated", trackId: tid, liked });
          }
          if (stateRef.current.smartPlaylists.length > 0) {
            void refreshSmartPlaylistsOnly();
          }
          dispatch({
            type: "pushToast",
            tone: "info",
            text: liked
              ? `Liked ${String(trackIds.length)} tracks`
              : `Removed ${String(trackIds.length)} tracks from Liked`,
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async setVolume(volume, options) {
        const clamped = Math.min(1.5, Math.max(0, volume));
        const shouldUnmute = Boolean(
          options?.unmuteIfNeeded &&
            (stateRef.current.snapshot.muted || volumePendingRef.current.unmute) &&
            clamped > 0,
        );
        dispatch({
          type: "setOptimisticControls",
          volume: clamped,
          ...(shouldUnmute ? { muted: false } : {}),
        });
        volumePendingRef.current.volume = clamped;
        if (shouldUnmute) {
          volumePendingRef.current.unmute = true;
        }
        if (options?.immediate === true) {
          flushVolumeIpc();
        } else if (volumePendingRef.current.timer === null) {
          volumePendingRef.current.timer = window.setTimeout(
            flushVolumeIpc,
            VOLUME_THROTTLE_MS,
          );
        }
        await volumeChainRef.current;
      },
      async toggleMute() {
        try {
          const next = !stateRef.current.snapshot.muted;
          dispatch({ type: "setOptimisticControls", muted: next });
          await twilitIpc.audioSetMute(next);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async cycleRepeat() {
        try {
          const next = nextRepeatMode(stateRef.current.snapshot.repeatMode);
          dispatch({ type: "setOptimisticControls", repeatMode: next });
          await twilitIpc.audioSetRepeat(next);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async toggleShuffle() {
        try {
          const next = !stateRef.current.snapshot.shuffle;
          dispatch({ type: "setOptimisticControls", shuffle: next });
          await twilitIpc.audioSetShuffle(next);
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async toggleLiked(trackId, currentlyLiked) {
        const nextLiked = !currentlyLiked;
        try {
          await twilitIpc.librarySetLiked(trackId, nextLiked);
          dispatch({ type: "trackLikedUpdated", trackId, liked: nextLiked });
          if (stateRef.current.smartPlaylists.length > 0) {
            void refreshSmartPlaylistsOnly();
          }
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
          await refreshPlaylistsOnly();
          dispatch({
            type: "setNav",
            nav: { kind: "playlist", playlistId: created.id },
          });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: `Created playlist "${created.name}"`,
          });
          return created.id;
        } catch (err: unknown) {
          reportError(err);
          return null;
        }
      },
      async renamePlaylist(playlistId, name) {
        try {
          const renamed = await twilitIpc.playlistRename(playlistId, name);
          await refreshPlaylistsOnly();
          dispatch({
            type: "pushToast",
            tone: "info",
            text: `Renamed playlist to "${renamed.name}"`,
          });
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
          await refreshPlaylistsOnly();
          dispatch({
            type: "pushToast",
            tone: "info",
            text: "Playlist deleted",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async addTrackToPlaylist(playlistId, trackId) {
        try {
          await twilitIpc.playlistAddTrack(playlistId, trackId);
          await refreshPlaylistsOnly();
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
          await refreshPlaylistsOnly();
          dispatch({
            type: "pushToast",
            tone: "info",
            text: "Removed track from playlist",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async reorderPlaylistTrack(playlistId, fromIndex, toIndex) {
        try {
          await twilitIpc.playlistReorderTrack(playlistId, fromIndex, toIndex);
          await refreshPlaylistsOnly();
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
          dispatch({
            type: "pushToast",
            tone: "info",
            text: formatScanSummaryToast(summary),
          });
        } catch (err: unknown) {
          dispatch({ type: "bumpLibraryRevision" });
          reportError(err);
        }
      },
      async removeMusicFolder(path) {
        try {
          await twilitIpc.libraryRemoveRoot(path);
          dispatch({ type: "bumpLibraryRevision" });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: "Music folder removed",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      async rescanLibrary() {
        try {
          dispatch({ type: "scanStarted" });
          const summary = await twilitIpc.libraryScanAll();
          dispatch({ type: "scanCompleted", summary });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: formatScanSummaryToast(summary),
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
      runSearch,
      searchMore() {
        const current = stateRef.current.searchResults;
        if (current.query.length === 0 || current.loading) {
          return;
        }
        const nextLimit = Math.min(5_000, current.searchLimit * 3);
        runSearch(stateRef.current.searchQuery, nextLimit);
      },
      clearSearch() {
        runSearch("");
      },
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
      async updateDspSettings(settings, options) {
        dispatch({ type: "setDspSettings", settings });
        dspPendingRef.current.settings = settings;
        const flushDsp = () => {
          if (dspPendingRef.current.timer !== null) {
            window.clearTimeout(dspPendingRef.current.timer);
            dspPendingRef.current.timer = null;
          }
          const latest = dspPendingRef.current.settings;
          if (latest === null) {
            return;
          }
          dspPendingRef.current.settings = null;
          dspChainRef.current = dspChainRef.current
            .then(async () => {
              const saved = await twilitIpc.audioUpdateDspSettings(latest);
              dispatch({ type: "setDspSettings", settings: saved });
            })
            .catch(reportError);
        };
        if (options?.immediate !== false) {
          flushDsp();
        } else if (dspPendingRef.current.timer === null) {
          dspPendingRef.current.timer = window.setTimeout(flushDsp, 55);
        }
        await dspChainRef.current;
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
          await refreshSmartPlaylistsOnly();
          dispatch({ type: "toggleSmartBuilder", open: false });
          dispatch({
            type: "setNav",
            nav: { kind: "smartPlaylist", smartPlaylistId: created.id },
          });
          dispatch({
            type: "pushToast",
            tone: "info",
            text: `Created smart playlist "${created.name}"`,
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
          await refreshSmartPlaylistsOnly();
          dispatch({
            type: "pushToast",
            tone: "info",
            text: "Smart playlist deleted",
          });
        } catch (err: unknown) {
          reportError(err);
        }
      },
    }),
    [
      flushVolumeIpc,
      refreshPlaylistsOnly,
      refreshSmartPlaylistsOnly,
      reportError,
      runSearch,
    ],
  );

  const value = useMemo<TwilitContextValue>(
    () => ({ state, actions, searchInputRef }),
    [state, actions],
  );

  return (
    <TwilitContext.Provider value={value}>{children}</TwilitContext.Provider>
  );
}

type TwilitUiStateSort = TwilitContextValue["state"]["sort"];

async function loadPlaylistCoverMap(
  playlists: Playlist[],
): Promise<Record<string, string[]>> {
  const entries = await Promise.all(
    playlists.map(async (pl) => {
      try {
        const tracks = await twilitIpc.playlistGetTracks(pl.id);
        return [pl.id, extractUniquePlaylistArtworkHashes(tracks, 4)] as const;
      } catch {
        return [pl.id, [] as string[]] as const;
      }
    }),
  );
  return Object.fromEntries(entries);
}
