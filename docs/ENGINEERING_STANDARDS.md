# Engineering Standards: `twilit-music`

This document is the **single canonical source** for all code quality, testing, security, dependency, and workflow rules across `twilit-music`. All agents, contributors, and CI checks must enforce these standards without exception.

---

## 1. Rust Standards (`crates/**`, `apps/desktop/src-tauri/**`)

### 1.1 Error Handling & Panic Freedom
- **Zero Panics in Non-Test Code:** `.unwrap()`, `.expect()`, `panic!()`, `unreachable!()` (unless mathematically invariant-proven and documented), and `todo!()` / `unimplemented!()` are **forbidden** in all production code (`#[cfg(not(test))]`).
  - Prefer enabling `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` or crate-level equivalent across workspace crates.
- **Typed Errors (`thiserror`):** Every library crate (`twilit-core`, `twilit-audio`, `twilit-library`, `twilit-providers`) must expose structured error enums implemented via `thiserror`. Do not erase internal library error types into `anyhow::Error` or raw strings across crate boundaries.
- **No Fake Stubs on `main`:** Do not commit placeholder no-op functions, mocked-out provider stubs pretending to succeed, or dead `todo!()` paths to `main`. Incomplete features belong behind unmerged branches or explicit capability traits.

### 1.2 Real-Time Audio Callback Safety (`crates/twilit-audio`)
Inside `cpal` audio output callbacks and any helper invoked from the real-time audio thread:
- **Zero Heap Allocations:** Never construct or grow `Vec`, `Box`, `String`, `format!`, or `Arc::new`. Pre-allocate all buffers before starting the stream.
- **Zero Locks or Blocking:** Never acquire `Mutex`, `RwLock`, `Condvar`, channels that block, or thread parking. Use only `rtrb` SPSC ring buffers and `std::sync::atomic` operations.
- **Zero I/O or Syscalls:** Never read files, write logs, perform DNS/network calls, or sleep.
- **Zero Panics / Traps:** Never index slices unchecked where length isn't clamped via `.min()` / `.iter().zip()`; handle ring-buffer underruns deterministically by zero-filling remaining output samples.

### 1.3 Platform Isolation
- Keep `twilit-core` 100% free of OS-specific APIs (`dbus`, Win32, Android JNI) and UI dependencies (`tauri`).
- Isolate platform adapters (MPRIS/SMTC via `souvlaki`, XDG/Known Folders paths, `keyring`) behind `twilit-core` traits implemented in host crates.

---

## 2. Frontend Standards (`apps/desktop/src/**`)

- **Thin View Layer Only:** React components render state and dispatch typed user intents. Business rules, queue ordering logic, tag parsing, SQLite access, and filesystem reads belong strictly in Rust.
- **Zero Duplicated Authoritative State:** Do not maintain a second source of truth in frontend stores. Subscribe to Rust `DomainEvent` updates and query Rust via typed commands.
- **Generated IPC Types Only:** Consume TypeScript definitions generated directly from Rust (`tauri-specta` or `ts-rs`). Never hand-write duplicate TypeScript DTOs or event schemas.
- **Mandatory List Virtualization:** All track tables, album grids, search result lists, and queue lists must use list virtualization (e.g., `@tanstack/react-virtual`) capable of scrolling 10k–100k+ items at 60fps without rendering off-screen DOM rows.
- **No Web Audio API Playback:** Never decode or play music through browser `<audio>` or `Web Audio API`. All audio runs through `crates/twilit-audio`.
- **Strict WebView CSP:** Configure Tauri CSP to disallow `unsafe-eval`, inline script execution, and unauthorized external origins (`connect-src 'none'` in v0.1 offline mode). Serve local cached artwork via Tauri's scoped asset protocol—never pass giant base64 strings over JSON IPC.

---

## 3. Testing Policy

- **Synthetic Audio Fixtures Only:** **Never commit copyrighted MP3/FLAC/M4A/Ogg files** to the repository. Generate deterministic audio fixtures programmatically in test helpers (e.g., sine waves, impulse clicks, frequency sweeps, exact-sample boundary clips) to test decoding, resampling, gapless transitions, seek accuracy, and DSP math.
- **SQLite In-Memory & Migration Tests:** Test `twilit-library` queries against `:memory:` SQLite databases and ephemeral temp directories (`tempfile`), and include explicit upgrade tests verifying every sequential migration from `v1` through the current schema version.
- **Headless Verification Gate:** Audio playback and library scanning features must be verifiable headlessly via `twilit-cli` and integration tests before wiring GUI components.
- **Regression Tests Mandatory:** Every bug fix PR/commit must include a targeted test that fails before the fix and passes after it.

---

## 4. Dependency & License Policy (`Apache-2.0`)

Enforced automatically via `cargo-deny` (`deny.toml` configured in M1):

- **Allowed Licenses:** `Apache-2.0`, `MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `MPL-2.0`.
- **Explicitly Blocked:** `GPL-*`, `AGPL-*`, and unverified proprietary dependencies.
- **New Dependency Justification:** Every new Rust crate or npm package requires an explicit justification (why existing dependencies are insufficient, maintenance health, license compliance, and binary/compile impact).
- **Pure-Rust Preference:** Prefer pure-Rust crates (`symphonia`, `rubato`, `rtrb`, `lofty`, `rusqlite` bundled or clean SQLite build, `rustls`) over C/C++ system libraries or FFmpeg bindings.

---

## 5. Security & Privacy Checklist

- **Offline-by-Default Posture:** v0.1 makes zero outbound network calls. Post-MVP online providers (`twilit-providers`) must be strictly opt-in, disabled by default, and preserve zero telemetry.
- **TLS via `rustls`:** Any post-MVP HTTPS client must use `rustls` (never link native OpenSSL dynamically across distros).
- **Parameterized SQL Only:** Never build SQLite or FTS5 queries via `format!()` string interpolation with user input; bind parameters exclusively and escape/quote FTS5 query syntax safely.
- **Path Validation:** Canonicalize and validate user-configured library roots and asset paths before filesystem read/serve operations to prevent path traversal outside allowed directories.
- **Secret Storage:** Store future opt-in provider credentials/tokens solely in the OS keyring via `keyring` (Secret Service/KWallet on Linux, Credential Manager on Windows)—never in plaintext SQLite, logs, or JSON config files.

---

## 6. Git, Formatting, Linting & ADR Policy

### 6.1 Required Verification Gates
Before considering any milestone task or PR complete, all applicable checks must pass with zero warnings:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

Once `apps/desktop` TypeScript scaffolding is initialized (M1+), frontend checks also apply:

```bash
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop lint
```

### 6.2 Commit & ADR Discipline
- **Commits:** Use clean Conventional Commit prefixes (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`) with focused, atomic changes.
- **ADR Requirement:** Any change altering workspace crate boundaries, the audio threading/DSP pipeline, storage engine architecture, IPC codegen strategy, license policy, or packaging targets requires a new numbered ADR under `docs/adr/NNNN-<slug>.md` (mark superseded ADRs accordingly rather than rewriting history silently).
