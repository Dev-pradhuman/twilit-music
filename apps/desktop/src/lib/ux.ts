import type { CSSProperties } from "react";
import type { CanonicalTrack } from "../bindings";

export type ContextPanelTab = "closed" | "queue" | "lyrics" | "info";

/** Collects up to `limit` unique non-empty BLAKE3 artwork hashes from `tracks` in order. */
export function extractUniquePlaylistArtworkHashes(
  tracks: readonly CanonicalTrack[],
  limit = 4,
): string[] {
  if (limit <= 0) {
    return [];
  }
  const seen = new Set<string>();
  const result: string[] = [];
  for (const track of tracks) {
    if (track.artworkHash !== null && track.artworkHash.length > 0 && !seen.has(track.artworkHash)) {
      seen.add(track.artworkHash);
      result.push(track.artworkHash);
      if (result.length >= limit) {
        break;
      }
    }
  }
  return result;
}

/** Updates multi-selection IDs and anchor index for normal, Ctrl/Cmd, and Shift range clicks. */
export function computeTrackMultiSelection(
  currentSelectedIds: readonly string[],
  anchorIndex: number | null,
  tracks: readonly CanonicalTrack[],
  clickedIndex: number,
  modifiers: { ctrlOrMeta: boolean; shift: boolean },
): { selectedIds: string[]; anchorIndex: number | null } {
  const clicked = tracks[clickedIndex];
  if (clicked === undefined) {
    return { selectedIds: [...currentSelectedIds], anchorIndex };
  }

  if (modifiers.shift) {
    const startAnchor =
      anchorIndex !== null && anchorIndex >= 0 && anchorIndex < tracks.length
        ? anchorIndex
        : clickedIndex;
    const low = Math.min(startAnchor, clickedIndex);
    const high = Math.max(startAnchor, clickedIndex);
    const rangeIds = tracks.slice(low, high + 1).map((t) => t.id);

    if (modifiers.ctrlOrMeta) {
      const merged = new Set(currentSelectedIds);
      for (const id of rangeIds) {
        merged.add(id);
      }
      return { selectedIds: Array.from(merged), anchorIndex: startAnchor };
    }
    return { selectedIds: rangeIds, anchorIndex: startAnchor };
  }

  if (modifiers.ctrlOrMeta) {
    const exists = currentSelectedIds.includes(clicked.id);
    const nextIds = exists
      ? currentSelectedIds.filter((id) => id !== clicked.id)
      : [...currentSelectedIds, clicked.id];
    return { selectedIds: nextIds, anchorIndex: clickedIndex };
  }

  return { selectedIds: [], anchorIndex: clickedIndex };
}

/** Resolves unified Right Context Panel tab transitions cleanly. */
export function resolveContextPanelTransition(
  current: ContextPanelTab,
  target: ContextPanelTab,
): ContextPanelTab {
  if (target === "closed") {
    return "closed";
  }
  return current === target ? "closed" : target;
}

const HEX_COLOR_RE = /^#[0-9a-fA-F]{6}$/;

/** Validates a dark-mode `#rrggbb` hex string for inline CSS glow styles. */
export function sanitizeHexColor(hex: string | null | undefined): string | null {
  if (typeof hex !== "string") {
    return null;
  }
  const clean = hex.trim();
  return HEX_COLOR_RE.test(clean) ? clean : null;
}

/** Converts `#rrggbb` to `rgba(r, g, b, alpha)` for translucent ambient backdrops. */
export function hexToRgba(hex: string | null | undefined, alpha: number): string | null {
  const clean = sanitizeHexColor(hex);
  if (clean === null) {
    return null;
  }
  const r = Number.parseInt(clean.slice(1, 3), 16);
  const g = Number.parseInt(clean.slice(3, 5), 16);
  const b = Number.parseInt(clean.slice(5, 7), 16);
  const clamped = Math.min(1, Math.max(0, alpha));
  return `rgba(${String(r)}, ${String(g)}, ${String(b)}, ${String(clamped)})`;
}

/** Builds a subtle layered radial ambient glow style from extracted cover colors. */
export function buildAmbientBackdropStyle(
  dominantHex: string | null | undefined,
  secondaryHex: string | null | undefined,
  intensity = 0.22,
): CSSProperties | undefined {
  const primary = hexToRgba(dominantHex, intensity);
  const secondary = hexToRgba(secondaryHex, intensity * 0.72);
  if (primary === null && secondary === null) {
    return undefined;
  }
  const p = primary ?? secondary ?? "rgba(139, 92, 246, 0.16)";
  const s = secondary ?? primary ?? "rgba(99, 102, 241, 0.12)";
  return {
    backgroundImage: `radial-gradient(ellipse 75% 65% at 15% 15%, ${p} 0%, transparent 65%), radial-gradient(ellipse 65% 60% at 85% 20%, ${s} 0%, transparent 70%)`,
  };
}
