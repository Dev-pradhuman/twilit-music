# ADR-0003: Pure-Rust Real-Time Audio Pipeline (`symphonia` -> `rubato` -> `rtrb` -> `cpal`)

- **Status:** Accepted
- **Date:** 2026-11-30
- **Scope:** Audio Decoding, Resampling, DSP, Real-Time Threading, Gapless Playback

## Context

`twilit-music` must play local `MP3`, `FLAC`, `WAV`, `M4A`, and `Ogg` files smoothly without dropouts under heavy UI scrolling or background library indexing, support sample-rate adaptation and DSP (volume, ReplayGain, parametric EQ, crossfade), guarantee true gapless track transitions, and remain verifiable in headless mode (`twilit-cli`) while complying with Apache-2.0 licensing (`ADR-0001`).

## Decision

1. **Pure-Rust Linear DSP Pipeline (`crates/twilit-audio`):**
   - Assemble the playback chain as:
     `symphonia` (demux/decode) -> optional `rubato` (resampler when track rate != output device rate) -> DSP stage (volume, ReplayGain, EQ, crossfade) -> lock-free `rtrb` SPSC ring buffer -> `cpal` real-time output callback.
   - Normalize decoded samples into interleaved `f32` frames at the active device sample rate and channel configuration prior to writing into `rtrb`.

2. **Two-Thread Real-Time Separation:**
   - **Decoder/Prefetch/DSP Thread (non-RT worker):** Reads media streams, decodes packets, performs resampling and DSP math, prefetches and pre-warms the next queued track prior to end-of-stream, and pushes interleaved `f32` samples into the `rtrb` ring buffer.
   - **Audio Callback Thread (`cpal` RT callback):** Strictly reads pre-rendered frames from the `rtrb` consumer and applies only atomic/lock-free mute or safety attenuation. Zero heap allocations, zero mutexes/locks, zero blocking I/O, and zero panics are permitted on this thread.

3. **Gapless Playback & Seek Isolation:**
   - Achieve gapless transitions by opening and priming the next track on the decoder thread immediately when the current track hits EOF, feeding a continuous sample stream into `rtrb` without tearing down or pausing the `cpal` stream.
   - Handle seeks, skips, and DSP parameter updates via bounded lock-free command passing and atomic sequence/generation counters so stale pre-seek frames in `rtrb` are discarded deterministically.

## Rejected Alternatives

- **`Web Audio API` (inside Tauri WebView):**
  - *Rejected because:* Couples audio scheduling to WebView GC/UI stalls, relies on inconsistent `WebKitGTK`/`WebView2` codec stacks, complicates gapless playback and multi-band DSP, and breaks headless playback in `twilit-cli` and future Android reuse.
- **`rodio` High-Level `Sink`:**
  - *Rejected because:* Abstracts away explicit ring-buffer backpressure, sample-exact gapless/crossfade orchestration, and deterministic DSP stage ordering required for glitch-free desktop playback.
- **`FFmpeg` (`libavcodec`/`libavformat`):**
  - *Rejected because:* Introduces native C build/packaging friction and `GPL`/`LGPL` codec license contamination risks incompatible with our strict Apache-2.0 `cargo-deny` policy (`ADR-0001`).

## Trade-offs & Consequences

- **Positive:**
  - Pure-Rust audio stack free of GPL/FFmpeg dependencies, portable across Linux ALSA/PulseAudio/PipeWire, Windows WASAPI, and future Android audio backends.
  - Deterministic gapless playback and full headless verification via `twilit-cli` using programmatic synthetic audio fixtures.
  - Complete isolation from WebView stalls or background SQLite indexing.
- **Negative / Mitigations:**
  - Requires strict real-time discipline in `twilit-audio` (enforced via `.agents/rules/rust-audio-rt.md` and `ENGINEERING_STANDARDS.md`) to manage `rtrb` ring-buffer sizing, underrun zero-filling, and seek flushing.
  - Format support is governed by `symphonia` pure-Rust decoders (covering v0.1 targets: `MP3`, `FLAC`, `WAV`, `M4A`, `Ogg`; proprietary/DRM codecs are intentionally unsupported).
