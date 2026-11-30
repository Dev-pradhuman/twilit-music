# Roadmap: `twilit-music`

Each milestone must satisfy its **Definition of Done (DoD)** and pass all applicable checks in [ENGINEERING_STANDARDS.md](./ENGINEERING_STANDARDS.md) before downstream milestones begin.

---

## Milestone Dependency Graph

```text
  Pre-M1 Docs
       |
       v
      M1 (Repo, CI, cargo-deny, Workspace Scaffold)
       |
       v
      M2 (twilit-core, SQLite Migrations, Logging, IPC Codegen)
       |
       +--------------------+
       v                    v
      M3 (Audio Engine)    M4 (Local Library & FTS5)
       |                    |
       +---------+----------+
                 v
                M5 (Desktop UI — v0.1 MVP Daily Driver)
                 |
       +---------+----------+
       v                    v
      M6 (Opt-in Providers) M7 (Advanced Playback & Library)
       |                    |
       +---------+----------+
                 v
                M8 (Hardening, Benchmarks, Security Audit)
                 |
                 v
                M9 (Packaging & Rollout: Linux -> Windows -> Post-v1.0 Android)
```

---

## M1: Environment & Repo Setup
- **Depends On:** Pre-M1 Documentation Baseline (`ADR-0001..0003`, `PRD`, `ARCHITECTURE`, `ENGINEERING_STANDARDS`)
- **Scope:**
  - Document and verify Arch Linux / EndeavourOS toolchain prerequisites (`rustup`, Tauri v2 / WebKitGTK system deps, ALSA/PipeWire dev headers, `cargo-deny`, `pnpm`).
  - Initialize the 5-crate Rust Cargo workspace (`crates/twilit-{core,audio,library,providers,cli}`) and Tauri v2 skeleton (`apps/desktop`).
  - Configure Apache-2.0 `LICENSE`, `deny.toml` (`cargo-deny`), workspace `clippy` lints (`unwrap_used`, `expect_used`, `panic`), `.gitignore`, and CI pipeline (`fmt`, `clippy`, `test`, `deny`, frontend `typecheck`/`lint`).
- **Definition of Done:**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo deny check` pass cleanly on empty/skeleton crates.
  - `apps/desktop` builds and opens a blank Tauri v2 window on Arch/EndeavourOS with strict CSP enabled.

## M2: Foundational Architecture
- **Depends On:** M1
- **Scope:**
  - Implement `twilit-core`: domain entities (`Track`, `Album`, `Artist`, `Playlist`, `QueueItem`, `PlaybackState`), `MusicProvider` and `MediaSource` traits, OS-abstraction traits (`MediaControls`, `AppPaths`, `SecretStore`), `CoreError` (`thiserror`), and `DomainEvent`.
  - Implement initial SQLite WAL connection setup + embedded migration runner (`v1` schema) in `twilit-library`.
  - Configure structured `tracing` logging (file + stderr) and end-to-end IPC type generation (`tauri-specta` or `ts-rs`) from Rust to `apps/desktop/src`.
- **Definition of Done:**
  - Zero circular dependencies across workspace crates verified via `cargo tree`.
  - Migration tests pass on `:memory:` SQLite verifying clean forward schema initialization.
  - Generated TypeScript types compile with `pnpm typecheck` directly from Rust structs/events.

## M3: Core Audio Engine
- **Depends On:** M2
- **Scope:**
  - Implement `twilit-audio`: `symphonia` decoder (`MP3`, `FLAC`, `WAV`, `M4A`, `Ogg`), optional `rubato` sample-rate converter, initial volume/mute DSP, lock-free `rtrb` SPSC ring buffer, and `cpal` RT callback.
  - Add decoder prefetch for seamless gapless track transitions, atomic seek/generation flushing, and playback telemetry events.
  - Expose playback verification commands in `twilit-cli`.
- **Definition of Done:**
  - `twilit-cli play <file1> <file2>` plays supported formats end-to-end with verified sample-exact gapless transition and responsive seek/pause/volume commands.
  - Unit & integration tests using programmatic synthetic audio fixtures pass (covering decoding, resampling ratios, ring-buffer underrun zero-fill, and gapless concatenation).
  - Zero allocations, locks, I/O, or panics inside the `cpal` RT callback confirmed by code review and lint enforcement.

## M4: Local Music Library
- **Depends On:** M2
- **Scope:**
  - Implement `twilit-library`: `walkdir` + `rayon` incremental scanner (`mtime`/`size` delta checks), `lofty` tag & cover art extraction, BLAKE3 content-addressed thumbnail cache, and `notify` filesystem watcher.
  - Implement FTS5 search (`tracks_fts`), track/album/artist/folder queries, user playlists, liked tracks, and persisted queue/playback state.
  - Implement `LocalProvider` in `twilit-providers` and scan/search commands in `twilit-cli`.
- **Definition of Done:**
  - `twilit-cli scan <dir>` and `twilit-cli search <query>` index synthetic test trees, deduplicate cover art by BLAKE3 hash, and return FTS5 matches in `<50ms` on a 10,000-track synthetic DB benchmark.
  - `notify` watcher tests pass for add/modify/delete events without full rescans.
  - Sequential SQLite migration upgrade tests pass cleanly.

## M5: Desktop UI — v0.1 MVP (Linux Daily Driver)
- **Depends On:** M3, M4
- **Scope:**
  - Wire host coordinator in `apps/desktop/src-tauri` connecting `twilit-audio`, `twilit-library`, `LocalProvider`, system tray, and `souvlaki` MPRIS media keys.
  - Build thin React + TypeScript + Tailwind UI in `apps/desktop/src`: library navigation (Tracks, Albums, Artists, Folders, Playlists, Liked Tracks), virtualized track lists, instant search bar, now-playing bar with seek/volume/shuffle/repeat, queue drawer, and folder onboarding/settings.
  - Serve cached BLAKE3 artwork safely via Tauri asset protocol.
- **Definition of Done:**
  - Every `FR-1` through `FR-7` requirement in [PRD.md](./PRD.md) works reliably on Arch/EndeavourOS (Wayland & X11).
  - Virtualized track view scrolls a 20,000-track library smoothly with zero duplicated business state in TypeScript.
  - `twilit-music` runs offline with zero network calls and serves as a daily driver on Linux.

## M6: Pluggable Streaming Providers
- **Depends On:** M5
- **Scope:**
  - Add opt-in legal provider implementations in `twilit-providers` (starting with **OpenSubsonic/Jellyfin** and/or **Audius**).
  - Implement OS `SecretStore` (`keyring`) for optional credentials, `rustls`-based HTTP streaming (`MediaSource`), provider capability UI settings, and an explicit global Offline Mode toggle.
- **Definition of Done:**
  - Offline-by-default guarantee preserved: zero network calls occur when no online provider is enabled.
  - Opt-in OpenSubsonic/Jellyfin and/or Audius playback, search, and artwork caching operate through the unified `MusicProvider` trait without altering `twilit-audio` or `twilit-core` contracts.
  - All provider credentials reside exclusively in OS keyring (verified absent from SQLite/config files).

## M7: Advanced Features
- **Depends On:** M5
- **Scope:**
  - Synced lyrics parsing (`.lrc` sidecars and embedded tag lyrics) with time-synced UI highlight.
  - Multi-band parametric EQ, configurable crossfade duration, and ReplayGain track/album loudness normalization inside `twilit-audio` DSP chain.
  - Local-only listening history/stats and rule-based smart playlists stored in SQLite.
- **Definition of Done:**
  - Parametric EQ, crossfade, and ReplayGain pass deterministic synthetic DSP verification tests with zero RT-thread allocations.
  - Synced lyrics scroll in lockstep with `PlaybackPositionUpdated` events; smart playlists and local stats operate 100% locally.

## M8: Testing, Hardening & Optimization
- **Depends On:** M6, M7
- **Scope:**
  - Benchmark and optimize scanner throughput, SQLite FTS5 latency, and WebView memory footprint on 50,000+ track libraries.
  - Stress-test audio engine under heavy concurrent disk/CPU load, rapid seeking, and audio device hot-plug/disconnect recovery.
  - Implement DB integrity checks, backup/recovery flows, and complete dependency/CSP/path-traversal security audit.
- **Definition of Done:**
  - Benchmark suite records `<50ms` FTS5 queries and glitch-free playback under load across 50,000+ tracks.
  - Audio engine recovers cleanly from output device unplug/switch without panics.
  - Zero high/critical advisories in `cargo deny check` and security checklist sign-off in [ENGINEERING_STANDARDS.md](./ENGINEERING_STANDARDS.md).

## M9: Packaging & Rollout
- **Depends On:** M8
- **Scope:**
  1. **Linux Release (Primary):** Publish Arch Linux AUR `PKGBUILD` and Flathub/Flatpak manifest (explicitly excluding AppImage due to WebKitGTK fragility), verifying PipeWire/PulseAudio, MPRIS, and Wayland/X11 behavior.
  2. **Windows Desktop Rollout:** Implement/verify Windows `souvlaki` SMTC adapter, Windows `keyring` backend, WASAPI `cpal` playback, and MSI/NSIS + WebView2 installers with zero core rewrites.
  3. **Android (Post-v1.0):** Expose the headless Rust core (`twilit-core`, `twilit-audio`, `twilit-library`, `twilit-providers`) via FFI beneath a thin native Kotlin `MediaSession` + Foreground Service audio wrapper.
- **Definition of Done:**
  - Linux AUR `PKGBUILD` and Flatpak packages install and run cleanly on fresh test environments.
  - Windows desktop installer passes full MVP + M7 smoke verification with working SMTC media keys and WASAPI playback.
  - Post-v1.0 Android prototype proves end-to-end playback using the unmodified Rust core behind Kotlin `MediaSession`.
