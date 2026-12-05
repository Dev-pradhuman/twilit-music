import { useState, type SyntheticEvent } from "react";
import {
  CheckCircle2,
  Globe,
  HardDrive,
  KeyRound,
  Loader2,
  MicVocal,
  Power,
  Radio,
  RefreshCw,
  Server,
  ShieldCheck,
  Sliders,
} from "lucide-react";
import { useTwilitStore } from "../state/context";

export function SettingsView() {
  const { state, actions } = useTwilitStore();
  const audius = state.providers.find((p) => p.id === "audius") ?? null;
  const subsonic = state.providers.find((p) => p.id === "subsonic") ?? null;

  const [serverUrlDraft, setServerUrlDraft] = useState<string | null>(null);
  const [usernameDraft, setUsernameDraft] = useState<string | null>(null);
  const [password, setPassword] = useState("");
  const [testingId, setTestingId] = useState<string | null>(null);
  const [savingSubsonic, setSavingSubsonic] = useState(false);

  const serverUrl = serverUrlDraft ?? subsonic?.baseUrl ?? "";
  const username = usernameDraft ?? subsonic?.username ?? "";

  async function handleSaveSubsonic(e: SyntheticEvent<HTMLFormElement>) {
    e.preventDefault();
    setSavingSubsonic(true);
    const saved = await actions.configureSubsonic({
      serverUrl,
      username,
      password,
    });
    setSavingSubsonic(false);
    if (saved) {
      setServerUrlDraft(null);
      setUsernameDraft(null);
      setPassword("");
    }
  }

  async function handleTest(providerId: string) {
    setTestingId(providerId);
    await actions.testProviderConnection(providerId);
    setTestingId(null);
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col overflow-y-auto p-4 sm:p-6">
      <div className="border-b border-white/[0.06] pb-5">
        <h1 className="text-xl font-semibold tracking-tight text-white">
          Providers &amp; Settings
        </h1>
        <p className="mt-1 text-xs text-zinc-400">
          Manage local playback privacy and optional external streaming sources.
        </p>
      </div>

      <div className="mt-5 flex items-start gap-3 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-4 py-3.5">
        <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
        <div className="text-xs leading-relaxed text-emerald-100">
          <span className="font-semibold">Offline by default</span> &mdash;
          external network requests occur only to providers you explicitly
          enable below. Passwords are stored exclusively in your OS keyring and
          never written to SQLite.
        </div>
      </div>

      <div className="mt-5 space-y-4">
        {/* Local Provider */}
        <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-5">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <div className="flex h-10 w-10 items-center justify-center rounded-lg bg-[#18181d] text-emerald-400">
                <HardDrive className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-sm font-semibold text-zinc-100">
                  Local Music Library
                </h2>
                <p className="text-xs text-zinc-400">
                  Pure-Rust SQLite FTS5 catalog with zero outbound sockets.
                </p>
              </div>
            </div>
            <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-[11px] font-medium text-emerald-300">
              <CheckCircle2 className="h-3.5 w-3.5" />
              Active · 0 Network
            </span>
          </div>
        </div>

        {/* Audius Provider */}
        <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-5">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="flex items-start gap-3">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-[#18181d] text-violet-400">
                <Globe className="h-5 w-5" />
              </div>
              <div>
                <div className="flex items-center gap-2">
                  <h2 className="text-sm font-semibold text-zinc-100">
                    Audius (Free Public Catalog)
                  </h2>
                  <span
                    className={`rounded-full px-2 py-0.5 text-[10px] font-medium ${
                      audius?.enabled === true
                        ? "bg-violet-500/20 text-violet-300"
                        : "bg-white/[0.06] text-zinc-500"
                    }`}
                  >
                    {audius?.enabled === true ? "Enabled" : "Disabled"}
                  </span>
                </div>
                <p className="mt-0.5 text-xs text-zinc-400">
                  No-account open catalog streaming via{" "}
                  <span className="font-mono text-zinc-300">
                    {audius?.baseUrl ?? "https://api.audius.co/v1"}
                  </span>
                  .
                </p>
                {audius?.lastError !== null && audius?.lastError !== undefined && (
                  <p className="mt-1.5 text-xs text-rose-400">
                    {audius.lastError}
                  </p>
                )}
              </div>
            </div>

            <div className="flex items-center gap-2">
              {audius?.enabled === true && (
                <>
                  <button
                    type="button"
                    disabled={testingId === "audius"}
                    onClick={() => {
                      void handleTest("audius");
                    }}
                    className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs font-medium text-zinc-200 hover:bg-[#222229] disabled:opacity-50"
                  >
                    {testingId === "audius" ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="h-3.5 w-3.5" />
                    )}
                    Test
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      actions.selectOnlineProvider("audius");
                      actions.setNav({ kind: "explore" });
                    }}
                    className="inline-flex h-8 items-center rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs font-medium text-violet-300 hover:bg-[#222229]"
                  >
                    Explore
                  </button>
                </>
              )}

              <button
                type="button"
                onClick={() => {
                  void actions.setAudiusEnabled(!(audius?.enabled ?? false));
                }}
                className={`inline-flex h-8 items-center gap-1.5 rounded-lg px-3.5 text-xs font-semibold transition-colors ${
                  audius?.enabled === true
                    ? "border border-white/[0.1] bg-[#18181d] text-zinc-200 hover:bg-rose-500/15 hover:text-rose-300"
                    : "bg-violet-500 text-white hover:bg-violet-400"
                }`}
              >
                <Power className="h-3.5 w-3.5" />
                {audius?.enabled === true ? "Disable" : "Enable Audius"}
              </button>
            </div>
          </div>
        </div>

        {/* OpenSubsonic / Navidrome / Jellyfin Provider */}
        <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-5">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="flex items-start gap-3">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-[#18181d] text-violet-400">
                <Server className="h-5 w-5" />
              </div>
              <div>
                <div className="flex items-center gap-2">
                  <h2 className="text-sm font-semibold text-zinc-100">
                    OpenSubsonic / Navidrome / Jellyfin
                  </h2>
                  <span
                    className={`rounded-full px-2 py-0.5 text-[10px] font-medium ${
                      subsonic?.enabled === true
                        ? subsonic.connected
                          ? "bg-emerald-500/20 text-emerald-300"
                          : "bg-violet-500/20 text-violet-300"
                        : "bg-white/[0.06] text-zinc-500"
                    }`}
                  >
                    {subsonic?.enabled === true
                      ? subsonic.connected
                        ? "Connected"
                        : "Enabled"
                      : "Disabled"}
                  </span>
                </div>
                <p className="mt-0.5 text-xs text-zinc-400">
                  Stream from your own OpenSubsonic server using salted MD5
                  token auth via OS keyring.
                </p>
                {subsonic?.enabled === true &&
                  subsonic.baseUrl !== null &&
                  subsonic.username !== null && (
                    <p className="mt-1 font-mono text-[11px] text-zinc-300">
                      {subsonic.username} @ {subsonic.baseUrl}
                    </p>
                  )}
                {subsonic?.lastError !== null &&
                  subsonic?.lastError !== undefined && (
                    <p className="mt-1.5 text-xs text-rose-400">
                      {subsonic.lastError}
                    </p>
                  )}
              </div>
            </div>

            {subsonic?.enabled === true && (
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={testingId === "subsonic"}
                  onClick={() => {
                    void handleTest("subsonic");
                  }}
                  className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs font-medium text-zinc-200 hover:bg-[#222229] disabled:opacity-50"
                >
                  {testingId === "subsonic" ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <RefreshCw className="h-3.5 w-3.5" />
                  )}
                  Test Connection
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setServerUrlDraft(null);
                    setUsernameDraft(null);
                    setPassword("");
                    void actions.disableSubsonic();
                  }}
                  className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 text-xs font-medium text-rose-300 hover:bg-rose-500/15"
                >
                  Disable &amp; Clear Keyring
                </button>
              </div>
            )}
          </div>

          <form
            onSubmit={(e) => {
              void handleSaveSubsonic(e);
            }}
            className="mt-4 grid gap-3 border-t border-white/[0.06] pt-4 sm:grid-cols-3"
          >
            <div>
              <label className="mb-1 block text-[11px] font-medium text-zinc-400">
                Server URL
              </label>
              <input
                type="url"
                required
                value={serverUrl}
                onChange={(e) => {
                  setServerUrlDraft(e.target.value);
                }}
                placeholder="https://music.example.com"
                className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] px-3 text-xs text-zinc-100 placeholder-zinc-600 outline-none focus:border-violet-400/50"
              />
            </div>

            <div>
              <label className="mb-1 block text-[11px] font-medium text-zinc-400">
                Username
              </label>
              <input
                type="text"
                required
                value={username}
                onChange={(e) => {
                  setUsernameDraft(e.target.value);
                }}
                placeholder="listener"
                className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] px-3 text-xs text-zinc-100 placeholder-zinc-600 outline-none focus:border-violet-400/50"
              />
            </div>

            <div>
              <label className="mb-1 flex items-center gap-1 text-[11px] font-medium text-zinc-400">
                <KeyRound className="h-3 w-3 text-zinc-500" />
                Password (OS Keyring only)
              </label>
              <input
                type="password"
                required
                value={password}
                onChange={(e) => {
                  setPassword(e.target.value);
                }}
                placeholder="Enter password to save..."
                className="h-9 w-full rounded-lg border border-white/[0.08] bg-[#18181d] px-3 text-xs text-zinc-100 placeholder-zinc-600 outline-none focus:border-violet-400/50"
              />
            </div>

            <div className="flex justify-end pt-1 sm:col-span-3">
              <button
                type="submit"
                disabled={savingSubsonic}
                className="inline-flex h-9 items-center gap-2 rounded-lg bg-violet-500 px-4 text-xs font-semibold text-white transition-colors hover:bg-violet-400 disabled:opacity-50"
              >
                {savingSubsonic && (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                )}
                Save &amp; Enable Server
              </button>
            </div>
          </form>
        </div>

        {/* Online Lyrics Lookup (LRCLIB) */}
        <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-5">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="flex items-start gap-3">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-[#18181d] text-violet-400">
                <MicVocal className="h-5 w-5" />
              </div>
              <div>
                <div className="flex items-center gap-2">
                  <h2 className="text-sm font-semibold text-zinc-100">
                    Online Lyrics Lookup (LRCLIB)
                  </h2>
                  <span
                    className={`rounded-full px-2 py-0.5 text-[10px] font-medium ${
                      state.lrclibEnabled
                        ? "bg-violet-500/20 text-violet-300"
                        : "bg-white/[0.06] text-zinc-500"
                    }`}
                  >
                    {state.lrclibEnabled ? "Enabled" : "Disabled (Offline)"}
                  </span>
                </div>
                <p className="mt-0.5 text-xs text-zinc-400">
                  Off by default. Sidecar <span className="font-mono">.lrc</span>{" "}
                  files and embedded tags are always checked first; when
                  enabled, missing lyrics query{" "}
                  <span className="font-mono text-zinc-300">lrclib.net</span>{" "}
                  by title/artist/duration and cache locally in SQLite.
                </p>
              </div>
            </div>

            <button
              type="button"
              onClick={() => {
                void actions.setLrclibEnabled(!state.lrclibEnabled);
              }}
              className={`inline-flex h-8 items-center gap-1.5 rounded-lg px-3.5 text-xs font-semibold transition-colors ${
                state.lrclibEnabled
                  ? "border border-white/[0.1] bg-[#18181d] text-zinc-200 hover:bg-rose-500/15 hover:text-rose-300"
                  : "bg-violet-500 text-white hover:bg-violet-400"
              }`}
            >
              <Power className="h-3.5 w-3.5" />
              {state.lrclibEnabled ? "Disable LRCLIB" : "Enable LRCLIB"}
            </button>
          </div>
        </div>

        {/* Desktop Behavior & Track Radio */}
        <div className="rounded-xl border border-white/[0.07] bg-[#111115] p-5">
          <div className="flex items-center gap-3 pb-4 border-b border-white/[0.06]">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-[#18181d] text-violet-400">
              <Sliders className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">
                Desktop &amp; Playback Behavior
              </h2>
              <p className="text-xs text-zinc-400">
                System tray integration and automatic local queue continuation.
              </p>
            </div>
          </div>

          <div className="mt-4 space-y-3 text-xs">
            <label className="flex cursor-pointer items-center justify-between gap-4 rounded-lg border border-white/[0.06] bg-white/[0.02] px-3.5 py-2.5">
              <div>
                <p className="font-medium text-zinc-100">
                  Minimize to System Tray on Close
                </p>
                <p className="text-zinc-400">
                  Keep audio playing quietly in the tray when closing the window. Use Tray &rarr; Quit to exit.
                </p>
              </div>
              <input
                type="checkbox"
                checked={state.minimizeToTray}
                onChange={(e) => {
                  void actions.setMinimizeToTray(e.target.checked);
                }}
                className="h-4 w-4 accent-violet-500"
              />
            </label>

            <label className="flex cursor-pointer items-center justify-between gap-4 rounded-lg border border-white/[0.06] bg-white/[0.02] px-3.5 py-2.5">
              <div className="flex items-start gap-2.5">
                <Radio className="mt-0.5 h-4 w-4 shrink-0 text-violet-400" />
                <div>
                  <p className="font-medium text-zinc-100">
                    Autoplay Local Track Radio
                  </p>
                  <p className="text-zinc-400">
                    Automatically queue similar tracks from your local library when playback reaches the end of the queue.
                  </p>
                </div>
              </div>
              <input
                type="checkbox"
                checked={state.autoplayRadio}
                onChange={(e) => {
                  void actions.setAutoplayRadio(e.target.checked);
                }}
                className="h-4 w-4 accent-violet-500"
              />
            </label>
          </div>
        </div>
      </div>
    </section>
  );
}
