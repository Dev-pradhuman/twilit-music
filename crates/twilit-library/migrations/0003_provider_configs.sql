CREATE TABLE IF NOT EXISTS provider_configs (
    provider_id     TEXT PRIMARY KEY,
    kind            TEXT NOT NULL,
    enabled         INTEGER NOT NULL DEFAULT 0,
    base_url        TEXT,
    username        TEXT,
    updated_at_unix INTEGER NOT NULL
);
