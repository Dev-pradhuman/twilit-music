//! Headless verification CLI for `twilit-music`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use twilit_audio::AudioEngine;
use twilit_core::{AppPaths, DomainEvent, HealthStatus, PlaybackState};
use twilit_library::{DbHealth, LibraryDb, LibraryError, scan_library};
use twilit_providers::{MemorySecretStore, ProviderRegistry};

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
        "play" => parse_play(iter),
        "scan" => parse_scan(iter),
        other => Err(format!("unknown command '{other}' (run with --help)")),
    }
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
        DomainEvent::QueueUpdated { .. }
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

fn run_providers_command(db_path: Option<&Path>) -> Result<String, String> {
    let mut db = match db_path {
        Some(path) => LibraryDb::open(path).map_err(|e| format!("open db failed: {e}"))?,
        None => LibraryDb::open_in_memory().map_err(|e| format!("open memory db failed: {e}"))?,
    };
    db.migrate().map_err(|e| format!("migration failed: {e}"))?;
    let cache_dir = tempfile::tempdir()
        .map_err(|e| format!("tempdir failed: {e}"))?
        .keep()
        .join("artwork");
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
    engine: &mut AudioEngine,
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
            "Usage:\n  twilit-cli [status]\n  twilit-cli check-db [--db-path <PATH>]\n  twilit-cli providers [--db-path <PATH>]\n  twilit-cli scan <DIR> [--query <TEXT>] [--db-path <PATH>]\n  twilit-cli play <FILE>... [--seconds <N>]"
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
        CliCommand::Scan {
            dir,
            query,
            db_path,
        } => run_scan_command(&dir, query.as_deref(), db_path.as_deref()),
        CliCommand::Play { files, seconds } => {
            let mut engine = AudioEngine::new_hardware()
                .map_err(|err| format!("failed to initialize audio device: {err}"))?;
            let mut stdout = std::io::stdout();
            run_play_on_engine(&mut engine, &files, seconds, &mut stdout)?;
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
    use super::{CliCommand, parse_args, run, run_play_on_engine, run_scan_command, verify_db};
    use std::f32::consts::TAU;
    use std::fs::File;
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use twilit_audio::{AudioEngine, NullOutputMode, OutputSpec};

    fn write_test_wav(path: &Path, sample_rate: u32, duration_ms: u64) {
        let frames = ((u64::from(sample_rate) * duration_ms) / 1_000) as usize;
        let data_bytes = frames * 4;
        let mut f = File::create(path).expect("create test wav");
        f.write_all(b"RIFF").expect("riff");
        f.write_all(&(36_u32 + data_bytes as u32).to_le_bytes())
            .expect("size");
        f.write_all(b"WAVEfmt ").expect("fmt");
        f.write_all(&16_u32.to_le_bytes()).expect("chunk");
        f.write_all(&1_u16.to_le_bytes()).expect("pcm");
        f.write_all(&2_u16.to_le_bytes()).expect("ch");
        f.write_all(&sample_rate.to_le_bytes()).expect("rate");
        f.write_all(&(sample_rate * 4).to_le_bytes()).expect("byte");
        f.write_all(&4_u16.to_le_bytes()).expect("align");
        f.write_all(&16_u16.to_le_bytes()).expect("bits");
        f.write_all(b"data").expect("data");
        f.write_all(&(data_bytes as u32).to_le_bytes())
            .expect("len");
        for i in 0..frames {
            let s = ((TAU * 440.0 * (i as f32 / sample_rate as f32)).sin()
                * 0.4
                * f32::from(i16::MAX)) as i16;
            f.write_all(&s.to_le_bytes()).expect("l");
            f.write_all(&s.to_le_bytes()).expect("r");
        }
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

        let (mut engine, _tap) = AudioEngine::new_null(
            OutputSpec {
                sample_rate_hz: 48_000,
                channels: 2,
            },
            NullOutputMode::FastTap,
        )
        .expect("null engine");

        let mut buf = Vec::new();
        run_play_on_engine(&mut engine, &[w1, w2], Some(3.0), &mut buf)
            .expect("play completes cleanly");
        let output = String::from_utf8(buf).expect("utf8 output");
        assert!(output.contains("TrackChanged(id=local:0:"));
        assert!(output.contains("TrackChanged(id=local:1:"));
        assert!(output.contains("PlaybackStateChanged(Stopped)"));
    }
}
