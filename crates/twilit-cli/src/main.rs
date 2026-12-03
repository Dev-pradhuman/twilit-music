//! Headless verification CLI for `twilit-music`.

use std::path::PathBuf;
use std::process::ExitCode;
use twilit_core::{AppPaths, HealthStatus};
use twilit_library::{DbHealth, LibraryDb, LibraryError};

#[derive(Debug, PartialEq, Eq)]
enum CliCommand {
    Help,
    Status,
    CheckDb { db_path: Option<PathBuf> },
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
            let mut db_path: Option<PathBuf> = None;
            while let Some(arg) = iter.next() {
                if arg == "--db-path" {
                    let Some(val) = iter.next() else {
                        return Err("--db-path requires a file path argument".to_owned());
                    };
                    db_path = Some(PathBuf::from(val));
                } else if arg == "-h" || arg == "--help" {
                    return Ok(CliCommand::Help);
                } else {
                    return Err(format!("unexpected argument for 'check-db': {arg}"));
                }
            }
            Ok(CliCommand::CheckDb { db_path })
        }
        other => Err(format!("unknown command '{other}' (run with --help)")),
    }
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

fn verify_db(db_path: Option<&PathBuf>) -> Result<DbHealth, LibraryError> {
    let mut db = match db_path {
        Some(path) => LibraryDb::open(path)?,
        None => LibraryDb::open_in_memory()?,
    };
    let _version = db.migrate()?;
    db.db_health()
}

fn run<I>(args: I) -> Result<String, String>
where
    I: IntoIterator<Item = String>,
{
    match parse_args(args)? {
        CliCommand::Help => {
            Ok("Usage: twilit-cli [status | check-db [--db-path <PATH>]]".to_owned())
        }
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
    }
}

fn main() -> ExitCode {
    let _ = twilit_core::init_tracing(Some("warn"));
    match run(std::env::args().skip(1)) {
        Ok(output) => {
            println!("{output}");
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
    use super::{CliCommand, parse_args, run, verify_db};
    use std::path::PathBuf;

    #[test]
    fn parses_default_status_and_check_db_commands() {
        assert_eq!(parse_args([]).expect("empty args"), CliCommand::Status);
        assert_eq!(
            parse_args(["check-db".to_owned()]).expect("check-db"),
            CliCommand::CheckDb { db_path: None }
        );
        assert_eq!(
            parse_args([
                "check-db".to_owned(),
                "--db-path".to_owned(),
                "/tmp/lib.db".to_owned()
            ])
            .expect("check-db with path"),
            CliCommand::CheckDb {
                db_path: Some(PathBuf::from("/tmp/lib.db"))
            }
        );
        assert!(parse_args(["check-db".to_owned(), "--db-path".to_owned()]).is_err());
        assert!(parse_args(["unknown".to_owned()]).is_err());
    }

    #[test]
    fn default_status_runs_core_and_memory_migration_checks() {
        let output = run([]).expect("default run succeeds");
        assert!(output.contains("twilit-music core"));
        assert!(output.contains("status: ok"));
        assert!(output.contains("sqlite ok=true schema_v1"));
    }

    #[test]
    fn check_db_verifies_file_backed_wal_database() {
        let temp = tempfile::tempdir().expect("tempdir");
        let db_file = temp.path().join("cli_test.db");
        let health = verify_db(Some(&db_file)).expect("file-backed db check");
        assert!(health.ok);
        assert_eq!(health.schema_version, 1);
        assert_eq!(health.journal_mode.to_lowercase(), "wal");
        assert!(health.foreign_keys_enabled);
    }
}
