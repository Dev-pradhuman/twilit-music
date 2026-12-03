CREATE TABLE IF NOT EXISTS artists (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL UNIQUE,
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS albums (
    id              TEXT PRIMARY KEY,
    title           TEXT NOT NULL,
    artist_id       TEXT REFERENCES artists(id) ON DELETE SET NULL,
    year            INTEGER,
    artwork_hash    TEXT,
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL,
    UNIQUE(title, artist_id)
);

CREATE TABLE IF NOT EXISTS tracks (
    id              TEXT PRIMARY KEY,
    provider_id     TEXT NOT NULL,
    external_id     TEXT NOT NULL,
    album_id        TEXT REFERENCES albums(id) ON DELETE SET NULL,
    artist_id       TEXT REFERENCES artists(id) ON DELETE SET NULL,
    title           TEXT NOT NULL,
    artist          TEXT NOT NULL,
    album           TEXT NOT NULL,
    album_artist    TEXT,
    track_number    INTEGER,
    disc_number     INTEGER,
    duration_ms     INTEGER NOT NULL,
    genre           TEXT,
    year            INTEGER,
    file_path       TEXT NOT NULL UNIQUE,
    file_size       INTEGER NOT NULL,
    bitrate_kbps    INTEGER,
    sample_rate_hz  INTEGER,
    format          TEXT NOT NULL,
    added_at_unix   INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tracks_album_id ON tracks(album_id);
CREATE INDEX IF NOT EXISTS idx_tracks_artist_id ON tracks(artist_id);

CREATE TABLE IF NOT EXISTS playlists (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    description     TEXT,
    created_at_unix INTEGER NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS playlist_tracks (
    playlist_id     TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position        INTEGER NOT NULL,
    track_id        TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    added_at_unix   INTEGER NOT NULL,
    PRIMARY KEY (playlist_id, position)
);

CREATE INDEX IF NOT EXISTS idx_playlist_tracks_track_id ON playlist_tracks(track_id);

CREATE TABLE IF NOT EXISTS play_history (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id        TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    played_at_unix  INTEGER NOT NULL,
    played_ms       INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_play_history_played_at ON play_history(played_at_unix);

CREATE TABLE IF NOT EXISTS app_settings (
    key             TEXT PRIMARY KEY,
    value           TEXT NOT NULL,
    updated_at_unix INTEGER NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS tracks_fts USING fts5(
    title,
    artist,
    album,
    genre,
    content='tracks',
    content_rowid='rowid',
    tokenize='unicode61 remove_diacritics 2'
);

CREATE TRIGGER IF NOT EXISTS tracks_fts_ai AFTER INSERT ON tracks BEGIN
    INSERT INTO tracks_fts(rowid, title, artist, album, genre)
    VALUES (new.rowid, new.title, new.artist, new.album, COALESCE(new.genre, ''));
END;

CREATE TRIGGER IF NOT EXISTS tracks_fts_ad AFTER DELETE ON tracks BEGIN
    INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album, genre)
    VALUES ('delete', old.rowid, old.title, old.artist, old.album, COALESCE(old.genre, ''));
END;

CREATE TRIGGER IF NOT EXISTS tracks_fts_au AFTER UPDATE ON tracks BEGIN
    INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album, genre)
    VALUES ('delete', old.rowid, old.title, old.artist, old.album, COALESCE(old.genre, ''));
    INSERT INTO tracks_fts(rowid, title, artist, album, genre)
    VALUES (new.rowid, new.title, new.artist, new.album, COALESCE(new.genre, ''));
END;
