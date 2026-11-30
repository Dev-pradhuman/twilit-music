import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

// M1 baseline DTO matching twilit_core::HealthStatus; M2 introduces automated IPC typegen.
interface HealthStatus {
  app: string;
  coreVersion: string;
  status: string;
}

type HealthState =
  | { kind: "loading" }
  | { kind: "ready"; data: HealthStatus }
  | { kind: "error"; message: string };

export function App() {
  const [health, setHealth] = useState<HealthState>({ kind: "loading" });

  useEffect(() => {
    let cancelled = false;

    async function loadHealth() {
      try {
        const result = await invoke<HealthStatus>("health_check");
        if (!cancelled) {
          setHealth({ kind: "ready", data: result });
        }
      } catch (err: unknown) {
        if (!cancelled) {
          const message = err instanceof Error ? err.message : String(err);
          setHealth({ kind: "error", message });
        }
      }
    }

    void loadHealth();

    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main className="flex min-h-screen items-center justify-center bg-zinc-950 p-6 text-zinc-100">
      <section className="w-full max-w-md rounded-xl border border-zinc-800 bg-zinc-900 p-6 shadow-lg">
        <h1 className="text-xl font-semibold tracking-tight text-white">twilit-music</h1>
        <p className="mt-1 text-sm text-zinc-400">Milestone 1 Desktop Shell</p>

        <div className="mt-5 rounded-lg border border-zinc-800 bg-zinc-950 p-4 text-sm">
          {health.kind === "loading" && (
            <p className="text-zinc-400">Checking Rust core IPC health...</p>
          )}
          {health.kind === "ready" && (
            <dl className="space-y-2">
              <div className="flex justify-between">
                <dt className="text-zinc-400">App</dt>
                <dd className="font-mono text-zinc-100">{health.data.app}</dd>
              </div>
              <div className="flex justify-between">
                <dt className="text-zinc-400">Core Version</dt>
                <dd className="font-mono text-zinc-100">{health.data.coreVersion}</dd>
              </div>
              <div className="flex justify-between">
                <dt className="text-zinc-400">IPC Status</dt>
                <dd className="font-mono text-emerald-400">{health.data.status}</dd>
              </div>
            </dl>
          )}
          {health.kind === "error" && (
            <p className="text-rose-400">IPC health check unavailable: {health.message}</p>
          )}
        </div>
      </section>
    </main>
  );
}
