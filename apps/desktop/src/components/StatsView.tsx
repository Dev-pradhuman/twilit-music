import { BarChart3, Clock, Disc3, Mic2, Play, RefreshCw } from "lucide-react";
import { formatDurationMs, formatTotalDuration } from "../lib/format";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";

const WINDOW_OPTIONS: ReadonlyArray<{ label: string; days: number | null }> = [
  { label: "7 Days", days: 7 },
  { label: "30 Days", days: 30 },
  { label: "All Time", days: null },
];

export function StatsView() {
  const { state, actions } = useTwilitStore();
  const { stats, statsWindowDays, statsLoading } = state;

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-y-auto p-4 sm:p-6">
      <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.06] pb-5">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-white">
            Listening Insights
          </h1>
          <p className="mt-1 text-xs text-zinc-400">
            100% local SQLite playback history analytics recorded on this device.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <div className="flex rounded-lg border border-white/[0.08] bg-[#141419] p-0.5">
            {WINDOW_OPTIONS.map((opt) => {
              const active = statsWindowDays === opt.days;
              return (
                <button
                  key={opt.label}
                  type="button"
                  onClick={() => {
                    actions.setStatsWindowDays(opt.days);
                  }}
                  className={`rounded-md px-3 py-1.5 text-xs font-medium transition-colors ${
                    active
                      ? "bg-violet-500 text-white"
                      : "text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>

          <button
            type="button"
            disabled={statsLoading}
            onClick={() => {
              void actions.refreshStats(statsWindowDays);
            }}
            title="Refresh Insights"
            className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#18181d] px-3 text-xs text-zinc-300 hover:bg-[#222229] disabled:opacity-50"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${statsLoading ? "animate-spin" : ""}`}
            />
            Refresh
          </button>
        </div>
      </div>

      {/* Summary KPI cards */}
      <div className="mt-5 grid gap-4 sm:grid-cols-2">
        <div className="flex items-center gap-4 rounded-xl border border-white/[0.07] bg-[#111115] p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-violet-500/15 text-violet-300">
            <BarChart3 className="h-5 w-5" />
          </div>
          <div>
            <p className="text-xs font-medium text-zinc-400">Total Plays</p>
            <p className="mt-0.5 text-2xl font-bold tracking-tight text-white tabular-nums">
              {(stats?.totalPlays ?? 0).toLocaleString()}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-4 rounded-xl border border-white/[0.07] bg-[#111115] p-5">
          <div className="flex h-11 w-11 items-center justify-center rounded-xl bg-emerald-500/15 text-emerald-300">
            <Clock className="h-5 w-5" />
          </div>
          <div>
            <p className="text-xs font-medium text-zinc-400">
              Time Listened
            </p>
            <p className="mt-0.5 text-2xl font-bold tracking-tight text-white tabular-nums">
              {formatTotalDuration(stats?.totalDurationMs ?? 0)}
            </p>
          </div>
        </div>
      </div>

      {statsLoading && stats === null ? (
        <div className="mt-6 grid gap-5 lg:grid-cols-3">
          {[0, 1, 2].map((col) => (
            <div
              key={col}
              className="space-y-3 rounded-xl border border-white/[0.07] bg-[#111115] p-4"
            >
              <div className="h-3 w-24 animate-pulse rounded bg-white/[0.08]" />
              {[0, 1, 2, 3].map((row) => (
                <div
                  key={row}
                  className="h-10 animate-pulse rounded-lg bg-white/[0.04]"
                />
              ))}
            </div>
          ))}
        </div>
      ) : (stats?.totalPlays ?? 0) === 0 ? (
        <div className="mt-8 flex flex-1 flex-col items-center justify-center rounded-xl border border-dashed border-white/[0.08] p-10 text-center">
          <BarChart3 className="mb-2 h-8 w-8 text-zinc-600" />
          <p className="text-sm font-medium text-zinc-300">
            No plays recorded in this window yet
          </p>
          <p className="mt-1 text-xs text-zinc-500">
            Plays record automatically once you listen to at least 30s or 50% of
            a local track.
          </p>
        </div>
      ) : (
        <div className="mt-6 grid gap-5 lg:grid-cols-3">
          {/* Top Tracks */}
          <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-4">
            <h2 className="mb-3 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
              Top Tracks
            </h2>
            <div className="space-y-2">
              {stats?.topTracks.map((entry, idx) => (
                <button
                  key={entry.track.id}
                  type="button"
                  onClick={() => {
                    void actions.playTracks(
                      stats.topTracks.map((t) => t.track.id),
                      idx,
                    );
                  }}
                  className="group flex w-full items-center gap-3 rounded-lg p-2 text-left transition-colors hover:bg-white/[0.05]"
                >
                  <span className="w-5 text-center font-mono text-xs text-zinc-500 tabular-nums">
                    {idx + 1}
                  </span>
                  <ArtworkCover
                    artworkHash={entry.track.artworkHash}
                    alt={entry.track.album}
                    sizeClass="h-9 w-9"
                  />
                  <div className="min-w-0 flex-1">
                    <p
                      title={entry.track.title}
                      className="truncate text-xs font-medium text-zinc-100"
                    >
                      {entry.track.title}
                    </p>
                    <p
                      title={entry.track.artist}
                      className="truncate text-[11px] text-zinc-400"
                    >
                      {entry.track.artist} ·{" "}
                      {formatDurationMs(entry.track.durationMs)}
                    </p>
                  </div>
                  <div className="flex items-center gap-1.5 text-right">
                    <span className="text-xs font-semibold text-violet-300 tabular-nums">
                      {entry.playCount}x
                    </span>
                    <Play className="hidden h-3.5 w-3.5 fill-current text-zinc-300 group-hover:block" />
                  </div>
                </button>
              ))}
            </div>
          </div>

          {/* Top Artists */}
          <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-4">
            <h2 className="mb-3 flex items-center gap-1.5 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
              <Mic2 className="h-3.5 w-3.5" />
              Top Artists
            </h2>
            <div className="space-y-2">
              {stats?.topArtists.map((entry, idx) => (
                <div
                  key={entry.artist}
                  className="flex items-center justify-between gap-3 rounded-lg px-2.5 py-2"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="w-5 text-center font-mono text-xs text-zinc-500 tabular-nums">
                      {idx + 1}
                    </span>
                    <div className="min-w-0">
                      <p
                        title={entry.artist}
                        className="truncate text-xs font-medium text-zinc-100"
                      >
                        {entry.artist}
                      </p>
                      <p className="text-[11px] text-zinc-400">
                        {formatTotalDuration(entry.totalPlayedMs)}
                      </p>
                    </div>
                  </div>
                  <span className="shrink-0 text-xs font-semibold text-violet-300 tabular-nums">
                    {entry.playCount} plays
                  </span>
                </div>
              ))}
            </div>
          </div>

          {/* Top Albums */}
          <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-4">
            <h2 className="mb-3 flex items-center gap-1.5 text-xs font-semibold tracking-wider text-zinc-400 uppercase">
              <Disc3 className="h-3.5 w-3.5" />
              Top Albums
            </h2>
            <div className="space-y-2">
              {stats?.topAlbums.map((entry, idx) => (
                <div
                  key={`${entry.album}:${entry.artist}`}
                  className="flex items-center gap-3 rounded-lg px-2 py-2"
                >
                  <span className="w-5 text-center font-mono text-xs text-zinc-500 tabular-nums">
                    {idx + 1}
                  </span>
                  <ArtworkCover
                    artworkHash={entry.artworkHash}
                    alt={entry.album}
                    sizeClass="h-9 w-9"
                    variant="album"
                  />
                  <div className="min-w-0 flex-1">
                    <p
                      title={entry.album}
                      className="truncate text-xs font-medium text-zinc-100"
                    >
                      {entry.album}
                    </p>
                    <p
                      title={entry.artist}
                      className="truncate text-[11px] text-zinc-400"
                    >
                      {entry.artist}
                    </p>
                  </div>
                  <span className="shrink-0 text-xs font-semibold text-violet-300 tabular-nums">
                    {entry.playCount}x
                  </span>
                </div>
              ))}
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
