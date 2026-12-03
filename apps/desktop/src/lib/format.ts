import type { AppError, RepeatMode } from "../bindings";

/** Formats millisecond durations cleanly as `M:SS` or `H:MM:SS`. */
export function formatDurationMs(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "0:00";
  }
  const totalSeconds = Math.floor(ms / 1000);
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const secStr = seconds.toString().padStart(2, "0");

  if (hours > 0) {
    return `${String(hours)}:${minutes.toString().padStart(2, "0")}:${secStr}`;
  }
  return `${String(minutes)}:${secStr}`;
}

/** Formats aggregate album/playlist totals cleanly (`1 hr 12 min`, `42 min`, `< 1 min`). */
export function formatTotalDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "0 min";
  }
  const totalMinutes = Math.floor(ms / 60_000);
  if (totalMinutes < 1) {
    return `${String(Math.max(1, Math.floor(ms / 1000)))} sec`;
  }
  const hours = Math.floor(totalMinutes / 60);
  const mins = totalMinutes % 60;
  if (hours === 0) {
    return `${String(mins)} min`;
  }
  if (mins === 0) {
    return `${String(hours)} hr`;
  }
  return `${String(hours)} hr ${String(mins)} min`;
}

/** Formats structured Tauri `AppError` or unknown errors into readable UI copy. */
export function formatIpcError(err: unknown): string {
  if (
    typeof err === "object" &&
    err !== null &&
    "code" in err &&
    "message" in err
  ) {
    const appErr = err as AppError;
    return `[${appErr.code}] ${appErr.message}`;
  }
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}

/** Cycles repeat mode matching `twilit-audio` transitions (`off -> all -> one -> off`). */
export function nextRepeatMode(current: RepeatMode): RepeatMode {
  switch (current) {
    case "off":
      return "all";
    case "all":
      return "one";
    case "one":
      return "off";
  }
}

/** Returns true when keyboard focus is currently inside a text-editable element. */
export function isEditableTarget(target: EventTarget | null): boolean {
  if (target === null || typeof target !== "object") {
    return false;
  }
  const candidate = target as {
    tagName?: unknown;
    isContentEditable?: unknown;
  };
  if (candidate.isContentEditable === true) {
    return true;
  }
  if (typeof candidate.tagName !== "string") {
    return false;
  }
  const tag = candidate.tagName.toUpperCase();
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
}

/** Trims and normalizes query whitespace prior to dispatching FTS5 search IPC. */
export function normalizeSearchQuery(raw: string): string {
  return raw.trim().replace(/\s+/g, " ");
}
