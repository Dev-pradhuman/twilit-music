import { useEffect, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Disc3, FolderOpen, Play } from "lucide-react";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";

interface GridMetrics {
  cols: number;
  rowHeight: number;
}

const SKELETON_CARDS = [0, 1, 2, 3, 4, 5, 6, 7];

function measureGrid(width: number): GridMetrics {
  let cols = 2;
  if (width >= 1200) cols = 6;
  else if (width >= 960) cols = 5;
  else if (width >= 720) cols = 4;
  else if (width >= 480) cols = 3;

  const horizontalPadding = 48;
  const totalGaps = (cols - 1) * 16;
  const cardWidth = Math.max(120, (width - horizontalPadding - totalGaps) / cols);
  const rowHeight = Math.ceil(cardWidth + 78);
  return { cols, rowHeight };
}

export function AlbumsView() {
  const { state, actions } = useTwilitStore();
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const [grid, setGrid] = useState<GridMetrics>({ cols: 4, rowHeight: 248 });

  useEffect(() => {
    const el = scrollRef.current;
    if (el === null) {
      return;
    }
    setGrid(measureGrid(el.clientWidth));
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (entry !== undefined) {
        setGrid(measureGrid(entry.contentRect.width));
      }
    });
    observer.observe(el);
    return () => {
      observer.disconnect();
    };
  }, []);

  const rowCount = Math.ceil(state.albums.length / grid.cols);
  const virtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => grid.rowHeight,
    overscan: 4,
  });

  useEffect(() => {
    virtualizer.measure();
  }, [grid.rowHeight, virtualizer]);

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="shrink-0 border-b border-white/[0.06] px-4 py-4 sm:px-6 sm:py-5">
        <h1 className="text-xl font-semibold tracking-tight text-white">
          Albums
        </h1>
        <p className="mt-0.5 text-xs tabular-nums text-zinc-400">
          {state.albums.length.toLocaleString()} indexed albums
        </p>
      </div>

      {!state.initialized && state.albums.length === 0 ? (
        <div className="grid grid-cols-2 gap-4 overflow-hidden p-4 sm:grid-cols-3 sm:p-6 md:grid-cols-4">
          {SKELETON_CARDS.map((idx) => (
            <div
              key={idx}
              className="animate-pulse rounded-xl border border-white/[0.06] bg-[#111115] p-3"
            >
              <div className="aspect-square w-full rounded-lg bg-white/[0.06]" />
              <div className="mt-2.5 h-3.5 w-3/4 rounded bg-white/[0.08]" />
              <div className="mt-1.5 h-2.5 w-1/2 rounded bg-white/[0.05]" />
            </div>
          ))}
        </div>
      ) : state.albums.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center p-6 text-center">
          <Disc3 className="mb-2.5 h-8 w-8 text-zinc-600" />
          <p className="text-sm font-medium text-zinc-300">No albums indexed</p>
          <p className="mt-1 text-xs text-zinc-500">
            Scan a music folder to browse albums and cover art.
          </p>
          <button
            type="button"
            onClick={() => {
              actions.setNav({ kind: "folders" });
            }}
            className="mt-4 inline-flex items-center gap-2 rounded-lg bg-violet-500 px-4 py-2 text-xs font-semibold text-white transition-colors hover:bg-violet-400"
          >
            <FolderOpen className="h-4 w-4" />
            Manage Music Folders
          </button>
        </div>
      ) : (
        <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto p-4 sm:p-6">
          <div
            style={{ height: `${String(virtualizer.getTotalSize())}px` }}
            className="relative w-full"
          >
            {virtualizer.getVirtualItems().map((vRow) => {
              const startIdx = vRow.index * grid.cols;
              const rowAlbums = state.albums.slice(startIdx, startIdx + grid.cols);
              return (
                <div
                  key={vRow.index}
                  style={{
                    height: `${String(grid.rowHeight)}px`,
                    transform: `translateY(${String(vRow.start)}px)`,
                    gridTemplateColumns: `repeat(${String(grid.cols)}, minmax(0, 1fr))`,
                  }}
                  className="absolute top-0 left-0 grid w-full gap-4 pb-4"
                >
                  {rowAlbums.map((album) => (
                    <div
                      key={album.id}
                      className="group relative flex flex-col rounded-xl border border-white/[0.06] bg-[#111115] p-3 text-left transition-colors hover:border-white/[0.14] hover:bg-[#18181d]"
                    >
                      <button
                        type="button"
                        onClick={() => {
                          actions.openAlbum(album);
                        }}
                        className="flex min-w-0 flex-1 flex-col text-left focus:outline-none"
                      >
                        <div className="relative aspect-square w-full overflow-hidden rounded-lg">
                          <ArtworkCover
                            artworkHash={album.artworkHash}
                            alt={album.title}
                            sizeClass="h-full w-full"
                            roundedClass="rounded-lg"
                            variant="album"
                            iconClassName="h-10 w-10"
                          />
                        </div>
                        <p
                          title={album.title}
                          className="mt-2.5 w-full truncate text-sm font-medium text-zinc-100 group-hover:text-white"
                        >
                          {album.title}
                        </p>
                        <p
                          title={`${album.artist}${album.year !== null ? ` · ${String(album.year)}` : ""}`}
                          className="mt-0.5 w-full truncate text-xs text-zinc-400"
                        >
                          {album.artist}
                          {album.year !== null ? ` · ${String(album.year)}` : ""}
                        </p>
                      </button>

                      <button
                        type="button"
                        aria-label={`Play ${album.title}`}
                        title={`Play ${album.title}`}
                        onClick={(e) => {
                          e.stopPropagation();
                          void actions.playAlbum(album.id);
                        }}
                        className="absolute right-5 bottom-16 flex h-9 w-9 translate-y-1 items-center justify-center rounded-full bg-violet-500 text-white opacity-0 shadow-lg transition-all duration-150 group-hover:translate-y-0 group-hover:opacity-100 focus-visible:translate-y-0 focus-visible:opacity-100 hover:scale-105 hover:bg-violet-400 active:scale-95"
                      >
                        <Play className="ml-0.5 h-4 w-4 fill-current" />
                      </button>
                    </div>
                  ))}
                </div>
              );
            })}
          </div>
        </div>
      )}
    </section>
  );
}
