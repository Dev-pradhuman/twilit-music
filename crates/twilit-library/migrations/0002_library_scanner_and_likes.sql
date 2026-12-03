CREATE TABLE IF NOT EXISTS library_roots (
    id                TEXT PRIMARY KEY,
    path              TEXT NOT NULL UNIQUE,
    enabled           INTEGER NOT NULL DEFAULT 1,
    last_scanned_unix INTEGER,
    created_at_unix   INTEGER NOT NULL
);

ALTER TABLE tracks ADD COLUMN file_mtime_unix INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tracks ADD COLUMN artwork_hash TEXT;
ALTER TABLE tracks ADD COLUMN is_liked INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tracks ADD COLUMN liked_at_unix INTEGER;

CREATE INDEX IF NOT EXISTS idx_tracks_is_liked ON tracks(is_liked);
CREATE INDEX IF NOT EXISTS idx_tracks_artwork_hash ON tracks(artwork_hash);
