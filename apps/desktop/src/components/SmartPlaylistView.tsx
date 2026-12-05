import { useState, type SyntheticEvent } from "react";
import { Play, Plus, Shuffle, Sparkles, Trash2, X } from "lucide-react";
import type {
  AudioFormat,
  SmartPlaylistRule,
  SmartPlaylistSort,
} from "../bindings";
import { formatTotalDuration } from "../lib/format";
import { useTwilitStore } from "../state/context";
import { TrackTable } from "./TrackTable";

function formatRuleBadge(rule: SmartPlaylistRule): string {
  switch (rule.kind) {
    case "likedOnly":
      return "Liked Only";
    case "minPlayCount":
      return `Plays >= ${String(rule.value)}`;
    case "genreContains":
      return `Genre contains "${rule.value}"`;
    case "artistContains":
      return `Artist contains "${rule.value}"`;
    case "formatEquals":
      return `Format: ${rule.value.toUpperCase()}`;
    case "addedWithinDays":
      return `Added last ${String(rule.value)}d`;
  }
}

export function SmartPlaylistView({
  smartPlaylistId,
}: {
  smartPlaylistId: string;
}) {
  const { state, actions } = useTwilitStore();
  const meta =
    state.smartPlaylists.find((sp) => sp.id === smartPlaylistId) ?? null;
  const tracks = state.smartPlaylistTracks;
  const trackIds = tracks.map((t) => t.id);
  const totalMs = tracks.reduce((sum, t) => sum + t.durationMs, 0);

  if (meta === null) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center p-8 text-center">
        <p className="text-sm text-zinc-400">Smart playlist not found.</p>
      </div>
    );
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-end justify-between gap-4 border-b border-white/[0.06] bg-gradient-to-b from-[#16161d] to-[#09090b] px-4 py-4 sm:px-6 sm:py-5">
        <div className="flex min-w-0 items-center gap-4">
          <div className="flex h-16 w-16 shrink-0 items-center justify-center rounded-xl border border-violet-400/25 bg-violet-500/15 text-violet-300 sm:h-20 sm:w-20">
            <Sparkles className="h-8 w-8" />
          </div>
          <div className="min-w-0">
            <p className="text-[11px] font-semibold tracking-wider text-violet-300 uppercase">
              Smart Playlist ·{" "}
              {meta.spec.matchAll ? "Match All Rules" : "Match Any Rule"}
            </p>
            <h1
              title={meta.name}
              className="mt-1 truncate text-xl font-bold tracking-tight text-white sm:text-2xl"
            >
              {meta.name}
            </h1>
            <p className="mt-1 text-xs tabular-nums text-zinc-400">
              {tracks.length} {tracks.length === 1 ? "track" : "tracks"} ·{" "}
              {formatTotalDuration(totalMs)}
            </p>
            <div className="mt-2.5 flex flex-wrap gap-1.5">
              {meta.spec.rules.map((rule, idx) => (
                <span
                  key={`${rule.kind}:${String(idx)}`}
                  className="rounded-full border border-white/[0.08] bg-[#18181d] px-2.5 py-0.5 text-[11px] text-zinc-300"
                >
                  {formatRuleBadge(rule)}
                </span>
              ))}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={trackIds.length === 0}
            onClick={() => {
              void actions.playTracks(trackIds, 0);
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-4 text-xs font-semibold text-white transition-colors hover:bg-violet-400 disabled:opacity-40"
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
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-4 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#222229] disabled:opacity-40"
          >
            <Shuffle className="h-3.5 w-3.5" />
            Shuffle
          </button>

          <button
            type="button"
            onClick={() => {
              void actions.deleteSmartPlaylist(meta.id);
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.08] bg-[#18181d] px-3 text-xs text-rose-300 transition-colors hover:bg-rose-500/15"
          >
            <Trash2 className="h-3.5 w-3.5" />
            Delete
          </button>
        </div>
      </div>

      <TrackTable
        tracks={tracks}
        loading={state.detailLoading}
        emptyState={
          <p className="text-sm text-zinc-500">
            No library tracks currently match this smart playlist&apos;s rules.
          </p>
        }
      />
    </section>
  );
}

type DraftRule = SmartPlaylistRule;

function defaultRuleForKind(kind: DraftRule["kind"]): DraftRule {
  switch (kind) {
    case "likedOnly":
      return { kind: "likedOnly" };
    case "minPlayCount":
      return { kind: "minPlayCount", value: 3 };
    case "genreContains":
      return { kind: "genreContains", value: "Electronic" };
    case "artistContains":
      return { kind: "artistContains", value: "" };
    case "formatEquals":
      return { kind: "formatEquals", value: "flac" };
    case "addedWithinDays":
      return { kind: "addedWithinDays", value: 30 };
  }
}

export function SmartPlaylistBuilderModal() {
  const { state, actions } = useTwilitStore();
  const [name, setName] = useState("");
  const [matchAll, setMatchAll] = useState(true);
  const [sortBy, setSortBy] =
    useState<SmartPlaylistSort>("mostPlayedDesc");
  const [limitText, setLimitText] = useState("100");
  const [rules, setRules] = useState<DraftRule[]>([{ kind: "likedOnly" }]);

  if (!state.smartBuilderOpen) {
    return null;
  }

  function updateRule(idx: number, next: DraftRule) {
    setRules((prev) => prev.map((r, i) => (i === idx ? next : r)));
  }

  function removeRule(idx: number) {
    setRules((prev) => prev.filter((_, i) => i !== idx));
  }

  async function handleSubmit(e: SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    const parsedLimit = Number.parseInt(limitText, 10);
    const cleanLimit =
      Number.isFinite(parsedLimit) && parsedLimit > 0 ? parsedLimit : null;
    const created = await actions.createSmartPlaylist(name, {
      matchAll,
      rules,
      sortBy,
      limit: cleanLimit,
    });
    if (created !== null) {
      setName("");
      setRules([{ kind: "likedOnly" }]);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Create Smart Playlist"
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          actions.toggleSmartBuilder(false);
        }
      }}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <form
        onSubmit={(e) => {
          void handleSubmit(e);
        }}
        className="flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-white/[0.1] bg-[#111115] shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-white/[0.06] px-6 py-4">
          <div className="flex items-center gap-2">
            <Sparkles className="h-4 w-4 text-violet-400" />
            <h2 className="text-sm font-semibold text-white">
              New Smart Playlist
            </h2>
          </div>
          <button
            type="button"
            aria-label="Close smart playlist builder"
            title="Close (Escape)"
            onClick={() => {
              actions.toggleSmartBuilder(false);
            }}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-white/[0.06] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-4 overflow-y-auto p-6">
          <div>
            <label className="mb-1 block text-xs font-medium text-zinc-300">
              Name
            </label>
            <input
              type="text"
              required
              autoFocus
              value={name}
              onChange={(e) => {
                setName(e.target.value);
              }}
              placeholder="e.g. Heavy FLAC Favorites"
              className="h-9 w-full rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs text-white placeholder-zinc-500 outline-none focus:border-violet-400/50"
            />
          </div>

          <div className="grid gap-3 sm:grid-cols-3">
            <div>
              <label className="mb-1 block text-[11px] font-medium text-zinc-400">
                Rule Matching
              </label>
              <select
                value={matchAll ? "all" : "any"}
                onChange={(e) => {
                  setMatchAll(e.target.value === "all");
                }}
                className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] px-2.5 text-xs text-zinc-200 outline-none"
              >
                <option value="all">Match ALL (AND)</option>
                <option value="any">Match ANY (OR)</option>
              </select>
            </div>

            <div>
              <label className="mb-1 block text-[11px] font-medium text-zinc-400">
                Sort Order
              </label>
              <select
                value={sortBy}
                onChange={(e) => {
                  setSortBy(e.target.value as SmartPlaylistSort);
                }}
                className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] px-2.5 text-xs text-zinc-200 outline-none"
              >
                <option value="mostPlayedDesc">Most Played</option>
                <option value="recentlyPlayedDesc">Recently Played</option>
                <option value="recentlyAddedDesc">Recently Added</option>
                <option value="titleAsc">Title (A-Z)</option>
                <option value="artistAsc">Artist (A-Z)</option>
              </select>
            </div>

            <div>
              <label className="mb-1 block text-[11px] font-medium text-zinc-400">
                Max Tracks
              </label>
              <input
                type="number"
                min={1}
                max={50000}
                value={limitText}
                onChange={(e) => {
                  setLimitText(e.target.value);
                }}
                className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] px-3 text-xs text-zinc-200 outline-none"
              />
            </div>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-zinc-300">Rules</span>
              <button
                type="button"
                onClick={() => {
                  setRules((prev) => [
                    ...prev,
                    { kind: "addedWithinDays", value: 30 },
                  ]);
                }}
                className="inline-flex items-center gap-1 rounded-md border border-white/[0.08] bg-[#18181d] px-2.5 py-1 text-[11px] font-medium text-violet-300 hover:bg-[#222229]"
              >
                <Plus className="h-3 w-3" />
                Add Rule
              </button>
            </div>

            {rules.map((rule, idx) => (
              <div
                key={`${rule.kind}:${String(idx)}`}
                className="flex flex-wrap items-center gap-2 rounded-lg border border-white/[0.07] bg-[#141419] p-2.5"
              >
                <select
                  value={rule.kind}
                  onChange={(e) => {
                    updateRule(
                      idx,
                      defaultRuleForKind(e.target.value as DraftRule["kind"]),
                    );
                  }}
                  className="h-8 rounded-md border border-white/[0.08] bg-[#18181d] px-2 text-xs text-zinc-200 outline-none"
                >
                  <option value="likedOnly">Liked Songs Only</option>
                  <option value="minPlayCount">Minimum Play Count</option>
                  <option value="genreContains">Genre Contains</option>
                  <option value="artistContains">Artist Contains</option>
                  <option value="formatEquals">Audio Format</option>
                  <option value="addedWithinDays">Added Within Days</option>
                </select>

                {(rule.kind === "minPlayCount" ||
                  rule.kind === "addedWithinDays") && (
                  <input
                    type="number"
                    min={1}
                    required
                    value={rule.value}
                    onChange={(e) => {
                      const val = Math.max(
                        1,
                        Number.parseInt(e.target.value, 10) || 1,
                      );
                      updateRule(idx, { kind: rule.kind, value: val });
                    }}
                    className="h-8 w-24 rounded-md border border-white/[0.08] bg-[#18181d] px-2.5 text-xs text-zinc-100 outline-none"
                  />
                )}

                {(rule.kind === "genreContains" ||
                  rule.kind === "artistContains") && (
                  <input
                    type="text"
                    required
                    value={rule.value}
                    placeholder="Filter text..."
                    onChange={(e) => {
                      updateRule(idx, {
                        kind: rule.kind,
                        value: e.target.value,
                      });
                    }}
                    className="h-8 min-w-[160px] flex-1 rounded-md border border-white/[0.08] bg-[#18181d] px-2.5 text-xs text-zinc-100 outline-none"
                  />
                )}

                {rule.kind === "formatEquals" && (
                  <select
                    value={rule.value}
                    onChange={(e) => {
                      updateRule(idx, {
                        kind: "formatEquals",
                        value: e.target.value as AudioFormat,
                      });
                    }}
                    className="h-8 rounded-md border border-white/[0.08] bg-[#18181d] px-2.5 text-xs text-zinc-100 outline-none"
                  >
                    <option value="flac">FLAC</option>
                    <option value="mp3">MP3</option>
                    <option value="wav">WAV</option>
                    <option value="m4a">M4A / AAC</option>
                    <option value="ogg">OGG / Opus</option>
                  </select>
                )}

                <button
                  type="button"
                  aria-label="Remove rule"
                  disabled={rules.length <= 1}
                  onClick={() => {
                    removeRule(idx);
                  }}
                  className="ml-auto rounded p-1 text-zinc-500 hover:text-rose-400 disabled:opacity-30"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        </div>

        <div className="flex justify-end gap-2 border-t border-white/[0.06] px-6 py-4">
          <button
            type="button"
            onClick={() => {
              actions.toggleSmartBuilder(false);
            }}
            className="h-9 rounded-lg border border-white/[0.1] bg-[#18181d] px-4 text-xs font-medium text-zinc-300 hover:bg-[#222229]"
          >
            Cancel
          </button>
          <button
            type="submit"
            className="h-9 rounded-lg bg-violet-500 px-4 text-xs font-semibold text-white hover:bg-violet-400"
          >
            Create Smart Playlist
          </button>
        </div>
      </form>
    </div>
  );
}
