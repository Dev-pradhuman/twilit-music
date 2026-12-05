import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type {
  AudioDspSettings,
  CanonicalTrack,
  DomainEvent,
  LyricLine,
  ProviderStatus,
} from "../bindings";
import { ErrorBoundary, ErrorFallback } from "../components/ErrorBoundary";
import {
  clearNegativeArtworkCache,
  configureArtworkForTests,
  getCachedArtworkUrl,
  invalidateArtworkUrl,
  resolveArtworkUrl,
} from "../lib/artwork";
import {
  formatDurationMs,
  formatIpcError,
  formatTotalDuration,
  isEditableTarget,
  nextRepeatMode,
  normalizeSearchQuery,
} from "../lib/format";
import { findActiveLyricIndex } from "../lib/lyrics";
import {
  computeTrackMultiSelection,
  extractUniquePlaylistArtworkHashes,
  resolveContextPanelTransition,
} from "../lib/ux";
import {
  applyDomainEvent,
  createInitialUiState,
  twilitUiReducer,
} from "../state/reducer";

function sampleTrack(id: string, title: string): CanonicalTrack {
  return {
    id,
    providerId: "local",
    externalId: `/music/${id}.flac`,
    title,
    artist: "Synth Artist",
    album: "Obsidian Waves",
    albumArtist: "Synth Artist",
    trackNumber: 1,
    discNumber: 1,
    durationMs: 215_000,
    genre: "Ambient",
    year: 2026,
    filePath: `/music/${id}.flac`,
    fileSize: 4_000_000,
    bitrateKbps: 900,
    sampleRateHz: 48_000,
    format: "flac",
    artworkHash: "abcdef0123456789",
    dominantColorHex: null,
    secondaryColorHex: null,
    isLiked: false,
    addedAtUnix: 1_700_000_000,
    updatedAtUnix: 1_700_000_000,
    replayGain: null,
  };
}

describe("DomainEvent reducer", () => {
  it("handles PlaybackStateChanged, TrackChanged, LibraryScanProgress, and ErrorOccurred", () => {
    let state = createInitialUiState();
    const track = sampleTrack("trk-1", "Nocturne in Obsidian");

    const trackChanged: DomainEvent = {
      type: "trackChanged",
      payload: { track },
    };
    state = applyDomainEvent(state, trackChanged);
    expect(state.snapshot.currentTrack?.id).toBe("trk-1");
    expect(state.snapshot.positionMs).toBe(0);
    expect(state.snapshot.durationMs).toBe(215_000);

    const stateChanged: DomainEvent = {
      type: "playbackStateChanged",
      payload: { state: "playing" },
    };
    state = applyDomainEvent(state, stateChanged);
    expect(state.snapshot.state).toBe("playing");

    const scanProgress: DomainEvent = {
      type: "libraryScanProgress",
      payload: {
        scanned: 42,
        total: 100,
        currentPath: "/music/album/track.flac",
      },
    };
    state = applyDomainEvent(state, scanProgress);
    expect(state.scanProgress.active).toBe(true);
    expect(state.scanProgress.scanned).toBe(42);
    expect(state.scanProgress.total).toBe(100);
    expect(state.scanProgress.currentPath).toBe("/music/album/track.flac");

    const scanDone: DomainEvent = {
      type: "libraryScanProgress",
      payload: {
        scanned: 100,
        total: 100,
        currentPath: null,
      },
    };
    state = applyDomainEvent(state, scanDone);
    expect(state.scanProgress.active).toBe(false);

    const errEv: DomainEvent = {
      type: "errorOccurred",
      payload: {
        error: {
          code: "DECODE_FAILED",
          message: "corrupt header",
          recoverable: true,
        },
      },
    };
    state = applyDomainEvent(state, errEv);
    expect(state.toast?.tone).toBe("error");
    expect(state.toast?.text).toBe("[DECODE_FAILED] corrupt header");
  });

  it("tracks provider statuses and online explore selection cleanly", () => {
    let state = createInitialUiState();
    const local: ProviderStatus = {
      id: "local",
      kind: "local",
      displayName: "Local Library",
      enabled: true,
      requiresNetwork: false,
      configured: true,
      baseUrl: null,
      username: null,
      connected: true,
      lastError: null,
      capabilities: {
        supportsSearch: true,
        supportsBrowse: true,
        supportsPlaylists: true,
        supportsStreaming: false,
        requiresNetwork: false,
        supportsOfflineCache: true,
      },
    };
    const audiusDisabled: ProviderStatus = {
      id: "audius",
      kind: "audius",
      displayName: "Audius",
      enabled: false,
      requiresNetwork: true,
      configured: true,
      baseUrl: "https://api.audius.co/v1",
      username: null,
      connected: false,
      lastError: null,
      capabilities: {
        supportsSearch: true,
        supportsBrowse: true,
        supportsPlaylists: false,
        supportsStreaming: true,
        requiresNetwork: true,
        supportsOfflineCache: true,
      },
    };

    state = twilitUiReducer(state, {
      type: "setProviders",
      providers: [local, audiusDisabled],
    });
    expect(state.onlineProviderId).toBeNull();

    state = twilitUiReducer(state, {
      type: "upsertProvider",
      provider: { ...audiusDisabled, enabled: true },
    });
    expect(state.onlineProviderId).toBe("audius");

    state = twilitUiReducer(state, {
      type: "setOnlineTracks",
      tracks: [sampleTrack("aud-1", "Online Pulse")],
      query: "pulse",
    });
    expect(state.onlineTracks).toHaveLength(1);
    expect(state.onlineQuery).toBe("pulse");
  });

  it("updates DSP settings, toggles Lyrics/Queue exclusivity, and syncs LRCLIB state", () => {
    let state = createInitialUiState();
    const dsp: AudioDspSettings = {
      eq: {
        enabled: true,
        preampDb: -1.5,
        bandsDb: [4, 3, 2, 0, 0, 1, 2, 1, 0, 0],
      },
      replayGain: "album",
      crossfadeMs: 4000,
    };
    state = applyDomainEvent(state, {
      type: "dspSettingsUpdated",
      payload: { settings: dsp },
    });
    expect(state.dspSettings.eq.enabled).toBe(true);
    expect(state.dspSettings.replayGain).toBe("album");
    expect(state.dspSettings.crossfadeMs).toBe(4000);

    state = twilitUiReducer(state, { type: "toggleQueue", open: true });
    expect(state.queueOpen).toBe(true);
    state = twilitUiReducer(state, { type: "toggleLyrics", open: true });
    expect(state.lyricsOpen).toBe(true);
    expect(state.queueOpen).toBe(false);

    expect(state.lrclibEnabled).toBe(false);
    state = twilitUiReducer(state, { type: "setLrclibEnabled", enabled: true });
    expect(state.lrclibEnabled).toBe(true);
  });
});

describe("Synced LRC active line lookup", () => {
  it("finds active lyric line from timestampMs and returns -1 when unsynced or before intro", () => {
    const lines: LyricLine[] = [
      { timestampMs: 1_500, text: "First verse" },
      { timestampMs: 5_000, text: "Pre-chorus" },
      { timestampMs: 12_250, text: "Chorus" },
    ];
    expect(findActiveLyricIndex(lines, 500, true)).toBe(-1);
    expect(findActiveLyricIndex(lines, 1_500, true)).toBe(0);
    expect(findActiveLyricIndex(lines, 4_999, true)).toBe(0);
    expect(findActiveLyricIndex(lines, 5_000, true)).toBe(1);
    expect(findActiveLyricIndex(lines, 99_000, true)).toBe(2);
    expect(findActiveLyricIndex(lines, 5_000, false)).toBe(-1);
  });
});

describe("Formatting and keyboard guards", () => {
  it("formats track and total durations cleanly", () => {
    expect(formatDurationMs(0)).toBe("0:00");
    expect(formatDurationMs(-500)).toBe("0:00");
    expect(formatDurationMs(65_000)).toBe("1:05");
    expect(formatDurationMs(3_661_000)).toBe("1:01:01");
    expect(formatTotalDuration(45 * 60_000)).toBe("45 min");
    expect(formatTotalDuration(90 * 60_000)).toBe("1 hr 30 min");
  });

  it("normalizes FTS5 search queries and cycles repeat modes", () => {
    expect(normalizeSearchQuery("  ambient   mix  ")).toBe("ambient mix");
    expect(normalizeSearchQuery("   ")).toBe("");
    expect(nextRepeatMode("off")).toBe("all");
    expect(nextRepeatMode("all")).toBe("one");
    expect(nextRepeatMode("one")).toBe("off");
  });

  it("guards global keyboard shortcuts when focus is inside editable controls", () => {
    expect(isEditableTarget(null)).toBe(false);
    expect(isEditableTarget({ tagName: "DIV", isContentEditable: false } as unknown as EventTarget)).toBe(false);
    expect(isEditableTarget({ tagName: "input" } as unknown as EventTarget)).toBe(true);
    expect(isEditableTarget({ tagName: "TEXTAREA" } as unknown as EventTarget)).toBe(true);
    expect(isEditableTarget({ tagName: "SELECT" } as unknown as EventTarget)).toBe(true);
    expect(
      isEditableTarget({ tagName: "DIV", isContentEditable: true } as unknown as EventTarget),
    ).toBe(true);
  });

  it("handles non-finite edge durations, search spacing, and IPC error strings cleanly", () => {
    expect(formatDurationMs(Number.NaN)).toBe("0:00");
    expect(formatDurationMs(Number.POSITIVE_INFINITY)).toBe("0:00");
    expect(formatTotalDuration(12_000)).toBe("12 sec");
    expect(formatTotalDuration(120 * 60_000)).toBe("2 hr");
    expect(formatTotalDuration(Number.NaN)).toBe("0 min");
    expect(normalizeSearchQuery("\t\n  echo\u0020\u0020\"nebula\"\n")).toBe(
      'echo "nebula"',
    );
    expect(
      formatIpcError({
        code: "IO_ERROR",
        message: "file missing",
        recoverable: true,
      }),
    ).toBe("[IO_ERROR] file missing");
    expect(formatIpcError(new Error("boom"))).toBe("boom");
  });
});

describe("ErrorBoundary and reducer error recovery", () => {
  it("captures UI exceptions cleanly and renders recovery UI with Reload Interface", () => {
    const captured = ErrorBoundary.getDerivedStateFromError(
      new Error("Virtual list overflow"),
    );
    expect(captured.hasError).toBe(true);
    expect(captured.errorMessage).toBe("Virtual list overflow");

    const emptyErr = ErrorBoundary.getDerivedStateFromError("");
    expect(emptyErr.hasError).toBe(true);
    expect(emptyErr.errorMessage).toBe("Unexpected UI exception");

    const html = renderToStaticMarkup(
      createElement(ErrorFallback, {
        message: captured.errorMessage,
        onReload: () => {},
      }),
    );
    expect(html).toContain("Interface encountered an unexpected error");
    expect(html).toContain("Virtual list overflow");
    expect(html).toContain("Reload Interface");
  });

  it("recovers reducer audio availability and clears toast after ErrorOccurred", () => {
    let state = createInitialUiState();
    state = twilitUiReducer(state, {
      type: "setAudioAvailable",
      available: false,
    });
    expect(state.audioAvailable).toBe(false);

    state = applyDomainEvent(state, {
      type: "errorOccurred",
      payload: {
        error: {
          code: "AUDIO_DECODE_ERROR",
          message: "corrupt track skipped",
          recoverable: true,
        },
      },
    });
    expect(state.toast?.tone).toBe("error");
    expect(state.toast?.text).toBe("[AUDIO_DECODE_ERROR] corrupt track skipped");

    state = twilitUiReducer(state, { type: "clearToast" });
    expect(state.toast).toBeNull();

    state = applyDomainEvent(state, {
      type: "playbackStateChanged",
      payload: { state: "playing" },
    });
    expect(state.audioAvailable).toBe(true);
    expect(state.snapshot.state).toBe("playing");
  });
});

describe("Bug audit regression coverage", () => {
  it("preserves elapsed position on same-track TrackChanged like-sync and applies PlaybackControlsChanged", () => {
    let state = createInitialUiState();
    const t1 = sampleTrack("trk-1", "Obsidian");
    state = applyDomainEvent(state, {
      type: "trackChanged",
      payload: { track: t1 },
    });
    state = applyDomainEvent(state, {
      type: "playbackPosition",
      payload: { positionMs: 92_400, durationMs: 215_000 },
    });
    expect(state.snapshot.positionMs).toBe(92_400);

    // Liking the active track emits TrackChanged for the same ID; progress must NOT reset to 0.
    state = applyDomainEvent(state, {
      type: "trackChanged",
      payload: { track: { ...t1, isLiked: true } },
    });
    expect(state.snapshot.positionMs).toBe(92_400);
    expect(state.snapshot.currentTrack?.isLiked).toBe(true);

    // Switching to a genuinely different track resets position to 0.
    const t2 = sampleTrack("trk-2", "Horizon");
    state = applyDomainEvent(state, {
      type: "trackChanged",
      payload: { track: t2 },
    });
    expect(state.snapshot.positionMs).toBe(0);

    // External MPRIS or engine control changes sync volume, mute, shuffle, and repeat.
    state = applyDomainEvent(state, {
      type: "playbackControlsChanged",
      payload: {
        volume: 0.65,
        muted: true,
        shuffle: true,
        repeatMode: "one",
      },
    });
    expect(state.snapshot.volume).toBeCloseTo(0.65);
    expect(state.snapshot.muted).toBe(true);
    expect(state.snapshot.shuffle).toBe(true);
    expect(state.snapshot.repeatMode).toBe("one");
  });

  it("synchronizes trackLikedUpdated across all projections, likedTracks, queue, and currentTrack", () => {
    let state = createInitialUiState();
    const track = sampleTrack("trk-sync", "Starlight");
    state = twilitUiReducer(state, { type: "setTracks", tracks: [track] });
    state = twilitUiReducer(state, { type: "setAlbumTracks", tracks: [track] });
    state = twilitUiReducer(state, { type: "setArtistTracks", tracks: [track] });
    state = twilitUiReducer(state, {
      type: "setPlaylistTracks",
      tracks: [track],
    });
    state = twilitUiReducer(state, {
      type: "setSmartPlaylistTracks",
      tracks: [track],
    });
    state = twilitUiReducer(state, {
      type: "setSearchResults",
      query: "",
      tracks: [track],
      albums: [],
      artists: [],
    });
    state = twilitUiReducer(state, {
      type: "domainEvent",
      event: {
        type: "queueUpdated",
        payload: {
          items: [
            {
              queueItemId: "qi-1",
              providerId: track.providerId,
              externalId: track.externalId,
              addedByUser: true,
              track,
            },
          ],
          currentIndex: 0,
        },
      },
    });
    state = twilitUiReducer(state, {
      type: "domainEvent",
      event: { type: "trackChanged", payload: { track } },
    });

    state = twilitUiReducer(state, {
      type: "trackLikedUpdated",
      trackId: track.id,
      liked: true,
    });
    expect(state.tracks[0]?.isLiked).toBe(true);
    expect(state.albumTracks[0]?.isLiked).toBe(true);
    expect(state.artistTracks[0]?.isLiked).toBe(true);
    expect(state.playlistTracks[0]?.isLiked).toBe(true);
    expect(state.smartPlaylistTracks[0]?.isLiked).toBe(true);
    expect(state.searchResults.tracks[0]?.isLiked).toBe(true);
    expect(state.queue[0]?.track.isLiked).toBe(true);
    expect(state.snapshot.currentTrack?.isLiked).toBe(true);
    expect(state.likedTracks.map((t) => t.id)).toEqual(["trk-sync"]);

    state = twilitUiReducer(state, {
      type: "trackLikedUpdated",
      trackId: track.id,
      liked: false,
    });
    expect(state.tracks[0]?.isLiked).toBe(false);
    expect(state.queue[0]?.track.isLiked).toBe(false);
    expect(state.snapshot.currentTrack?.isLiked).toBe(false);
    expect(state.likedTracks).toHaveLength(0);
  });

  it("merges paginated track chunks without duplicates, clears stale detail views, and stacks toasts", () => {
    let state = createInitialUiState();
    const t1 = sampleTrack("trk-1", "One");
    const t2 = sampleTrack("trk-2", "Two");
    const t3 = sampleTrack("trk-3", "Three");

    state = twilitUiReducer(state, { type: "setTracks", tracks: [t1, t2] });
    state = twilitUiReducer(state, { type: "appendTracks", tracks: [t2, t3] });
    expect(state.tracks.map((t) => t.id)).toEqual(["trk-1", "trk-2", "trk-3"]);

    state = twilitUiReducer(state, { type: "setAlbumTracks", tracks: [t1] });
    state = twilitUiReducer(state, {
      type: "setNav",
      nav: {
        kind: "albumDetail",
        album: {
          id: "al-next",
          title: "Next Album",
          artist: "Artist",
          year: 2026,
          trackCount: 3,
          totalDurationMs: 120_000,
          artworkHash: null,
          dominantColorHex: null,
          secondaryColorHex: null,
        },
      },
    });
    expect(state.albumTracks).toHaveLength(0);
    expect(state.detailLoading).toBe(true);

    for (let i = 1; i <= 4; i++) {
      state = twilitUiReducer(state, {
        type: "pushToast",
        tone: "info",
        text: `Toast ${String(i)}`,
      });
    }
    expect(state.toasts).toHaveLength(3);
    expect(state.toasts.map((t) => t.text)).toEqual([
      "Toast 2",
      "Toast 3",
      "Toast 4",
    ]);
    const middleId = state.toasts[1]?.id;
    expect(middleId).toBeDefined();
    if (middleId !== undefined) {
      state = twilitUiReducer(state, { type: "dismissToast", id: middleId });
    }
    expect(state.toasts.map((t) => t.text)).toEqual(["Toast 2", "Toast 4"]);
    expect(state.toast?.text).toBe("Toast 4");
  });

  it("microtask-batches artwork IPC lookups, negative-caches misses, and invalidates cleanly", async () => {
    const batchCalls: string[][] = [];
    let attempt = 0;
    configureArtworkForTests(
      async (hashes) => {
        attempt += 1;
        batchCalls.push(hashes);
        return Promise.resolve(
          Object.fromEntries(
            hashes.map((h) => [
              h,
              h === "hash_valid" || (attempt > 1 && h === "hash_missing")
                ? `/cache/${h}.webp`
                : null,
            ]),
          ),
        );
      },
      (p) => `asset://localhost${p}`,
    );

    const [u1, u1Dup, u2] = await Promise.all([
      resolveArtworkUrl("hash_valid"),
      resolveArtworkUrl("hash_valid"),
      resolveArtworkUrl("hash_missing"),
    ]);
    expect(batchCalls).toHaveLength(1);
    expect(batchCalls[0]?.slice().sort()).toEqual(["hash_missing", "hash_valid"]);
    expect(u1).toBe("asset://localhost/cache/hash_valid.webp");
    expect(u1Dup).toBe(u1);
    expect(u2).toBeNull();
    expect(getCachedArtworkUrl("hash_missing")).toBeNull();

    // Negative cache avoids redundant IPC on subsequent renders.
    expect(await resolveArtworkUrl("hash_missing")).toBeNull();
    expect(batchCalls).toHaveLength(1);

    // Clearing negative cache on LibraryUpdated allows newly scanned artwork to resolve.
    clearNegativeArtworkCache();
    expect(await resolveArtworkUrl("hash_missing")).toBe(
      "asset://localhost/cache/hash_missing.webp",
    );
    expect(batchCalls).toHaveLength(2);

    // Image load error invalidates cached entry across components immediately.
    invalidateArtworkUrl("hash_valid");
    expect(getCachedArtworkUrl("hash_valid")).toBeNull();

    configureArtworkForTests(null, null);
  });

  it("supports Shift range and Ctrl/Cmd toggle track multi-selection and 2x2 playlist covers", () => {
    const t1 = { ...sampleTrack("t1", "Alpha"), artworkHash: "h1" };
    const t2 = { ...sampleTrack("t2", "Beta"), artworkHash: "h1" };
    const t3 = { ...sampleTrack("t3", "Gamma"), artworkHash: "h2" };
    const t4 = { ...sampleTrack("t4", "Delta"), artworkHash: "h3" };
    const t5 = { ...sampleTrack("t5", "Epsilon"), artworkHash: "h4" };
    const tracks = [t1, t2, t3, t4, t5];

    expect(extractUniquePlaylistArtworkHashes(tracks, 4)).toEqual([
      "h1",
      "h2",
      "h3",
      "h4",
    ]);

    let sel = computeTrackMultiSelection([], null, tracks, 1, {
      ctrlOrMeta: true,
      shift: false,
    });
    expect(sel.selectedIds).toEqual(["t2"]);
    expect(sel.anchorIndex).toBe(1);

    sel = computeTrackMultiSelection(sel.selectedIds, sel.anchorIndex, tracks, 3, {
      ctrlOrMeta: false,
      shift: true,
    });
    expect(sel.selectedIds).toEqual(["t2", "t3", "t4"]);

    sel = computeTrackMultiSelection(sel.selectedIds, sel.anchorIndex, tracks, 2, {
      ctrlOrMeta: true,
      shift: false,
    });
    expect(sel.selectedIds).toEqual(["t2", "t4"]);

    sel = computeTrackMultiSelection(sel.selectedIds, sel.anchorIndex, tracks, 0, {
      ctrlOrMeta: false,
      shift: false,
    });
    expect(sel.selectedIds).toEqual([]);
  });

  it("switches unified right context panel tabs cleanly and manages theatre, inspector, and compact state", () => {
    expect(resolveContextPanelTransition("closed", "queue")).toBe("queue");
    expect(resolveContextPanelTransition("queue", "queue")).toBe("closed");
    expect(resolveContextPanelTransition("queue", "info")).toBe("info");
    expect(resolveContextPanelTransition("info", "closed")).toBe("closed");

    let state = createInitialUiState();
    state = twilitUiReducer(state, {
      type: "setContextPanel",
      tab: "info",
      toggle: true,
    });
    expect(state.contextPanel).toBe("info");
    expect(state.queueOpen).toBe(false);
    expect(state.lyricsOpen).toBe(false);

    state = twilitUiReducer(state, {
      type: "setContextPanel",
      tab: "queue",
      toggle: true,
    });
    expect(state.contextPanel).toBe("queue");
    expect(state.queueOpen).toBe(true);

    const track = sampleTrack("t-inspect", "Deep Inspect");
    state = twilitUiReducer(state, { type: "openTrackInspector", track });
    expect(state.inspectorTrack?.id).toBe("t-inspect");
    state = twilitUiReducer(state, { type: "toggleTheatre", open: true });
    expect(state.theatreOpen).toBe(true);
    state = twilitUiReducer(state, { type: "toggleCompactMode", compact: true });
    expect(state.compactMode).toBe(true);
  });
});
