import { memo, useEffect, useState } from "react";
import { Disc3, Music2 } from "lucide-react";
import {
  getCachedArtworkUrl,
  invalidateArtworkUrl,
  resolveArtworkUrl,
} from "../lib/artwork";

interface ArtworkCoverProps {
  artworkHash: string | null | undefined;
  alt: string;
  sizeClass?: string;
  roundedClass?: string;
  variant?: "track" | "album";
  iconClassName?: string;
}

export const ArtworkCover = memo(function ArtworkCover({
  artworkHash,
  alt,
  sizeClass = "h-10 w-10",
  roundedClass = "rounded-md",
  variant = "track",
  iconClassName = "h-4 w-4",
}: ArtworkCoverProps) {
  const immediateUrl = getCachedArtworkUrl(artworkHash);
  const [asyncResult, setAsyncResult] = useState<{
    hash: string;
    url: string | null;
  } | null>(null);
  const [failedHash, setFailedHash] = useState<string | null>(null);

  useEffect(() => {
    if (!artworkHash || getCachedArtworkUrl(artworkHash) !== undefined) {
      return;
    }
    let cancelled = false;
    void resolveArtworkUrl(artworkHash).then((resolved) => {
      if (!cancelled) {
        setAsyncResult({ hash: artworkHash, url: resolved });
      }
    });
    return () => {
      cancelled = true;
    };
  }, [artworkHash]);

  let activeUrl: string | null = null;
  if (artworkHash && failedHash !== artworkHash) {
    if (immediateUrl !== undefined) {
      activeUrl = immediateUrl;
    } else if (asyncResult?.hash === artworkHash) {
      activeUrl = asyncResult.url;
    }
  }

  return (
    <div
      className={`${sizeClass} ${roundedClass} relative flex shrink-0 items-center justify-center overflow-hidden border border-white/[0.08] bg-gradient-to-br from-[#1b1b22] to-[#111116]`}
    >
      {activeUrl !== null ? (
        <img
          src={activeUrl}
          alt={alt}
          loading="lazy"
          decoding="async"
          draggable={false}
          className="h-full w-full object-cover"
          onError={() => {
            if (artworkHash) {
              invalidateArtworkUrl(artworkHash);
              setFailedHash(artworkHash);
            }
          }}
        />
      ) : (
        <span className="flex items-center justify-center text-zinc-500">
          {variant === "album" ? (
            <Disc3 className={iconClassName} />
          ) : (
            <Music2 className={iconClassName} />
          )}
        </span>
      )}
    </div>
  );
});
