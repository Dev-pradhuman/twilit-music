import { useState, type SyntheticEvent } from "react";
import {
  ArrowLeft,
  Check,
  Download,
  Edit3,
  ListMusic,
  Mic2,
  Play,
  Shuffle,
  Trash2,
} from "lucide-react";
import type { AlbumSummary, ArtistSummary } from "../bindings";
import { formatTotalDuration } from "../lib/format";
import {
  buildAmbientBackdropStyle,
  extractUniquePlaylistArtworkHashes,
} from "../lib/ux";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";
import { PlaylistCover } from "./PlaylistCover";
import { TrackTable } from "./TrackTable";

export function AlbumDetailView({ album }: { album: AlbumSummary }) {
  const { state, actions } = useTwilitStore();
  const trackIds = state.albumTracks.map((t) => t.id);
  const loadedDurationMs = state.albumTracks.reduce(
    (sum, t) => sum + t.durationMs,
    0,
  );
  const displayTrackCount = state.detailLoading
    ? album.trackCount
    : state.albumTracks.length;
  const displayDurationMs = state.detailLoading
    ? album.totalDurationMs
    : loadedDurationMs;
  const ambientStyle = buildAmbientBackdropStyle(
    album.dominantColorHex ?? state.albumTracks[0]?.dominantColorHex,
    album.secondaryColorHex ?? state.albumTracks[0]?.secondaryColorHex,
    0.26,
  );

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div
        style={ambientStyle}
        className="flex shrink-0 flex-wrap items-end gap-4 border-b border-white/[0.06] bg-gradient-to-b from-[#16161d] to-[#09090b] px-4 py-4 sm:gap-5 sm:px-6 sm:py-5"
      >
        <ArtworkCover
          artworkHash={album.artworkHash}
          alt={album.title}
          sizeClass="h-24 w-24 sm:h-28 sm:w-28"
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
          <h1
            title={album.title}
            className="truncate text-xl font-bold tracking-tight text-white sm:text-2xl"
          >
            {album.title}
          </h1>
          <p className="mt-1 text-xs tabular-nums text-zinc-400">
            <span className="font-medium text-zinc-200">{album.artist}</span>
            {album.year !== null ? ` · ${String(album.year)}` : ""}
            {` · ${String(displayTrackCount)} ${displayTrackCount === 1 ? "track" : "tracks"} · ${formatTotalDuration(displayDurationMs)}`}
          </p>

          <div className="mt-4 flex flex-wrap items-center gap-2.5">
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
        loading={state.detailLoading}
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
  const displayTrackCount = state.detailLoading
    ? artist.trackCount
    : state.artistTracks.length;

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="flex shrink-0 flex-wrap items-end justify-between gap-4 border-b border-white/[0.06] bg-gradient-to-b from-[#16161d] to-[#09090b] px-4 py-4 sm:px-6 sm:py-5">
        <div className="flex min-w-0 items-center gap-4">
          <div className="flex h-14 w-14 shrink-0 items-center justify-center rounded-full border border-white/[0.1] bg-[#18181d] text-violet-300 sm:h-16 sm:w-16">
            <Mic2 className="h-7 w-7" />
          </div>
          <div className="min-w-0">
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
            <h1
              title={artist.name}
              className="truncate text-xl font-bold tracking-tight text-white sm:text-2xl"
            >
              {artist.name}
            </h1>
            <p className="mt-0.5 text-xs tabular-nums text-zinc-400">
              {artist.albumCount} {artist.albumCount === 1 ? "album" : "albums"}{" "}
              · {displayTrackCount}{" "}
              {displayTrackCount === 1 ? "track" : "tracks"}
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
        loading={state.detailLoading}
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
      <div className="flex shrink-0 flex-wrap items-end justify-between gap-4 border-b border-white/[0.06] bg-gradient-to-b from-[#16161d] to-[#09090b] px-4 py-4 sm:px-6 sm:py-5">
        <div className="flex min-w-0 items-center gap-4">
          <PlaylistCover
            hashes={extractUniquePlaylistArtworkHashes(state.playlistTracks, 4)}
            alt={playlist.name}
            sizeClass="h-14 w-14 sm:h-16 sm:w-16"
            roundedClass="rounded-xl"
            iconClassName="h-7 w-7"
          />
          <div className="min-w-0">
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
                      e.stopPropagation();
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
                <h1
                  title={playlist.name}
                  className="truncate text-xl font-bold tracking-tight text-white sm:text-2xl"
                >
                  {playlist.name}
                </h1>
                <button
                  type="button"
                  aria-label="Rename playlist"
                  onClick={() => {
                    setRenameDraft(playlist.name);
                    setRenaming(true);
                  }}
                  className="shrink-0 rounded-md p-1 text-zinc-500 hover:bg-white/[0.06] hover:text-zinc-200"
                >
                  <Edit3 className="h-3.5 w-3.5" />
                </button>
              </div>
            )}
            <p className="mt-1 text-xs tabular-nums text-zinc-400">
              {state.playlistTracks.length}{" "}
              {state.playlistTracks.length === 1 ? "track" : "tracks"} ·{" "}
              {formatTotalDuration(totalMs)}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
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
          <button
            type="button"
            onClick={() => {
              void actions.exportPlaylistM3u8(playlist.id, playlist.name);
            }}
            title="Export as .m3u8 playlist"
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#222229]"
          >
            <Download className="h-3.5 w-3.5 text-zinc-400" />
            Export M3U8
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
        loading={state.detailLoading}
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
