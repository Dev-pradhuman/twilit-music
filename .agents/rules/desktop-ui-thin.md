---
trigger: glob
globs: "apps/desktop/src/**/*.{ts,tsx}"
description: "Thin frontend, IPC boundary, virtualization, and CSP rules for the Tauri v2 UI."
---

# Thin Desktop UI Rules (`apps/desktop/src`)

When editing TypeScript/React code in `apps/desktop/src`, enforce the Tauri v2 architecture (`ADR-0002`) and frontend standards (`docs/ENGINEERING_STANDARDS.md`):

1. **Rust as Single Source of Truth:**
   - Keep React strictly a thin presentation layer. Never duplicate authoritative queue, playback, playlist, or library state in TypeScript stores.
   - Dispatch user intents via typed Tauri IPC commands and reflect canonical Rust `DomainEvent` updates.

2. **Generated IPC Bindings Only:**
   - Import IPC command signatures, DTOs, and event payload types strictly from Rust-generated bindings (`tauri-specta` or `ts-rs`). Never hand-write or duplicate Rust data models in TypeScript.

3. **Mandatory List Virtualization:**
   - Render all track tables, album grids, search results, and queue lists via list virtualization so 10k–100k+ track collections scroll smoothly without DOM bloat.

4. **Strict Capability & Audio Boundaries:**
   - **Zero Direct DB or Filesystem Access:** Never open SQLite files, scan directories, or read audio tags directly from the frontend.
   - **Zero Web Audio API Playback:** Never use `<audio>` or `Web Audio API` for music decoding or playback; all audio runs through `crates/twilit-audio`.
   - **Strict WebView CSP & Asset Handling:** Assume strict CSP (no `eval`, no arbitrary remote scripts, offline by default in v0.1). Load cached BLAKE3 artwork through Tauri's scoped asset protocol rather than large base64 IPC payloads.

Canonical references: `docs/ENGINEERING_STANDARDS.md`, `docs/ARCHITECTURE.md`, `docs/adr/0002-tauri-v2-desktop-ui.md`.
