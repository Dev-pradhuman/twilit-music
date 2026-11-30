---
trigger: glob
globs: "crates/twilit-audio/**/*.rs"
description: "Real-time audio thread safety and DSP invariants for twilit-audio."
---

# Real-Time Audio Safety Rules (`crates/twilit-audio`)

When editing Rust code in `crates/twilit-audio`, enforce the canonical pipeline (`ADR-0003`) and real-time audio rules (`docs/ENGINEERING_STANDARDS.md`):

1. **Real-Time `cpal` Callback Constraints:**
   - **Zero Heap Allocations:** Never allocate or resize `Vec`, `Box`, `String`, `format!`, or `Arc::new` inside the `cpal` callback or any function reachable from the RT audio thread.
   - **Zero Locks or Blocking:** Never acquire `Mutex`, `RwLock`, `Condvar`, or blocking channels on the RT thread.
   - **Zero I/O or Syscalls:** Never read files, write logs, perform network/DNS calls, or sleep on the RT thread.
   - **Zero Panics / Traps:** Never use `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or unchecked slice indexing on the RT thread; handle `rtrb` underruns cleanly by zero-filling remaining output frames.

2. **SPSC Ring Buffer & Threading Discipline:**
   - Strictly maintain two-thread separation: the decoder/prefetch/DSP worker thread is the sole `rtrb` producer, and the `cpal` RT callback is the sole `rtrb` consumer.
   - Pass control commands (play/pause/seek/volume/EQ) via bounded lock-free channels or atomics, using atomic generation counters to discard stale pre-seek samples cleanly.

3. **Pipeline & Dependency Boundaries:**
   - Follow `symphonia` -> optional `rubato` -> DSP (volume, ReplayGain, EQ, crossfade) -> `rtrb` -> `cpal`.
   - Never introduce FFmpeg, GPL/AGPL codecs, or Web Audio delegation.

4. **Deterministic Synthetic Audio Tests:**
   - Never commit copyrighted audio files; generate deterministic synthetic PCM/WAV/encoded fixtures programmatically in tests to verify gapless sample continuity, resampling, DSP math, and underrun safety.

Canonical references: `docs/ENGINEERING_STANDARDS.md`, `docs/ARCHITECTURE.md`, `docs/adr/0003-audio-engine-pipeline.md`.
