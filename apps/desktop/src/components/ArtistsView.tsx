import { useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronRight, Mic2 } from "lucide-react";
import { useTwilitStore } from "../state/context";

const ARTIST_ROW_HEIGHT = 60;

export function ArtistsView() {
  const { state, actions } = useTwilitStore();
  const scrollRef = useRef<HTMLDivElement | null>(null);

  const virtualizer = useVirtualizer({
    count: state.artists.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ARTIST_ROW_HEIGHT,
    overscan: 10,
  });

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="shrink-0 border-b border-white/[0.06] px-6 py-5">
        <h1 className="text-xl font-semibold tracking-tight text-white">
          Artists
        </h1>
        <p className="mt-0.5 text-xs tabular-nums text-zinc-400">
          {state.artists.length.toLocaleString()} artists in library
        </p>
      </div>

      {state.artists.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center p-6 text-center">
          <Mic2 className="mb-2.5 h-8 w-8 text-zinc-600" />
          <p className="text-sm font-medium text-zinc-300">
            No artists indexed
          </p>
          <p className="mt-1 text-xs text-zinc-500">
            Add and scan local folders to explore your artist directory.
          </p>
        </div>
      ) : (
        <div ref={scrollRef} className="min-h-0 flex-1 overflow-y-auto px-6 py-4">
          <div
            style={{ height: `${String(virtualizer.getTotalSize())}px` }}
            className="relative w-full"
          >
            {virtualizer.getVirtualItems().map((vRow) => {
              const artist = state.artists[vRow.index];
              if (artist === undefined) {
                return null;
              }
              return (
                <button
                  key={artist.id}
                  type="button"
                  style={{
                    height: `${String(ARTIST_ROW_HEIGHT)}px`,
                    transform: `translateY(${String(vRow.start)}px)`,
                  }}
                  onClick={() => {
                    actions.openArtist(artist);
                  }}
                  className="group absolute top-0 left-0 flex w-full items-center justify-between rounded-xl border border-transparent px-3 transition-colors hover:border-white/[0.08] hover:bg-[#18181d]"
                >
                  <div className="flex min-w-0 items-center gap-3.5">
                    <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full border border-white/[0.08] bg-[#18181d] text-zinc-400 group-hover:text-violet-300">
                      <Mic2 className="h-4 w-4" />
                    </div>
                    <div className="min-w-0 text-left">
                      <p className="truncate text-sm font-medium text-zinc-100">
                        {artist.name}
                      </p>
                      <p className="text-xs tabular-nums text-zinc-500">
                        {artist.albumCount}{" "}
                        {artist.albumCount === 1 ? "album" : "albums"} ·{" "}
                        {artist.trackCount}{" "}
                        {artist.trackCount === 1 ? "track" : "tracks"}
                      </p>
                    </div>
                  </div>
                  <ChevronRight className="h-4 w-4 shrink-0 text-zinc-600 transition-transform group-hover:translate-x-0.5 group-hover:text-zinc-300" />
                </button>
              );
            })}
          </div>
        </div>
      )}
    </section>
  );
}
