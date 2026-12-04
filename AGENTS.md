# AGENTS.md — `twilit-music`

`twilit-music` is a free, ad-free, offline-first, privacy-respecting local desktop music player licensed under Apache-2.0.
It pairs a headless 5-crate Rust core (`symphonia` -> `rubato` -> `rtrb` -> `cpal`, SQLite WAL + FTS5) with a thin Tauri v2 + React/TypeScript UI.
**Current Status:** `M9 Complete (v0.1.0 Release Ready) -> Maintenance & Post-v1.0 Android Rollout`.

## Target Repository Layout

- `crates/twilit-core` — Domain models, `MusicProvider`/OS traits, typed errors, `DomainEvent` (leaf crate; zero internal deps)
- `crates/twilit-audio` — Pure-Rust decoder, resampler, DSP, `rtrb` SPSC ring buffer, `cpal` RT audio output
- `crates/twilit-library` — SQLite WAL + FTS5, embedded migrations, `lofty` tag parser, `walkdir`/`rayon` scanner, `notify` watcher, BLAKE3 cache
- `crates/twilit-providers` — `local` provider (v0.1); opt-in legal online providers (post-MVP)
- `crates/twilit-cli` — Headless smoke-test CLI for scan/search/playback without GUI
- `apps/desktop/src-tauri` — Thin Tauri v2 IPC bridge, system tray, `souvlaki` OS media controls
- `apps/desktop/src` — Thin React + TypeScript + Tailwind CSS UI (virtualized lists, generated IPC types)
- `docs/` & `.agents/rules/` — Canonical specs, ADRs, standards, and path-scoped agent rules

## Target Verification Commands (Active Once M1 Is Initialized)

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
pnpm --dir apps/desktop typecheck
pnpm --dir apps/desktop lint
```

## Non-Negotiable Engineering Invariants

- **Rust Panic Freedom:** Zero `.unwrap()`, `.expect()`, `panic!()`, or `todo!()` in non-test code; use `thiserror` typed errors.
- **Audio RT Safety:** Zero heap allocations, locks, blocking I/O, or panics inside `cpal` callbacks; use `rtrb` + atomics only.
- **Thin UI / Single Source of Truth:** Rust owns all authoritative state; `apps/desktop/src` renders virtualized views using generated IPC types only (zero Web Audio API playback, zero direct DB/FS calls, strict WebView CSP).
- **Offline & Privacy Default:** Zero mandatory telemetry and zero outbound network calls in v0.1; no cloud servers, accounts, or unofficial scrapers.
- **Clean-Room Assets & Dependencies:** Never commit copyrighted audio (generate synthetic audio in tests); enforce Apache-2.0 dependency allowlist via `cargo-deny` (no GPL/AGPL or FFmpeg).
- **Platform Boundary:** Linux-first (AUR `PKGBUILD` + Flatpak, avoid AppImage); isolate MPRIS/SMTC, keyring, and paths behind traits for zero-rewrite Windows and post-v1.0 Android support.
- **Agent Instruction File Policy:** Do NOT create `GEMINI.md`; Antigravity CLI loads `AGENTS.md` natively.

## Git Workflow (Automated)

- Never commit directly to `main` unless explicitly instructed; always work on a feature branch (`feat/...`, `fix/...`, `chore/...`).
- Always verify `git rev-parse --show-toplevel` ends in `twilit-music` before staging or committing.
- After completing a milestone or cohesive task AND verifying all lint, build, audit, and test gates pass, automatically stage relevant files and run `git commit` using Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`).
- Never auto-push to `main`; report the commit hash and branch for user review.

## Authoritative Workspace References

Read only the specific referenced spec needed for your task (full canonical rules live in these documents):

- Product scope, v0.1 MVP requirements & non-goals: @docs/PRD.md
- Crate DAG, threading, IPC, storage & OS traits: @docs/ARCHITECTURE.md
- Canonical coding, RT, UI, testing, license & security rules: @docs/ENGINEERING_STANDARDS.md
- Milestones M1–M9 & Definition of Done: @docs/ROADMAP.md
- Architecture Decision Records: @docs/adr/
