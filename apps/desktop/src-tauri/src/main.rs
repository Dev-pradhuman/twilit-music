//! Tauri v2 desktop host for `twilit-music`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;
use std::sync::Mutex;
use tauri::State;
use twilit_core::{AppError, AppPaths, HealthStatus};
use twilit_library::{DbHealth, LibraryDb};

/// Managed Rust state shared across Tauri IPC commands.
pub struct AppState {
    paths: AppPaths,
    db: Mutex<LibraryDb>,
}

impl AppState {
    /// Initializes directories, opens SQLite WAL storage, and applies pending migrations.
    pub fn from_paths(paths: AppPaths) -> Result<Self, AppError> {
        paths.ensure_dirs()?;
        let mut db = LibraryDb::open(&paths.db_path)?;
        let schema_version = db.migrate()?;
        tracing::info!(
            schema_version,
            db_path = %paths.db_path.display(),
            "twilit-desktop library database initialized"
        );
        Ok(Self {
            paths,
            db: Mutex::new(db),
        })
    }

    fn db_health(&self) -> Result<DbHealth, AppError> {
        let guard = self
            .db
            .lock()
            .map_err(|_| AppError::internal("library database lock poisoned"))?;
        guard.db_health().map_err(AppError::from)
    }

    fn paths(&self) -> &AppPaths {
        &self.paths
    }
}

/// Returns baseline core health metadata to the thin desktop UI over Tauri IPC.
#[tauri::command]
fn health_check() -> Result<HealthStatus, AppError> {
    Ok(HealthStatus::healthy())
}

/// Queries SQLite WAL, foreign key, schema migration, and entity count health.
#[tauri::command]
fn db_health_check(state: State<'_, AppState>) -> Result<DbHealth, AppError> {
    state.db_health()
}

/// Returns resolved OS-native application paths.
#[tauri::command]
fn get_app_paths(state: State<'_, AppState>) -> Result<AppPaths, AppError> {
    Ok(state.paths().clone())
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let _ = twilit_core::init_tracing(Some("info"));
    let paths = AppPaths::resolve()?;
    let state = AppState::from_paths(paths)
        .map_err(|err| std::io::Error::other(format!("{}: {}", err.code, err.message)))?;

    let app = tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            health_check,
            db_health_check,
            get_app_paths
        ])
        .build(tauri::generate_context!())?;
    app.run(|_, _| {});
    Ok(())
}

fn main() -> ExitCode {
    if let Err(err) = run() {
        eprintln!("failed to initialize twilit-desktop: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{AppState, health_check};
    use twilit_core::AppPaths;

    #[test]
    fn health_check_command_reports_ok() {
        let status = health_check().expect("health_check returns ok");
        assert_eq!(status.app, "twilit-music");
        assert_eq!(status.status, "ok");
    }

    #[test]
    fn app_state_initializes_sqlite_migrations_and_reports_health() {
        let temp = tempfile::tempdir().expect("create tempdir");
        let paths = AppPaths::from_base_dir(temp.path());
        let state = AppState::from_paths(paths.clone()).expect("init AppState");

        assert_eq!(state.paths(), &paths);
        let db_health = state.db_health().expect("query db health");
        assert!(db_health.ok);
        assert_eq!(db_health.schema_version, 1);
        assert_eq!(db_health.journal_mode.to_lowercase(), "wal");
        assert!(db_health.foreign_keys_enabled);
    }
}
