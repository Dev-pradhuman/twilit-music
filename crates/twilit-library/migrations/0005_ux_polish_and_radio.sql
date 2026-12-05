-- Migration 0005: Ambient cover palette colors and local Track Radio autoplay preference.

ALTER TABLE tracks ADD COLUMN dominant_color_hex TEXT;
ALTER TABLE tracks ADD COLUMN secondary_color_hex TEXT;

INSERT OR IGNORE INTO app_settings (key, value, updated_at_unix)
VALUES ('playback.autoplay_radio_enabled', 'false', 0);
