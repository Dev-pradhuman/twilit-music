import { convertFileSrc } from "@tauri-apps/api/core";
import { twilitIpc } from "./ipc";

const resolvedUrlCache = new Map<string, string | null>();
const inflightLookups = new Map<string, Promise<string | null>>();

/** Synchronously retrieves a cached asset URL if this BLAKE3 hash has already resolved. */
export function getCachedArtworkUrl(
  artworkHash: string | null | undefined,
): string | null | undefined {
  if (!artworkHash) {
    return null;
  }
  return resolvedUrlCache.get(artworkHash);
}

/** Resolves a validated BLAKE3 artwork hash to a scoped Tauri `asset:` URL with deduplication. */
export async function resolveArtworkUrl(
  artworkHash: string | null | undefined,
): Promise<string | null> {
  if (!artworkHash) {
    return null;
  }
  if (resolvedUrlCache.has(artworkHash)) {
    return resolvedUrlCache.get(artworkHash) ?? null;
  }

  const inflight = inflightLookups.get(artworkHash);
  if (inflight) {
    return inflight;
  }

  const pending = twilitIpc
    .libraryResolveArtworkPath(artworkHash)
    .then((filePath) => {
      const url = filePath ? convertFileSrc(filePath) : null;
      resolvedUrlCache.set(artworkHash, url);
      inflightLookups.delete(artworkHash);
      return url;
    })
    .catch(() => {
      inflightLookups.delete(artworkHash);
      return null;
    });

  inflightLookups.set(artworkHash, pending);
  return pending;
}
