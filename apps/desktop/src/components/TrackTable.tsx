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
  loading?: boolean;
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
const SKELETON_ROWS = [0, 1, 2, 3, 4, 5];

function EqualizerIndicator({ playing }: { playing: boolean }) {
  return (
    <span
      aria-label={playing ? "Playing" : "Paused"}
      className="inline-flex h-3.5 items-end gap-[2px]"
    >
      <span
        className={`w-[2.5px] rounded-full bg-violet-400 ${
          playing ? "twilit-eq-bar-1 h-3" : "h-1.5 opacity-80"
        }`}
      />
      <span
        className={`w-[2.5px] rounded-full bg-violet-400 ${
          playing ? "twilit-eq-bar-2 h-3.5" : "h-2.5 opacity-80"
        }`}
      />
      <span
        className={`w-[2.5px] rounded-full bg-violet-400 ${
          playing ? "twilit-eq-bar-3 h-2.5" : "h-1.5 opacity-80"
        }`}
      />
    </span>
  );
}

export function TrackTable({
  tracks,
  emptyState,
  loading = false,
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
  const isActivelyPlaying =
    state.snapshot.state === "playing" || state.snapshot.state === "buffering";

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
        e.stopPropagation();
        setMenu(null);
      }
    };
    window.addEventListener("click", closeMenu);
    window.addEventListener("keydown", onKey, true);
    const scrollEl = scrollParentRef.current;
    scrollEl?.addEventListener("scroll", closeMenu, { passive: true });
    return () => {
      window.removeEventListener("click", closeMenu);
      window.removeEventListener("keydown", onKey, true);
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
    const menuWidth = 224;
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

  if (loading && tracks.length === 0) {
    return (
      <div className="flex-1 space-y-2 overflow-hidden px-4 py-4 sm:px-6">
        {SKELETON_ROWS.map((idx) => (
          <div
            key={idx}
            className="flex h-12 animate-pulse items-center gap-3 rounded-lg bg-white/[0.03] px-3"
          >
            <div className="h-4 w-6 rounded bg-white/[0.06]" />
            <div className="h-9 w-9 shrink-0 rounded bg-white/[0.07]" />
            <div className="min-w-0 flex-1 space-y-1.5">
              <div className="h-3 w-48 max-w-full rounded bg-white/[0.08]" />
              <div className="h-2.5 w-32 max-w-full rounded bg-white/[0.05]" />
            </div>
            <div className="h-3 w-12 rounded bg-white/[0.06]" />
          </div>
        ))}
      </div>
    );
  }

  if (tracks.length === 0) {
    return (
      <div className="flex h-full min-h-0 flex-1 items-center justify-center p-6">
        {emptyState}
      </div>
    );
  }

  const gridTemplate = showAlbumColumn
    ? "grid-cols-[40px_minmax(0,2.2fr)_minmax(0,1.2fr)_36px_54px_36px] md:grid-cols-[44px_minmax(0,2fr)_minmax(0,1.2fr)_minmax(0,1.2fr)_38px_58px_38px] lg:grid-cols-[44px_minmax(0,2fr)_minmax(0,1.2fr)_minmax(0,1.2fr)_56px_38px_60px_38px]"
    : "grid-cols-[40px_minmax(0,2.2fr)_minmax(0,1.3fr)_36px_54px_36px] lg:grid-cols-[44px_minmax(0,2.2fr)_minmax(0,1.3fr)_56px_38px_60px_38px]";

  const virtualItems = virtualizer.getVirtualItems();

  return (
    <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden">
      <div
        className={`grid shrink-0 items-center gap-2.5 border-b border-white/[0.06] bg-[#09090b] px-4 py-2.5 text-[11px] font-medium tracking-wider text-zinc-500 uppercase sm:gap-3 sm:px-6 ${gridTemplate}`}
      >
        <span className="text-center">#</span>
        <span>Title</span>
        <span>Artist</span>
        {showAlbumColumn && <span className="hidden md:block">Album</span>}
        <span className="hidden text-center lg:block">Format</span>
        <span className="sr-only">Like</span>
        <span className="text-right">Time</span>
        <span className="sr-only">Actions</span>
      </div>

      <div
        ref={scrollParentRef}
        className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-2 py-1 sm:px-3"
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
                className={`group absolute top-0 left-0 grid w-full items-center gap-2.5 rounded-lg px-2 transition-colors sm:gap-3 sm:px-3 ${gridTemplate} ${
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
                    aria-label={`Play ${track.title}`}
                    className="flex h-7 w-7 items-center justify-center rounded-md text-xs tabular-nums transition-colors group-hover:bg-white/[0.08]"
                  >
                    {isPlayingTrack ? (
                      <>
                        <span className="flex items-center justify-center group-hover:hidden">
                          <EqualizerIndicator playing={isActivelyPlaying} />
                        </span>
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
                  <div className="min-w-0 flex-1">
                    <p
                      title={track.title}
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
                    title={track.artist}
                    onClick={() => {
                      void actions.openTrackArtist(track.id);
                    }}
                    className="truncate text-left text-sm text-zinc-400 transition-colors hover:text-zinc-100 hover:underline"
                  >
                    {track.artist}
                  </button>
                ) : (
                  <span
                    title={track.artist}
                    className="truncate text-left text-sm text-zinc-400"
                  >
                    {track.artist}
                  </span>
                )}

                {showAlbumColumn &&
                  (track.providerId === "local" ? (
                    <button
                      type="button"
                      title={track.album}
                      onClick={() => {
                        void actions.openTrackAlbum(track.id);
                      }}
                      className="hidden truncate text-left text-sm text-zinc-400 transition-colors hover:text-zinc-100 hover:underline md:block"
                    >
                      {track.album}
                    </button>
                  ) : (
                    <span
                      title={track.album}
                      className="hidden truncate text-left text-sm text-zinc-400 md:block"
                    >
                      {track.album}
                    </span>
                  ))}

                <span className="hidden text-center text-[10px] font-medium tracking-wide text-zinc-500 uppercase lg:block">
                  {track.providerId === "local" ? track.format : track.providerId}
                </span>

                <div className="flex items-center justify-center">
                  {track.providerId === "local" && (
                    <button
                      type="button"
                      aria-label={track.isLiked ? "Unlike track" : "Like track"}
                      title={track.isLiked ? "Unlike" : "Like"}
                      onClick={() => {
                        void actions.toggleLiked(track.id, track.isLiked);
                      }}
                      className={`rounded-md p-1.5 transition-colors ${
                        track.isLiked
                          ? "text-violet-400 hover:text-violet-300"
                          : "text-zinc-500 opacity-0 group-hover:opacity-100 focus-visible:opacity-100 hover:text-zinc-200"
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
                    title="Track actions"
                    onClick={(e) => {
                      handleOpenMenu(e, track, vRow.index);
                    }}
                    className="rounded-md p-1 text-zinc-400 opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 hover:bg-white/[0.08] hover:text-white"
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
                    <span className="truncate" title={pl.name}>
                      {pl.name}
                    </span>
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
