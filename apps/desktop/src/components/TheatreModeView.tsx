import { useEffect, useMemo, useRef } from "react";
import {
  Heart,
  Info,
  Minimize2,
  Pause,
  Play,
  Radio,
  SkipBack,
  SkipForward,
  X,
} from "lucide-react";
import { formatDurationMs } from "../lib/format";
import { findActiveLyricIndex } from "../lib/lyrics";
import { buildAmbientBackdropStyle } from "../lib/ux";
import { useTwilitStore } from "../state/context";
import { useInterpolatedPosition } from "../state/useInterpolatedPosition";
import { ArtworkCover } from "./ArtworkCover";

export function TheatreModeView() {
  const { state, actions } = useTwilitStore();
  const { snapshot, lyrics, theatreOpen } = state;
  const track = snapshot.currentTrack;

  const positionMs = useInterpolatedPosition(
    snapshot.positionMs,
    snapshot.durationMs,
    theatreOpen ? snapshot.state : "paused",
    track?.id ?? null,
  );

  const activeLineIdx = useMemo(() => {
    if (lyrics === null) {
      return -1;
    }
    return findActiveLyricIndex(lyrics.lines, positionMs, lyrics.synced);
  }, [lyrics, positionMs]);

  const activeLineRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (!theatreOpen || activeLineIdx < 0) {
      return;
    }
    activeLineRef.current?.scrollIntoView({
      behavior: "smooth",
      block: "center",
    });
  }, [theatreOpen, activeLineIdx]);

  if (!theatreOpen) {
    return null;
  }

  const isPlaying =
    snapshot.state === "playing" || snapshot.state === "buffering";
  const progressPct =
    snapshot.durationMs > 0
      ? Math.min(100, Math.max(0, (positionMs / snapshot.durationMs) * 100))
      : 0;
  const ambientStyle = buildAmbientBackdropStyle(
    track?.dominantColorHex,
    track?.secondaryColorHex,
    0.34,
  );

  return (
    <div
      style={ambientStyle}
      className="fixed inset-0 z-45 flex flex-col overflow-hidden bg-[#09090b]"
    >
      <header className="flex h-14 shrink-0 items-center justify-between border-b border-white/[0.06] px-6 backdrop-blur-md">
        <div className="flex items-center gap-2 text-xs font-medium text-zinc-400">
          <span className="h-2 w-2 rounded-full bg-violet-400" />
          Theatre Now Playing
        </div>
        <div className="flex items-center gap-2">
          {track !== null && (
            <button
              type="button"
              onClick={() => {
                actions.openTrackInspector(track);
              }}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.04] px-3 py-1.5 text-xs text-zinc-200 hover:bg-white/[0.08]"
            >
              <Info className="h-3.5 w-3.5" />
              Inspect Track
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              actions.toggleTheatre(false);
            }}
            title="Exit Theatre Mode (Escape)"
            aria-label="Exit Theatre Mode"
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.04] px-3 py-1.5 text-xs text-zinc-200 hover:bg-white/[0.1]"
          >
            <Minimize2 className="h-3.5 w-3.5" />
            Exit Theatre
          </button>
          <button
            type="button"
            onClick={() => {
              actions.toggleTheatre(false);
            }}
            aria-label="Close theatre view"
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-white/[0.06] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </header>

      <div className="mx-auto grid min-h-0 w-full max-w-6xl flex-1 grid-cols-1 items-center gap-8 overflow-y-auto px-6 py-8 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.05fr)]">
        <div className="flex flex-col items-center text-center">
          <ArtworkCover
            artworkHash={track?.artworkHash}
            alt={track?.album ?? "Now Playing"}
            sizeClass="h-64 w-64 sm:h-80 sm:w-80 shadow-[0_24px_60px_rgba(0,0,0,0.65)]"
            roundedClass="rounded-2xl"
            variant="album"
            iconClassName="h-16 w-16"
          />

          <div className="mt-6 w-full max-w-md space-y-1.5">
            <h1 className="truncate text-2xl font-bold tracking-tight text-white">
              {track?.title ?? "Nothing Playing"}
            </h1>
            <p className="truncate text-sm text-zinc-300">
              {track?.artist ?? "Select a track to listen"}
              {track !== null ? ` — ${track.album}` : ""}
            </p>
            {track !== null && (
              <div className="flex items-center justify-center gap-2 pt-1 text-[11px] font-medium text-zinc-400">
                <span className="rounded-full border border-white/[0.1] bg-white/[0.05] px-2.5 py-0.5 uppercase">
                  {track.format}
                </span>
                {track.sampleRateHz !== null && (
                  <span className="tabular-nums">
                    {(track.sampleRateHz / 1000).toFixed(1).replace(/\.0$/, "")}{" "}
                    kHz
                  </span>
                )}
              </div>
            )}
          </div>

          <div className="mt-6 w-full max-w-md space-y-3">
            <div className="flex items-center gap-3">
              <span className="w-10 text-right text-xs tabular-nums text-zinc-400">
                {formatDurationMs(positionMs)}
              </span>
              <div className="relative h-1.5 flex-1 overflow-hidden rounded-full bg-white/[0.14]">
                <div
                  style={{ width: `${String(progressPct)}%` }}
                  className="h-full rounded-full bg-violet-400"
                />
              </div>
              <span className="w-10 text-xs tabular-nums text-zinc-400">
                {formatDurationMs(snapshot.durationMs)}
              </span>
            </div>

            <div className="flex items-center justify-center gap-4 pt-1">
              {track?.providerId === "local" && (
                <button
                  type="button"
                  title="Start Local Radio"
                  aria-label="Start Local Radio"
                  onClick={() => {
                    void actions.startTrackRadio(track.id);
                  }}
                  className="rounded-full p-2 text-zinc-300 hover:bg-white/[0.08] hover:text-violet-300"
                >
                  <Radio className="h-5 w-5" />
                </button>
              )}
              <button
                type="button"
                aria-label="Previous"
                disabled={track === null}
                onClick={() => {
                  void actions.previousTrack();
                }}
                className="rounded-full p-2 text-zinc-200 hover:bg-white/[0.08] disabled:opacity-40"
              >
                <SkipBack className="h-5 w-5 fill-current" />
              </button>
              <button
                type="button"
                aria-label={isPlaying ? "Pause" : "Play"}
                disabled={track === null && state.queue.length === 0}
                onClick={() => {
                  void actions.togglePlayPause();
                }}
                className="flex h-12 w-12 items-center justify-center rounded-full bg-white text-zinc-950 shadow-lg transition-transform hover:scale-105 active:scale-95 disabled:opacity-40"
              >
                {isPlaying ? (
                  <Pause className="h-5 w-5 fill-current" />
                ) : (
                  <Play className="ml-0.5 h-5 w-5 fill-current" />
                )}
              </button>
              <button
                type="button"
                aria-label="Next"
                disabled={track === null}
                onClick={() => {
                  void actions.nextTrack();
                }}
                className="rounded-full p-2 text-zinc-200 hover:bg-white/[0.08] disabled:opacity-40"
              >
                <SkipForward className="h-5 w-5 fill-current" />
              </button>
              {track?.providerId === "local" && (
                <button
                  type="button"
                  aria-label={track.isLiked ? "Unlike" : "Like"}
                  onClick={() => {
                    void actions.toggleLiked(track.id, track.isLiked);
                  }}
                  className={`rounded-full p-2 hover:bg-white/[0.08] ${
                    track.isLiked ? "text-violet-400" : "text-zinc-300"
                  }`}
                >
                  <Heart
                    className={`h-5 w-5 ${track.isLiked ? "fill-current" : ""}`}
                  />
                </button>
              )}
            </div>
          </div>
        </div>

        <div className="flex max-h-[62vh] min-h-[260px] flex-col overflow-hidden rounded-2xl border border-white/[0.08] bg-black/30 p-5 backdrop-blur-md">
          <div className="mb-3 flex items-center justify-between border-b border-white/[0.06] pb-2.5">
            <h2 className="text-xs font-semibold tracking-wider text-zinc-400 uppercase">
              Synced Lyrics
            </h2>
            {lyrics !== null && (
              <span className="text-[11px] text-zinc-500">
                {lyrics.synced ? "Click any line to seek" : "Plain text"}
              </span>
            )}
          </div>
          {lyrics !== null && lyrics.lines.length > 0 ? (
            <div className="min-h-0 flex-1 space-y-2 overflow-y-auto pr-2">
              {lyrics.lines.map((line, idx) => {
                const isActive = idx === activeLineIdx;
                return (
                  <button
                    key={`${String(idx)}:${String(line.timestampMs ?? "p")}`}
                    ref={isActive ? activeLineRef : undefined}
                    type="button"
                    disabled={line.timestampMs === null}
                    onClick={() => {
                      if (line.timestampMs !== null) {
                        void actions.seekMs(line.timestampMs);
                      }
                    }}
                    className={`block w-full rounded-xl px-3 py-2 text-left transition-all ${
                      isActive
                        ? "bg-violet-500/20 text-base font-semibold text-white"
                        : "text-sm text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                    }`}
                  >
                    {line.text.length > 0 ? line.text : "♪"}
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="flex flex-1 items-center justify-center text-center text-xs text-zinc-500">
              No lyrics available for this track. Add a sidecar{" "}
              <span className="mx-1 font-mono text-zinc-400">.lrc</span> file
              or enable LRCLIB in Settings.
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
