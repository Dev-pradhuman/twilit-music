import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowDown,
  ArrowUp,
  Heart,
  ListEnd,
  ListPlus,
  MoreHorizontal,
  Play,
  Plus,
  Trash2,
  Volume2,
} from "lucide-react";
import type { CanonicalTrack } from "../bindings";
import { formatDurationMs } from "../lib/format";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";

interface PlaylistContext {
  playlistId: string;
}

interface TrackTableProps {
  tracks: CanonicalTrack[];
  emptyState: ReactNode;
  showAlbumColumn?: boolean;
  showTrackNumbers?: boolean;
  playlistContext?: PlaylistContext;
}

interface ActiveMenuState {
  track: CanonicalTrack;
  index: number;
  top: number;
  left: number;
}

const ROW_HEIGHT_PX = 56;

export function TrackTable({
  tracks,
  emptyState,
  showAlbumColumn = true,
  showTrackNumbers = false,
  playlistContext,
}: TrackTableProps) {
  const { state, actions } = useTwilitStore();
  const scrollParentRef = useRef<HTMLDivElement | null>(null);
  const [menu, setMenu] = useState<ActiveMenuState | null>(null);

  const trackIds = useMemo(() => tracks.map((t) => t.id), [tracks]);
  const hasRemoteTracks = useMemo(
    () => tracks.some((t) => t.providerId !== "local"),
    [tracks],
  );
  const activeTrackId = state.snapshot.currentTrack?.id ?? null;

  function handlePlayAt(index: number) {
    if (hasRemoteTracks) {
      void actions.playOnlineTracks(tracks, index);
    } else {
      void actions.playTracks(trackIds, index);
    }
  }

  const virtualizer = useVirtualizer({
    count: tracks.length,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => ROW_HEIGHT_PX,
    overscan: 12,
  });

  useEffect(() => {
    if (menu === null) {
      return;
    }
    const closeMenu = () => {
      setMenu(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setMenu(null);
      }
    };
    window.addEventListener("click", closeMenu);
    window.addEventListener("keydown", onKey);
    const scrollEl = scrollParentRef.current;
    scrollEl?.addEventListener("scroll", closeMenu, { passive: true });
    return () => {
      window.removeEventListener("click", closeMenu);
      window.removeEventListener("keydown", onKey);
      scrollEl?.removeEventListener("scroll", closeMenu);
    };
  }, [menu]);

  function handleOpenMenu(
    e: MouseEvent<HTMLButtonElement>,
    track: CanonicalTrack,
    index: number,
  ) {
    e.stopPropagation();
    const rect = e.currentTarget.getBoundingClientRect();
    const menuWidth = 220;
    const menuHeightEstimate = 260;
    const left = Math.max(
      12,
      Math.min(rect.right - menuWidth, window.innerWidth - menuWidth - 12),
    );
    const top =
      rect.bottom + menuHeightEstimate > window.innerHeight - 90
        ? Math.max(12, rect.top - menuHeightEstimate)
        : rect.bottom + 6;
    setMenu({ track, index, top, left });
  }

  if (tracks.length === 0) {
    return (
      <div className="flex h-full min-h-0 flex-1 items-center justify-center p-6">
        {emptyState}
      </div>
    );
  }

  const gridTemplate = showAlbumColumn
    ? "grid-cols-[44px_minmax(180px,2fr)_minmax(130px,1.2fr)_minmax(140px,1.2fr)_64px_40px_68px_40px]"
    : "grid-cols-[44px_minmax(220px,2.2fr)_minmax(150px,1.3fr)_64px_40px_68px_40px]";

  const virtualItems = virtualizer.getVirtualItems();

  return (
    <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
      <div
        className={`grid shrink-0 items-center gap-3 border-b border-white/[0.06] bg-[#09090b] px-6 py-2.5 text-[11px] font-medium tracking-wider text-zinc-500 uppercase ${gridTemplate}`}
      >
        <span className="text-center">#</span>
        <span>Title</span>
        <span>Artist</span>
        {showAlbumColumn && <span>Album</span>}
        <span className="text-center">Format</span>
        <span className="sr-only">Like</span>
        <span className="text-right">Time</span>
        <span className="sr-only">Actions</span>
      </div>

      <div
        ref={scrollParentRef}
        className="min-h-0 flex-1 overflow-y-auto px-3 py-1"
      >
        <div
          style={{ height: `${String(virtualizer.getTotalSize())}px` }}
          className="relative w-full"
        >
          {virtualItems.map((vRow) => {
            const track = tracks[vRow.index];
            if (track === undefined) {
              return null;
            }
            const isPlayingTrack = activeTrackId === track.id;
            const displayIndex =
              showTrackNumbers && track.trackNumber !== null
                ? track.trackNumber
                : vRow.index + 1;

            return (
              <div
                key={`${track.id}:${String(vRow.index)}`}
                style={{
                  height: `${String(ROW_HEIGHT_PX)}px`,
                  transform: `translateY(${String(vRow.start)}px)`,
                }}
                onDoubleClick={() => {
                  handlePlayAt(vRow.index);
                }}
                className={`group absolute top-0 left-0 grid w-full items-center gap-3 rounded-lg px-3 transition-colors ${gridTemplate} ${
                  isPlayingTrack
                    ? "bg-violet-500/12 text-white"
                    : "hover:bg-white/[0.05]"
                }`}
              >
                <div className="flex items-center justify-center">
                  <button
                    type="button"
                    onClick={() => {
                      handlePlayAt(vRow.index);
                    }}
                    title={`Play ${track.title}`}
                    className="flex h-7 w-7 items-center justify-center rounded-md text-xs tabular-nums transition-colors group-hover:bg-white/[0.08]"
                  >
                    {isPlayingTrack ? (
                      <>
                        <Volume2 className="h-3.5 w-3.5 text-violet-400 group-hover:hidden" />
                        <Play className="hidden h-3.5 w-3.5 fill-current text-violet-300 group-hover:block" />
                      </>
                    ) : (
                      <>
                        <span className="text-zinc-500 group-hover:hidden">
                          {displayIndex}
                        </span>
                        <Play className="hidden h-3.5 w-3.5 fill-current text-white group-hover:block" />
                      </>
                    )}
                  </button>
                </div>

                <div className="flex min-w-0 items-center gap-3">
                  <ArtworkCover
                    artworkHash={track.artworkHash}
                    alt={track.album}
                    sizeClass="h-9 w-9"
                    roundedClass="rounded"
                  />
                  <div className="min-w-0">
                    <p
                      className={`truncate text-sm font-medium ${
                        isPlayingTrack ? "text-violet-300" : "text-zinc-100"
                      }`}
                    >
                      {track.title}
                    </p>
                  </div>
                </div>

                {track.providerId === "local" ? (
                  <button
                    type="button"
                    onClick={() => {
                      void actions.openTrackArtist(track.id);
                    }}
                    className="truncate text-left text-sm text-zinc-400 transition-colors hover:text-zinc-100 hover:underline"
                  >
                    {track.artist}
                  </button>
                ) : (
                  <span className="truncate text-left text-sm text-zinc-400">
                    {track.artist}
                  </span>
                )}

                {showAlbumColumn &&
                  (track.providerId === "local" ? (
                    <button
                      type="button"
                      onClick={() => {
                        void actions.openTrackAlbum(track.id);
                      }}
                      className="truncate text-left text-sm text-zinc-400 transition-colors hover:text-zinc-100 hover:underline"
                    >
                      {track.album}
                    </button>
                  ) : (
                    <span className="truncate text-left text-sm text-zinc-400">
                      {track.album}
                    </span>
                  ))}

                <span className="text-center text-[10px] font-medium tracking-wide text-zinc-500 uppercase">
                  {track.providerId === "local" ? track.format : track.providerId}
                </span>

                <div className="flex items-center justify-center">
                  {track.providerId === "local" && (
                    <button
                      type="button"
                      aria-label={track.isLiked ? "Unlike track" : "Like track"}
                      onClick={() => {
                        void actions.toggleLiked(track.id, track.isLiked);
                      }}
                      className={`rounded-md p-1.5 transition-colors ${
                        track.isLiked
                          ? "text-violet-400 hover:text-violet-300"
                          : "text-zinc-500 opacity-0 group-hover:opacity-100 hover:text-zinc-200"
                      }`}
                    >
                      <Heart
                        className={`h-3.5 w-3.5 ${
                          track.isLiked ? "fill-current" : ""
                        }`}
                      />
                    </button>
                  )}
                </div>

                <span className="text-right text-xs tabular-nums text-zinc-400">
                  {formatDurationMs(track.durationMs)}
                </span>

                <div className="flex items-center justify-center">
                  <button
                    type="button"
                    aria-label={`Actions for ${track.title}`}
                    onClick={(e) => {
                      handleOpenMenu(e, track, vRow.index);
                    }}
                    className="rounded-md p-1 text-zinc-400 opacity-0 transition-opacity group-hover:opacity-100 hover:bg-white/[0.08] hover:text-white focus:opacity-100"
                  >
                    <MoreHorizontal className="h-4 w-4" />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {menu !== null && (
        <div
          onClick={(e) => {
            e.stopPropagation();
          }}
          style={{ top: `${String(menu.top)}px`, left: `${String(menu.left)}px` }}
          className="fixed z-50 w-56 rounded-xl border border-white/[0.1] bg-[#18181d] p-1.5 shadow-2xl"
        >
          <button
            type="button"
            onClick={() => {
              if (menu.track.providerId === "local") {
                void actions.enqueueTracks([menu.track.id], true);
              } else {
                void actions.enqueueOnlineTracks([menu.track], true);
              }
              setMenu(null);
            }}
            className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-xs text-zinc-200 hover:bg-white/[0.08]"
          >
            <ListPlus className="h-3.5 w-3.5 text-zinc-400" />
            Play Next
          </button>
          <button
            type="button"
            onClick={() => {
              if (menu.track.providerId === "local") {
                void actions.enqueueTracks([menu.track.id], false);
              } else {
                void actions.enqueueOnlineTracks([menu.track], false);
              }
              setMenu(null);
            }}
            className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-xs text-zinc-200 hover:bg-white/[0.08]"
          >
            <ListEnd className="h-3.5 w-3.5 text-zinc-400" />
            Add to Queue
          </button>

          {playlistContext !== undefined && (
            <div className="my-1 border-t border-white/[0.07] pt-1">
              {menu.index > 0 && (
                <button
                  type="button"
                  onClick={() => {
                    void actions.reorderPlaylistTrack(
                      playlistContext.playlistId,
                      menu.index,
                      menu.index - 1,
                    );
                    setMenu(null);
                  }}
                  className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-xs text-zinc-200 hover:bg-white/[0.08]"
                >
                  <ArrowUp className="h-3.5 w-3.5 text-zinc-400" />
                  Move Up
                </button>
              )}
              {menu.index + 1 < tracks.length && (
                <button
                  type="button"
                  onClick={() => {
                    void actions.reorderPlaylistTrack(
                      playlistContext.playlistId,
                      menu.index,
                      menu.index + 1,
                    );
                    setMenu(null);
                  }}
                  className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-xs text-zinc-200 hover:bg-white/[0.08]"
                >
                  <ArrowDown className="h-3.5 w-3.5 text-zinc-400" />
                  Move Down
                </button>
              )}
              <button
                type="button"
                onClick={() => {
                  void actions.removeTrackFromPlaylist(
                    playlistContext.playlistId,
                    menu.index,
                  );
                  setMenu(null);
                }}
                className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-xs text-rose-400 hover:bg-rose-500/10"
              >
                <Trash2 className="h-3.5 w-3.5" />
                Remove from Playlist
              </button>
            </div>
          )}

          {menu.track.providerId === "local" && state.playlists.length > 0 && (
            <div className="my-1 border-t border-white/[0.07] pt-1">
              <p className="px-2.5 py-1 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
                Add to Playlist
              </p>
              <div className="max-h-36 overflow-y-auto">
                {state.playlists.map((pl) => (
                  <button
                    key={pl.id}
                    type="button"
                    onClick={() => {
                      void actions.addTrackToPlaylist(pl.id, menu.track.id);
                      setMenu(null);
                    }}
                    className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs text-zinc-300 hover:bg-white/[0.08]"
                  >
                    <Plus className="h-3 w-3 shrink-0 text-zinc-500" />
                    <span className="truncate">{pl.name}</span>
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
