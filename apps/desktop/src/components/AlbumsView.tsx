import { useEffect, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Disc3 } from "lucide-react";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";

interface GridMetrics {
  cols: number;
  rowHeight: number;
}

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
      <div className="shrink-0 border-b border-white/[0.06] px-6 py-5">
        <h1 className="text-xl font-semibold tracking-tight text-white">
          Albums
        </h1>
        <p className="mt-0.5 text-xs tabular-nums text-zinc-400">
          {state.albums.length.toLocaleString()} indexed albums
        </p>
      </div>

      {state.albums.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center p-6 text-center">
          <Disc3 className="mb-2.5 h-8 w-8 text-zinc-600" />
          <p className="text-sm font-medium text-zinc-300">No albums indexed</p>
          <p className="mt-1 text-xs text-zinc-500">
            Scan a music folder to browse albums and cover art.
          </p>
        </div>
      ) : (
        <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto p-6">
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
                    <button
                      key={album.id}
                      type="button"
                      onClick={() => {
                        actions.openAlbum(album);
                      }}
                      className="group flex flex-col rounded-xl border border-white/[0.06] bg-[#111115] p-3 text-left transition-colors hover:border-white/[0.14] hover:bg-[#18181d]"
                    >
                      <div className="aspect-square w-full overflow-hidden rounded-lg">
                        <ArtworkCover
                          artworkHash={album.artworkHash}
                          alt={album.title}
                          sizeClass="h-full w-full"
                          roundedClass="rounded-lg"
                          variant="album"
                          iconClassName="h-10 w-10"
                        />
                      </div>
                      <p className="mt-2.5 truncate text-sm font-medium text-zinc-100 group-hover:text-white">
                        {album.title}
                      </p>
                      <p className="mt-0.5 truncate text-xs text-zinc-400">
                        {album.artist}
                        {album.year !== null ? ` · ${String(album.year)}` : ""}
                      </p>
                    </button>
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
