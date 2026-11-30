# ADR-0002: Tauri v2 Desktop Host and Thin TypeScript UI

- **Status:** Accepted
- **Date:** 2026-11-30
- **Scope:** Desktop UI Framework, IPC Boundary, Linux Packaging Strategy

## Context

`twilit-music` requires a desktop interface capable of delivering a Spotify-grade experience (responsive dark/themed layouts, fluid transitions, smooth scrolling across 10k–100k+ tracks, queue drawers, and native OS integration) while integrating cleanly with our headless Apache-2.0 Rust core (`ADR-0001`).

The desktop layer must keep Linux-first development velocity high (Arch Linux / EndeavourOS primary environment), package cleanly for Linux users, and transition smoothly to Windows desktop without duplicating domain state or violating Apache-2.0 licensing.

## Decision

1. **Tauri v2 Desktop Shell (`apps/desktop/src-tauri`):**
   - Use Tauri v2 as a thin Rust host bridging the headless workspace crates to the desktop WebView.
   - Manage native desktop integrations directly in Rust inside `src-tauri`, including system tray controls and OS media keys / Now Playing metadata via `souvlaki` (MPRIS on Linux, SMTC on Windows), behind OS-abstraction traits.

2. **Thin React + TypeScript + Tailwind CSS Frontend (`apps/desktop/src`):**
   - Render the UI with React, TypeScript, and Tailwind CSS using virtualized lists for track tables, albums, and queues.
   - Enforce Rust as the **single source of truth**: the frontend holds zero authoritative library/queue/playback state, runs zero SQLite/filesystem/audio-decoding logic, and consumes generated IPC types (`tauri-specta` or `ts-rs`).

3. **Linux Packaging Strategy (AUR + Flatpak over AppImage):**
   - Prioritize Arch Linux AUR (`PKGBUILD`) and Flatpak as primary Linux distribution targets.
   - Do not rely on AppImage as a primary distribution artifact due to `WebKitGTK` / GStreamer / glibc runtime fragility across Linux distributions.

## Rejected Alternatives

- **`Slint`:**
  - *Rejected because:* Dual GPLv3 / commercial licensing model conflicts with our strict Apache-2.0 dependency policy (`ADR-0001`).
- **`iced`:**
  - *Rejected because:* Custom styling velocity, rich typography/animation ergonomics, and table virtualization maturity lag behind React/Tailwind for achieving a streaming-grade desktop UI quickly.
- **`GTK4-rs`:**
  - *Rejected because:* Tightly couples UI styling and layout primitives to GTK/libadwaita conventions, raising friction for Windows parity and custom Spotify-grade media layouts.
- **`Electron`:**
  - *Rejected because:* Bundles full Chromium + Node.js per application, inflating binary size and baseline memory usage while tempting business logic to drift into JS when Rust already owns audio and library subsystems.

## Trade-offs & Consequences

- **Positive:**
  - Fast UI iteration with React + Tailwind CSS while retaining pure-Rust performance for audio, SQLite/FTS5, and scanning.
  - Type-safe IPC contract generated directly from Rust definitions prevents schema drift.
  - Smaller installer footprint than Electron and clean native OS tray/MPRIS/SMTC integration via Rust crates.
- **Negative / Mitigations:**
  - System WebView dependency (`WebKitGTK` on Linux, `WebView2` on Windows) introduces higher idle RAM than native Rust widgets and occasional Wayland/DMABUF rendering quirks on Linux compositors.
  - Flatpak and native distro packages (`PKGBUILD`) isolate `WebKitGTK` runtime dependencies cleanly compared to fragile AppImage bundles.
  - Uncontrolled JS/DOM state could bloat memory or leak business rules; mitigated by strict thin-UI rules, mandatory list virtualization, and strict WebView CSP.
