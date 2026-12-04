# `twilit-music`

Free, ad-free, offline-first, privacy-respecting local desktop music player licensed under Apache-2.0.

`twilit-music` pairs a pure-Rust audio and library core (`symphonia` -> `rubato` -> `rtrb` -> `cpal`, SQLite WAL + FTS5) with a thin Tauri v2 + React/TypeScript UI.

## Features

- **Real-Time Gapless Audio Engine:** Pure-Rust decoding (`MP3`, `FLAC`, `WAV`, `M4A/AAC`, `Ogg/Vorbis`), cubic `rubato` resampling, lock-free `rtrb` SPSC ring buffering, and native `cpal` playback.
- **Audiophile DSP Chain:** Pure-Rust 64-bit 10-band ISO octave RBJ equalizer (`31 Hz–16 kHz`) with presets and preamp, `Track`/`Album` ReplayGain loudness normalization with peak limiting, and configurable `0–12s` equal-power crossfade (`0s` preserves exact gapless splicing).
- **Fast Local Library & FTS5 Search:** Parallel incremental scanner (`walkdir` + `rayon`), live filesystem watcher (`notify`), embedded & BLAKE3 WebP cover art cache, sub-millisecond SQLite FTS5 search across tracks/albums/artists, playlists, and liked songs.
- **Synced Lyrics, Local Insights & Smart Playlists:** Time-synced `.lrc` sidecars and embedded tag lyrics with click-to-seek, 100% local listening statistics (`7d`, `30d`, `All Time`), and rule-based dynamic smart playlists.
- **OS Media Controls:** Native MPRIS (Linux) and SMTC (Windows) transport/metadata integration via `souvlaki`.

## Privacy & Offline-First Guarantee

- **Zero Outbound Network Calls by Default:** Startup and local library playback perform zero network I/O and emit zero telemetry.
- **Strict Opt-In Integrations:** Optional streaming (`Audius`, `OpenSubsonic`/`Navidrome`/`Jellyfin`) and `LRCLIB` lyrics lookup ship **disabled** and activate only when explicitly enabled in Settings.
- **Secret Isolation:** OpenSubsonic passwords live strictly in the OS keyring (`Secret Service`/`KWallet` on Linux, Credential Manager on Windows)—never in SQLite, JSON config, logs, or URL errors.
- **Strict WebView CSP:** Frontend code cannot access SQLite, files, or external HTTP endpoints directly; artwork thumbnails are served solely via Tauri's `$APPCACHE/**` asset protocol scope.

## Installation

### Arch Linux (AUR / Local PKGBUILD)

```bash
cd packaging/aur
makepkg -si
```

Or build system prerequisites directly on Arch/EndeavourOS:

```bash
sudo pacman -S --needed base-devel rustup nodejs npm webkit2gtk-4.1 gtk3 \
  libayatana-appindicator librsvg openssl alsa-lib pipewire cargo-deny
rustup default stable
```

### Linux `.deb` / `.rpm` / Flatpak

- **Ubuntu/Debian & Fedora/RHEL:** Download the `.deb`, `.rpm`, or `.tar.gz` release archive from GitHub Releases. *(AppImage is intentionally avoided per ADR-0002.)*
- **Flatpak:** Build locally from [packaging/flatpak/io.github.devpradhuman.twilitmusic.yml](./packaging/flatpak/io.github.devpradhuman.twilitmusic.yml).

### Windows

- Download either the **NSIS (`-setup.exe`)** or **MSI (`.msi`)** installer from GitHub Releases (requires Microsoft Edge WebView2 Runtime, automatically bootstrapped if missing).

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Space` | Play / Pause |
| `Left Arrow` / `Right Arrow` | Seek `-5s` / `+5s` |
| `M` | Mute / Unmute |
| `Ctrl+K` / `Cmd+K` or `/` | Focus Library Search |

## Development, Testing & Benchmarks

```bash
# Workspace verification gates
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check

# Headless CLI checks & reproducible benchmark suite
cargo run -p twilit-cli -- status
cargo run -p twilit-cli -- check-db
cargo run -p twilit-cli -- bench --tracks 200

# Desktop frontend gates & bundle build
npm --prefix apps/desktop ci
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run lint -- --max-warnings 0
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

## Documentation

- Product Requirements: [docs/PRD.md](./docs/PRD.md)
- System Architecture: [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)
- Engineering Standards: [docs/ENGINEERING_STANDARDS.md](./docs/ENGINEERING_STANDARDS.md)
- Roadmap & Milestones: [docs/ROADMAP.md](./docs/ROADMAP.md)
- Android Post-v1.0 Port Guide: [docs/ANDROID_PORT_GUIDE.md](./docs/ANDROID_PORT_GUIDE.md)
- Release Changelog: [CHANGELOG.md](./CHANGELOG.md)
- Architecture Decision Records: [docs/adr/](./docs/adr/)
