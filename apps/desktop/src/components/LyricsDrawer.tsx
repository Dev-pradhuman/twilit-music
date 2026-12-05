import { useEffect, useMemo, useRef } from "react";
import { Loader2, MicVocal, RefreshCw, X } from "lucide-react";
import { formatDurationMs } from "../lib/format";
import { findActiveLyricIndex } from "../lib/lyrics";
import { useTwilitStore } from "../state/context";
import { useInterpolatedPosition } from "../state/useInterpolatedPosition";

function sourceLabel(source: string): string {
  switch (source) {
    case "sidecar_lrc":
      return "Local .lrc";
    case "embedded_tag":
      return "Embedded Tag";
    case "lrclib":
      return "LRCLIB Cached";
    default:
      return source;
  }
}

export function LyricsDrawer() {
  const { state, actions } = useTwilitStore();
  const { snapshot, lyrics, lyricsOpen, lyricsLoading } = state;
  const track = snapshot.currentTrack;

  const positionMs = useInterpolatedPosition(
    snapshot.positionMs,
    snapshot.durationMs,
    lyricsOpen ? snapshot.state : "paused",
    track?.id ?? null,
  );

  const activeIndex = useMemo(() => {
    if (lyrics === null) {
      return -1;
    }
    return findActiveLyricIndex(lyrics.lines, positionMs, lyrics.synced);
  }, [lyrics, positionMs]);

  const activeLineRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (!lyricsOpen || activeIndex < 0) {
      return;
    }
    activeLineRef.current?.scrollIntoView({
      behavior: "smooth",
      block: "center",
    });
  }, [lyricsOpen, activeIndex]);

  if (!lyricsOpen) {
    return null;
  }

  return (
    <aside className="flex h-full w-72 shrink-0 flex-col border-l border-white/[0.08] bg-[#111115] max-md:fixed max-md:top-14 max-md:right-0 max-md:bottom-22 max-md:z-40 max-md:shadow-2xl lg:w-88">
      <div className="flex h-14 shrink-0 items-center justify-between border-b border-white/[0.06] px-4">
        <div className="flex items-center gap-2">
          <MicVocal className="h-4 w-4 text-violet-400" />
          <h2 className="text-sm font-semibold text-zinc-100">Lyrics</h2>
          {lyrics !== null && (
            <span className="rounded-full bg-white/[0.07] px-2 py-0.5 text-[10px] font-medium text-zinc-300">
              {sourceLabel(lyrics.source)}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1">
          {track !== null && (
            <button
              type="button"
              aria-label="Reload lyrics"
              title="Reload lyrics"
              disabled={lyricsLoading}
              onClick={() => {
                void actions.refreshTrackLyrics(track.id);
              }}
              className="rounded-md p-1.5 text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-white disabled:opacity-40"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${lyricsLoading ? "animate-spin" : ""}`}
              />
            </button>
          )}
          <button
            type="button"
            aria-label="Close lyrics drawer"
            title="Close Lyrics (Escape)"
            onClick={() => {
              actions.toggleLyrics(false);
            }}
            className="rounded-md p-1 text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {track === null ? (
        <div className="flex flex-1 flex-col items-center justify-center p-6 text-center text-sm text-zinc-500">
          <MicVocal className="mb-2 h-8 w-8 text-zinc-600" />
          <p className="font-medium text-zinc-400">No track playing</p>
          <p className="mt-1 text-xs text-zinc-500">
            Start a song to view synced `.lrc` or embedded lyrics.
          </p>
        </div>
      ) : lyricsLoading ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-xs text-zinc-400">
          <Loader2 className="h-5 w-5 animate-spin text-violet-400" />
          <span>Looking up lyrics for {track.title}...</span>
        </div>
      ) : lyrics === null || lyrics.lines.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center p-6 text-center">
          <MicVocal className="mb-2 h-8 w-8 text-zinc-600" />
          <p className="text-sm font-medium text-zinc-300">No lyrics found</p>
          <p className="mt-1.5 text-xs leading-relaxed text-zinc-500">
            Add a <span className="font-mono text-zinc-400">.lrc</span> file
            beside the audio track
            {state.lrclibEnabled
              ? " — no LRCLIB match was found either."
              : ", or enable optional LRCLIB lookup in Settings."}
          </p>
          {!state.lrclibEnabled && (
            <button
              type="button"
              onClick={() => {
                actions.setNav({ kind: "settings" });
              }}
              className="mt-4 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 py-1.5 text-xs font-medium text-violet-300 hover:bg-[#222229]"
            >
              Open Settings
            </button>
          )}
        </div>
      ) : (
        <div className="min-h-0 flex-1 overflow-y-auto px-4 py-5">
          <div className="mb-4 border-b border-white/[0.06] pb-3">
            <p
              title={track.title}
              className="truncate text-xs font-semibold text-zinc-100"
            >
              {track.title}
            </p>
            <p
              title={track.artist}
              className="truncate text-[11px] text-zinc-400"
            >
              {track.artist}
              {lyrics.synced ? " · Click any line to seek" : " · Plain text"}
            </p>
          </div>

          <div className="space-y-1.5 pb-12">
            {lyrics.lines.map((line, idx) => {
              const isActive = idx === activeIndex;
              const isPast =
                lyrics.synced && activeIndex >= 0 && idx < activeIndex;
              const clickable = line.timestampMs !== null;
              return (
                <button
                  key={`${String(idx)}:${String(line.timestampMs ?? "plain")}`}
                  ref={isActive ? activeLineRef : undefined}
                  type="button"
                  disabled={!clickable}
                  onClick={() => {
                    if (line.timestampMs !== null) {
                      void actions.seekMs(line.timestampMs);
                    }
                  }}
                  className={`flex w-full items-start gap-2 rounded-lg px-2.5 py-2 text-left transition-colors ${
                    isActive
                      ? "bg-violet-500/20 text-white ring-1 ring-violet-400/35"
                      : clickable
                        ? "hover:bg-white/[0.05]"
                        : "cursor-default"
                  }`}
                >
                  {line.timestampMs !== null && (
                    <span
                      className={`mt-0.5 shrink-0 font-mono text-[10px] tabular-nums ${
                        isActive ? "text-violet-300" : "text-zinc-600"
                      }`}
                    >
                      {formatDurationMs(line.timestampMs)}
                    </span>
                  )}
                  <span
                    className={`text-sm leading-relaxed ${
                      isActive
                        ? "font-semibold text-white"
                        : isPast
                          ? "text-zinc-500"
                          : "text-zinc-300"
                    }`}
                  >
                    {line.text.length > 0 ? line.text : "♪"}
                  </span>
                </button>
              );
            })}
          </div>
        </div>
      )}
    </aside>
  );
}
