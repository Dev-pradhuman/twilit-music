import { memo } from "react";
import { ListMusic } from "lucide-react";
import { ArtworkCover } from "./ArtworkCover";

interface PlaylistCoverProps {
  hashes: readonly string[];
  alt: string;
  sizeClass?: string;
  roundedClass?: string;
  iconClassName?: string;
}

export const PlaylistCover = memo(function PlaylistCover({
  hashes,
  alt,
  sizeClass = "h-12 w-12",
  roundedClass = "rounded-xl",
  iconClassName = "h-5 w-5",
}: PlaylistCoverProps) {
  const unique = hashes.slice(0, 4);

  if (unique.length === 0) {
    return (
      <div
        className={`${sizeClass} ${roundedClass} flex shrink-0 items-center justify-center border border-white/[0.1] bg-[#18181d] text-violet-300`}
      >
        <ListMusic className={iconClassName} />
      </div>
    );
  }

  if (unique.length === 1) {
    return (
      <ArtworkCover
        artworkHash={unique[0]}
        alt={alt}
        sizeClass={sizeClass}
        roundedClass={roundedClass}
        variant="album"
        iconClassName={iconClassName}
      />
    );
  }

  if (unique.length < 4) {
    return (
      <div
        className={`${sizeClass} ${roundedClass} grid shrink-0 grid-cols-2 overflow-hidden border border-white/[0.1] bg-[#18181d]`}
      >
        {unique.slice(0, 2).map((hash, idx) => (
          <ArtworkCover
            key={`${hash}:${String(idx)}`}
            artworkHash={hash}
            alt={alt}
            sizeClass="h-full w-full"
            roundedClass="rounded-none"
          />
        ))}
      </div>
    );
  }

  return (
    <div
      className={`${sizeClass} ${roundedClass} grid shrink-0 grid-cols-2 grid-rows-2 overflow-hidden border border-white/[0.1] bg-[#18181d]`}
    >
      {unique.map((hash, idx) => (
        <ArtworkCover
          key={`${hash}:${String(idx)}`}
          artworkHash={hash}
          alt={alt}
          sizeClass="h-full w-full"
          roundedClass="rounded-none"
        />
      ))}
    </div>
  );
});
