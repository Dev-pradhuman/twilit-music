import { Check, Copy, FolderOpen, Palette, X } from "lucide-react";
import { useState } from "react";
import { formatDurationMs } from "../lib/format";
import { sanitizeHexColor } from "../lib/ux";
import { useTwilitStore } from "../state/context";
import { ArtworkCover } from "./ArtworkCover";

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "Unknown";
  }
  if (bytes >= 1_048_576) {
    return `${(bytes / 1_048_576).toFixed(2)} MB`;
  }
  if (bytes >= 1_024) {
    return `${(bytes / 1_024).toFixed(1)} KB`;
  }
  return `${String(bytes)} B`;
}

export function TrackInspectorModal() {
  const { state, actions } = useTwilitStore();
  const track = state.inspectorTrack;
  const [copiedPath, setCopiedPath] = useState(false);

  if (track === null) {
    return null;
  }

  const domColor = sanitizeHexColor(track.dominantColorHex);
  const secColor = sanitizeHexColor(track.secondaryColorHex);
  const rg = track.replayGain;

  function handleCopyPath() {
    if (track === null || track.filePath.length === 0) {
      return;
    }
    void navigator.clipboard.writeText(track.filePath).then(() => {
      setCopiedPath(true);
      window.setTimeout(() => {
        setCopiedPath(false);
      }, 1500);
    });
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Track Metadata Inspector"
      onClick={() => {
        actions.openTrackInspector(null);
      }}
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm"
    >
      <div
        onClick={(e) => {
          e.stopPropagation();
        }}
        className="flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-white/[0.12] bg-[#131318] shadow-2xl"
      >
        <div className="flex items-center justify-between border-b border-white/[0.06] px-5 py-4">
          <div className="flex min-w-0 items-center gap-3.5">
            <ArtworkCover
              artworkHash={track.artworkHash}
              alt={track.album}
              sizeClass="h-14 w-14"
              roundedClass="rounded-xl"
              variant="album"
            />
            <div className="min-w-0">
              <h2 className="truncate text-base font-semibold text-white">
                {track.title}
              </h2>
              <p className="truncate text-xs text-zinc-400">
                {track.artist} &middot; {track.album}
              </p>
            </div>
          </div>

          <button
            type="button"
            aria-label="Close track inspector"
            onClick={() => {
              actions.openTrackInspector(null);
            }}
            className="rounded-lg p-1.5 text-zinc-400 hover:bg-white/[0.06] hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto p-5 text-xs">
          <div className="grid grid-cols-2 gap-3 rounded-xl border border-white/[0.06] bg-white/[0.02] p-3.5 sm:grid-cols-3">
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Format
              </p>
              <p className="mt-0.5 font-medium text-zinc-100 uppercase">
                {track.format}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Sample Rate
              </p>
              <p className="mt-0.5 font-medium tabular-nums text-zinc-100">
                {track.sampleRateHz !== null
                  ? `${track.sampleRateHz.toLocaleString()} Hz`
                  : "Unknown"}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Bitrate
              </p>
              <p className="mt-0.5 font-medium tabular-nums text-zinc-100">
                {track.bitrateKbps !== null
                  ? `${String(track.bitrateKbps)} kbps`
                  : "Lossless / VBR"}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Duration
              </p>
              <p className="mt-0.5 font-medium tabular-nums text-zinc-100">
                {formatDurationMs(track.durationMs)}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                File Size
              </p>
              <p className="mt-0.5 font-medium tabular-nums text-zinc-100">
                {formatBytes(track.fileSize)}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Track / Disc
              </p>
              <p className="mt-0.5 font-medium tabular-nums text-zinc-100">
                {track.trackNumber ?? "—"} / {track.discNumber ?? "—"}
              </p>
            </div>
          </div>

          <div className="grid grid-cols-1 gap-2 rounded-xl border border-white/[0.06] bg-white/[0.02] p-3.5 sm:grid-cols-2">
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Album Artist
              </p>
              <p className="mt-0.5 truncate text-zinc-200">
                {track.albumArtist ?? track.artist}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Genre &amp; Year
              </p>
              <p className="mt-0.5 truncate text-zinc-200">
                {[track.genre, track.year !== null ? String(track.year) : null]
                  .filter(Boolean)
                  .join(" · ") || "Untagged"}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                ReplayGain (Track / Album)
              </p>
              <p className="mt-0.5 font-mono text-[11px] text-zinc-300">
                {rg !== null
                  ? `${rg.trackGainDb?.toFixed(2) ?? "—"} dB / ${rg.albumGainDb?.toFixed(2) ?? "—"} dB`
                  : "Not tagged"}
              </p>
            </div>
            <div>
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                Provider Source
              </p>
              <p className="mt-0.5 font-mono text-[11px] text-zinc-300">
                {track.providerId}
              </p>
            </div>
          </div>

          {(domColor !== null || secColor !== null) && (
            <div className="flex items-center justify-between rounded-xl border border-white/[0.06] bg-white/[0.02] p-3.5">
              <div className="flex items-center gap-2 text-zinc-300">
                <Palette className="h-4 w-4 text-violet-400" />
                <span className="font-medium">Ambient Cover Palette</span>
              </div>
              <div className="flex items-center gap-3 font-mono text-[11px] text-zinc-300">
                {domColor !== null && (
                  <span className="inline-flex items-center gap-1.5">
                    <span
                      style={{ backgroundColor: domColor }}
                      className="h-3.5 w-3.5 rounded-full border border-white/20"
                    />
                    {domColor}
                  </span>
                )}
                {secColor !== null && (
                  <span className="inline-flex items-center gap-1.5">
                    <span
                      style={{ backgroundColor: secColor }}
                      className="h-3.5 w-3.5 rounded-full border border-white/20"
                    />
                    {secColor}
                  </span>
                )}
              </div>
            </div>
          )}

          {track.filePath.length > 0 && (
            <div className="rounded-xl border border-white/[0.06] bg-white/[0.02] p-3.5">
              <p className="text-[10px] font-semibold text-zinc-500 uppercase">
                File Location
              </p>
              <p className="mt-1 break-all font-mono text-[11px] text-zinc-300">
                {track.filePath}
              </p>
              <div className="mt-3 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => {
                    void actions.revealInFileManager(track.filePath);
                  }}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-violet-500 px-3 py-1.5 text-xs font-semibold text-white hover:bg-violet-400"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  Reveal in File Manager
                </button>
                <button
                  type="button"
                  onClick={handleCopyPath}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-[#18181d] px-3 py-1.5 text-xs text-zinc-200 hover:bg-[#222229]"
                >
                  {copiedPath ? (
                    <Check className="h-3.5 w-3.5 text-emerald-400" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                  {copiedPath ? "Copied" : "Copy Path"}
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
