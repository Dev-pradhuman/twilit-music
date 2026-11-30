# ADR-0001: Local-First Architecture and Headless 5-Crate Rust Core

- **Status:** Accepted
- **Date:** 2026-11-30
- **Scope:** Core Architecture, Storage Strategy, Licensing Baseline

## Context

`twilit-music` targets listeners who want a fast, ad-free, privacy-respecting desktop music player with modern UX and zero mandatory cloud dependencies. Supporting local playback reliably while keeping the codebase testable without a GUI—and reusable across Linux, Windows, and a future post-v1.0 Android client—requires separating domain, audio, storage, and provider logic from any UI framework.

Additionally, the project is licensed under **Apache License 2.0**, requiring strict dependency hygiene to prevent copyleft contamination or unverified proprietary code from entering the build graph.

## Decision

1. **Local-First, Offline-by-Default Architecture:**
   - v1 runs strictly on the user's machine with zero cloud backend servers, zero user accounts, and zero mandatory outbound network requests or telemetry.
   - External/online music sources are modeled behind an opt-in `MusicProvider` trait and deferred until post-v0.1 (`local` provider only in v0.1).

2. **Headless 5-Crate Rust Workspace:**
   - Isolate all non-UI responsibilities in a headless Cargo workspace (`crates/`):
     - `twilit-core`: Domain models, `MusicProvider` and OS-abstraction traits, typed errors, domain events.
     - `twilit-audio`: Real-time audio decoding, resampling, DSP, ring buffer, and device output.
     - `twilit-library`: Embedded storage, tag indexing, filesystem watcher, and artwork cache.
     - `twilit-providers`: Provider implementations (`local` in v0.1; pluggable legal providers later).
     - `twilit-cli`: Headless CLI for smoke-testing library scans and audio playback without a GUI.

3. **Embedded Storage (SQLite + FTS5 + BLAKE3 Cache):**
   - Store all library metadata, playlists, likes, and persisted queue state in an embedded SQLite database (WAL mode) with SQLite FTS5 full-text search and embedded schema migrations.
   - Cache deduplicated cover artwork on disk using BLAKE3 content hashes.

4. **Apache-2.0 Dependency Governance (`cargo-deny`):**
   - Enforce license compliance in CI using `cargo-deny`: allow only `Apache-2.0`, `MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, and `MPL-2.0`.
   - Explicitly deny `GPL-*`, `AGPL-*`, and unverified proprietary dependencies.

## Rejected Alternatives

- **Cloud-Backed Stack (Node.js API + PostgreSQL + Redis + Meilisearch):**
  - *Rejected because:* Requires running and securing backend infrastructure, breaks offline-first operation, introduces user account and privacy liabilities, increases local RAM/ops overhead, and violates the v1 product identity.
- **UI-Coupled Monolithic Rust Crate:**
  - *Rejected because:* Prevents headless CLI testing via `twilit-cli` and blocks reusing the core behind a future native Kotlin `MediaSession`/Foreground Service wrapper on Android.
- **Unrestricted Crate / C-FFI Dependency Graph:**
  - *Rejected because:* System bindings (e.g., FFmpeg/GPL builds) risk Apache-2.0 incompatibility and complicate Linux/Windows cross-platform packaging.

## Trade-offs & Consequences

- **Positive:**
  - Zero server hosting cost, deterministic offline reliability, and instant local FTS5 search.
  - Core audio and library subsystems can be verified deterministically in headless tests and `twilit-cli`.
  - Clean trait isolation enables Linux-first shipping, Windows parity without core rewrites, and future Android core reuse.
- **Negative / Mitigations:**
  - Cross-device library/playback sync is intentionally excluded from v1; users manage local folders or future opt-in self-hosted/legal providers (e.g., OpenSubsonic/Jellyfin).
  - Embedded SQLite requires disciplined forward-only schema migrations tested on every release.
  - Strict `cargo-deny` rules restrict crate choices to permissively licensed pure-Rust or clean bindings (documented per crate addition).
