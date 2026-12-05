import { memo, useCallback, useEffect, useState, type ChangeEvent } from "react";
import {
  Activity,
  Heart,
  Info,
  ListMusic,
  Maximize2,
  MicVocal,
  Minimize2,
  Pause,
  Play,
  Radio,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
  Volume2,
  VolumeX,
} from "lucide-react";
import type { PlaybackState } from "../bindings";
import { formatDurationMs } from "../lib/format";
import { buildAmbientBackdropStyle } from "../lib/ux";
import { useTwilitStore } from "../state/context";
import { useInterpolatedPosition } from "../state/useInterpolatedPosition";
import { ArtworkCover } from "./ArtworkCover";

interface PlaybackSeekBarProps {
  trackId: string | null;
  positionMs: number;
  durationMs: number;
  playbackState: PlaybackState;
  onSeek: (targetMs: number) => void;
}

const PlaybackSeekBar = memo(function PlaybackSeekBar({
  trackId,
  positionMs,
  durationMs,
  playbackState,
  onSeek,
}: PlaybackSeekBarProps) {
  const [scrubState, setScrubState] = useState<{
    trackId: string | null;
    valueMs: number;
  } | null>(null);
  const activeScrubMs =
    scrubState !== null && scrubState.trackId === trackId
      ? scrubState.valueMs
      : null;

  const livePositionMs = useInterpolatedPosition(
    positionMs,
    durationMs,
    activeScrubMs !== null ? "paused" : playbackState,
    trackId,
  );

  const displayedPosMs = activeScrubMs ?? livePositionMs;
  const progressPct =
    durationMs > 0
      ? Math.min(100, Math.max(0, (displayedPosMs / durationMs) * 100))
      : 0;

  const commitScrub = useCallback(() => {
    setScrubState((prev) => {
      if (prev !== null && prev.trackId === trackId) {
        onSeek(prev.valueMs);
      }
      return null;
    });
  }, [onSeek, trackId]);

  useEffect(() => {
    if (activeScrubMs === null) {
      return;
    }
    const onPointerUp = () => {
      commitScrub();
    };
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", onPointerUp);
    return () => {
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", onPointerUp);
    };
  }, [activeScrubMs, commitScrub]);

  function handleSeekChange(e: ChangeEvent<HTMLInputElement>) {
    const val = Number(e.target.value);
    setScrubState({ trackId, valueMs: val });
  }

  return (
    <div className="flex w-full items-center gap-2 sm:gap-2.5">
      <span className="w-10 text-right text-[11px] tabular-nums text-zinc-400">
        {formatDurationMs(displayedPosMs)}
      </span>
      <div className="relative flex h-4 flex-1 items-center">
        <div className="h-1 w-full overflow-hidden rounded-full bg-white/[0.12]">
          <div
            style={{ width: `${String(progressPct)}%` }}
            className="h-full rounded-full bg-violet-400"
          />
        </div>
        <input
          type="range"
          aria-label="Seek position"
          min={0}
          max={Math.max(1, durationMs)}
          value={Math.min(displayedPosMs, Math.max(1, durationMs))}
          disabled={trackId === null || durationMs === 0}
          onChange={handleSeekChange}
          onMouseUp={commitScrub}
          onTouchEnd={commitScrub}
          onKeyUp={commitScrub}
          className="twilit-range absolute inset-0 w-full disabled:cursor-default disabled:opacity-0"
        />
      </div>
      <span className="w-10 text-[11px] tabular-nums text-zinc-400">
        {formatDurationMs(durationMs)}
      </span>
    </div>
  );
});

export function NowPlayingBar() {
  const { state, actions } = useTwilitStore();
  const { snapshot } = state;
  const track = snapshot.currentTrack;

  const volumeSliderValue = Math.min(1, Math.max(0, snapshot.volume));
  const volumePct = snapshot.muted ? 0 : volumeSliderValue * 100;
  const isPlaying =
    snapshot.state === "playing" || snapshot.state === "buffering";
  const dspActive =
    state.dspSettings.eq.enabled ||
    state.dspSettings.replayGain !== "off" ||
    state.dspSettings.crossfadeMs > 0;

  const handleCommitSeek = useCallback(
    (targetMs: number) => {
      void actions.seekMs(targetMs);
    },
    [actions],
  );

  const footerAmbientStyle = buildAmbientBackdropStyle(
    track?.dominantColorHex,
    track?.secondaryColorHex,
    0.16,
  );
  const signalRateLabel =
    track?.sampleRateHz !== null && track?.sampleRateHz !== undefined
      ? `${(track.sampleRateHz / 1000).toFixed(1).replace(/\.0$/, "")}kHz`
      : null;
  const signalBadgeLabel =
    track !== null
      ? [track.format.toUpperCase(), signalRateLabel].filter(Boolean).join(" · ")
      : "Signal Path";

  return (
    <footer
      style={footerAmbientStyle}
      className="grid h-22 shrink-0 grid-cols-[minmax(160px,1fr)_minmax(220px,1.5fr)_auto] items-center gap-2 border-t border-white/[0.08] bg-[#111115] px-3 sm:gap-4 sm:px-5"
    >
      {/* Left: Track info & like */}
      <div className="flex min-w-0 items-center gap-2.5 sm:gap-3.5">
        {track !== null ? (
          <>
            <button
              type="button"
              onClick={() => {
                actions.toggleTheatre(true);
              }}
              title="Expand Theatre Now Playing"
              aria-label="Open Theatre Now Playing"
              className="group relative shrink-0 rounded-lg focus:outline-none"
            >
              <ArtworkCover
                artworkHash={track.artworkHash}
                alt={track.album}
                sizeClass="h-11 w-11 sm:h-12 sm:w-12"
                roundedClass="rounded-lg"
              />
              <span className="absolute inset-0 flex items-center justify-center rounded-lg bg-black/50 opacity-0 transition-opacity group-hover:opacity-100">
                <Maximize2 className="h-3.5 w-3.5 text-white" />
              </span>
            </button>
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5">
                {track.providerId === "local" ? (
                  <button
                    type="button"
                    title={track.title}
                    onClick={() => {
                      void actions.openTrackAlbum(track.id);
                    }}
                    className="block max-w-full truncate text-left text-sm font-medium text-zinc-100 hover:underline"
                  >
                    {track.title}
                  </button>
                ) : (
                  <span
                    title={track.title}
                    className="block max-w-full truncate text-sm font-medium text-zinc-100"
                  >
                    {track.title}
                  </span>
                )}
                {track.providerId !== "local" && (
                  <span className="hidden shrink-0 rounded border border-violet-400/30 bg-violet-500/15 px-1.5 py-0.5 text-[9px] font-semibold tracking-wider text-violet-300 uppercase sm:inline-block">
                    {track.providerId}
                  </span>
                )}
              </div>
              {track.providerId === "local" ? (
                <button
                  type="button"
                  title={track.artist}
                  onClick={() => {
                    void actions.openTrackArtist(track.id);
                  }}
                  className="block max-w-full truncate text-left text-xs text-zinc-400 hover:text-zinc-200 hover:underline"
                >
                  {track.artist}
                </button>
              ) : (
                <span
                  title={track.artist}
                  className="block max-w-full truncate text-xs text-zinc-400"
                >
                  {track.artist}
                </span>
              )}
            </div>
            {track.providerId === "local" && (
              <button
                type="button"
                aria-label={
                  track.isLiked ? "Unlike current track" : "Like current track"
                }
                title={track.isLiked ? "Unlike current track" : "Like track"}
                onClick={() => {
                  void actions.toggleLiked(track.id, track.isLiked);
                }}
                className={`shrink-0 rounded-md p-1.5 transition-colors ${
                  track.isLiked
                    ? "text-violet-400 hover:text-violet-300"
                    : "text-zinc-500 hover:text-zinc-200"
                }`}
              >
                <Heart
                  className={`h-4 w-4 ${track.isLiked ? "fill-current" : ""}`}
                />
              </button>
            )}
          </>
        ) : (
          <div className="flex items-center gap-3 text-xs text-zinc-500">
            <ArtworkCover
              artworkHash={null}
              alt="Idle"
              sizeClass="h-11 w-11 sm:h-12 sm:w-12"
              roundedClass="rounded-lg"
            />
            <span className="hidden sm:inline">Nothing playing</span>
          </div>
        )}
      </div>

      {/* Center: Transport & isolated interactive seek scrubber */}
      <div className="mx-auto flex w-full max-w-xl flex-col items-center gap-1.5">
        <div className="flex items-center gap-2 sm:gap-3">
          <button
            type="button"
            aria-label="Toggle shuffle"
            title={snapshot.shuffle ? "Shuffle on" : "Shuffle off"}
            onClick={() => {
              void actions.toggleShuffle();
            }}
            className={`rounded-md p-1.5 transition-colors ${
              snapshot.shuffle
                ? "text-violet-400 hover:text-violet-300"
                : "text-zinc-500 hover:text-zinc-200"
            }`}
          >
            <Shuffle className="h-4 w-4" />
          </button>

          <button
            type="button"
            aria-label="Previous track"
            title="Previous track"
            disabled={track === null}
            onClick={() => {
              void actions.previousTrack();
            }}
            className="rounded-md p-1.5 text-zinc-300 transition-colors hover:text-white disabled:opacity-40"
          >
            <SkipBack className="h-4 w-4 fill-current" />
          </button>

          <button
            type="button"
            aria-label={isPlaying ? "Pause playback" : "Play"}
            title={isPlaying ? "Pause (Space)" : "Play (Space)"}
            disabled={track === null && state.queue.length === 0}
            onClick={() => {
              void actions.togglePlayPause();
            }}
            className="flex h-9 w-9 items-center justify-center rounded-full bg-white text-zinc-950 shadow-sm transition-transform hover:scale-105 active:scale-95 disabled:opacity-40"
          >
            {isPlaying ? (
              <Pause className="h-4 w-4 fill-current" />
            ) : (
              <Play className="ml-0.5 h-4 w-4 fill-current" />
            )}
          </button>

          <button
            type="button"
            aria-label="Next track"
            title="Next track"
            disabled={track === null}
            onClick={() => {
              void actions.nextTrack();
            }}
            className="rounded-md p-1.5 text-zinc-300 transition-colors hover:text-white disabled:opacity-40"
          >
            <SkipForward className="h-4 w-4 fill-current" />
          </button>

          <button
            type="button"
            aria-label={`Repeat mode: ${snapshot.repeatMode}`}
            title={`Repeat: ${snapshot.repeatMode}`}
            onClick={() => {
              void actions.cycleRepeat();
            }}
            className={`rounded-md p-1.5 transition-colors ${
              snapshot.repeatMode !== "off"
                ? "text-violet-400 hover:text-violet-300"
                : "text-zinc-500 hover:text-zinc-200"
            }`}
          >
            {snapshot.repeatMode === "one" ? (
              <Repeat1 className="h-4 w-4" />
            ) : (
              <Repeat className="h-4 w-4" />
            )}
          </button>
        </div>

        <PlaybackSeekBar
          trackId={track?.id ?? null}
          positionMs={snapshot.positionMs}
          durationMs={snapshot.durationMs}
          playbackState={snapshot.state}
          onSeek={handleCommitSeek}
        />
      </div>

      {/* Right: Signal Path, EQ, Unified Panel tabs, Radio, Theatre & Volume */}
      <div className="flex shrink-0 items-center justify-end gap-1 sm:gap-1.5">
        <button
          type="button"
          aria-label="Audio signal path details"
          title="Audio Signal Path"
          onClick={() => {
            actions.toggleSignalPathPopover();
          }}
          className={`hidden items-center gap-1 rounded-lg border px-2 py-1 text-[10px] font-semibold tracking-wide transition-colors xl:inline-flex ${
            state.signalPathOpen
              ? "border-violet-400/40 bg-violet-500/20 text-violet-200"
              : "border-white/[0.08] bg-white/[0.03] text-zinc-400 hover:border-white/[0.15] hover:text-zinc-200"
          }`}
        >
          <Activity className="h-3 w-3 text-violet-400" />
          <span className="tabular-nums">{signalBadgeLabel}</span>
        </button>

        {track?.providerId === "local" && (
          <button
            type="button"
            aria-label="Start local track radio"
            title="Start Local Radio from Current Track"
            onClick={() => {
              void actions.startTrackRadio(track.id);
            }}
            className="hidden rounded-lg p-1.5 text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-violet-300 lg:inline-flex"
          >
            <Radio className="h-4 w-4" />
          </button>
        )}

        <button
          type="button"
          aria-label="Open EQ and Audio DSP settings"
          title="Audio & 10-Band EQ"
          onClick={() => {
            actions.toggleDspModal(true);
          }}
          className={`flex items-center gap-1 rounded-lg px-2 py-1.5 text-xs font-medium transition-colors ${
            state.dspModalOpen || dspActive
              ? "bg-violet-500/20 text-violet-300 ring-1 ring-violet-400/30"
              : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
          }`}
        >
          <SlidersHorizontal className="h-4 w-4" />
        </button>

        <button
          type="button"
          aria-label="Toggle track info panel"
          title="Track Info & Signal (I)"
          onClick={() => {
            actions.setContextPanel("info", true);
          }}
          className={`hidden items-center rounded-lg px-2 py-1.5 text-xs font-medium transition-colors sm:flex ${
            state.contextPanel === "info"
              ? "bg-violet-500/20 text-violet-300 ring-1 ring-violet-400/30"
              : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
          }`}
        >
          <Info className="h-4 w-4" />
        </button>

        <button
          type="button"
          aria-label="Toggle lyrics drawer"
          title="Synced Lyrics (L)"
          onClick={() => {
            actions.toggleLyrics();
          }}
          className={`flex items-center gap-1 rounded-lg px-2 py-1.5 text-xs font-medium transition-colors ${
            state.lyricsOpen
              ? "bg-violet-500/20 text-violet-300 ring-1 ring-violet-400/30"
              : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
          }`}
        >
          <MicVocal className="h-4 w-4" />
        </button>

        <button
          type="button"
          aria-label="Toggle queue drawer"
          title="Queue (Q)"
          onClick={() => {
            actions.toggleQueue();
          }}
          className={`flex items-center gap-1.5 rounded-lg px-2 py-1.5 text-xs font-medium transition-colors sm:px-2.5 ${
            state.queueOpen
              ? "bg-violet-500/20 text-violet-300 ring-1 ring-violet-400/30"
              : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
          }`}
        >
          <ListMusic className="h-4 w-4" />
          <span className="tabular-nums">{state.queue.length}</span>
        </button>

        <button
          type="button"
          aria-label={state.compactMode ? "Exit compact mini-player" : "Compact mini-player"}
          title={state.compactMode ? "Exit Compact Mode" : "Compact Mini-Player"}
          onClick={() => {
            actions.toggleCompactMode();
          }}
          className={`hidden items-center rounded-lg p-1.5 transition-colors md:inline-flex ${
            state.compactMode
              ? "bg-violet-500/20 text-violet-300 ring-1 ring-violet-400/30"
              : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
          }`}
        >
          <Minimize2 className="h-4 w-4" />
        </button>

        <div className="flex items-center gap-1.5 sm:gap-2">
          <button
            type="button"
            aria-label={snapshot.muted ? "Unmute" : "Mute"}
            title={snapshot.muted ? "Unmute (M)" : "Mute (M)"}
            onClick={() => {
              void actions.toggleMute();
            }}
            className="rounded-md p-1.5 text-zinc-400 transition-colors hover:text-white"
          >
            {snapshot.muted || snapshot.volume === 0 ? (
              <VolumeX className="h-4 w-4 text-zinc-500" />
            ) : (
              <Volume2 className="h-4 w-4" />
            )}
          </button>

          <div className="relative flex h-4 w-16 items-center sm:w-24">
            <div className="h-1 w-full overflow-hidden rounded-full bg-white/[0.12]">
              <div
                style={{ width: `${String(volumePct)}%` }}
                className="h-full rounded-full bg-zinc-200"
              />
            </div>
            <input
              type="range"
              aria-label="Volume"
              min={0}
              max={1}
              step={0.01}
              value={snapshot.muted ? 0 : volumeSliderValue}
              onChange={(e) => {
                const vol = Number(e.target.value);
                void actions.setVolume(vol, { unmuteIfNeeded: true });
              }}
              onMouseUp={(e) => {
                const vol = Number(e.currentTarget.value);
                void actions.setVolume(vol, {
                  unmuteIfNeeded: true,
                  immediate: true,
                });
              }}
              onTouchEnd={(e) => {
                const vol = Number(e.currentTarget.value);
                void actions.setVolume(vol, {
                  unmuteIfNeeded: true,
                  immediate: true,
                });
              }}
              onBlur={(e) => {
                const vol = Number(e.currentTarget.value);
                void actions.setVolume(vol, {
                  unmuteIfNeeded: true,
                  immediate: true,
                });
              }}
              className="twilit-range absolute inset-0 w-full"
            />
          </div>
        </div>
      </div>
    </footer>
  );
}
