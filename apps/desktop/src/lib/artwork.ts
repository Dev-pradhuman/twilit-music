import { convertFileSrc } from "@tauri-apps/api/core";
import { twilitIpc } from "./ipc";

const MAX_CACHE_ENTRIES = 10_000;
const MAX_BATCH_SIZE = 200;

const resolvedUrlCache = new Map<string, string | null>();
const inflightLookups = new Map<string, Promise<string | null>>();
const pendingBatch = new Map<
  string,
  Array<(resolvedUrl: string | null) => void>
>();
let batchScheduled = false;

export type BatchArtworkFetcher = (
  hashes: string[],
) => Promise<Record<string, string | null>>;

export type UrlConverter = (filePath: string) => string;

let customBatchFetcher: BatchArtworkFetcher | null = null;
let customUrlConverter: UrlConverter | null = null;

function setCacheEntry(hash: string, value: string | null) {
  if (resolvedUrlCache.has(hash)) {
    resolvedUrlCache.delete(hash);
  } else if (resolvedUrlCache.size >= MAX_CACHE_ENTRIES) {
    const oldestKey = resolvedUrlCache.keys().next().value;
    if (oldestKey !== undefined) {
      resolvedUrlCache.delete(oldestKey);
    }
  }
  resolvedUrlCache.set(hash, value);
}

/** Synchronously retrieves a cached asset URL (or negative `null`) if resolved. */
export function getCachedArtworkUrl(
  artworkHash: string | null | undefined,
): string | null | undefined {
  if (!artworkHash) {
    return null;
  }
  const hit = resolvedUrlCache.get(artworkHash);
  if (hit !== undefined) {
    // Touch LRU position cleanly without extra allocations.
    resolvedUrlCache.delete(artworkHash);
    resolvedUrlCache.set(artworkHash, hit);
  }
  return hit;
}

/** Marks a cached artwork hash as unavailable so broken images are not retried across re-renders. */
export function invalidateArtworkUrl(
  artworkHash: string | null | undefined,
): void {
  if (!artworkHash) {
    return;
  }
  setCacheEntry(artworkHash, null);
}

/** Drops negative (`null`) cache entries after library updates so newly added thumbnails resolve cleanly. */
export function clearNegativeArtworkCache(): void {
  for (const [hash, url] of resolvedUrlCache.entries()) {
    if (url === null) {
      resolvedUrlCache.delete(hash);
    }
  }
}

/** Test-only helper allowing deterministic unit verification of artwork batching and negative caching. */
export function configureArtworkForTests(
  fetcher: BatchArtworkFetcher | null,
  urlConverter: UrlConverter | null = null,
): void {
  customBatchFetcher = fetcher;
  customUrlConverter = urlConverter;
  resolvedUrlCache.clear();
  inflightLookups.clear();
  pendingBatch.clear();
  batchScheduled = false;
}

async function flushBatch(): Promise<void> {
  batchScheduled = false;
  if (pendingBatch.size === 0) {
    return;
  }

  const snapshot = new Map(pendingBatch);
  pendingBatch.clear();
  const hashes = Array.from(snapshot.keys());
  const fetcher: BatchArtworkFetcher =
    customBatchFetcher ??
    ((batch) => twilitIpc.libraryResolveArtworkPaths(batch));
  const toAssetUrl: UrlConverter = customUrlConverter ?? convertFileSrc;

  for (let i = 0; i < hashes.length; i += MAX_BATCH_SIZE) {
    const chunk = hashes.slice(i, i + MAX_BATCH_SIZE);
    try {
      const results = await fetcher(chunk);
      for (const hash of chunk) {
        const filePath = results[hash] ?? null;
        const url = filePath ? toAssetUrl(filePath) : null;
        setCacheEntry(hash, url);
        inflightLookups.delete(hash);
        const waiters = snapshot.get(hash) ?? [];
        for (const resolveWaiter of waiters) {
          resolveWaiter(url);
        }
      }
    } catch {
      for (const hash of chunk) {
        inflightLookups.delete(hash);
        const waiters = snapshot.get(hash) ?? [];
        for (const resolveWaiter of waiters) {
          resolveWaiter(null);
        }
      }
    }
  }
}

/** Resolves a validated BLAKE3 artwork hash using deduplication and microtask-batched IPC. */
export function resolveArtworkUrl(
  artworkHash: string | null | undefined,
): Promise<string | null> {
  if (!artworkHash) {
    return Promise.resolve(null);
  }
  const cached = getCachedArtworkUrl(artworkHash);
  if (cached !== undefined) {
    return Promise.resolve(cached);
  }

  const inflight = inflightLookups.get(artworkHash);
  if (inflight) {
    return inflight;
  }

  const pending = new Promise<string | null>((resolve) => {
    const waiters = pendingBatch.get(artworkHash);
    if (waiters) {
      waiters.push(resolve);
    } else {
      pendingBatch.set(artworkHash, [resolve]);
    }
  });

  inflightLookups.set(artworkHash, pending);
  if (!batchScheduled) {
    batchScheduled = true;
    queueMicrotask(() => {
      void flushBatch();
    });
  }

  return pending;
}
