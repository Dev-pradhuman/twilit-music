ALTER TABLE tracks ADD COLUMN replaygain_track_db REAL;
ALTER TABLE tracks ADD COLUMN replaygain_track_peak REAL;
ALTER TABLE tracks ADD COLUMN replaygain_album_db REAL;
ALTER TABLE tracks ADD COLUMN replaygain_album_peak REAL;

CREATE TABLE IF NOT EXISTS track_lyrics (
    track_id        TEXT PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    synced          INTEGER NOT NULL DEFAULT 0,
    source          TEXT NOT NULL,
    raw_lrc         TEXT NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS smart_playlists (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    spec_json       TEXT NOT NULL,
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL
);
