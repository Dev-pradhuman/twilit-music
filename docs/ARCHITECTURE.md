# System Architecture: `twilit-music`

## 1. High-Level System Overview

`twilit-music` separates headless Rust domain/audio/storage subsystems from UI hosts so the entire player works identically in GUI mode (`apps/desktop`) and headless verification mode (`twilit-cli`), while remaining portable to Windows and post-v1.0 Android.

```text
+-------------------------------------------------------------------------+
|                         apps/desktop/src (WebView)                      |
|     React + TypeScript + Tailwind CSS + Virtualized Lists (Thin UI)     |
+------------------------------------+------------------------------------+
                                     | Typed Commands (Invoke)
                                     ^ DomainEvent Stream (Tauri Events)
+------------------------------------+------------------------------------+
|                    apps/desktop/src-tauri (Desktop Host)                |
|   App Coordinator | Typed IPC Bridge | System Tray | souvlaki (MPRIS/   |
|   (State Owner)   | (specta / ts-rs) |             | SMTC) | Asset Proto|
+-------+------------------+------------------+------------------+--------+
        |                  |                  |                  |
        v                  v                  v                  v
+---------------+  +---------------+  +---------------+  +----------------+
| twilit-audio  |  |twilit-provider|  |twilit-library |  |  twilit-cli    |
| symphonia ->  |  | MusicProvider |  | SQLite WAL +  |  | Headless smoke |
| rubato -> DSP |  | impls (local  |  | FTS5 | lofty  |  | & verify host  |
| -> rtrb ->    |  | in v0.1; legal|  | walkdir/rayon |  | (no GUI deps)  |
| cpal RT cb    |  | online later) |  | notify|BLAKE3 |  |                |
+-------+-------+  +-------+-------+  +-------+-------+  +-------+--------+
        |                  |                  |                  |
        +------------------+--------+---------+------------------+
                                    v
+-------------------------------------------------------------------------+
|                        twilit-core (Leaf Crate)                         |
| Domain Models | MusicProvider Trait | OS Traits | CoreError | Events    |
+-------------------------------------------------------------------------+
```

## 2. Crate Dependency DAG (Zero Circular Dependencies)

All Rust workspace crates under `crates/` and hosts form a strict Directed Acyclic Graph (DAG):

```text
  apps/desktop/src-tauri          crates/twilit-cli
          \        \               /        /
           \        v             v        /
            \     crates/twilit-providers /
             \        |         |        /
              v       v         v       v
         crates/twilit-audio   crates/twilit-library
                  \               /
                   v             v
                 crates/twilit-core  (zero internal deps)
```

| Crate / Host | Allowed Internal Dependencies | Owns |
| :--- | :--- | :--- |
| `crates/twilit-core` | *(none)* | Canonical domain structs/IDs, `MusicProvider` & `MediaSource` traits, OS-abstraction traits, `CoreError`, `DomainEvent`. |
| `crates/twilit-audio` | `twilit-core` | Playback engine, `symphonia` decoding, `rubato` resampling, DSP pipeline, `rtrb` ring buffer, `cpal` RT stream. |
| `crates/twilit-library` | `twilit-core` | SQLite WAL + FTS5 DB, embedded migrations, `lofty` tag parser, `walkdir`/`rayon` scanner, `notify` watcher, BLAKE3 artwork cache. |
| `crates/twilit-providers` | `twilit-core`, `twilit-library` | `LocalProvider` (v0.1); future opt-in online providers (e.g., OpenSubsonic/Jellyfin, Audius). |
| `crates/twilit-cli` | `twilit-core`, `twilit-audio`, `twilit-library`, `twilit-providers` | Headless CLI commands for scan/search/playback smoke testing. |
| `apps/desktop/src-tauri` | `twilit-core`, `twilit-audio`, `twilit-library`, `twilit-providers` | Desktop coordinator, Tauri v2 IPC commands/events, tray, `souvlaki`, asset handler. |

*Invariant:* `twilit-audio` and `twilit-library` never depend on each other; all cross-subsystem coordination flows through `twilit-core` abstractions in the host (`src-tauri` or `twilit-cli`).

## 3. Unidirectional Data Flow

Rust owns **100% of authoritative state** (playback status, active track/position, queue, library index, playlists). The frontend never mutates state locally as a source of truth:

```text
  [React UI Action]
         |
         v  1. Typed Tauri Command (e.g. play_track, enqueue, search_library)
  [Host Coordinator (src-tauri)]
         |
         +---> 2a. Persist / Query -> [twilit-library / twilit-providers]
         +---> 2b. Audio Control   -> [twilit-audio Engine Handle]
         |
         v  3. Emit canonical state change
  [DomainEvent Enum]
         |
         +---> 4a. Tauri Event Push -> [React Store -> Virtualized Views]
         +---> 4b. OS Media Update  -> [souvlaki (MPRIS / SMTC)]
```

- Seek bars and elapsed-time indicators are driven by throttled `PlaybackPositionUpdated` events (or lightweight timestamp interpolation strictly bounded by Rust state transitions).

## 4. Audio Threading Model

Audio execution in `crates/twilit-audio` isolates non-deterministic I/O and decoding from the OS real-time audio thread ([ADR-0003](./adr/0003-audio-engine-pipeline.md)):

```text
  [Host Coordinator]
         |  Bounded lock-free AudioCommand (Play, Pause, Seek, SetVolume/EQ)
         v
  [Decoder / Prefetch / DSP Thread]  <-- Reads MediaSource (file/stream I/O)
         |  1. symphonia decode
         |  2. optional rubato resample -> device rate
         |  3. DSP (volume, ReplayGain, EQ, crossfade)
         |  4. Prefetch next track prior to EOF for gapless transition
         v  Push interleaved f32 frames (non-blocking spin/park on full)
  [rtrb SPSC Ring Buffer]
         |  Pop pre-rendered f32 frames (zero alloc, zero lock, zero panic)
         v
  [cpal Real-Time Callback Thread] ---> OS Audio Device (PipeWire/ALSA/WASAPI)
```

- **Telemetry Return Path:** The RT callback updates lock-free atomics (frames consumed, active track generation ID, underrun counters); the coordinator polls or receives notifications without blocking the RT thread.
- **Seek / Track Switch Synchronization:** Incrementing an atomic generation counter invalidates buffered pre-seek samples cleanly across both threads without locking.

## 5. `MusicProvider` Trait Boundary

`twilit-core` defines `MusicProvider` so local and future legal online sources share one contract:

- **Capabilities & Identity:** `provider_id()`, `display_name()`, `requires_network()` (strictly `false` for `local`).
- **Catalog & Search:** Paginated queries and search returning canonical `Track`, `Album`, `Artist`, and `ProviderArtworkRef` models.
- **Stream Resolution:** `open_media_source(track_id) -> Result<Box<dyn MediaSource>, CoreError>`, supplying a seekable byte stream + MIME/format hint directly to `twilit-audio`.
- **v0.1 Scope:** Only `LocalProvider` is compiled/enabled by default (`twilit-providers`), backed directly by `twilit-library`.

## 6. SQLite & Artwork Cache Storage Design (`twilit-library`)

- **SQLite Engine:**
  - Opened in **WAL mode** (`journal_mode = WAL`, `foreign_keys = ON`) with embedded versioned SQL migrations executed on startup.
  - Core tables: `library_roots`, `artists`, `albums`, `tracks`, `playlists`, `playlist_tracks`, `liked_tracks`, `playback_queue`, `playback_state`.
  - **FTS5 Search:** Virtual table `tracks_fts` indexed on `title`, `artist_name`, `album_title`, and `file_name`, synchronized transactionally with `tracks` for sub-50ms incremental search.
- **Incremental Scanning & Live Watch:**
  - `walkdir` discovers audio files (`mp3`, `flac`, `wav`, `m4a`, `ogg`); unchanged `(path, mtime, byte_size)` tuples skip re-parsing.
  - Changed/new files are parsed in parallel via `rayon` + `lofty`, then committed in batched SQLite transactions.
  - `notify` watches active `library_roots` and debounces filesystem events into targeted incremental updates or tombstones.
- **BLAKE3 Artwork Cache:**
  - Embedded cover art and directory artwork (`cover.*`, `folder.*`) are hashed via **BLAKE3**.
  - Stored content-addressed once on disk under `<app_cache_dir>/artwork/<hash[0..2]>/<hash>.<ext>`, preventing duplicate copies across multi-track albums.

## 7. IPC Contract & Thin UI Rules

- All Tauri commands and `DomainEvent` payloads are defined in Rust (`serde`) and exported automatically to TypeScript via `tauri-specta` or `ts-rs`—zero hand-written duplicate TypeScript interfaces.
- Large track collections are queried with pagination/virtualization windows or compact track summaries; artwork images are resolved via a local Tauri asset protocol/URL referencing the BLAKE3 cache path rather than encoding megabytes of base64 over JSON IPC.
- Authoritative enforcement rules live in [ENGINEERING_STANDARDS.md](./ENGINEERING_STANDARDS.md).

## 8. OS-Abstraction Boundary & Platform Rollout

Platform-specific behaviors are isolated behind traits in `twilit-core` with adapters in `src-tauri` (and future platform hosts), ensuring zero core rewrites across rollout stages:

| Capability | Trait / Abstraction | Phase 1: Linux (Primary) | Phase 2: Windows | Phase 3: Android (Post-v1.0) |
| :--- | :--- | :--- | :--- | :--- |
| **OS Media Controls** | `MediaControls` | `souvlaki` -> MPRIS D-Bus | `souvlaki` -> Windows SMTC | Native Kotlin `MediaSession` + Foreground Service |
| **App Data / Cache Dirs** | `AppPaths` | XDG Base Dirs (`~/.local/share`, `~/.cache`) | Windows Known Folders (`%LOCALAPPDATA%`) | Android `Context.filesDir` / `cacheDir` |
| **Credential Storage** *(post-MVP)* | `SecretStore` | `keyring` -> Secret Service / KWallet | `keyring` -> Windows Credential Manager | Android Keystore |
| **Audio Device Backend** | `cpal` / Host | PipeWire / PulseAudio / ALSA | WASAPI | Oboe / AAudio via Rust core |
| **Packaging** | Release Targets | AUR `PKGBUILD` + Flatpak *(no AppImage)* | MSI / NSIS + WebView2 | Signed APK / AAB wrapping Rust FFI |
