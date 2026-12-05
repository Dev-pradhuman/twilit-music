//! Headless verification CLI for `twilit-music`.

use std::f32::consts::TAU;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use twilit_audio::{AudioEngine, EqFilterBank, PeakLimiter};
use twilit_core::{AppPaths, DomainEvent, EqPreset, EqSettings, HealthStatus, PlaybackState};
use twilit_library::{DbHealth, LibraryDb, LibraryError, scan_library};
use twilit_providers::{MemorySecretStore, ProviderRegistry};

const DEFAULT_BENCH_TRACKS: usize = 500;

#[derive(Debug, PartialEq)]
enum CliCommand {
    Help,
    Status,
    CheckDb {
        db_path: Option<PathBuf>,
    },
    Providers {
        db_path: Option<PathBuf>,
    },
    Bench {
        tracks: usize,
    },
    Play {
        files: Vec<PathBuf>,
        seconds: Option<f64>,
    },
    Scan {
        dir: PathBuf,
        query: Option<String>,
        db_path: Option<PathBuf>,
    },
}

fn parse_args<I>(args: I) -> Result<CliCommand, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let Some(first) = iter.next() else {
        return Ok(CliCommand::Status);
    };

    match first.as_str() {
        "-h" | "--help" | "help" => Ok(CliCommand::Help),
        "status" => {
            if let Some(extra) = iter.next() {
                return Err(format!("unexpected argument for 'status': {extra}"));
            }
            Ok(CliCommand::Status)
        }
        "check-db" => {
            parse_db_flag_command("check-db", iter).map(|db_path| CliCommand::CheckDb { db_path })
        }
        "providers" => parse_db_flag_command("providers", iter)
            .map(|db_path| CliCommand::Providers { db_path }),
        "bench" => parse_bench(iter),
        "play" => parse_play(iter),
        "scan" => parse_scan(iter),
        other => Err(format!("unknown command '{other}' (run with --help)")),
    }
}

fn parse_bench<I>(mut iter: I) -> Result<CliCommand, String>
where
    I: Iterator<Item = String>,
{
    let mut tracks = DEFAULT_BENCH_TRACKS;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--tracks" => {
                let Some(raw) = iter.next() else {
                    return Err("--tracks requires a positive integer count".to_owned());
                };
                let parsed = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --tracks value '{raw}'"))?;
                if parsed == 0 {
                    return Err("--tracks must be greater than 0".to_owned());
                }
                tracks = parsed;
            }
            other => return Err(format!("unexpected argument for 'bench': {other}")),
        }
    }
    Ok(CliCommand::Bench { tracks })
}

fn parse_db_flag_command<I>(cmd: &str, mut iter: I) -> Result<Option<PathBuf>, String>
where
    I: Iterator<Item = String>,
{
    let mut db_path: Option<PathBuf> = None;
    while let Some(arg) = iter.next() {
        if arg == "--db-path" {
            let Some(val) = iter.next() else {
                return Err("--db-path requires a file path argument".to_owned());
            };
            db_path = Some(PathBuf::from(val));
        } else if arg == "-h" || arg == "--help" {
            return Err("help requested".to_owned());
        } else {
            return Err(format!("unexpected argument for '{cmd}': {arg}"));
        }
    }
    Ok(db_path)
}

fn parse_play<I>(mut iter: I) -> Result<CliCommand, String>
where
    I: Iterator<Item = String>,
{
    let mut files = Vec::new();
    let mut seconds: Option<f64> = None;

    while let Some(arg) = iter.next() {
        if arg == "--seconds" {
            let Some(raw) = iter.next() else {
                return Err("--seconds requires a positive numeric duration".to_owned());
            };
            let parsed = raw
                .parse::<f64>()
                .map_err(|_| format!("invalid --seconds value '{raw}'"))?;
            if !parsed.is_finite() || parsed <= 0.0 {
                return Err("--seconds must be a finite positive number".to_owned());
            }
            seconds = Some(parsed);
        } else if arg == "-h" || arg == "--help" {
            return Ok(CliCommand::Help);
        } else {
            files.push(PathBuf::from(arg));
        }
    }

    if files.is_empty() {
        return Err("play requires at least one <FILE> path".to_owned());
    }

    Ok(CliCommand::Play { files, seconds })
}

fn parse_scan<I>(mut iter: I) -> Result<CliCommand, String>
where
    I: Iterator<Item = String>,
{
    let mut dir: Option<PathBuf> = None;
    let mut query: Option<String> = None;
    let mut db_path: Option<PathBuf> = None;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliCommand::Help),
            "--query" => {
                let Some(val) = iter.next() else {
                    return Err("--query requires a search query argument".to_owned());
                };
                query = Some(val);
            }
            "--db-path" => {
                let Some(val) = iter.next() else {
                    return Err("--db-path requires a file path argument".to_owned());
                };
                db_path = Some(PathBuf::from(val));
            }
            other if dir.is_none() => {
                dir = Some(PathBuf::from(other));
            }
            other => {
                return Err(format!("unexpected argument for 'scan': {other}"));
            }
        }
    }

    let Some(dir) = dir else {
        return Err("scan requires a <DIR> path".to_owned());
    };

    Ok(CliCommand::Scan {
        dir,
        query,
        db_path,
    })
}

#[must_use]
fn format_status_line(health: &HealthStatus) -> String {
    format!(
        "{} core v{} status: {}",
        health.app, health.core_version, health.status
    )
}

#[must_use]
fn format_db_health_line(db: &DbHealth) -> String {
    format!(
        "sqlite ok={} schema_v{} journal={} fk={} tracks={} playlists={}",
        db.ok,
        db.schema_version,
        db.journal_mode,
        db.foreign_keys_enabled,
        db.track_count,
        db.playlist_count
    )
}

#[must_use]
fn format_domain_event(event: &DomainEvent) -> Option<String> {
    match event {
        DomainEvent::PlaybackStateChanged { state } => {
            Some(format!("[event] PlaybackStateChanged({state:?})"))
        }
        DomainEvent::TrackChanged { track } => match track {
            Some(t) => Some(format!(
                "[event] TrackChanged(id={}, title={}, duration_ms={})",
                t.id, t.title, t.duration_ms
            )),
            None => Some("[event] TrackChanged(none)".to_owned()),
        },
        DomainEvent::PlaybackPosition {
            position_ms,
            duration_ms,
        } => Some(format!(
            "[event] PlaybackPosition({position_ms}ms / {duration_ms}ms)"
        )),
        DomainEvent::ErrorOccurred { error } => Some(format!(
            "[event] ErrorOccurred({}: {})",
            error.code, error.message
        )),
        DomainEvent::PlaybackControlsChanged { .. }
        | DomainEvent::QueueUpdated { .. }
        | DomainEvent::LibraryScanProgress { .. }
        | DomainEvent::LibraryUpdated { .. }
        | DomainEvent::DspSettingsUpdated { .. } => None,
    }
}

fn verify_db(db_path: Option<&PathBuf>) -> Result<DbHealth, LibraryError> {
    let mut db = match db_path {
        Some(path) => LibraryDb::open(path)?,
        None => LibraryDb::open_in_memory()?,
    };
    let _version = db.migrate()?;
    db.db_health()
}

fn write_synthetic_wav(path: &Path, sample_rate: u32, duration_ms: u64) -> Result<(), String> {
    let frames = ((u64::from(sample_rate) * duration_ms) / 1_000) as usize;
    let data_bytes = frames * 4;
    let riff_size = u32::try_from(36 + data_bytes)
        .map_err(|_| "synthetic WAV size exceeds 32-bit RIFF limit".to_owned())?;
    let data_u32 =
        u32::try_from(data_bytes).map_err(|_| "synthetic WAV data size exceeds u32".to_owned())?;

    let mut f = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    f.write_all(b"RIFF")
        .and_then(|()| f.write_all(&riff_size.to_le_bytes()))
        .and_then(|()| f.write_all(b"WAVEfmt "))
        .and_then(|()| f.write_all(&16_u32.to_le_bytes()))
        .and_then(|()| f.write_all(&1_u16.to_le_bytes()))
        .and_then(|()| f.write_all(&2_u16.to_le_bytes()))
        .and_then(|()| f.write_all(&sample_rate.to_le_bytes()))
        .and_then(|()| f.write_all(&(sample_rate * 4).to_le_bytes()))
        .and_then(|()| f.write_all(&4_u16.to_le_bytes()))
        .and_then(|()| f.write_all(&16_u16.to_le_bytes()))
        .and_then(|()| f.write_all(b"data"))
        .and_then(|()| f.write_all(&data_u32.to_le_bytes()))
        .map_err(|e| format!("write WAV header: {e}"))?;

    for i in 0..frames {
        let s = ((TAU * 440.0 * (i as f32 / sample_rate as f32)).sin() * 0.35 * f32::from(i16::MAX))
            as i16;
        let bytes = s.to_le_bytes();
        f.write_all(&bytes)
            .and_then(|()| f.write_all(&bytes))
            .map_err(|e| format!("write WAV samples: {e}"))?;
    }
    Ok(())
}

fn run_bench_command(track_count: usize) -> Result<String, String> {
    let temp = tempfile::tempdir().map_err(|e| format!("tempdir failed: {e}"))?;
    let music_dir = temp.path().join("music");
    let cache_dir = temp.path().join("artwork");
    let db_path = temp.path().join("bench.db");
    fs::create_dir_all(&music_dir).map_err(|e| format!("mkdir failed: {e}"))?;

    let tags = ["horizon", "nebula", "aurora", "pulse", "velvet"];
    for idx in 0..track_count {
        let album_dir = music_dir.join(format!("album_{}", idx % 10));
        if idx < 10 {
            fs::create_dir_all(&album_dir).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        let word = tags.get(idx % tags.len()).copied().unwrap_or("horizon");
        let wav_path = album_dir.join(format!("track_{idx:04}_{word}.wav"));
        write_synthetic_wav(&wav_path, 44_100, 40)?;
    }

    let mut db = LibraryDb::open(&db_path).map_err(|e| format!("open bench db failed: {e}"))?;
    db.migrate().map_err(|e| format!("migrate failed: {e}"))?;
    db.add_library_root(&music_dir)
        .map_err(|e| format!("add root failed: {e}"))?;

    // 1. Cold scan + SQLite WAL/FTS5 indexing.
    let cold_started = Instant::now();
    let cold =
        scan_library(&mut db, &cache_dir, None).map_err(|e| format!("cold scan failed: {e}"))?;
    let cold_secs = cold_started.elapsed().as_secs_f64().max(1e-6);
    if usize::try_from(cold.added).unwrap_or(0) != track_count {
        return Err(format!(
            "cold scan expected {track_count} added tracks, got {}",
            cold.added
        ));
    }
    let cold_throughput = (track_count as f64) / cold_secs;

    // 2. Incremental no-op rescan fast-path verification.
    let noop_started = Instant::now();
    let noop =
        scan_library(&mut db, &cache_dir, None).map_err(|e| format!("noop rescan failed: {e}"))?;
    let noop_ms = noop_started.elapsed().as_secs_f64() * 1_000.0;
    if noop.added != 0
        || noop.updated != 0
        || usize::try_from(noop.unchanged).unwrap_or(0) != track_count
    {
        return Err(format!(
            "unexpected incremental rescan counts: added={}, updated={}, unchanged={}",
            noop.added, noop.updated, noop.unchanged
        ));
    }

    // 3. Parameterized FTS5 search latency p50 / p99.
    let queries = ["track_00", "horizon", "nebula", "aurora", "pulse"];
    let mut query_latencies_ms = Vec::with_capacity(100);
    for idx in 0..100 {
        let q = queries
            .get(idx % queries.len())
            .copied()
            .unwrap_or("horizon");
        let q_started = Instant::now();
        let hits = db
            .search_tracks_fts(q, 50)
            .map_err(|e| format!("fts search failed: {e}"))?;
        std::hint::black_box(hits.len());
        query_latencies_ms.push(q_started.elapsed().as_secs_f64() * 1_000.0);
    }
    query_latencies_ms.sort_by(f64::total_cmp);
    let p50_ms = query_latencies_ms.get(49).copied().unwrap_or(0.0);
    let p99_ms = query_latencies_ms.get(98).copied().unwrap_or(0.0);
    if p99_ms >= 20.0 {
        return Err(format!("FTS5 p99 latency {p99_ms:.3}ms exceeded 20ms gate"));
    }

    // 4. EqFilterBank (all 10 bands active) + PeakLimiter throughput.
    let sample_rate = 48_000_u32;
    let channels = 2_usize;
    let chunk_frames = 48_000_usize; // 1.0s per pass
    let passes = 20_usize; // 20.0s total stereo f32 PCM
    let audio_seconds = passes as f64;
    let mut dsp_buf = Vec::with_capacity(chunk_frames * channels);
    for frame in 0..chunk_frames {
        let t = (frame as f32) / (sample_rate as f32);
        let sample = ((TAU * 440.0 * t).sin() + (TAU * 2_000.0 * t).cos()) * 0.25;
        dsp_buf.push(sample);
        dsp_buf.push(-sample);
    }

    let mut eq = EqFilterBank::new(sample_rate);
    // Use non-zero gain across every single band so all 10 biquads execute on every sample.
    let active_eq = EqSettings {
        enabled: true,
        preamp_db: -2.0,
        bands_db: [3.5, 2.5, 1.5, 0.5, -0.5, 1.0, 1.5, 2.0, 2.5, 3.0],
    };
    let preset_sanity = EqSettings::preset(EqPreset::BassBoost);
    assert!(preset_sanity.enabled);
    eq.update_settings(&active_eq);
    let mut limiter = PeakLimiter::new(sample_rate);

    let dsp_started = Instant::now();
    for _ in 0..passes {
        eq.process_interleaved(&mut dsp_buf, channels);
        limiter.process_interleaved(&mut dsp_buf, channels);
    }
    std::hint::black_box(&dsp_buf);
    let dsp_secs = dsp_started.elapsed().as_secs_f64().max(1e-9);
    let dsp_realtime_factor = audio_seconds / dsp_secs;
    if dsp_realtime_factor <= 10.0 {
        return Err(format!(
            "DSP throughput {dsp_realtime_factor:.1}x failed >10x real-time headroom gate"
        ));
    }

    Ok(format!(
        "bench tracks={track_count}:\n  cold_scan={:.1}ms ({cold_throughput:.1} files/s, added={})\n  noop_rescan={noop_ms:.2}ms (unchanged={})\n  fts5_latency p50={p50_ms:.3}ms p99={p99_ms:.3}ms (<20ms ok)\n  dsp_10band_eq+limiter={:.2}ms for {audio_seconds:.0}s stereo@48kHz ({dsp_realtime_factor:.1}x real-time, >>10x ok)",
        cold_secs * 1_000.0,
        cold.added,
        noop.unchanged,
        dsp_secs * 1_000.0
    ))
}

fn run_providers_command(db_path: Option<&Path>) -> Result<String, String> {
    let mut db = match db_path {
        Some(path) => LibraryDb::open(path).map_err(|e| format!("open db failed: {e}"))?,
        None => LibraryDb::open_in_memory().map_err(|e| format!("open memory db failed: {e}"))?,
    };
    db.migrate().map_err(|e| format!("migration failed: {e}"))?;
    let temp_dir = tempfile::tempdir().map_err(|e| format!("tempdir failed: {e}"))?;
    let cache_dir = temp_dir.path().join("artwork");
    let registry = ProviderRegistry::new(
        Arc::new(Mutex::new(db)),
        Arc::new(MemorySecretStore::new()),
        cache_dir,
    )
    .map_err(|e| format!("provider registry init failed: {e}"))?;
    let statuses = registry
        .list_statuses()
        .map_err(|e| format!("list providers failed: {e}"))?;
    let lines: Vec<String> = statuses
        .into_iter()
        .map(|s| {
            format!(
                "provider={} kind={} enabled={} network={} configured={} url={}",
                s.id,
                s.kind.as_str(),
                s.enabled,
                s.requires_network,
                s.configured,
                s.base_url.as_deref().unwrap_or("-")
            )
        })
        .collect();
    Ok(lines.join("\n"))
}

fn run_scan_command(
    dir: &Path,
    query: Option<&str>,
    db_path: Option<&Path>,
) -> Result<String, String> {
    let temp_cache = tempfile::tempdir().map_err(|e| format!("failed to create tempdir: {e}"))?;
    let (mut db, artwork_dir) = match db_path {
        Some(path) => {
            let db = LibraryDb::open(path).map_err(|e| format!("open db failed: {e}"))?;
            let cache_dir = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map_or_else(|| temp_cache.path().to_path_buf(), |p| p.join("artwork"));
            (db, cache_dir)
        }
        None => {
            let db =
                LibraryDb::open_in_memory().map_err(|e| format!("open memory db failed: {e}"))?;
            (db, temp_cache.path().join("artwork"))
        }
    };

    db.migrate().map_err(|e| format!("migration failed: {e}"))?;
    db.add_library_root(dir)
        .map_err(|e| format!("invalid scan directory: {e}"))?;

    let summary =
        scan_library(&mut db, &artwork_dir, None).map_err(|e| format!("scan failed: {e}"))?;
    let albums = db
        .list_albums(10_000, 0)
        .map_err(|e| format!("list albums failed: {e}"))?;
    let artists = db
        .list_artists(10_000, 0)
        .map_err(|e| format!("list artists failed: {e}"))?;
    let health = db
        .db_health()
        .map_err(|e| format!("db health failed: {e}"))?;

    let mut lines = vec![format!(
        "scan complete: tracks={} albums={} artists={} (added={}, updated={}, unchanged={}, removed={}, errors={}) in {}ms",
        health.track_count,
        albums.len(),
        artists.len(),
        summary.added,
        summary.updated,
        summary.unchanged,
        summary.removed,
        summary.errors,
        summary.duration_ms
    )];

    if let Some(q) = query {
        let hits = db
            .search_tracks_fts(q, 50)
            .map_err(|e| format!("search failed: {e}"))?;
        lines.push(format!("search '{q}': {} match(es)", hits.len()));
        for track in hits {
            lines.push(format!(
                "  - {} | {} — {} ({})",
                track.id, track.artist, track.title, track.album
            ));
        }
    }

    Ok(lines.join("\n"))
}

fn run_play_on_engine(
    engine: &AudioEngine,
    files: &[PathBuf],
    seconds: Option<f64>,
    out: &mut dyn Write,
) -> Result<(), String> {
    let events_rx = engine.subscribe_events();
    let path_refs: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    engine
        .play_local_files(&path_refs, 0)
        .map_err(|err| format!("failed to start playback: {err}"))?;

    let deadline = seconds.map(|secs| Instant::now() + Duration::from_secs_f64(secs));
    let mut saw_playing = false;

    loop {
        if let Some(end_at) = deadline
            && Instant::now() >= end_at
        {
            let _ = engine.stop();
            let _ = writeln!(out, "[cli] playback limit reached; stopped cleanly");
            break;
        }

        let wait_time = match deadline {
            Some(end_at) => end_at
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(50)),
            None => Duration::from_millis(50),
        };

        match events_rx.recv_timeout(wait_time) {
            Ok(event) => {
                if let Some(line) = format_domain_event(&event) {
                    let _ = writeln!(out, "{line}");
                }
                match event {
                    DomainEvent::PlaybackStateChanged {
                        state: PlaybackState::Playing,
                    } => {
                        saw_playing = true;
                    }
                    DomainEvent::PlaybackStateChanged {
                        state: PlaybackState::Stopped,
                    } if saw_playing => {
                        break;
                    }
                    DomainEvent::ErrorOccurred { error } => {
                        return Err(format!(
                            "playback error [{}]: {}",
                            error.code, error.message
                        ));
                    }
                    _ => {}
                }
            }
            Err(err) if err.is_timeout() => {}
            Err(_) => break,
        }
    }

    engine.shutdown();
    Ok(())
}

fn run<I>(args: I) -> Result<String, String>
where
    I: IntoIterator<Item = String>,
{
    match parse_args(args)? {
        CliCommand::Help => Ok(
            "Usage:\n  twilit-cli [status]\n  twilit-cli check-db [--db-path <PATH>]\n  twilit-cli providers [--db-path <PATH>]\n  twilit-cli bench [--tracks <N>]\n  twilit-cli scan <DIR> [--query <TEXT>] [--db-path <PATH>]\n  twilit-cli play <FILE>... [--seconds <N>]"
                .to_owned(),
        ),
        CliCommand::Status => {
            let core_health = HealthStatus::healthy();
            let db_health =
                verify_db(None).map_err(|err| format!("in-memory db check failed: {err}"))?;
            Ok(format!(
                "{}\n{}",
                format_status_line(&core_health),
                format_db_health_line(&db_health)
            ))
        }
        CliCommand::CheckDb { db_path } => {
            let db_health = verify_db(db_path.as_ref())
                .map_err(|err| format!("database check failed: {err}"))?;
            let paths_note = match db_path {
                Some(path) => format!("target={}", path.display()),
                None => match AppPaths::resolve() {
                    Ok(paths) => format!("target=:memory: default_db={}", paths.db_path.display()),
                    Err(_) => "target=:memory:".to_owned(),
                },
            };
            Ok(format!(
                "{} ({paths_note})",
                format_db_health_line(&db_health)
            ))
        }
        CliCommand::Providers { db_path } => run_providers_command(db_path.as_deref()),
        CliCommand::Bench { tracks } => run_bench_command(tracks),
        CliCommand::Scan {
            dir,
            query,
            db_path,
        } => run_scan_command(&dir, query.as_deref(), db_path.as_deref()),
        CliCommand::Play { files, seconds } => {
            let engine = AudioEngine::new_hardware()
                .map_err(|err| format!("failed to initialize audio device: {err}"))?;
            let mut stdout = std::io::stdout();
            run_play_on_engine(&engine, &files, seconds, &mut stdout)?;
            Ok(String::new())
        }
    }
}

fn main() -> ExitCode {
    let _ = twilit_core::init_tracing(Some("warn"));
    match run(std::env::args().skip(1)) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CliCommand, parse_args, run, run_bench_command, run_play_on_engine, run_scan_command,
        verify_db,
    };
    use std::path::PathBuf;
    use twilit_audio::{AudioEngine, NullOutputMode, OutputSpec};

    fn write_test_wav(path: &std::path::Path, sample_rate: u32, duration_ms: u64) {
        super::write_synthetic_wav(path, sample_rate, duration_ms).expect("write test wav");
    }

    #[test]
    fn parses_status_check_db_scan_and_play_commands() {
        assert_eq!(parse_args([]).expect("empty args"), CliCommand::Status);
        assert_eq!(
            parse_args(["check-db".to_owned()]).expect("check-db"),
            CliCommand::CheckDb { db_path: None }
        );
        assert_eq!(
            parse_args([
                "scan".to_owned(),
                "/music".to_owned(),
                "--query".to_owned(),
                "horizon".to_owned(),
                "--db-path".to_owned(),
                "/tmp/lib.db".to_owned(),
            ])
            .expect("scan args"),
            CliCommand::Scan {
                dir: PathBuf::from("/music"),
                query: Some("horizon".to_owned()),
                db_path: Some(PathBuf::from("/tmp/lib.db")),
            }
        );
        assert_eq!(
            parse_args([
                "play".to_owned(),
                "a.wav".to_owned(),
                "b.wav".to_owned(),
                "--seconds".to_owned(),
                "1.5".to_owned(),
            ])
            .expect("play args"),
            CliCommand::Play {
                files: vec![PathBuf::from("a.wav"), PathBuf::from("b.wav")],
                seconds: Some(1.5),
            }
        );
        assert_eq!(
            parse_args(["providers".to_owned()]).expect("providers"),
            CliCommand::Providers { db_path: None }
        );
        assert_eq!(
            parse_args(["bench".to_owned()]).expect("bench default"),
            CliCommand::Bench { tracks: 500 }
        );
        assert_eq!(
            parse_args(["bench".to_owned(), "--tracks".to_owned(), "25".to_owned()])
                .expect("bench custom"),
            CliCommand::Bench { tracks: 25 }
        );
        assert!(parse_args(["bench".to_owned(), "--tracks".to_owned(), "0".to_owned()]).is_err());
        assert!(parse_args(["scan".to_owned()]).is_err());
        assert!(parse_args(["play".to_owned()]).is_err());
        assert!(parse_args(["unknown".to_owned()]).is_err());
    }

    #[test]
    fn default_status_runs_core_and_memory_migration_checks() {
        let output = run([]).expect("default run succeeds");
        assert!(output.contains("twilit-music core"));
        assert!(output.contains("status: ok"));
        assert!(output.contains("sqlite ok=true schema_v4"));

        let providers_out = run(["providers".to_owned()]).expect("providers command succeeds");
        assert!(providers_out.contains("provider=local kind=local enabled=true network=false"));
        assert!(providers_out.contains("provider=audius kind=audius enabled=false network=true"));
        assert!(
            providers_out.contains("provider=subsonic kind=subsonic enabled=false network=true")
        );
    }

    #[test]
    fn check_db_verifies_file_backed_wal_database() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_file = temp.path().join("cli_test.db");
        let health = verify_db(Some(&db_file)).expect("file-backed db check");
        assert!(health.ok);
        assert_eq!(health.schema_version, 4);
        assert_eq!(health.journal_mode.to_lowercase(), "wal");
        assert!(health.foreign_keys_enabled);
    }

    #[test]
    fn cli_scan_indexes_temp_directory_and_executes_fts_query() {
        let temp = tempfile::tempdir().expect("tempdir");
        let wav = temp.path().join("nebula_theme.wav");
        write_test_wav(&wav, 44_100, 100);

        let output = run_scan_command(temp.path(), Some("nebula"), None).expect("scan command");
        assert!(output.contains("tracks=1 albums=1 artists=1 (added=1"));
        assert!(output.contains("search 'nebula': 1 match(es)"));
        assert!(output.contains("nebula_theme"));
    }

    #[test]
    fn cli_play_transitions_gaplessly_through_null_output() {
        let temp = tempfile::tempdir().expect("tempdir");
        let w1 = temp.path().join("one.wav");
        let w2 = temp.path().join("two.wav");
        write_test_wav(&w1, 44_100, 120);
        write_test_wav(&w2, 48_000, 120);

        let (engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");

        let mut buf = Vec::new();
        run_play_on_engine(&engine, &[w1, w2], Some(3.0), &mut buf)
            .expect("play completes cleanly");
        let output = String::from_utf8(buf).expect("utf8 output");
        assert!(output.contains("TrackChanged(id=local:0:"));
        assert!(output.contains("TrackChanged(id=local:1:"));
        assert!(output.contains("PlaybackStateChanged(Stopped)"));
    }

    #[test]
    fn cli_bench_suite_meets_fts5_and_dsp_targets() {
        let report = run_bench_command(30).expect("bench 30 tracks succeeds");
        assert!(report.contains("bench tracks=30:"));
        assert!(report.contains("added=30"));
        assert!(report.contains("unchanged=30"));
        assert!(report.contains("<20ms ok"));
        assert!(report.contains(">>10x ok"));
    }
}
