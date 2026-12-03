import { describe, expect, it } from "vitest";
import type { CanonicalTrack, DomainEvent, ProviderStatus } from "../bindings";
import {
  formatDurationMs,
  formatTotalDuration,
  isEditableTarget,
  nextRepeatMode,
  normalizeSearchQuery,
} from "../lib/format";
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
    isLiked: false,
    addedAtUnix: 1_700_000_000,
    updatedAtUnix: 1_700_000_000,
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
});
