import { useState, type SyntheticEvent } from "react";
import {
  BarChart3,
  Disc3,
  Download,
  FolderOpen,
  Globe,
  Heart,
  Loader2,
  Mic2,
  Music,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Settings,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { useTwilitStore } from "../state/context";
import type { NavView } from "../state/reducer";
import { PlaylistCover } from "./PlaylistCover";

function basename(path: string): string {
  const parts = path.split(/[/\\]/);
  return parts[parts.length - 1] ?? path;
}

export function Sidebar() {
  const { state, actions } = useTwilitStore();
  const [creatingPlaylist, setCreatingPlaylist] = useState(false);
  const [playlistDraft, setPlaylistDraft] = useState("");
  const collapsed = state.sidebarCollapsed;

  function isNavActive(kind: NavView["kind"]): boolean {
    if (kind === "albums" && state.nav.kind === "albumDetail") {
      return true;
    }
    if (kind === "artists" && state.nav.kind === "artistDetail") {
      return true;
    }
    return state.nav.kind === kind;
  }

  async function handleCreatePlaylist(e: SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    const trimmed = playlistDraft.trim();
    if (trimmed.length === 0) {
      return;
    }
    const createdId = await actions.createPlaylist(trimmed);
    if (createdId !== null) {
      setPlaylistDraft("");
      setCreatingPlaylist(false);
    }
  }

  const hasOnlineProviders = state.providers.some(
    (p) => p.requiresNetwork && p.enabled,
  );

  const navItems: Array<{
    kind: "songs" | "albums" | "artists" | "liked" | "stats" | "folders";
    label: string;
    count?: number;
    icon: typeof Music;
  }> = [
    { kind: "songs", label: "All Songs", count: state.tracks.length, icon: Music },
    { kind: "albums", label: "Albums", count: state.albums.length, icon: Disc3 },
    {
      kind: "artists",
      label: "Artists",
      count: state.artists.length,
      icon: Mic2,
    },
    {
      kind: "liked",
      label: "Liked Songs",
      count: state.likedTracks.length,
      icon: Heart,
    },
    {
      kind: "stats",
      label: "Insights",
      icon: BarChart3,
    },
    {
      kind: "folders",
      label: "Music Folders",
      count: state.roots.length,
      icon: FolderOpen,
    },
  ];

  return (
    <aside
      className={`flex shrink-0 flex-col border-r border-white/[0.07] bg-[#111115] transition-[width] duration-150 ${
        collapsed ? "w-16" : "w-56 lg:w-64"
      }`}
    >
      <div
        className={`flex h-14 items-center border-b border-white/[0.06] ${
          collapsed ? "justify-center px-2" : "justify-between px-4"
        }`}
      >
        {!collapsed && (
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-violet-500/20 text-violet-300 ring-1 ring-violet-400/30">
              <Music className="h-4 w-4" />
            </div>
            <span className="truncate text-sm font-semibold tracking-tight text-zinc-100">
              twilit
            </span>
          </div>
        )}

        <div className="flex items-center gap-1.5">
          {!collapsed && (
            <span
              title={
                hasOnlineProviders
                  ? "Opt-in streaming providers enabled"
                  : "100% offline local library"
              }
              className="hidden items-center gap-1 rounded-full border border-white/[0.08] bg-[#18181d] px-2 py-0.5 text-[10px] font-medium text-zinc-400 xl:inline-flex"
            >
              {hasOnlineProviders ? (
                <>
                  <Globe className="h-3 w-3 text-violet-400" />
                  Opt-in
                </>
              ) : (
                <>
                  <ShieldCheck className="h-3 w-3 text-emerald-400" />
                  Offline
                </>
              )}
            </span>
          )}
          <button
            type="button"
            aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"}
            title={collapsed ? "Expand sidebar" : "Collapse sidebar"}
            onClick={() => {
              actions.toggleSidebar();
            }}
            className="rounded-md p-1.5 text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-zinc-100"
          >
            {collapsed ? (
              <PanelLeftOpen className="h-4 w-4" />
            ) : (
              <PanelLeftClose className="h-4 w-4" />
            )}
          </button>
        </div>
      </div>

      <nav className={`space-y-0.5 pt-3 ${collapsed ? "px-2" : "px-2.5"}`}>
        {!collapsed && (
          <p className="px-2.5 pb-1 text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
            Library
          </p>
        )}
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = isNavActive(item.kind);
          return (
            <button
              key={item.kind}
              type="button"
              title={
                item.count !== undefined
                  ? `${item.label} (${item.count.toLocaleString()})`
                  : item.label
              }
              onClick={() => {
                actions.setNav({ kind: item.kind });
              }}
              className={`flex w-full items-center rounded-lg py-2 text-left text-sm transition-colors ${
                collapsed ? "justify-center px-2" : "justify-between px-2.5"
              } ${
                active
                  ? "bg-white/[0.08] font-medium text-white"
                  : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
              }`}
            >
              <span className="flex min-w-0 items-center gap-2.5">
                <Icon
                  className={`h-4 w-4 shrink-0 ${
                    active ? "text-violet-400" : "text-zinc-500"
                  }`}
                />
                {!collapsed && <span className="truncate">{item.label}</span>}
              </span>
              {!collapsed && item.count !== undefined && item.count > 0 && (
                <span className="ml-2 text-xs tabular-nums text-zinc-500">
                  {item.count.toLocaleString()}
                </span>
              )}
            </button>
          );
        })}

        {hasOnlineProviders && (
          <button
            type="button"
            title="Explore Online"
            onClick={() => {
              actions.setNav({ kind: "explore" });
            }}
            className={`flex w-full items-center rounded-lg py-2 text-left text-sm transition-colors ${
              collapsed ? "justify-center px-2" : "justify-between px-2.5"
            } ${
              isNavActive("explore")
                ? "bg-white/[0.08] font-medium text-white"
                : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
            }`}
          >
            <span className="flex min-w-0 items-center gap-2.5">
              <Globe
                className={`h-4 w-4 shrink-0 ${
                  isNavActive("explore") ? "text-violet-400" : "text-zinc-500"
                }`}
              />
              {!collapsed && <span className="truncate">Explore Online</span>}
            </span>
          </button>
        )}

        <button
          type="button"
          title="Providers & Settings"
          onClick={() => {
            actions.setNav({ kind: "settings" });
          }}
          className={`flex w-full items-center rounded-lg py-2 text-left text-sm transition-colors ${
            collapsed ? "justify-center px-2" : "justify-between px-2.5"
          } ${
            isNavActive("settings")
              ? "bg-white/[0.08] font-medium text-white"
              : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
          }`}
        >
          <span className="flex min-w-0 items-center gap-2.5">
            <Settings
              className={`h-4 w-4 shrink-0 ${
                isNavActive("settings") ? "text-violet-400" : "text-zinc-500"
              }`}
            />
            {!collapsed && (
              <span className="truncate">Providers &amp; Settings</span>
            )}
          </span>
        </button>
      </nav>

      <div className="mt-4 flex min-h-0 flex-1 flex-col overflow-y-auto border-t border-white/[0.06] pt-3">
        {!collapsed ? (
          <>
            <div className="flex items-center justify-between px-4 pb-1.5">
              <p className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
                Smart Playlists
              </p>
              <button
                type="button"
                onClick={() => {
                  actions.toggleSmartBuilder(true);
                }}
                title="New Smart Playlist"
                className="flex items-center gap-1 rounded-md px-1.5 py-0.5 text-xs text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-white"
              >
                <Plus className="h-3.5 w-3.5" />
                New
              </button>
            </div>

            <div className="mb-3 space-y-0.5 px-2.5">
              {state.smartPlaylists.length === 0 ? (
                <p className="px-2.5 py-1 text-xs text-zinc-600">
                  No smart playlists yet.
                </p>
              ) : (
                state.smartPlaylists.map((sp) => {
                  const active =
                    state.nav.kind === "smartPlaylist" &&
                    state.nav.smartPlaylistId === sp.id;
                  return (
                    <button
                      key={sp.id}
                      type="button"
                      title={sp.name}
                      onClick={() => {
                        actions.setNav({
                          kind: "smartPlaylist",
                          smartPlaylistId: sp.id,
                        });
                      }}
                      className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-sm transition-colors ${
                        active
                          ? "bg-white/[0.08] font-medium text-white"
                          : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                      }`}
                    >
                      <span className="flex min-w-0 items-center gap-2">
                        <Sparkles
                          className={`h-3.5 w-3.5 shrink-0 ${
                            active ? "text-violet-400" : "text-zinc-500"
                          }`}
                        />
                        <span className="truncate">{sp.name}</span>
                      </span>
                      <span className="ml-2 shrink-0 text-xs tabular-nums text-zinc-500">
                        {sp.trackCount}
                      </span>
                    </button>
                  );
                })
              )}
            </div>

            <div className="flex items-center justify-between border-t border-white/[0.06] px-4 pt-3 pb-1.5">
              <p className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
                Playlists
              </p>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => {
                    void actions.importPlaylistM3u8();
                  }}
                  title="Import M3U / M3U8 Playlist"
                  aria-label="Import M3U8 playlist"
                  className="rounded-md p-1 text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-white"
                >
                  <Download className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setCreatingPlaylist((prev) => !prev);
                    setPlaylistDraft("");
                  }}
                  title="New Playlist"
                  className="flex items-center gap-1 rounded-md px-1.5 py-0.5 text-xs text-zinc-400 transition-colors hover:bg-white/[0.06] hover:text-white"
                >
                  <Plus className="h-3.5 w-3.5" />
                  New
                </button>
              </div>
            </div>

            {creatingPlaylist && (
              <form
                onSubmit={(e) => {
                  void handleCreatePlaylist(e);
                }}
                className="mx-3 mb-2 rounded-lg border border-white/[0.1] bg-[#18181d] p-1.5"
              >
                <input
                  type="text"
                  autoFocus
                  value={playlistDraft}
                  placeholder="Playlist name..."
                  onChange={(e) => {
                    setPlaylistDraft(e.target.value);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Escape") {
                      e.stopPropagation();
                      setCreatingPlaylist(false);
                      setPlaylistDraft("");
                    }
                  }}
                  className="w-full rounded bg-transparent px-2 py-1 text-xs text-zinc-100 placeholder-zinc-500 outline-none"
                />
              </form>
            )}

            <div className="space-y-0.5 px-2.5 pb-3">
              {state.playlists.length === 0 ? (
                <p className="px-2.5 py-2 text-xs text-zinc-600">
                  No playlists yet.
                </p>
              ) : (
                state.playlists.map((pl) => {
                  const active =
                    state.nav.kind === "playlist" &&
                    state.nav.playlistId === pl.id;
                  return (
                    <button
                      key={pl.id}
                      type="button"
                      title={pl.name}
                      onClick={() => {
                        actions.setNav({ kind: "playlist", playlistId: pl.id });
                      }}
                      className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-sm transition-colors ${
                        active
                          ? "bg-white/[0.08] font-medium text-white"
                          : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                      }`}
                    >
                      <span className="flex min-w-0 items-center gap-2">
                        <PlaylistCover
                          hashes={state.playlistCovers[pl.id] ?? []}
                          alt={pl.name}
                          sizeClass="h-5 w-5"
                          roundedClass="rounded"
                          iconClassName="h-3 w-3"
                        />
                        <span className="truncate">{pl.name}</span>
                      </span>
                      <span className="ml-2 shrink-0 text-xs tabular-nums text-zinc-500">
                        {pl.trackCount}
                      </span>
                    </button>
                  );
                })
              )}
            </div>
          </>
        ) : (
          <div className="space-y-1 px-2">
            {state.smartPlaylists.map((sp) => {
              const active =
                state.nav.kind === "smartPlaylist" &&
                state.nav.smartPlaylistId === sp.id;
              return (
                <button
                  key={sp.id}
                  type="button"
                  title={`${sp.name} (${String(sp.trackCount)})`}
                  onClick={() => {
                    actions.setNav({
                      kind: "smartPlaylist",
                      smartPlaylistId: sp.id,
                    });
                  }}
                  className={`flex w-full items-center justify-center rounded-lg p-2 transition-colors ${
                    active
                      ? "bg-white/[0.08] text-violet-300"
                      : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                  }`}
                >
                  <Sparkles className="h-4 w-4" />
                </button>
              );
            })}
            {state.playlists.map((pl) => {
              const active =
                state.nav.kind === "playlist" &&
                state.nav.playlistId === pl.id;
              return (
                <button
                  key={pl.id}
                  type="button"
                  title={`${pl.name} (${String(pl.trackCount)})`}
                  onClick={() => {
                    actions.setNav({ kind: "playlist", playlistId: pl.id });
                  }}
                  className={`flex w-full items-center justify-center rounded-lg p-2 transition-colors ${
                    active
                      ? "bg-white/[0.08] text-violet-300"
                      : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
                  }`}
                >
                  <PlaylistCover
                    hashes={state.playlistCovers[pl.id] ?? []}
                    alt={pl.name}
                    sizeClass="h-5 w-5"
                    roundedClass="rounded"
                    iconClassName="h-3.5 w-3.5"
                  />
                </button>
              );
            })}
          </div>
        )}
      </div>

      {state.scanProgress.active && (
        <div
          title={
            state.scanProgress.currentPath ?? "Scanning local music folders..."
          }
          className="border-t border-white/[0.06] bg-[#141419] px-3 py-2.5"
        >
          <div
            className={`flex items-center gap-2 text-xs font-medium text-violet-300 ${
              collapsed ? "justify-center" : ""
            }`}
          >
            <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin" />
            {!collapsed && (
              <span>
                Scanning {state.scanProgress.scanned.toLocaleString()}
                {state.scanProgress.total !== null
                  ? ` / ${state.scanProgress.total.toLocaleString()}`
                  : ""}
              </span>
            )}
          </div>
          {!collapsed && state.scanProgress.currentPath !== null && (
            <p className="mt-1 truncate text-[11px] text-zinc-500">
              {basename(state.scanProgress.currentPath)}
            </p>
          )}
        </div>
      )}
    </aside>
  );
}
