import type { ChangeEvent, KeyboardEvent } from "react";
import { AlertTriangle, Search, X } from "lucide-react";
import { useTwilitStore } from "../state/context";

export function SearchHeader() {
  const { state, actions, searchInputRef } = useTwilitStore();

  function handleChange(e: ChangeEvent<HTMLInputElement>) {
    actions.runSearch(e.target.value);
  }

  function handleClear() {
    actions.clearSearch();
    searchInputRef.current?.focus();
  }

  function handleKeyDown(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Escape") {
      e.stopPropagation();
      if (state.searchQuery.length > 0) {
        actions.clearSearch();
      } else {
        searchInputRef.current?.blur();
      }
    }
  }

  return (
    <header className="flex h-14 shrink-0 items-center justify-between gap-3 border-b border-white/[0.06] bg-[#09090b] px-4 sm:px-6">
      <div className="relative flex min-w-0 flex-1 max-w-md items-center">
        <Search className="pointer-events-none absolute left-3 h-4 w-4 text-zinc-500" />
        <input
          ref={searchInputRef}
          type="text"
          value={state.searchQuery}
          onChange={handleChange}
          onKeyDown={handleKeyDown}
          placeholder="Search songs, albums, artists..."
          aria-label="Global Library Search"
          className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] pr-16 pl-9 text-sm text-zinc-100 placeholder-zinc-500 transition-colors outline-none focus:border-violet-400/50 focus:bg-[#1b1b22]"
        />
        {state.searchQuery.length > 0 ? (
          <button
            type="button"
            onClick={handleClear}
            title="Clear search (Escape)"
            aria-label="Clear search"
            className="absolute right-2 rounded p-1 text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-100"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        ) : (
          <kbd className="pointer-events-none absolute right-2.5 hidden rounded border border-white/[0.08] bg-[#111115] px-1.5 py-0.5 text-[10px] font-medium text-zinc-500 sm:inline">
            Ctrl K
          </kbd>
        )}
      </div>

      <div className="flex shrink-0 items-center gap-3">
        {!state.audioAvailable && (
          <div className="flex items-center gap-1.5 rounded-full border border-amber-500/30 bg-amber-500/10 px-2.5 py-1 text-xs text-amber-300">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            <span className="hidden md:inline">Audio device unavailable</span>
          </div>
        )}
        {state.dbHealth !== null && (
          <span className="hidden text-xs tabular-nums text-zinc-500 md:inline">
            {state.dbHealth.trackCount.toLocaleString()} indexed tracks
          </span>
        )}
      </div>
    </header>
  );
}
