import { useEffect, useRef } from "react";
import { AlertCircle, CheckCircle2, Maximize2, X } from "lucide-react";
import { isEditableTarget } from "./lib/format";
import { buildAmbientBackdropStyle } from "./lib/ux";
import { TwilitProvider } from "./state/TwilitProvider";
import { useTwilitStore } from "./state/context";
import { AlbumsView } from "./components/AlbumsView";
import { ArtistsView } from "./components/ArtistsView";
import { ArtworkCover } from "./components/ArtworkCover";
import {
  AlbumDetailView,
  ArtistDetailView,
  PlaylistDetailView,
} from "./components/DetailViews";
import { ExploreView } from "./components/ExploreView";
import { EqModal } from "./components/EqModal";
import { FoldersView } from "./components/FoldersView";
import { NowPlayingBar } from "./components/NowPlayingBar";
import { RightContextPanel } from "./components/RightContextPanel";
import { SearchHeader } from "./components/SearchHeader";
import { SearchView } from "./components/SearchView";
import { SettingsView } from "./components/SettingsView";
import { Sidebar } from "./components/Sidebar";
import { SignalPathPopover } from "./components/SignalPathPopover";
import {
  SmartPlaylistBuilderModal,
  SmartPlaylistView,
} from "./components/SmartPlaylistView";
import { LikedView, SongsView } from "./components/SongsView";
import { StatsView } from "./components/StatsView";
import { TheatreModeView } from "./components/TheatreModeView";
import { TrackInspectorModal } from "./components/TrackInspectorModal";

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
        if (cur.signalPathOpen) {
          e.preventDefault();
          actions.toggleSignalPathPopover(false);
          return;
        }
        if (cur.inspectorTrack !== null) {
          e.preventDefault();
          actions.openTrackInspector(null);
          return;
        }
        if (cur.theatreOpen) {
          e.preventDefault();
          actions.toggleTheatre(false);
          return;
        }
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
        if (cur.contextPanel !== "closed") {
          e.preventDefault();
          actions.setContextPanel("closed");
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
        return;
      }

      if (e.key === "q" || e.key === "Q") {
        e.preventDefault();
        actions.setContextPanel("queue", true);
        return;
      }

      if (e.key === "l" || e.key === "L") {
        e.preventDefault();
        actions.setContextPanel("lyrics", true);
        return;
      }

      if (e.key === "i" || e.key === "I") {
        e.preventDefault();
        actions.setContextPanel("info", true);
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

  const activeTrack = state.snapshot.currentTrack;
  const ambientBackdropStyle = buildAmbientBackdropStyle(
    activeTrack?.dominantColorHex,
    activeTrack?.secondaryColorHex,
    0.16,
  );

  return (
    <div
      style={ambientBackdropStyle}
      className="flex h-screen w-screen flex-col overflow-hidden bg-[#09090b] text-zinc-100 select-none"
    >
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {!state.compactMode && <Sidebar />}
        <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
          {!state.compactMode && <SearchHeader />}
          <div className="relative flex min-h-0 flex-1 overflow-hidden">
            {state.compactMode ? (
              <main className="flex min-w-0 flex-1 flex-col items-center justify-center overflow-y-auto p-6">
                <div className="flex w-full max-w-md flex-col items-center rounded-2xl border border-white/[0.08] bg-[#111115]/90 p-6 text-center shadow-2xl backdrop-blur-md">
                  <div className="mb-3 flex w-full items-center justify-between text-xs text-zinc-400">
                    <span>Compact Mini-Player</span>
                    <button
                      type="button"
                      onClick={() => {
                        actions.toggleCompactMode(false);
                      }}
                      className="inline-flex items-center gap-1 rounded-md border border-white/[0.08] px-2 py-1 text-zinc-200 hover:bg-white/[0.06]"
                    >
                      <Maximize2 className="h-3 w-3" />
                      Full Window
                    </button>
                  </div>
                  <ArtworkCover
                    artworkHash={activeTrack?.artworkHash}
                    alt={activeTrack?.album ?? "Compact Player"}
                    sizeClass="h-44 w-44"
                    roundedClass="rounded-2xl"
                    variant="album"
                    iconClassName="h-12 w-12"
                  />
                  <h2 className="mt-4 max-w-full truncate text-lg font-semibold text-white">
                    {activeTrack?.title ?? "Nothing playing"}
                  </h2>
                  <p className="mt-0.5 max-w-full truncate text-xs text-zinc-400">
                    {activeTrack?.artist ?? "Open Full Window to browse your library"}
                  </p>
                </div>
              </main>
            ) : (
              <main className="flex min-w-0 flex-1 flex-col overflow-hidden">
                {renderMainView()}
              </main>
            )}
            <RightContextPanel />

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
      <SignalPathPopover />
      <TrackInspectorModal />
      <TheatreModeView />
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
