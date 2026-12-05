import { Download, FolderOpen, Heart, Music, Play, Shuffle } from "lucide-react";
import { useMemo, useState } from "react";
import type { CanonicalTrack, TrackSort } from "../bindings";
import { useTwilitStore } from "../state/context";
import { TrackTable } from "./TrackTable";

const SORT_OPTIONS: Array<{ value: TrackSort; label: string }> = [
  { value: "titleAsc", label: "Title (A-Z)" },
  { value: "artistAsc", label: "Artist" },
  { value: "albumAsc", label: "Album" },
  { value: "recentlyAddedDesc", label: "Recently Added" },
];

type SongFilter = "all" | "lossless" | "liked" | "hires" | `genre:${string}`;

function isLosslessTrack(track: CanonicalTrack): boolean {
  return track.format === "flac" || track.format === "wav";
}

function isHiResTrack(track: CanonicalTrack): boolean {
  return (track.sampleRateHz ?? 0) >= 48_000;
}

export function SongsView() {
  const { state, actions } = useTwilitStore();
  const [activeFilter, setActiveFilter] = useState<SongFilter>("all");

  const topGenres = useMemo(() => {
    const counts = new Map<string, number>();
    for (const track of state.tracks) {
      const g = track.genre?.trim();
      if (g !== undefined && g.length > 0) {
        counts.set(g, (counts.get(g) ?? 0) + 1);
      }
    }
    return Array.from(counts.entries())
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, 4)
      .map(([genre]) => genre);
  }, [state.tracks]);

  const filteredTracks = useMemo(() => {
    if (activeFilter === "all") {
      return state.tracks;
    }
    if (activeFilter === "lossless") {
      return state.tracks.filter(isLosslessTrack);
    }
    if (activeFilter === "liked") {
      return state.tracks.filter((t) => t.isLiked);
    }
    if (activeFilter === "hires") {
      return state.tracks.filter(isHiResTrack);
    }
    const genreTarget = activeFilter.slice("genre:".length);
    return state.tracks.filter((t) => t.genre?.trim() === genreTarget);
  }, [state.tracks, activeFilter]);

  const effectiveFilter: SongFilter =
    activeFilter.startsWith("genre:") &&
    !topGenres.includes(activeFilter.slice("genre:".length))
      ? "all"
      : activeFilter;

  const trackIds = filteredTracks.map((t) => t.id);
  const totalIndexed = state.dbHealth?.trackCount ?? state.tracks.length;

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-white/[0.06] px-4 py-4 sm:px-6 sm:py-5">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-white">
            All Songs
          </h1>
          <p className="mt-0.5 text-xs tabular-nums text-zinc-400">
            {filteredTracks.length.toLocaleString()}
            {effectiveFilter !== "all"
              ? ` filtered of ${state.tracks.length.toLocaleString()}`
              : state.libraryLoadingMore && totalIndexed > state.tracks.length
                ? ` of ${totalIndexed.toLocaleString()} loading...`
                : " local tracks"}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => {
              void actions.importPlaylistM3u8();
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#222229]"
            title="Import .m3u or .m3u8 playlist"
          >
            <Download className="h-3.5 w-3.5 text-zinc-400" />
            Import M3U8
          </button>

          <select
            aria-label="Sort tracks"
            value={state.sort}
            onChange={(e) => {
              actions.setSort(e.target.value as TrackSort);
            }}
            className="h-9 rounded-lg border border-white/[0.08] bg-[#18181d] px-3 text-xs font-medium text-zinc-200 outline-none focus:border-violet-400/50"
          >
            {SORT_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>
                Sort: {opt.label}
              </option>
            ))}
          </select>

          <button
            type="button"
            disabled={trackIds.length === 0}
            onClick={() => {
              void actions.playTracks(trackIds, 0);
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-3.5 text-xs font-semibold text-white transition-colors hover:bg-violet-400 disabled:opacity-40"
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            Play All
          </button>

          <button
            type="button"
            disabled={trackIds.length === 0}
            onClick={() => {
              void actions.playShuffled(trackIds);
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3.5 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#222229] disabled:opacity-40"
          >
            <Shuffle className="h-3.5 w-3.5" />
            Shuffle
          </button>
        </div>

        {state.tracks.length > 0 && (
          <div className="flex w-full flex-wrap items-center gap-1.5 pt-1">
            {(
              [
                ["all", "All"],
                ["lossless", "Lossless (FLAC/WAV)"],
                ["hires", "48kHz+"],
                ["liked", "Liked"],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                onClick={() => {
                  setActiveFilter(key);
                }}
                className={`rounded-full px-3 py-1 text-[11px] font-medium transition-colors ${
                  effectiveFilter === key
                    ? "bg-violet-500 text-white"
                    : "border border-white/[0.08] bg-[#16161b] text-zinc-400 hover:text-zinc-100"
                }`}
              >
                {label}
              </button>
            ))}
            {topGenres.map((genre) => {
              const key: SongFilter = `genre:${genre}`;
              return (
                <button
                  key={genre}
                  type="button"
                  onClick={() => {
                    setActiveFilter(key);
                  }}
                  className={`rounded-full px-3 py-1 text-[11px] font-medium transition-colors ${
                    effectiveFilter === key
                      ? "bg-violet-500 text-white"
                      : "border border-white/[0.08] bg-[#16161b] text-zinc-400 hover:text-zinc-100"
                  }`}
                >
                  {genre}
                </button>
              );
            })}
          </div>
        )}
      </div>

      <TrackTable
        tracks={filteredTracks}
        loading={!state.initialized}
        emptyState={
          effectiveFilter !== "all" ? (
            <div className="max-w-sm text-center">
              <p className="text-sm font-medium text-zinc-300">
                No tracks match this filter
              </p>
              <button
                type="button"
                onClick={() => {
                  setActiveFilter("all");
                }}
                className="mt-3 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 py-1.5 text-xs text-violet-300 hover:bg-[#222229]"
              >
                Reset Filter
              </button>
            </div>
          ) : (
          <div className="max-w-sm text-center">
            <div className="mx-auto mb-3 flex h-12 w-12 items-center justify-center rounded-2xl border border-white/[0.08] bg-[#18181d] text-violet-400">
              <Music className="h-6 w-6" />
            </div>
            <h2 className="text-base font-semibold text-zinc-100">
              Your local library is empty
            </h2>
            <p className="mt-1.5 text-xs leading-relaxed text-zinc-400">
              Add a local music directory containing MP3, FLAC, WAV, M4A, or Ogg
              files to start listening offline.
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
          )
        }
      />
    </section>
  );
}

export function LikedView() {
  const { state, actions } = useTwilitStore();
  const trackIds = state.likedTracks.map((t) => t.id);

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-white/[0.06] px-4 py-4 sm:px-6 sm:py-5">
        <div className="flex items-center gap-3.5">
          <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-gradient-to-br from-violet-500/30 to-indigo-500/20 text-violet-300 ring-1 ring-violet-400/30">
            <Heart className="h-5 w-5 fill-current" />
          </div>
          <div>
            <h1 className="text-xl font-semibold tracking-tight text-white">
              Liked Songs
            </h1>
            <p className="mt-0.5 text-xs tabular-nums text-zinc-400">
              {state.likedTracks.length.toLocaleString()} favorite tracks
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2.5">
          <button
            type="button"
            disabled={trackIds.length === 0}
            onClick={() => {
              void actions.playTracks(trackIds, 0);
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-3.5 text-xs font-semibold text-white transition-colors hover:bg-violet-400 disabled:opacity-40"
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            Play Liked
          </button>
          <button
            type="button"
            disabled={trackIds.length === 0}
            onClick={() => {
              void actions.playShuffled(trackIds);
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3.5 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#222229] disabled:opacity-40"
          >
            <Shuffle className="h-3.5 w-3.5" />
            Shuffle
          </button>
        </div>
      </div>

      <TrackTable
        tracks={state.likedTracks}
        loading={!state.initialized}
        emptyState={
          <div className="max-w-sm text-center">
            <Heart className="mx-auto mb-2.5 h-8 w-8 text-zinc-600" />
            <p className="text-sm font-medium text-zinc-300">
              No liked songs yet
            </p>
            <p className="mt-1 text-xs text-zinc-500">
              Click the heart icon on any track or in the player bar to save
              favorites here.
            </p>
          </div>
        }
      />
    </section>
  );
}
