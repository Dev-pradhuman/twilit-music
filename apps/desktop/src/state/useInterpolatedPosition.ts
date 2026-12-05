import { useEffect, useState } from "react";
import type { PlaybackState } from "../bindings";

interface PlayingSample {
  anchorKey: string;
  anchorPosMs: number;
  valueMs: number;
}

/**
 * Smooth client-side `requestAnimationFrame` elapsed position interpolation
 * strictly bounded by Rust `PlaybackPosition` events, `trackKey`, and track duration.
 */
export function useInterpolatedPosition(
  positionMs: number,
  durationMs: number,
  playbackState: PlaybackState,
  trackKey: string | null = null,
): number {
  const anchorKey = `${trackKey ?? "none"}:${String(durationMs)}`;
  const [sample, setSample] = useState<PlayingSample>({
    anchorKey,
    anchorPosMs: positionMs,
    valueMs: positionMs,
  });

  useEffect(() => {
    if (playbackState !== "playing") {
      return;
    }

    const startTime = performance.now();
    const baseMs = positionMs;
    const currentKey = anchorKey;
    let rafId = 0;

    const tick = (now: number) => {
      const elapsed = Math.max(0, now - startTime);
      const raw = baseMs + elapsed;
      const bounded = durationMs > 0 ? Math.min(durationMs, raw) : raw;
      setSample({ anchorKey: currentKey, anchorPosMs: baseMs, valueMs: bounded });
      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);
    return () => {
      window.cancelAnimationFrame(rafId);
    };
  }, [positionMs, durationMs, playbackState, anchorKey]);

  if (playbackState !== "playing") {
    return positionMs;
  }
  return sample.anchorKey === anchorKey && sample.anchorPosMs === positionMs
    ? sample.valueMs
    : positionMs;
}
