# Product Requirements Document (PRD): `twilit-music`

- **Version:** 1.0 (Pre-M1 Baseline)
- **License:** Apache License 2.0
- **Status:** Approved

## 1. Product Vision & Identity

`twilit-music` is a **free, ad-free, offline-first, privacy-respecting local desktop music player** delivering a responsive, Spotify-grade listening experience.

- **Zero Mandatory Telemetry:** No analytics, usage tracking, or crash-reporting phone-home.
- **Zero Mandatory Network Calls:** v0.1 operates 100% offline. Any future online source requires explicit user opt-in.
- **Open & Extensible Core:** Powered by a headless Rust workspace ([ADR-0001](./adr/0001-local-first-rust-core.md)) behind a thin Tauri v2 desktop UI ([ADR-0002](./adr/0002-tauri-v2-desktop-ui.md)).

## 2. Target User

- Desktop listeners (starting on Linux—Arch/EndeavourOS primary—followed by Windows) who maintain local music collections and demand:
  - Fast, uncluttered, Spotify-grade browsing, search, and queue control.
  - Gapless, audiophile-grade playback without audio glitches or browser/Electron bloat.
  - Complete ownership of library metadata, playlists, and listening privacy without accounts or subscription paywalls.

## 3. Scope Summary

| Phase | Scope |
| :--- | :--- |
| **v0.1 MVP** | Strictly local audio files (`MP3`, `FLAC`, `WAV`, `M4A`, `Ogg`) via the `local` `MusicProvider`, instant local FTS5 search, gapless playback, playlists/likes, OS media integration, and Linux desktop usability. |
| **Post-MVP (v0.2–v1.0)** | Opt-in legal online `MusicProvider`s (e.g., OpenSubsonic/Jellyfin, Audius), synced lyrics, parametric EQ, crossfade, ReplayGain, local stats, smart playlists, performance hardening, and Windows desktop rollout. |
| **Post-v1.0** | Android release reusing the headless Rust core behind a thin native Kotlin `MediaSession` / Foreground Service wrapper. |

## 4. v0.1 MVP Functional Requirements

### `FR-1` Playback & Transport
- Play, pause, stop, seek (scrubbing with real-time position updates), next track, and previous track (restart track after threshold or jump back).
- Volume adjustment, mute toggle, shuffle mode, and repeat modes (`Off`, `One`, `All`).
- Gapless transitions across supported local formats (`MP3`, `FLAC`, `WAV`, `M4A`, `Ogg`) using the pure-Rust audio pipeline ([ADR-0003](./adr/0003-audio-engine-pipeline.md)).

### `FR-2` Queue Management
- View the current playback queue (now playing, upcoming user queue, upcoming context tracks).
- Enqueue actions: Play Next, Add to Queue, Reorder queue items, Remove item, Clear queue.
- Persist queue state and playback position cleanly across application restarts.

### `FR-3` Local Library Indexing & Live Watch
- Add, remove, and rescan one or more user-selected local music directories.
- Extract tags (`title`, `artist`, `album`, `album_artist`, `track_number`, `disc_number`, `duration`, `year`, `genre`) and embedded or folder cover artwork incrementally.
- Watch configured directories for filesystem changes (file additions, edits, moves, deletions) and update the library index automatically without full rescans.

### `FR-4` Browsing & Instant Search
- Browse indexed library by **Tracks**, **Albums**, **Artists**, **Playlists**, **Liked Tracks**, and **Folders**.
- Virtualized scrolling able to render 10,000–100,000+ tracks smoothly without UI frame drops.
- Sub-50ms local full-text search (FTS5) matching track titles, artists, albums, and filenames as the user types.

### `FR-5` Playlists & Likes
- Create, rename, and delete local user playlists.
- Add, remove, and reorder tracks within playlists.
- One-click Like / Unlike toggle for tracks, surfaced in a dedicated **Liked Tracks** collection.

### `FR-6` OS Desktop Integration
- Native system tray icon with status and quick actions (Play/Pause, Next, Previous, Show/Hide window, Quit).
- Hardware media key handling and OS Now Playing integration (MPRIS D-Bus on Linux; Windows SMTC-ready abstraction).

### `FR-7` Headless Verification Mode
- Ship `twilit-cli` to run library scans, search queries, and gapless playback directly from the terminal so core audio and library behavior can be verified without launching the GUI.

## 5. Explicit Non-Goals (v1)

The following are strictly **out of scope** for v1 and must not be introduced:
- Cloud backend servers, user accounts, sign-in flows, or cloud storage.
- Cross-device state, playlist, or library synchronization.
- Social features (follower graphs, friend activity feeds, collaborative public playlists).
- Commercial music label licensing, DRM-protected streams, Spotify API streaming/ML scraping, or unofficial/ToS-violating scrapers.
- Mandatory telemetry, crash analytics, or background update beacons.
- Mobile (Android/iOS) builds during v1 (deferred to post-v1.0).

## 6. Privacy, Offline & Legal Boundaries

1. **Offline-First Guarantee:** In v0.1, `twilit-music` opens zero outbound network sockets. When future opt-in online providers (e.g., OpenSubsonic/Jellyfin, Audius) are added, network activity remains disabled until explicitly configured by the user.
2. **Data Locality:** All SQLite databases, artwork caches, logs, and playlists stay strictly on the user's local filesystem under standard OS app directories.
3. **Licensing & Clean-Room Assets:** All workspace code and dependencies comply with Apache-2.0 compatibility rules ([ENGINEERING_STANDARDS.md](./ENGINEERING_STANDARDS.md)). Zero copyrighted audio assets may ever be committed to the repository.

## 7. Cross-References

- System architecture & crate boundaries: [ARCHITECTURE.md](./ARCHITECTURE.md)
- Engineering, security & testing standards: [ENGINEERING_STANDARDS.md](./ENGINEERING_STANDARDS.md)
- Milestone schedule & Definition of Done: [ROADMAP.md](./ROADMAP.md)
