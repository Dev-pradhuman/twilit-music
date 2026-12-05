import { useEffect, useRef } from "react";
import { AlertCircle, CheckCircle2, X } from "lucide-react";
import { isEditableTarget } from "./lib/format";
import { TwilitProvider } from "./state/TwilitProvider";
import { useTwilitStore } from "./state/context";
import { AlbumsView } from "./components/AlbumsView";
import { ArtistsView } from "./components/ArtistsView";
import {
  AlbumDetailView,
  ArtistDetailView,
  PlaylistDetailView,
} from "./components/DetailViews";
import { ExploreView } from "./components/ExploreView";
import { EqModal } from "./components/EqModal";
import { FoldersView } from "./components/FoldersView";
import { LyricsDrawer } from "./components/LyricsDrawer";
import { NowPlayingBar } from "./components/NowPlayingBar";
import { QueueDrawer } from "./components/QueueDrawer";
import { SearchHeader } from "./components/SearchHeader";
import { SearchView } from "./components/SearchView";
import { SettingsView } from "./components/SettingsView";
import { Sidebar } from "./components/Sidebar";
import {
  SmartPlaylistBuilderModal,
  SmartPlaylistView,
} from "./components/SmartPlaylistView";
import { LikedView, SongsView } from "./components/SongsView";
import { StatsView } from "./components/StatsView";

function DesktopShell() {
  const { state, actions, searchInputRef } = useTwilitStore();
  const stateRef = useRef(state);

  useEffect(() => {
    stateRef.current = state;
  }, [state]);

  useEffect(() => {
    function handleKeyDown(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }

      if (e.key === "Escape") {
        const cur = stateRef.current;
        if (cur.smartBuilderOpen) {
          e.preventDefault();
          actions.toggleSmartBuilder(false);
          return;
        }
        if (cur.dspModalOpen) {
          e.preventDefault();
          actions.toggleDspModal(false);
          return;
        }
        if (cur.queueOpen) {
          e.preventDefault();
          actions.toggleQueue(false);
          return;
        }
        if (cur.lyricsOpen) {
          e.preventDefault();
          actions.toggleLyrics(false);
          return;
        }
      }

      if (isEditableTarget(e.target)) {
        return;
      }

      if (e.key === "/") {
        e.preventDefault();
        searchInputRef.current?.focus();
        return;
      }

      if (e.code === "Space" || e.key === " ") {
        e.preventDefault();
        void actions.togglePlayPause();
        return;
      }

      if (e.key === "ArrowLeft") {
        e.preventDefault();
        void actions.seekRelative(-5_000);
        return;
      }

      if (e.key === "ArrowRight") {
        e.preventDefault();
        void actions.seekRelative(5_000);
        return;
      }

      if (e.key === "m" || e.key === "M") {
        e.preventDefault();
        void actions.toggleMute();
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [actions, searchInputRef]);

  function renderMainView() {
    switch (state.nav.kind) {
      case "songs":
        return <SongsView />;
      case "albums":
        return <AlbumsView />;
      case "albumDetail":
        return <AlbumDetailView album={state.nav.album} />;
      case "artists":
        return <ArtistsView />;
      case "artistDetail":
        return <ArtistDetailView artist={state.nav.artist} />;
      case "liked":
        return <LikedView />;
      case "playlist":
        return <PlaylistDetailView playlistId={state.nav.playlistId} />;
      case "smartPlaylist":
        return (
          <SmartPlaylistView smartPlaylistId={state.nav.smartPlaylistId} />
        );
      case "stats":
        return <StatsView />;
      case "folders":
        return <FoldersView />;
      case "explore":
        return <ExploreView />;
      case "settings":
        return <SettingsView />;
      case "search":
        return <SearchView query={state.nav.query} />;
    }
  }

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#09090b] text-zinc-100 select-none">
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <Sidebar />
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          <SearchHeader />
          <div className="relative flex min-h-0 flex-1 overflow-hidden">
            <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
              {renderMainView()}
            </main>
            <QueueDrawer />
            <LyricsDrawer />

            {state.toasts.length > 0 && (
              <div
                aria-live="polite"
                className="pointer-events-none absolute right-4 bottom-4 z-40 flex max-w-md flex-col items-end gap-2"
              >
                {state.toasts.map((item) => (
                  <div
                    key={item.id}
                    role="status"
                    className={`pointer-events-auto flex w-full items-center gap-2.5 rounded-xl border px-3.5 py-2.5 text-xs shadow-2xl transition-all ${
                      item.tone === "error"
                        ? "border-rose-500/40 bg-[#1c1215]/95 text-rose-200 backdrop-blur-md"
                        : "border-white/[0.12] bg-[#18181d]/95 text-zinc-100 backdrop-blur-md"
                    }`}
                  >
                    {item.tone === "error" ? (
                      <AlertCircle className="h-4 w-4 shrink-0 text-rose-400" />
                    ) : (
                      <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                    )}
                    <span className="truncate" title={item.text}>
                      {item.text}
                    </span>
                    <button
                      type="button"
                      aria-label="Dismiss notification"
                      onClick={() => {
                        actions.dismissToast(item.id);
                      }}
                      className="ml-1 rounded p-0.5 text-zinc-400 hover:text-white"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>

      <NowPlayingBar />
      <EqModal />
      <SmartPlaylistBuilderModal />
    </div>
  );
}

export function App() {
  return (
    <TwilitProvider>
      <DesktopShell />
    </TwilitProvider>
  );
}
