import { Loader2, Mic2, Search, X } from "lucide-react";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";
import { TrackTable } from "./TrackTable";

export function SearchView({ query }: { query: string }) {
  const { state, actions } = useTwilitStore();
  const { searchResults } = state;

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-white/[0.06] px-4 py-4 sm:px-6">
        <div className="flex min-w-0 items-center gap-2.5">
          <Search className="h-4 w-4 shrink-0 text-violet-400" />
          <h1 className="truncate text-lg font-semibold text-white">
            Results for &ldquo;{query}&rdquo;
          </h1>
          {searchResults.loading && (
            <Loader2 className="h-4 w-4 shrink-0 animate-spin text-zinc-400" />
          )}
        </div>
        <div className="flex items-center gap-3">
          <span className="text-xs tabular-nums text-zinc-500">
            {searchResults.tracks.length}
            {searchResults.hasMoreTracks ? "+" : ""} tracks ·{" "}
            {searchResults.albums.length} albums ·{" "}
            {searchResults.artists.length} artists
          </span>
          {searchResults.hasMoreTracks && (
            <button
              type="button"
              disabled={searchResults.loading}
              onClick={actions.searchMore}
              className="rounded-lg border border-white/[0.1] bg-[#18181d] px-2.5 py-1 text-xs font-medium text-violet-300 transition-colors hover:bg-[#222229] disabled:opacity-40"
            >
              Show More
            </button>
          )}
        </div>
      </div>

      {(searchResults.artists.length > 0 || searchResults.albums.length > 0) && (
        <div className="shrink-0 space-y-4 border-b border-white/[0.06] bg-[#0c0c10] px-4 py-4 sm:px-6">
          {searchResults.artists.length > 0 && (
            <div>
              <p className="mb-2 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
                Artists
              </p>
              <div className="flex flex-wrap gap-2">
                {searchResults.artists.slice(0, 8).map((artist) => (
                  <button
                    key={artist.id}
                    type="button"
                    onClick={() => {
                      actions.openArtist(artist);
                    }}
                    className="inline-flex items-center gap-2 rounded-full border border-white/[0.08] bg-[#18181d] px-3 py-1.5 text-xs font-medium text-zinc-200 transition-colors hover:border-white/[0.16] hover:bg-[#222229]"
                  >
                    <Mic2 className="h-3.5 w-3.5 text-violet-400" />
                    <span title={artist.name}>{artist.name}</span>
                  </button>
                ))}
              </div>
            </div>
          )}

          {searchResults.albums.length > 0 && (
            <div>
              <p className="mb-2 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
                Albums
              </p>
              <div className="flex gap-3 overflow-x-auto pb-1">
                {searchResults.albums.slice(0, 12).map((album) => (
                  <button
                    key={album.id}
                    type="button"
                    onClick={() => {
                      actions.openAlbum(album);
                    }}
                    className="flex w-44 shrink-0 items-center gap-2.5 rounded-lg border border-white/[0.07] bg-[#141419] p-2 text-left transition-colors hover:border-white/[0.15] hover:bg-[#1c1c23]"
                  >
                    <ArtworkCover
                      artworkHash={album.artworkHash}
                      alt={album.title}
                      sizeClass="h-10 w-10"
                      roundedClass="rounded"
                      variant="album"
                    />
                    <div className="min-w-0 flex-1">
                      <p
                        title={album.title}
                        className="truncate text-xs font-medium text-zinc-100"
                      >
                        {album.title}
                      </p>
                      <p
                        title={album.artist}
                        className="truncate text-[11px] text-zinc-400"
                      >
                        {album.artist}
                      </p>
                    </div>
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
      )}

      <TrackTable
        tracks={searchResults.tracks}
        loading={searchResults.loading && searchResults.tracks.length === 0}
        emptyState={
          <div className="max-w-sm text-center">
            <Search className="mx-auto mb-2.5 h-8 w-8 text-zinc-600" />
            <p className="text-sm font-medium text-zinc-300">
              No matches for &ldquo;{query}&rdquo;
            </p>
            <p className="mt-1 text-xs text-zinc-500">
              Try fewer keywords or clear search to return to your library.
            </p>
            <button
              type="button"
              onClick={actions.clearSearch}
              className="mt-4 inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3.5 py-1.5 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#222229]"
            >
              <X className="h-3.5 w-3.5" />
              Clear Search Filters
            </button>
          </div>
        }
      />
    </section>
  );
}
