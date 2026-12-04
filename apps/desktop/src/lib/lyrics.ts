import type { EqPreset, EqSettings, LyricLine } from "../bindings";

/** Standard 10-band ISO octave center frequency labels matching Rust `EQ_CENTER_FREQS_HZ`. */
export const EQ_BAND_LABELS = [
  "31",
  "62",
  "125",
  "250",
  "500",
  "1k",
  "2k",
  "4k",
  "8k",
  "16k",
] as const;

export type EqBandsTuple = EqSettings["bandsDb"];

/** Built-in UI preset metadata matching Rust `EqSettings::preset`. */
export const EQ_PRESETS: ReadonlyArray<{
  id: EqPreset;
  label: string;
  preampDb: number;
  bandsDb: EqBandsTuple;
}> = [
  {
    id: "flat",
    label: "Flat",
    preampDb: 0,
    bandsDb: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  },
  {
    id: "bassBoost",
    label: "Bass Boost",
    preampDb: -2,
    bandsDb: [5.5, 4.5, 3.5, 2.0, 0.5, 0, 0, 0, 0.5, 1.0],
  },
  {
    id: "vocal",
    label: "Vocal",
    preampDb: -1.5,
    bandsDb: [-2.0, -1.5, -0.5, 1.5, 3.5, 4.5, 4.0, 2.5, 0.5, -1.0],
  },
  {
    id: "acoustic",
    label: "Acoustic",
    preampDb: -1.0,
    bandsDb: [2.5, 2.0, 1.5, 0.5, 1.0, 1.5, 2.5, 3.0, 2.5, 1.5],
  },
  {
    id: "electronic",
    label: "Electronic",
    preampDb: -2.0,
    bandsDb: [4.5, 3.5, 1.5, -0.5, -1.5, 0.5, 1.5, 3.0, 4.0, 4.5],
  },
];

/**
 * Computes the active synced lyric line index (`-1` when unsynced or before first timestamp).
 * Assumes synced `lines` are ordered by ascending `timestampMs`.
 */
export function findActiveLyricIndex(
  lines: readonly LyricLine[],
  positionMs: number,
  synced: boolean,
): number {
  if (!synced || lines.length === 0 || !Number.isFinite(positionMs)) {
    return -1;
  }
  const pos = Math.max(0, positionMs);
  let activeIdx = -1;
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (line === undefined || line.timestampMs === null) {
      continue;
    }
    if (line.timestampMs <= pos) {
      activeIdx = i;
    } else {
      break;
    }
  }
  return activeIdx;
}
