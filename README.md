# `twilit-music`

Free, ad-free, offline-first, privacy-respecting local desktop music player licensed under Apache-2.0.

`twilit-music` pairs a headless 5-crate Rust core (`symphonia` -> `rubato` -> `rtrb` -> `cpal`, SQLite WAL + FTS5) with a thin Tauri v2 + React/TypeScript desktop shell.

## v0.1 Scope

- Local playback for `MP3`, `FLAC`, `WAV`, `M4A`, and `Ogg` files via the `local` provider.
- Gapless queue playback, local FTS5 search, playlists, liked tracks, BLAKE3 cover art cache, and OS media controls (`souvlaki`).
- Zero mandatory telemetry, zero accounts, and zero outbound network calls in v0.1.

## Repository Layout

- `crates/twilit-core` — Domain models, provider/OS traits, typed errors, and domain events.
- `crates/twilit-audio` — Pure-Rust real-time audio engine (`symphonia`, `rubato`, `rtrb`, `cpal`).
- `crates/twilit-library` — Embedded SQLite WAL + FTS5 storage, tag indexing, watcher, and artwork cache.
- `crates/twilit-providers` — Music provider implementations (`local` in v0.1).
- `crates/twilit-cli` — Headless CLI for verification without launching the GUI.
- `apps/desktop` — Thin Tauri v2 host (`src-tauri`) + React/TypeScript/Tailwind UI (`src`).

## Arch Linux Prerequisites

```bash
sudo pacman -S --needed base-devel rustup nodejs npm webkit2gtk-4.1 gtk3 \
  libayatana-appindicator librsvg openssl alsa-lib pipewire cargo-deny
rustup default stable
```

## Development & Verification Commands

```bash
# Rust workspace checks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo run -p twilit-cli

# Desktop frontend checks & build
npm --prefix apps/desktop ci
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run lint
npm --prefix apps/desktop run build
```

## Documentation

- Product Requirements: [docs/PRD.md](./docs/PRD.md)
- System Architecture: [docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)
- Engineering Standards: [docs/ENGINEERING_STANDARDS.md](./docs/ENGINEERING_STANDARDS.md)
- Roadmap & Milestones: [docs/ROADMAP.md](./docs/ROADMAP.md)
- Architecture Decision Records: [docs/adr/](./docs/adr/)
