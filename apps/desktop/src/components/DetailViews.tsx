import { useState, type SyntheticEvent } from "react";
import {
  ArrowLeft,
  Check,
  Edit3,
  ListMusic,
  Mic2,
  Play,
  Shuffle,
  Trash2,
} from "lucide-react";
import type { AlbumSummary, ArtistSummary } from "../bindings";
import { formatTotalDuration } from "../lib/format";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";
import { TrackTable } from "./TrackTable";

export function AlbumDetailView({ album }: { album: AlbumSummary }) {
  const { state, actions } = useTwilitStore();
  const trackIds = state.albumTracks.map((t) => t.id);

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-end gap-5 border-b border-white/[0.06] bg-gradient-to-b from-[#16161d] to-[#09090b] px-6 py-5">
        <ArtworkCover
          artworkHash={album.artworkHash}
          alt={album.title}
          sizeClass="h-28 w-28"
          roundedClass="rounded-xl"
          variant="album"
          iconClassName="h-10 w-10"
        />
        <div className="min-w-0 flex-1">
          <button
            type="button"
            onClick={() => {
              actions.setNav({ kind: "albums" });
            }}
            className="mb-2 inline-flex items-center gap-1 text-xs text-zinc-400 hover:text-zinc-100"
          >
            <ArrowLeft className="h-3.5 w-3.5" />
            All Albums
          </button>
          <h1 className="truncate text-2xl font-bold tracking-tight text-white">
            {album.title}
          </h1>
          <p className="mt-1 text-xs text-zinc-400">
            <span className="font-medium text-zinc-200">{album.artist}</span>
            {album.year !== null ? ` · ${String(album.year)}` : ""}
            {` · ${String(album.trackCount)} tracks · ${formatTotalDuration(album.totalDurationMs)}`}
          </p>

          <div className="mt-4 flex items-center gap-2.5">
            <button
              type="button"
              disabled={trackIds.length === 0}
              onClick={() => {
                void actions.playTracks(trackIds, 0);
              }}
              className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-4 text-xs font-semibold text-white transition-colors hover:bg-violet-400 disabled:opacity-40"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              Play Album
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
              Shuffle Album
            </button>
          </div>
        </div>
      </div>

      <TrackTable
        tracks={state.albumTracks}
        showAlbumColumn={false}
        showTrackNumbers
        emptyState={
          <p className="text-sm text-zinc-500">No tracks found in this album.</p>
        }
      />
    </section>
  );
}

export function ArtistDetailView({ artist }: { artist: ArtistSummary }) {
  const { state, actions } = useTwilitStore();
  const trackIds = state.artistTracks.map((t) => t.id);

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-end justify-between gap-4 border-b border-white/[0.06] bg-gradient-to-b from-[#16161d] to-[#09090b] px-6 py-5">
        <div className="flex items-center gap-4">
          <div className="flex h-16 w-16 items-center justify-center rounded-full border border-white/[0.1] bg-[#18181d] text-violet-300">
            <Mic2 className="h-7 w-7" />
          </div>
          <div>
            <button
              type="button"
              onClick={() => {
                actions.setNav({ kind: "artists" });
              }}
              className="mb-1 inline-flex items-center gap-1 text-xs text-zinc-400 hover:text-zinc-100"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              All Artists
            </button>
            <h1 className="text-2xl font-bold tracking-tight text-white">
              {artist.name}
            </h1>
            <p className="mt-0.5 text-xs text-zinc-400">
              {artist.albumCount} {artist.albumCount === 1 ? "album" : "albums"}{" "}
              · {artist.trackCount}{" "}
              {artist.trackCount === 1 ? "track" : "tracks"}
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
            className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-4 text-xs font-semibold text-white transition-colors hover:bg-violet-400 disabled:opacity-40"
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            Play Artist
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
        </div>
      </div>

      <TrackTable
        tracks={state.artistTracks}
        emptyState={
          <p className="text-sm text-zinc-500">
            No tracks found for this artist.
          </p>
        }
      />
    </section>
  );
}

export function PlaylistDetailView({ playlistId }: { playlistId: string }) {
  const { state, actions } = useTwilitStore();
  const playlist = state.playlists.find((p) => p.id === playlistId) ?? null;
  const [renaming, setRenaming] = useState(false);
  const [renameDraft, setRenameDraft] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);

  const trackIds = state.playlistTracks.map((t) => t.id);

  if (playlist === null) {
    return (
      <div className="flex flex-1 items-center justify-center p-6 text-sm text-zinc-500">
        Playlist not found.
      </div>
    );
  }

  const totalMs = state.playlistTracks.reduce(
    (sum, t) => sum + t.durationMs,
    0,
  );

  async function submitRename(e: SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    const clean = renameDraft.trim();
    if (clean.length === 0 || playlist === null) {
      setRenaming(false);
      return;
    }
    await actions.renamePlaylist(playlist.id, clean);
    setRenaming(false);
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-end justify-between gap-4 border-b border-white/[0.06] bg-gradient-to-b from-[#16161d] to-[#09090b] px-6 py-5">
        <div className="flex items-center gap-4">
          <div className="flex h-16 w-16 items-center justify-center rounded-xl border border-white/[0.1] bg-[#18181d] text-violet-300">
            <ListMusic className="h-7 w-7" />
          </div>
          <div>
            {renaming ? (
              <form
                onSubmit={(e) => {
                  void submitRename(e);
                }}
                className="flex items-center gap-2"
              >
                <input
                  type="text"
                  autoFocus
                  value={renameDraft}
                  onChange={(e) => {
                    setRenameDraft(e.target.value);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Escape") {
                      setRenaming(false);
                    }
                  }}
                  className="rounded-md border border-violet-400/50 bg-[#18181d] px-2.5 py-1 text-lg font-bold text-white outline-none"
                />
                <button
                  type="submit"
                  className="rounded-md bg-violet-500 p-1.5 text-white hover:bg-violet-400"
                >
                  <Check className="h-4 w-4" />
                </button>
              </form>
            ) : (
              <div className="flex items-center gap-2">
                <h1 className="text-2xl font-bold tracking-tight text-white">
                  {playlist.name}
                </h1>
                <button
                  type="button"
                  aria-label="Rename playlist"
                  onClick={() => {
                    setRenameDraft(playlist.name);
                    setRenaming(true);
                  }}
                  className="rounded-md p-1 text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200"
                >
                  <Edit3 className="h-3.5 w-3.5" />
                </button>
              </div>
            )}
            <p className="mt-1 text-xs text-zinc-400">
              {state.playlistTracks.length}{" "}
              {state.playlistTracks.length === 1 ? "track" : "tracks"} ·{" "}
              {formatTotalDuration(totalMs)}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={trackIds.length === 0}
            onClick={() => {
              void actions.playTracks(trackIds, 0);
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-3.5 text-xs font-semibold text-white transition-colors hover:bg-violet-400 disabled:opacity-40"
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            Play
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
          {confirmDelete ? (
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => {
                  void actions.deletePlaylist(playlist.id);
                }}
                className="inline-flex h-9 items-center gap-1 rounded-lg bg-rose-600 px-3 text-xs font-semibold text-white hover:bg-rose-500"
              >
                Confirm Delete
              </button>
              <button
                type="button"
                onClick={() => {
                  setConfirmDelete(false);
                }}
                className="inline-flex h-9 items-center rounded-lg border border-white/[0.1] px-2.5 text-xs text-zinc-400 hover:text-white"
              >
                Cancel
              </button>
            </div>
          ) : (
            <button
              type="button"
              onClick={() => {
                setConfirmDelete(true);
              }}
              title="Delete playlist"
              className="inline-flex h-9 items-center gap-1 rounded-lg border border-white/[0.08] px-3 text-xs text-zinc-400 transition-colors hover:border-rose-500/40 hover:text-rose-400"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Delete
            </button>
          )}
        </div>
      </div>

      <TrackTable
        tracks={state.playlistTracks}
        playlistContext={{ playlistId: playlist.id }}
        emptyState={
          <div className="max-w-sm text-center">
            <ListMusic className="mx-auto mb-2.5 h-8 w-8 text-zinc-600" />
            <p className="text-sm font-medium text-zinc-300">
              This playlist is empty
            </p>
            <p className="mt-1 text-xs text-zinc-500">
              Use the menu button (&hellip;) on any song to add tracks to this
              playlist.
            </p>
          </div>
        }
      />
    </section>
  );
}
