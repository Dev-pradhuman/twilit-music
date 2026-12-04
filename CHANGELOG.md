# Changelog

All notable changes to `twilit-music` are documented in this file.

## [0.1.0] - 2026-12-04

Initial v0.1.0 desktop release across Milestones M1–M9.

### Added
- **Workspace & Architecture (M1–M2):** Headless Rust crates (`twilit-core`, `twilit-audio`, `twilit-library`, `twilit-providers`, `twilit-cli`) with typed `thiserror`/`AppError` boundaries, `ts-rs` TypeScript codegen, XDG/platform paths, SQLite WAL + FTS5 schema migrations, and Apache-2.0 `cargo-deny` policy.
- **Real-Time Audio Engine (M3):** Pure-Rust playback pipeline (`symphonia` -> `rubato` -> `rtrb` SPSC ring buffer -> `cpal`), lock-free epoch-tagged seek flushing, deterministic `NullOutput` harness, queue management (shuffle/repeat/jump/reorder), and sample-accurate gapless transitions.
- **Local Music Library & Indexing (M4):** Parallel incremental filesystem scanner (`walkdir` + `rayon`), `lofty` tag & ReplayGain extraction, BLAKE3 WebP thumbnail cache, live `notify` filesystem watcher, FTS5 search, playlists, and liked songs.
- **Desktop UI & OS Media Controls (M5):** Thin Tauri v2 + React/Tailwind UI with virtualized track/album/artist/queue views, instant search, playlist management, folder picker, keyboard shortcuts, and `souvlaki` MPRIS/SMTC media keys.
- **Opt-In Streaming Providers (M6):** Disabled-by-default `Audius` and `OpenSubsonic` (`Navidrome`/`Jellyfin`) providers, salted MD5 auth with OS keyring (`keyring`) credential storage, progressive HTTP streaming with `Range` seek and bounded BLAKE3 LRU disk cache, and Rust-proxied remote artwork thumbnails.
- **Advanced Audio, Lyrics & Library Features (M7):** Pure-Rust 10-band RBJ biquad equalizer with presets and preamp, ReplayGain normalization (`Off`/`Track`/`Album`) with peak limiter, configurable equal-power crossfade (`0–12s`), `.lrc`/embedded synced lyrics with click-to-seek and opt-in LRCLIB caching, local listening insights (`7d`/`30d`/`All Time`), and parameterized dynamic smart playlists.
- **Hardening & Benchmarks (M8):** `twilit-cli bench` suite, corrupt/missing-media and bounded-cache fault-injection tests, SQLite migration/FTS5 fuzz tests, automatic secret query redaction across errors/logs, Tauri CSP/capability hardening audit, frontend `ErrorBoundary`, and zero-warning ESLint enforcement.
- **Packaging & Rollout (M9):** Production multi-resolution app icons (`.png`, `.ico`, `.icns`), Tauri Linux (`.deb`, `.rpm`) and Windows (`nsis`, `msi`) bundle config with `.desktop` integration, Arch Linux AUR `PKGBUILD`/`.SRCINFO`, Flatpak + AppStream manifests, multi-OS GitHub Release workflow with `SHA256SUMS.txt`, and Android port guide.
