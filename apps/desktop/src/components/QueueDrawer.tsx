import { useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ListMusic, Trash2, X } from "lucide-react";
import { formatDurationMs } from "../lib/format";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";

const QUEUE_ROW_HEIGHT = 56;

export function QueueDrawer() {
  const { state, actions } = useTwilitStore();
  const scrollRef = useRef<HTMLDivElement | null>(null);

  const virtualizer = useVirtualizer({
    count: state.queue.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => QUEUE_ROW_HEIGHT,
    overscan: 8,
  });

  if (!state.queueOpen) {
    return null;
  }

  const isPlaying =
    state.snapshot.state === "playing" || state.snapshot.state === "buffering";

  return (
    <aside className="flex h-full w-72 shrink-0 flex-col border-l border-white/[0.08] bg-[#111115] max-md:fixed max-md:top-14 max-md:right-0 max-md:bottom-22 max-md:z-40 max-md:shadow-2xl lg:w-88">
      <div className="flex h-14 shrink-0 items-center justify-between border-b border-white/[0.06] px-4">
        <div className="flex items-center gap-2">
          <ListMusic className="h-4 w-4 text-violet-400" />
          <h2 className="text-sm font-semibold text-zinc-100">Queue</h2>
          <span className="rounded-full bg-white/[0.07] px-2 py-0.5 text-[11px] tabular-nums text-zinc-400">
            {state.queue.length}
          </span>
        </div>

        <div className="flex items-center gap-1">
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
          <button
            type="button"
            aria-label="Close queue drawer"
            title="Close Queue (Escape)"
            onClick={() => {
              actions.toggleQueue(false);
            }}
            className="rounded-md p-1 text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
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
              const isActive = state.snapshot.currentIndex === vRow.index;
              return (
                <div
                  key={`${item.queueItemId}:${String(vRow.index)}`}
                  style={{
                    height: `${String(QUEUE_ROW_HEIGHT)}px`,
                    transform: `translateY(${String(vRow.start)}px)`,
                  }}
                  className={`group absolute top-0 left-0 flex w-full items-center gap-2.5 rounded-lg px-2 transition-colors ${
                    isActive
                      ? "bg-violet-500/15 ring-1 ring-violet-400/30"
                      : "hover:bg-white/[0.05]"
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => {
                      void actions.jumpToQueueItem(vRow.index);
                    }}
                    className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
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

                  <div className="flex shrink-0 items-center gap-1.5">
                    {isActive && (
                      <span className="inline-flex h-3.5 items-end gap-[2px]">
                        <span
                          className={`w-[2px] rounded-full bg-violet-400 ${
                            isPlaying ? "twilit-eq-bar-1 h-3" : "h-1.5 opacity-80"
                          }`}
                        />
                        <span
                          className={`w-[2px] rounded-full bg-violet-400 ${
                            isPlaying ? "twilit-eq-bar-2 h-3.5" : "h-2.5 opacity-80"
                          }`}
                        />
                        <span
                          className={`w-[2px] rounded-full bg-violet-400 ${
                            isPlaying ? "twilit-eq-bar-3 h-2" : "h-1.5 opacity-80"
                          }`}
                        />
                      </span>
                    )}
                    <span className="text-[11px] tabular-nums text-zinc-500">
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
    </aside>
  );
}
