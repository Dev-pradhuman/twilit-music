import { useState, type SyntheticEvent } from "react";
import {
  Compass,
  Globe,
  Loader2,
  Play,
  Search,
  Settings,
  Shuffle,
} from "lucide-react";
import { useTwilitStore } from "../state/context";
import { TrackTable } from "./TrackTable";

export function ExploreView() {
  const { state, actions } = useTwilitStore();
  const enabledOnline = state.providers.filter(
    (p) => p.requiresNetwork && p.enabled,
  );
  const activeProvider =
    enabledOnline.find((p) => p.id === state.onlineProviderId) ??
    enabledOnline[0] ??
    null;

  const [queryText, setQueryText] = useState("");

  if (activeProvider === null) {
    return (
      <section className="flex flex-1 flex-col items-center justify-center p-6 text-center">
        <div className="mb-3 flex h-12 w-12 items-center justify-center rounded-2xl border border-white/[0.08] bg-[#18181d] text-zinc-400">
          <Globe className="h-6 w-6" />
        </div>
        <h1 className="text-base font-semibold text-zinc-100">
          No online streaming providers enabled
        </h1>
        <p className="mt-1.5 max-w-sm text-xs leading-relaxed text-zinc-400">
          twilit-music stays offline by default. Enable Audius or configure an
          OpenSubsonic / Navidrome server in Providers &amp; Settings to stream
          remote tracks.
        </p>
        <button
          type="button"
          onClick={() => {
            actions.setNav({ kind: "settings" });
          }}
          className="mt-4 inline-flex items-center gap-2 rounded-lg bg-violet-500 px-4 py-2 text-xs font-semibold text-white hover:bg-violet-400"
        >
          <Settings className="h-4 w-4" />
          Open Providers &amp; Settings
        </button>
      </section>
    );
  }

  function handleSearchSubmit(e: SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    if (activeProvider === null) {
      return;
    }
    const clean = queryText.trim();
    if (clean.length === 0) {
      void actions.browseOnline(activeProvider.id);
    } else {
      void actions.searchOnline(activeProvider.id, clean);
    }
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="shrink-0 space-y-4 border-b border-white/[0.06] px-6 py-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <h1 className="text-xl font-semibold tracking-tight text-white">
              Explore Online
            </h1>
            <p className="mt-0.5 text-xs text-zinc-400">
              Stream tracks lazily from opt-in providers and mix freely with
              your local queue.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {enabledOnline.map((provider) => {
              const selected = provider.id === activeProvider.id;
              return (
                <button
                  key={provider.id}
                  type="button"
                  onClick={() => {
                    actions.selectOnlineProvider(provider.id);
                  }}
                  className={`rounded-lg px-3 py-1.5 text-xs font-medium transition-colors ${
                    selected
                      ? "bg-violet-500 text-white"
                      : "border border-white/[0.1] bg-[#18181d] text-zinc-300 hover:bg-[#222229]"
                  }`}
                >
                  {provider.displayName}
                </button>
              );
            })}
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <form
            onSubmit={handleSearchSubmit}
            className="relative flex w-full max-w-md items-center gap-2"
          >
            <div className="relative flex-1">
              <Search className="pointer-events-none absolute left-3 top-2.5 h-4 w-4 text-zinc-500" />
              <input
                type="text"
                value={queryText}
                onChange={(e) => {
                  setQueryText(e.target.value);
                }}
                placeholder={`Search ${activeProvider.displayName}...`}
                className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] pr-3 pl-9 text-xs text-zinc-100 placeholder-zinc-500 outline-none focus:border-violet-400/50"
              />
            </div>
            <button
              type="submit"
              disabled={state.onlineLoading}
              className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3.5 text-xs font-medium text-zinc-200 hover:bg-[#222229] disabled:opacity-40"
            >
              Search
            </button>
            <button
              type="button"
              disabled={state.onlineLoading}
              onClick={() => {
                void actions.browseOnline(activeProvider.id);
              }}
              className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3.5 text-xs font-medium text-violet-300 hover:bg-[#222229] disabled:opacity-40"
            >
              {state.onlineLoading ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Compass className="h-3.5 w-3.5" />
              )}
              Browse Trending / Recent
            </button>
          </form>

          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={state.onlineTracks.length === 0}
              onClick={() => {
                void actions.playOnlineTracks(state.onlineTracks, 0);
              }}
              className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-3.5 text-xs font-semibold text-white hover:bg-violet-400 disabled:opacity-40"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              Play All
            </button>
            <button
              type="button"
              disabled={state.onlineTracks.length === 0}
              onClick={() => {
                void actions.playOnlineShuffled(state.onlineTracks);
              }}
              className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3.5 text-xs font-medium text-zinc-200 hover:bg-[#222229] disabled:opacity-40"
            >
              <Shuffle className="h-3.5 w-3.5" />
              Shuffle
            </button>
          </div>
        </div>
      </div>

      <TrackTable
        tracks={state.onlineTracks}
        emptyState={
          <div className="max-w-sm text-center">
            {state.onlineLoading ? (
              <Loader2 className="mx-auto mb-2.5 h-8 w-8 animate-spin text-violet-400" />
            ) : (
              <Compass className="mx-auto mb-2.5 h-8 w-8 text-zinc-600" />
            )}
            <p className="text-sm font-medium text-zinc-300">
              {state.onlineLoading
                ? `Fetching from ${activeProvider.displayName}...`
                : `Ready to query ${activeProvider.displayName}`}
            </p>
            <p className="mt-1 text-xs text-zinc-500">
              Click &ldquo;Browse Trending / Recent&rdquo; or enter a search
              query above. Nothing is fetched until you request it.
            </p>
          </div>
        }
      />
    </section>
  );
}
