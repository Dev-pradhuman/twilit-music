import {
  CheckCircle2,
  FolderOpen,
  FolderPlus,
  Loader2,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { useTwilitStore } from "../state/context";

function formatUnixTimestamp(unixSecs: number | null): string {
  if (unixSecs === null || unixSecs <= 0) {
    return "Never scanned";
  }
  return new Date(unixSecs * 1000).toLocaleString();
}

export function FoldersView() {
  const { state, actions } = useTwilitStore();
  const isScanning = state.scanProgress.active;

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-y-auto p-6">
      <div className="flex flex-wrap items-center justify-between gap-4 border-b border-white/[0.06] pb-5">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-white">
            Music Folders
          </h1>
          <p className="mt-1 text-xs text-zinc-400">
            Select local directories to index incrementally and watch live for
            changes.
          </p>
        </div>

        <div className="flex items-center gap-2.5">
          <button
            type="button"
            disabled={isScanning || state.roots.length === 0}
            onClick={() => {
              void actions.rescanLibrary();
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3.5 text-xs font-medium text-zinc-200 transition-colors hover:bg-[#222229] disabled:opacity-40"
          >
            {isScanning ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin text-violet-400" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
            Rescan All
          </button>

          <button
            type="button"
            onClick={() => {
              void actions.pickAndAddMusicFolder();
            }}
            className="inline-flex h-9 items-center gap-1.5 rounded-lg bg-violet-500 px-4 text-xs font-semibold text-white transition-colors hover:bg-violet-400"
          >
            <FolderPlus className="h-4 w-4" />
            Add Music Folder
          </button>
        </div>
      </div>

      {isScanning && (
        <div className="mt-5 rounded-xl border border-violet-500/30 bg-violet-500/10 p-4">
          <div className="flex items-center justify-between text-xs font-medium text-violet-200">
            <span className="flex items-center gap-2">
              <Loader2 className="h-4 w-4 animate-spin text-violet-400" />
              Indexing local audio library...
            </span>
            <span className="tabular-nums">
              {state.scanProgress.scanned.toLocaleString()}
              {state.scanProgress.total !== null
                ? ` / ${state.scanProgress.total.toLocaleString()}`
                : ""}{" "}
              files
            </span>
          </div>
          {state.scanProgress.currentPath !== null && (
            <p className="mt-1.5 truncate font-mono text-[11px] text-violet-300/80">
              {state.scanProgress.currentPath}
            </p>
          )}
        </div>
      )}

      {!isScanning && state.lastScanSummary !== null && (
        <div className="mt-5 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-[#111115] px-4 py-3 text-xs">
          <div className="flex items-center gap-2 text-emerald-400">
            <CheckCircle2 className="h-4 w-4 shrink-0" />
            <span className="font-medium">Last scan completed</span>
          </div>
          <div className="flex flex-wrap items-center gap-4 tabular-nums text-zinc-400">
            <span>Scanned: {state.lastScanSummary.scannedFiles}</span>
            <span className="text-emerald-400">
              +{state.lastScanSummary.added} added
            </span>
            <span>{state.lastScanSummary.updated} updated</span>
            <span>{state.lastScanSummary.unchanged} unchanged</span>
            <span>{state.lastScanSummary.removed} removed</span>
            <span>{state.lastScanSummary.durationMs} ms</span>
          </div>
        </div>
      )}

      <div className="mt-5 space-y-2.5">
        {state.roots.length === 0 ? (
          <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-white/[0.1] bg-[#111115]/60 px-6 py-14 text-center">
            <FolderOpen className="mb-3 h-9 w-9 text-zinc-600" />
            <p className="text-sm font-medium text-zinc-200">
              No music directories configured
            </p>
            <p className="mt-1 max-w-md text-xs text-zinc-500">
              Click &ldquo;Add Music Folder&rdquo; above to choose a folder on
              disk. Your audio files stay untouched and nothing leaves your
              machine.
            </p>
          </div>
        ) : (
          state.roots.map((root) => (
            <div
              key={root.id}
              className="flex items-center justify-between gap-4 rounded-xl border border-white/[0.07] bg-[#111115] px-4 py-3.5"
            >
              <div className="flex min-w-0 items-center gap-3">
                <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg bg-[#18181d] text-violet-400">
                  <FolderOpen className="h-4 w-4" />
                </div>
                <div className="min-w-0">
                  <p className="truncate font-mono text-xs font-medium text-zinc-100">
                    {root.path}
                  </p>
                  <p className="mt-0.5 text-[11px] text-zinc-500">
                    Last scanned: {formatUnixTimestamp(root.lastScannedUnix)}
                  </p>
                </div>
              </div>

              <button
                type="button"
                aria-label={`Remove folder ${root.path}`}
                onClick={() => {
                  void actions.removeMusicFolder(root.path);
                }}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-white/[0.08] px-2.5 py-1.5 text-xs text-zinc-400 transition-colors hover:border-rose-500/40 hover:bg-rose-500/10 hover:text-rose-300"
              >
                <Trash2 className="h-3.5 w-3.5" />
                Remove
              </button>
            </div>
          ))
        )}
      </div>
    </section>
  );
}
