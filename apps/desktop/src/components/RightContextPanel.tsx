import { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Activity,
  ArrowDown,
  ArrowUp,
  FolderOpen,
  GripVertical,
  Info,
  ListMusic,
  Loader2,
  MicVocal,
  Radio,
  RefreshCw,
  Trash2,
  X,
} from "lucide-react";
import { formatDurationMs } from "../lib/format";
import { findActiveLyricIndex } from "../lib/lyrics";
import { sanitizeHexColor } from "../lib/ux";
import { useTwilitStore } from "../state/context";
import { useInterpolatedPosition } from "../state/useInterpolatedPosition";
import { ArtworkCover } from "./ArtworkCover";

const QUEUE_ROW_HEIGHT = 58;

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

export function RightContextPanel() {
  const { state, actions } = useTwilitStore();
  const { contextPanel, snapshot, lyrics, lyricsLoading } = state;
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [dragOverIndex, setDragOverIndex] = useState<number | null>(null);

  const track = snapshot.currentTrack;

  const virtualizer = useVirtualizer({
    count: state.queue.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => QUEUE_ROW_HEIGHT,
    overscan: 8,
  });

  const positionMs = useInterpolatedPosition(
    snapshot.positionMs,
    snapshot.durationMs,
    contextPanel === "lyrics" ? snapshot.state : "paused",
    track?.id ?? null,
  );

  const activeLyricIndex = useMemo(() => {
    if (lyrics === null) {
      return -1;
    }
    return findActiveLyricIndex(lyrics.lines, positionMs, lyrics.synced);
  }, [lyrics, positionMs]);

  const activeLineRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    if (contextPanel !== "lyrics" || activeLyricIndex < 0) {
      return;
    }
    activeLineRef.current?.scrollIntoView({
      behavior: "smooth",
      block: "center",
    });
  }, [contextPanel, activeLyricIndex]);

  if (contextPanel === "closed") {
    return null;
  }

  const isPlaying =
    snapshot.state === "playing" || snapshot.state === "buffering";

  return (
    <aside className="flex h-full w-72 shrink-0 flex-col border-l border-white/[0.08] bg-[#111115] max-md:fixed max-md:top-14 max-md:right-0 max-md:bottom-22 max-md:z-40 max-md:shadow-2xl lg:w-88">
      <div className="flex h-14 shrink-0 items-center justify-between gap-2 border-b border-white/[0.06] px-3">
        <div className="flex items-center gap-1 rounded-lg bg-white/[0.04] p-0.5">
          <button
            type="button"
            onClick={() => {
              actions.setContextPanel("queue");
            }}
            className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
              contextPanel === "queue"
                ? "bg-violet-500/25 text-violet-200"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <ListMusic className="h-3.5 w-3.5" />
            Queue
            <span className="tabular-nums opacity-75">{state.queue.length}</span>
          </button>
          <button
            type="button"
            onClick={() => {
              actions.setContextPanel("lyrics");
            }}
            className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
              contextPanel === "lyrics"
                ? "bg-violet-500/25 text-violet-200"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <MicVocal className="h-3.5 w-3.5" />
            Lyrics
          </button>
          <button
            type="button"
            onClick={() => {
              actions.setContextPanel("info");
            }}
            className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
              contextPanel === "info"
                ? "bg-violet-500/25 text-violet-200"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            <Info className="h-3.5 w-3.5" />
            Info
          </button>
        </div>

        <button
          type="button"
          aria-label="Close context panel"
          title="Close Panel (Escape)"
          onClick={() => {
            actions.setContextPanel("closed");
          }}
          className="rounded-md p-1 text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-white"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {contextPanel === "queue" && (
        <>
          <div className="flex shrink-0 items-center justify-between border-b border-white/[0.06] px-3.5 py-2">
            <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-zinc-300">
              <input
                type="checkbox"
                checked={state.autoplayRadio}
                onChange={(e) => {
                  void actions.setAutoplayRadio(e.target.checked);
                }}
                className="h-3.5 w-3.5 accent-violet-500"
              />
              <Radio className="h-3.5 w-3.5 text-violet-400" />
              <span>Autoplay Radio</span>
            </label>
            {state.queue.length > 0 && (
              <button
                type="button"
                onClick={() => {
                  void actions.clearQueue();
                }}
                className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-zinc-100"
              >
                <Trash2 className="h-3.5 w-3.5" />
                Clear
              </button>
            )}
          </div>

          {state.queue.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center p-6 text-center text-sm text-zinc-500">
              <ListMusic className="mb-2 h-8 w-8 text-zinc-600" />
              <p className="font-medium text-zinc-400">Your queue is empty</p>
              <p className="mt-1 text-xs text-zinc-500">
                Double-click any song or album to start listening.
              </p>
            </div>
          ) : (
            <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto p-2">
              <div
                style={{ height: `${String(virtualizer.getTotalSize())}px` }}
                className="relative w-full"
              >
                {virtualizer.getVirtualItems().map((vRow) => {
                  const item = state.queue[vRow.index];
                  if (item === undefined) {
                    return null;
                  }
                  const isActive = snapshot.currentIndex === vRow.index;
                  const isDropTarget =
                    dragIndex !== null &&
                    dragOverIndex === vRow.index &&
                    dragIndex !== vRow.index;

                  return (
                    <div
                      key={`${item.queueItemId}:${String(vRow.index)}`}
                      draggable
                      onDragStart={() => {
                        setDragIndex(vRow.index);
                        setDragOverIndex(vRow.index);
                      }}
                      onDragOver={(e) => {
                        e.preventDefault();
                        if (dragOverIndex !== vRow.index) {
                          setDragOverIndex(vRow.index);
                        }
                      }}
                      onDrop={(e) => {
                        e.preventDefault();
                        if (dragIndex !== null && dragIndex !== vRow.index) {
                          void actions.moveQueueItem(dragIndex, vRow.index);
                        }
                        setDragIndex(null);
                        setDragOverIndex(null);
                      }}
                      onDragEnd={() => {
                        setDragIndex(null);
                        setDragOverIndex(null);
                      }}
                      style={{
                        height: `${String(QUEUE_ROW_HEIGHT)}px`,
                        transform: `translateY(${String(vRow.start)}px)`,
                      }}
                      className={`group absolute top-0 left-0 flex w-full items-center gap-1.5 rounded-lg px-1.5 transition-colors ${
                        isActive
                          ? "bg-violet-500/15 ring-1 ring-violet-400/30"
                          : isDropTarget
                            ? "border-t-2 border-violet-400 bg-white/[0.06]"
                            : "hover:bg-white/[0.05]"
                      }`}
                    >
                      <span
                        title="Drag to reorder"
                        className="cursor-grab text-zinc-600 opacity-0 transition-opacity group-hover:opacity-100"
                      >
                        <GripVertical className="h-3.5 w-3.5" />
                      </span>

                      <button
                        type="button"
                        onClick={() => {
                          void actions.jumpToQueueItem(vRow.index);
                        }}
                        className="flex min-w-0 flex-1 items-center gap-2 text-left"
                      >
                        <ArtworkCover
                          artworkHash={item.track.artworkHash}
                          alt={item.track.album}
                          sizeClass="h-9 w-9"
                          roundedClass="rounded"
                        />
                        <div className="min-w-0 flex-1">
                          <p
                            title={item.track.title}
                            className={`truncate text-sm font-medium ${
                              isActive ? "text-violet-300" : "text-zinc-100"
                            }`}
                          >
                            {item.track.title}
                          </p>
                          <p
                            title={item.track.artist}
                            className="truncate text-xs text-zinc-400"
                          >
                            {item.track.artist}
                          </p>
                        </div>
                      </button>

                      <div className="flex shrink-0 items-center gap-0.5">
                        {isActive && (
                          <span className="mr-1 inline-flex h-3.5 items-end gap-[2px]">
                            <span
                              className={`w-[2px] rounded-full bg-violet-400 ${
                                isPlaying
                                  ? "twilit-eq-bar-1 h-3"
                                  : "h-1.5 opacity-80"
                              }`}
                            />
                            <span
                              className={`w-[2px] rounded-full bg-violet-400 ${
                                isPlaying
                                  ? "twilit-eq-bar-2 h-3.5"
                                  : "h-2.5 opacity-80"
                              }`}
                            />
                            <span
                              className={`w-[2px] rounded-full bg-violet-400 ${
                                isPlaying
                                  ? "twilit-eq-bar-3 h-2"
                                  : "h-1.5 opacity-80"
                              }`}
                            />
                          </span>
                        )}

                        <button
                          type="button"
                          aria-label={`Move ${item.track.title} up`}
                          disabled={vRow.index === 0}
                          onClick={() => {
                            void actions.moveQueueItem(
                              vRow.index,
                              vRow.index - 1,
                            );
                          }}
                          className="hidden rounded p-0.5 text-zinc-500 group-hover:block hover:text-zinc-200 disabled:hidden"
                        >
                          <ArrowUp className="h-3 w-3" />
                        </button>
                        <button
                          type="button"
                          aria-label={`Move ${item.track.title} down`}
                          disabled={vRow.index + 1 >= state.queue.length}
                          onClick={() => {
                            void actions.moveQueueItem(
                              vRow.index,
                              vRow.index + 1,
                            );
                          }}
                          className="hidden rounded p-0.5 text-zinc-500 group-hover:block hover:text-zinc-200 disabled:hidden"
                        >
                          <ArrowDown className="h-3 w-3" />
                        </button>

                        <span className="px-1 text-[11px] tabular-nums text-zinc-500">
                          {formatDurationMs(item.track.durationMs)}
                        </span>
                        <button
                          type="button"
                          aria-label={`Remove ${item.track.title} from queue`}
                          onClick={() => {
                            void actions.removeQueueItem(vRow.index);
                          }}
                          className="rounded p-1 text-zinc-500 opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 hover:bg-white/[0.08] hover:text-zinc-200"
                        >
                          <X className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </>
      )}

      {contextPanel === "lyrics" && (
        <>
          <div className="flex shrink-0 items-center justify-between border-b border-white/[0.06] px-4 py-2">
            <span className="text-[11px] text-zinc-400">
              {lyrics !== null ? sourceLabel(lyrics.source) : "Lyrics Engine"}
            </span>
            {track !== null && (
              <button
                type="button"
                aria-label="Reload lyrics"
                disabled={lyricsLoading}
                onClick={() => {
                  void actions.refreshTrackLyrics(track.id);
                }}
                className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs text-zinc-400 hover:bg-white/[0.06] hover:text-white disabled:opacity-40"
              >
                <RefreshCw
                  className={`h-3 w-3 ${lyricsLoading ? "animate-spin" : ""}`}
                />
                Reload
              </button>
            )}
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
            </div>
          ) : (
            <div className="min-h-0 flex-1 overflow-y-auto px-4 py-4">
              <div className="space-y-1.5 pb-12">
                {lyrics.lines.map((line, idx) => {
                  const isActive = idx === activeLyricIndex;
                  const isPast =
                    lyrics.synced &&
                    activeLyricIndex >= 0 &&
                    idx < activeLyricIndex;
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
        </>
      )}

      {contextPanel === "info" && (
        <div className="min-h-0 flex-1 overflow-y-auto p-4 text-xs">
          {track === null ? (
            <div className="flex h-full flex-col items-center justify-center p-4 text-center text-zinc-500">
              <Info className="mb-2 h-8 w-8 text-zinc-600" />
              <p className="font-medium text-zinc-400">No track active</p>
              <p className="mt-1 text-xs">
                Play any track or inspect rows via &ldquo;Track Info&rdquo; to
                view signal chain and audio metadata.
              </p>
            </div>
          ) : (
            <div className="space-y-4">
              <div className="flex items-center gap-3">
                <ArtworkCover
                  artworkHash={track.artworkHash}
                  alt={track.album}
                  sizeClass="h-16 w-16"
                  roundedClass="rounded-xl"
                  variant="album"
                />
                <div className="min-w-0">
                  <p className="truncate text-sm font-semibold text-white">
                    {track.title}
                  </p>
                  <p className="truncate text-zinc-400">{track.artist}</p>
                  <p className="truncate text-[11px] text-zinc-500">
                    {track.album}
                  </p>
                </div>
              </div>

              {(sanitizeHexColor(track.dominantColorHex) !== null ||
                sanitizeHexColor(track.secondaryColorHex) !== null) && (
                <div className="flex items-center justify-between rounded-xl border border-white/[0.06] bg-white/[0.02] px-3 py-2">
                  <span className="text-[11px] text-zinc-400">
                    Ambient Colors
                  </span>
                  <div className="flex items-center gap-2 font-mono text-[11px] text-zinc-300">
                    {sanitizeHexColor(track.dominantColorHex) !== null && (
                      <span
                        title={track.dominantColorHex ?? ""}
                        style={{
                          backgroundColor: track.dominantColorHex ?? undefined,
                        }}
                        className="h-4 w-4 rounded-full border border-white/25"
                      />
                    )}
                    {sanitizeHexColor(track.secondaryColorHex) !== null && (
                      <span
                        title={track.secondaryColorHex ?? ""}
                        style={{
                          backgroundColor: track.secondaryColorHex ?? undefined,
                        }}
                        className="h-4 w-4 rounded-full border border-white/25"
                      />
                    )}
                  </div>
                </div>
              )}

              {state.signalPath !== null && (
                <div className="space-y-1.5 rounded-xl border border-white/[0.06] bg-white/[0.02] p-3">
                  <div className="flex items-center gap-1.5 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
                    <Activity className="h-3.5 w-3.5 text-violet-400" />
                    Signal Path
                  </div>
                  <p className="text-zinc-200">
                    {state.signalPath.sourceFormat.toUpperCase()} &rarr;{" "}
                    {state.signalPath.resamplerMode}
                  </p>
                  <p className="text-[11px] text-zinc-400">
                    DSP: {state.signalPath.dspSummary}
                  </p>
                  <p className="text-[11px] text-zinc-400">
                    Out: {(state.signalPath.outputSampleRateHz / 1000).toFixed(1)} kHz (
                    {state.signalPath.backend.toUpperCase()})
                  </p>
                </div>
              )}

              <div className="space-y-2 rounded-xl border border-white/[0.06] bg-white/[0.02] p-3">
                <div className="flex justify-between">
                  <span className="text-zinc-500">Genre</span>
                  <span className="text-zinc-200">{track.genre ?? "—"}</span>
                </div>
                <div className="flex justify-between">
                  <span className="text-zinc-500">Year</span>
                  <span className="tabular-nums text-zinc-200">
                    {track.year ?? "—"}
                  </span>
                </div>
                <div className="flex justify-between">
                  <span className="text-zinc-500">Format</span>
                  <span className="text-zinc-200 uppercase">
                    {track.format}
                  </span>
                </div>
                {track.filePath.length > 0 && (
                  <p className="border-t border-white/[0.06] pt-2 break-all font-mono text-[10px] text-zinc-400">
                    {track.filePath}
                  </p>
                )}
              </div>

              <div className="flex flex-col gap-2">
                <button
                  type="button"
                  onClick={() => {
                    actions.openTrackInspector(track);
                  }}
                  className="inline-flex h-8 w-full items-center justify-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs font-medium text-zinc-200 hover:bg-[#222229]"
                >
                  <Info className="h-3.5 w-3.5" />
                  Open Metadata Inspector
                </button>
                {track.filePath.length > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      void actions.revealInFileManager(track.filePath);
                    }}
                    className="inline-flex h-8 w-full items-center justify-center gap-1.5 rounded-lg bg-violet-500/20 px-3 text-xs font-medium text-violet-200 hover:bg-violet-500/30"
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                    Reveal in File Manager
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </aside>
  );
}
