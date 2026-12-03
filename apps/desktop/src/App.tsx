import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { AppError, AppPaths, DbHealth, HealthStatus } from "./bindings";

interface DiagnosticsPayload {
  core: HealthStatus;
  db: DbHealth;
  paths: AppPaths;
}

type DiagnosticsState =
  | { kind: "loading" }
  | { kind: "ready"; data: DiagnosticsPayload }
  | { kind: "error"; message: string };

function formatIpcError(err: unknown): string {
  if (typeof err === "object" && err !== null && "code" in err && "message" in err) {
    const appErr = err as AppError;
    return `[${appErr.code}] ${appErr.message}`;
  }
  return err instanceof Error ? err.message : String(err);
}

export function App() {
  const [state, setState] = useState<DiagnosticsState>({ kind: "loading" });

  useEffect(() => {
    let cancelled = false;

    async function loadDiagnostics() {
      try {
        const [core, db, paths] = await Promise.all([
          invoke<HealthStatus>("health_check"),
          invoke<DbHealth>("db_health_check"),
          invoke<AppPaths>("get_app_paths"),
        ]);
        if (!cancelled) {
          setState({ kind: "ready", data: { core, db, paths } });
        }
      } catch (err: unknown) {
        if (!cancelled) {
          setState({ kind: "error", message: formatIpcError(err) });
        }
      }
    }

    void loadDiagnostics();

    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main className="flex min-h-screen items-center justify-center bg-zinc-950 p-6 text-zinc-100">
      <section className="w-full max-w-lg rounded-xl border border-zinc-800 bg-zinc-900 p-6 shadow-lg">
        <h1 className="text-xl font-semibold tracking-tight text-white">twilit-music</h1>
        <p className="mt-1 text-sm text-zinc-400">Milestone 2 Foundational Diagnostics</p>

        <div className="mt-5 space-y-4 text-sm">
          {state.kind === "loading" && (
            <div className="rounded-lg border border-zinc-800 bg-zinc-950 p-4 text-zinc-400">
              Initializing Rust core and SQLite storage diagnostics...
            </div>
          )}

          {state.kind === "ready" && (
            <>
              <div className="rounded-lg border border-zinc-800 bg-zinc-950 p-4">
                <h2 className="mb-2 text-xs font-medium tracking-wider text-zinc-400 uppercase">
                  Core Health
                </h2>
                <dl className="space-y-1.5">
                  <div className="flex justify-between">
                    <dt className="text-zinc-400">App</dt>
                    <dd className="font-mono text-zinc-100">{state.data.core.app}</dd>
                  </div>
                  <div className="flex justify-between">
                    <dt className="text-zinc-400">Core Version</dt>
                    <dd className="font-mono text-zinc-100">{state.data.core.coreVersion}</dd>
                  </div>
                  <div className="flex justify-between">
                    <dt className="text-zinc-400">IPC Status</dt>
                    <dd className="font-mono text-emerald-400">{state.data.core.status}</dd>
                  </div>
                </dl>
              </div>

              <div className="rounded-lg border border-zinc-800 bg-zinc-950 p-4">
                <h2 className="mb-2 text-xs font-medium tracking-wider text-zinc-400 uppercase">
                  SQLite Storage
                </h2>
                <dl className="space-y-1.5">
                  <div className="flex justify-between">
                    <dt className="text-zinc-400">Migration Status</dt>
                    <dd className="font-mono text-emerald-400">
                      {state.data.db.ok ? "ok" : "degraded"} (v{state.data.db.schemaVersion})
                    </dd>
                  </div>
                  <div className="flex justify-between">
                    <dt className="text-zinc-400">Journal / Foreign Keys</dt>
                    <dd className="font-mono text-zinc-100">
                      {state.data.db.journalMode.toUpperCase()} /{" "}
                      {state.data.db.foreignKeysEnabled ? "ON" : "OFF"}
                    </dd>
                  </div>
                  <div className="flex justify-between">
                    <dt className="text-zinc-400">Tracks / Playlists</dt>
                    <dd className="font-mono text-zinc-100">
                      {state.data.db.trackCount} / {state.data.db.playlistCount}
                    </dd>
                  </div>
                </dl>
              </div>

              <div className="rounded-lg border border-zinc-800 bg-zinc-950 p-4">
                <h2 className="mb-2 text-xs font-medium tracking-wider text-zinc-400 uppercase">
                  Resolved OS Paths
                </h2>
                <dl className="space-y-1.5">
                  <div>
                    <dt className="text-xs text-zinc-400">Database</dt>
                    <dd className="truncate font-mono text-xs text-zinc-200">
                      {state.data.paths.dbPath}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-xs text-zinc-400">Artwork Cache</dt>
                    <dd className="truncate font-mono text-xs text-zinc-200">
                      {state.data.paths.artworkCacheDir}
                    </dd>
                  </div>
                </dl>
              </div>
            </>
          )}

          {state.kind === "error" && (
            <div className="rounded-lg border border-rose-900 bg-zinc-950 p-4 text-rose-400">
              Diagnostics unavailable: {state.message}
            </div>
          )}
        </div>
      </section>
    </main>
  );
}
