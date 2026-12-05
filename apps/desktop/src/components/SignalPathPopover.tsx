import { useEffect, useRef } from "react";
import {
  Activity,
  Cpu,
  Disc3,
  SlidersHorizontal,
  Speaker,
  Waves,
  X,
} from "lucide-react";
import { useTwilitStore } from "../state/context";

export function SignalPathPopover() {
  const { state, actions } = useTwilitStore();
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const signal = state.signalPath;

  useEffect(() => {
    if (!state.signalPathOpen) {
      return;
    }
    function handleOutsideClick(e: MouseEvent) {
      if (
        popoverRef.current !== null &&
        !popoverRef.current.contains(e.target as Node)
      ) {
        actions.toggleSignalPathPopover(false);
      }
    }
    const timer = window.setTimeout(() => {
      window.addEventListener("mousedown", handleOutsideClick);
    }, 0);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("mousedown", handleOutsideClick);
    };
  }, [state.signalPathOpen, actions]);

  if (!state.signalPathOpen || signal === null) {
    return null;
  }

  const isDirectPass = signal.resamplerMode.startsWith("Direct");
  const sourceFormatLabel = signal.sourceFormat.toUpperCase();
  const sourceDetails = [
    sourceFormatLabel,
    signal.sourceSampleRateHz !== null
      ? `${(signal.sourceSampleRateHz / 1000).toFixed(1).replace(/\.0$/, "")} kHz`
      : null,
    signal.sourceBitDepth !== null ? `${String(signal.sourceBitDepth)}-bit` : null,
    signal.sourceBitrateKbps !== null
      ? `${String(signal.sourceBitrateKbps)} kbps`
      : null,
  ]
    .filter((x): x is string => x !== null)
    .join(" · ");

  return (
    <div
      ref={popoverRef}
      role="dialog"
      aria-label="Audio Signal Path"
      className="fixed right-4 bottom-24 z-50 w-80 rounded-2xl border border-white/[0.12] bg-[#141419]/95 p-4 shadow-2xl backdrop-blur-xl"
    >
      <div className="mb-3 flex items-center justify-between border-b border-white/[0.06] pb-2.5">
        <div className="flex items-center gap-2">
          <Activity className="h-4 w-4 text-violet-400" />
          <h3 className="text-xs font-semibold tracking-wide text-zinc-100 uppercase">
            Audio Signal Path
          </h3>
        </div>
        <button
          type="button"
          aria-label="Close signal path popover"
          onClick={() => {
            actions.toggleSignalPathPopover(false);
          }}
          className="rounded-md p-1 text-zinc-400 hover:bg-white/[0.06] hover:text-white"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>

      <div className="space-y-2.5 text-xs">
        <div className="flex items-start gap-2.5 rounded-xl border border-white/[0.06] bg-white/[0.02] p-2.5">
          <Disc3 className="mt-0.5 h-4 w-4 shrink-0 text-sky-400" />
          <div className="min-w-0 flex-1">
            <p className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
              Source Stream
            </p>
            <p className="truncate font-medium text-zinc-100">
              {sourceDetails || "Idle"}
            </p>
          </div>
        </div>

        <div className="flex items-start gap-2.5 rounded-xl border border-white/[0.06] bg-white/[0.02] p-2.5">
          <Waves
            className={`mt-0.5 h-4 w-4 shrink-0 ${
              isDirectPass ? "text-emerald-400" : "text-violet-400"
            }`}
          />
          <div className="min-w-0 flex-1">
            <p className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
              Resampler
            </p>
            <p className="font-medium text-zinc-100">{signal.resamplerMode}</p>
          </div>
        </div>

        <div className="flex items-start gap-2.5 rounded-xl border border-white/[0.06] bg-white/[0.02] p-2.5">
          <Cpu className="mt-0.5 h-4 w-4 shrink-0 text-amber-400" />
          <div className="min-w-0 flex-1">
            <p className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
              32-Bit Float DSP Pipeline
            </p>
            <p className="font-medium text-zinc-100">{signal.dspSummary}</p>
          </div>
        </div>

        <div className="flex items-start gap-2.5 rounded-xl border border-white/[0.06] bg-white/[0.02] p-2.5">
          <Speaker className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
          <div className="min-w-0 flex-1">
            <p className="text-[10px] font-semibold tracking-wider text-zinc-500 uppercase">
              Hardware Output ({signal.backend.toUpperCase()})
            </p>
            <p className="font-medium text-zinc-100">
              {(signal.outputSampleRateHz / 1000).toFixed(1).replace(/\.0$/, "")}{" "}
              kHz · {signal.outputChannels}ch Lock-Free Ring Buffer
            </p>
          </div>
        </div>
      </div>

      <div className="mt-3 flex justify-end border-t border-white/[0.06] pt-2.5">
        <button
          type="button"
          onClick={() => {
            actions.toggleSignalPathPopover(false);
            actions.toggleDspModal(true);
          }}
          className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#1b1b22] px-3 py-1.5 text-xs font-medium text-zinc-200 hover:bg-violet-500/20 hover:text-violet-200"
        >
          <SlidersHorizontal className="h-3.5 w-3.5" />
          Configure EQ &amp; DSP
        </button>
      </div>
    </div>
  );
}
