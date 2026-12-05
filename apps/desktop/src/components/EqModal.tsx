import { SlidersHorizontal, Sparkles, Volume2, X } from "lucide-react";
import type { AudioDspSettings, EqPreset, ReplayGainMode } from "../bindings";
import { EQ_BAND_LABELS, EQ_PRESETS, type EqBandsTuple } from "../lib/lyrics";
import { useTwilitStore } from "../state/context";

function withBandGain(
  bands: EqBandsTuple,
  index: number,
  nextVal: number,
): EqBandsTuple {
  const copy: [
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
  ] = [...bands];
  if (index >= 0 && index < 10) {
    copy[index] = nextVal;
  }
  return copy;
}

function formatDb(db: number): string {
  const sign = db > 0 ? "+" : "";
  return `${sign}${db.toFixed(1)}`;
}

export function EqModal() {
  const { state, actions } = useTwilitStore();
  if (!state.dspModalOpen) {
    return null;
  }

  const dsp = state.dspSettings;
  const activeRg = state.snapshot.currentTrack?.replayGain ?? null;

  function commitDsp(next: AudioDspSettings, immediate = true) {
    void actions.updateDspSettings(next, { immediate });
  }

  function applyPreset(presetId: EqPreset) {
    const found = EQ_PRESETS.find((p) => p.id === presetId);
    if (found === undefined) {
      return;
    }
    commitDsp({
      ...dsp,
      eq: {
        enabled: presetId === "flat" ? dsp.eq.enabled : true,
        preampDb: found.preampDb,
        bandsDb: [...found.bandsDb] as EqBandsTuple,
      },
    });
  }

  const rgOptions: ReadonlyArray<{
    value: ReplayGainMode;
    label: string;
    desc: string;
  }> = [
    { value: "off", label: "Off", desc: "Bit-exact playback gain" },
    { value: "track", label: "Track", desc: "Normalize individual tracks" },
    { value: "album", label: "Album", desc: "Preserve album dynamics" },
  ];

  const crossfadeSecs = dsp.crossfadeMs / 1000;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Audio DSP and Equalizer Settings"
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          actions.toggleDspModal(false);
        }
      }}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <div className="flex max-h-[90vh] w-full max-w-3xl flex-col overflow-hidden rounded-2xl border border-white/[0.1] bg-[#111115] shadow-2xl">
        <div className="flex items-center justify-between border-b border-white/[0.06] px-6 py-4">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-violet-500/20 text-violet-300">
              <SlidersHorizontal className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-white">
                Audio Engine &amp; 10-Band EQ
              </h2>
              <p className="text-[11px] text-zinc-400">
                Pure-Rust 64-bit RBJ biquad equalizer, ReplayGain &amp;
                equal-power crossfade
              </p>
            </div>
          </div>

          <button
            type="button"
            aria-label="Close Audio Settings"
            title="Close (Escape)"
            onClick={() => {
              actions.toggleDspModal(false);
            }}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-white/[0.06] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-6 overflow-y-auto p-6">
          {/* Equalizer section */}
          <div className="rounded-xl border border-white/[0.07] bg-[#141419] p-4">
            <div className="flex flex-wrap items-center justify-between gap-3 pb-4">
              <div className="flex flex-wrap items-center gap-3">
                <button
                  type="button"
                  onClick={() => {
                    commitDsp({
                      ...dsp,
                      eq: {
                        ...dsp.eq,
                        enabled: !dsp.eq.enabled,
                      },
                    });
                  }}
                  className={`rounded-lg px-3 py-1.5 text-xs font-semibold transition-colors ${
                    dsp.eq.enabled
                      ? "bg-violet-500 text-white"
                      : "border border-white/[0.1] bg-[#18181d] text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  EQ: {dsp.eq.enabled ? "On" : "Bypassed"}
                </button>
                <span className="text-xs text-zinc-400">Presets:</span>
                <div className="flex flex-wrap gap-1.5">
                  {EQ_PRESETS.map((preset) => (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => {
                        applyPreset(preset.id);
                      }}
                      className="rounded-md border border-white/[0.08] bg-[#18181d] px-2.5 py-1 text-[11px] font-medium text-zinc-300 transition-colors hover:border-violet-400/40 hover:text-white"
                    >
                      {preset.label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="flex items-center gap-2 text-xs text-zinc-300">
                <span className="text-zinc-400">Preamp</span>
                <input
                  type="range"
                  aria-label="EQ Preamp"
                  min={-12}
                  max={12}
                  step={0.5}
                  value={dsp.eq.preampDb}
                  onChange={(e) => {
                    commitDsp(
                      {
                        ...dsp,
                        eq: {
                          ...dsp.eq,
                          preampDb: Number(e.target.value),
                        },
                      },
                      false,
                    );
                  }}
                  onMouseUp={(e) => {
                    commitDsp(
                      {
                        ...dsp,
                        eq: {
                          ...dsp.eq,
                          preampDb: Number(e.currentTarget.value),
                        },
                      },
                      true,
                    );
                  }}
                  onTouchEnd={(e) => {
                    commitDsp(
                      {
                        ...dsp,
                        eq: {
                          ...dsp.eq,
                          preampDb: Number(e.currentTarget.value),
                        },
                      },
                      true,
                    );
                  }}
                  className="w-24 accent-violet-400"
                />
                <span className="w-12 text-right font-mono text-[11px] tabular-nums text-violet-300">
                  {formatDb(dsp.eq.preampDb)} dB
                </span>
              </div>
            </div>

            <div className="grid grid-cols-5 gap-3 sm:grid-cols-10">
              {EQ_BAND_LABELS.map((label, idx) => {
                const dbVal = dsp.eq.bandsDb[idx] ?? 0;
                return (
                  <div
                    key={label}
                    className="flex flex-col items-center gap-2 rounded-lg border border-white/[0.05] bg-[#111115] px-1.5 py-3"
                  >
                    <span className="font-mono text-[10px] tabular-nums text-violet-300">
                      {formatDb(dbVal)}
                    </span>
                    <input
                      type="range"
                      aria-label={`${label} Hz EQ band`}
                      min={-12}
                      max={12}
                      step={0.5}
                      value={dbVal}
                      onChange={(e) => {
                        const val = Number(e.target.value);
                        commitDsp(
                          {
                            ...dsp,
                            eq: {
                              ...dsp.eq,
                              enabled: true,
                              bandsDb: withBandGain(dsp.eq.bandsDb, idx, val),
                            },
                          },
                          false,
                        );
                      }}
                      onMouseUp={(e) => {
                        const val = Number(e.currentTarget.value);
                        commitDsp(
                          {
                            ...dsp,
                            eq: {
                              ...dsp.eq,
                              enabled: true,
                              bandsDb: withBandGain(dsp.eq.bandsDb, idx, val),
                            },
                          },
                          true,
                        );
                      }}
                      onTouchEnd={(e) => {
                        const val = Number(e.currentTarget.value);
                        commitDsp(
                          {
                            ...dsp,
                            eq: {
                              ...dsp.eq,
                              enabled: true,
                              bandsDb: withBandGain(dsp.eq.bandsDb, idx, val),
                            },
                          },
                          true,
                        );
                      }}
                      className="h-24 w-4 cursor-pointer accent-violet-400 [writing-mode:vertical-lr] [direction:rtl]"
                    />
                    <span className="text-[10px] font-medium text-zinc-400">
                      {label}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>

          {/* ReplayGain & Crossfade Grid */}
          <div className="grid gap-4 sm:grid-cols-2">
            <div className="rounded-xl border border-white/[0.07] bg-[#141419] p-4">
              <div className="flex items-center gap-2 text-xs font-semibold text-zinc-100">
                <Volume2 className="h-4 w-4 text-violet-400" />
                ReplayGain Loudness Normalization
              </div>
              <p className="mt-1 text-[11px] text-zinc-400">
                Applies tagged gain with peak anti-clipping protection.
              </p>

              <div className="mt-3 grid grid-cols-3 gap-1.5">
                {rgOptions.map((opt) => {
                  const selected = dsp.replayGain === opt.value;
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      onClick={() => {
                        commitDsp({
                          ...dsp,
                          replayGain: opt.value,
                        });
                      }}
                      title={opt.desc}
                      className={`rounded-lg px-2.5 py-2 text-xs font-medium transition-colors ${
                        selected
                          ? "bg-violet-500 text-white"
                          : "border border-white/[0.08] bg-[#18181d] text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>

              {activeRg !== null && (
                <p className="mt-2.5 font-mono text-[10px] text-zinc-500">
                  Track:{" "}
                  {activeRg.trackGainDb !== null
                    ? `${formatDb(activeRg.trackGainDb)} dB`
                    : "--"}{" "}
                  · Album:{" "}
                  {activeRg.albumGainDb !== null
                    ? `${formatDb(activeRg.albumGainDb)} dB`
                    : "--"}
                </p>
              )}
            </div>

            <div className="rounded-xl border border-white/[0.07] bg-[#141419] p-4">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-2 text-xs font-semibold text-zinc-100">
                  <Sparkles className="h-4 w-4 text-violet-400" />
                  Track Crossfade
                </div>
                <span className="font-mono text-xs font-medium text-violet-300 tabular-nums">
                  {dsp.crossfadeMs === 0
                    ? "0.0s (Gapless)"
                    : `${crossfadeSecs.toFixed(1)}s`}
                </span>
              </div>
              <p className="mt-1 text-[11px] text-zinc-400">
                Equal-power transition between consecutive tracks (`0s` keeps
                exact sample-accurate gapless splicing).
              </p>

              <div className="mt-4 flex items-center gap-3">
                <span className="text-[10px] text-zinc-500">0s</span>
                <input
                  type="range"
                  aria-label="Crossfade duration"
                  min={0}
                  max={12000}
                  step={500}
                  value={dsp.crossfadeMs}
                  onChange={(e) => {
                    commitDsp(
                      {
                        ...dsp,
                        crossfadeMs: Number(e.target.value),
                      },
                      false,
                    );
                  }}
                  onMouseUp={(e) => {
                    commitDsp(
                      {
                        ...dsp,
                        crossfadeMs: Number(e.currentTarget.value),
                      },
                      true,
                    );
                  }}
                  onTouchEnd={(e) => {
                    commitDsp(
                      {
                        ...dsp,
                        crossfadeMs: Number(e.currentTarget.value),
                      },
                      true,
                    );
                  }}
                  className="flex-1 accent-violet-400"
                />
                <span className="text-[10px] text-zinc-500">12s</span>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
