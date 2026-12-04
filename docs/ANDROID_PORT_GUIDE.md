# Android Port Guide (Post-v1.0 Blueprint)

`twilit-music` isolates all desktop UI, WebView, tray, D-Bus/MPRIS, and SMTC integrations inside `apps/desktop`, keeping the four core Rust crates cleanly portable to Android (`aarch64-linux-android` / `armv7-linux-androideabi`).

## 1. Core Crate Android Isolation Audit

Verified via `cargo tree --target aarch64-linux-android -p twilit-core -p twilit-audio -p twilit-library -p twilit-providers`:

| Crate | Role | Android Backend / Notes | Desktop-Only Crates |
|---|---|---|---|
| `twilit-core` | Domain models, `MusicProvider`/`StreamResolver`, `DomainEvent`, typed errors | Pure Rust (`serde`, `thiserror`, `tracing`, `directories`) | Zero |
| `twilit-audio` | `symphonia` decoder, `rubato` resampler, 10-band EQ, ReplayGain, crossfade, `rtrb`, `cpal` | `cpal v0.18` automatically targets Android NDK / `AAudio` (`ndk`, `ndk-context`, `jni`) | Zero |
| `twilit-library` | SQLite WAL + FTS5, migrations, `lofty` tags, BLAKE3 cache, `.lrc` parser, stats, smart playlists | `rusqlite` builds bundled `libsqlite3-sys`; `reqwest` uses `rustls` | Zero |
| `twilit-providers` | `LocalProvider`, `AudiusProvider`, `SubsonicProvider`, `ArtworkProxy`, `SecretStore` trait | `keyring v4` omits `zbus-secret-service-keyring-store` on Android; inject Android Keystore via `SecretStore` | Zero |

## 2. FFI / UniFFI Binding Architecture

Do **not** embed WebViews or duplicate queue/SQLite logic in Kotlin:

1. Introduce a dedicated crate `crates/twilit-android-ffi` depending on `twilit-core`, `twilit-audio`, `twilit-library`, `twilit-providers`, and `uniffi`.
2. Export a slim stateful facade (`TwilitCoreHandle`) mirroring `AppState` commands in `apps/desktop/src-tauri/src/main.rs`:
   - Path injection via `AppPaths::from_base_dir(context.filesDir)` (database, artwork cache, stream cache).
   - Event listener interface forwarding serialized `DomainEvent` updates (`TrackChanged`, `PlaybackPosition`, `PlaybackStateChanged`, `QueueUpdated`, `DspSettingsUpdated`) over JNI callbacks cleanly to Kotlin coroutines/StateFlow.
   - `SecretStore` FFI callback interface implemented in Kotlin via `EncryptedSharedPreferences` / Android `KeyStore` so `SubsonicProvider` credentials stay in hardware-backed Android storage.
3. Build `.so` libraries with `cargo-ndk` for `arm64-v8a` and `armeabi-v7a` (`rustup target add aarch64-linux-android armv7-linux-androideabi`).

## 3. Kotlin Shell Responsibilities

1. **Foreground Audio Service + `MediaSession`:**
   - Initialize `ndk-context` before constructing `AudioEngine::with_hardware_resolver(...)` so `cpal` resolves the Android `Context`.
   - Bind Rust `AudioEngine` playback commands (`play`, `pause`, `seek`, `next`, `previous`) to Android Jetpack Media3 `MediaSession` callbacks (handling audio focus, Bluetooth AVRCP, notification controls, and noisy-audio unplug pause).
2. **Storage Access Framework (SAF) / MediaStore Sync:**
   - Expose user-selected Android folders (`DocumentFile` / filesystem paths where permitted, or temporary `ContentResolver` fd handoff) into `scan_roots`.
3. **Jetpack Compose Presentation Layer:**
   - Thin Compose views mirror `apps/desktop/src/` (`Songs`, `Albums`, `Artists`, `Smart Playlists`, `Lyrics`, `Insights`, `10-Band EQ`) consuming immutable snapshots from Rust.
