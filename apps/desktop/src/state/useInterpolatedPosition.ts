import { useEffect, useState } from "react";
import type { PlaybackState } from "../bindings";

interface PlayingSample {
  anchorPosMs: number;
  valueMs: number;
}

/**
 * Smooth client-side `requestAnimationFrame` elapsed position interpolation
 * strictly bounded by Rust `PlaybackPosition` events and track duration.
 */
export function useInterpolatedPosition(
  positionMs: number,
  durationMs: number,
  playbackState: PlaybackState,
): number {
  const [sample, setSample] = useState<PlayingSample>({
    anchorPosMs: positionMs,
    valueMs: positionMs,
  });

  useEffect(() => {
    if (playbackState !== "playing") {
      return;
    }

    const startTime = performance.now();
    const baseMs = positionMs;
    let rafId = 0;

    const tick = (now: number) => {
      const elapsed = Math.max(0, now - startTime);
      const raw = baseMs + elapsed;
      const bounded = durationMs > 0 ? Math.min(durationMs, raw) : raw;
      setSample({ anchorPosMs: baseMs, valueMs: bounded });
      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);
    return () => {
      window.cancelAnimationFrame(rafId);
    };
  }, [positionMs, durationMs, playbackState]);

  if (playbackState !== "playing") {
    return positionMs;
  }
  return sample.anchorPosMs === positionMs ? sample.valueMs : positionMs;
}
