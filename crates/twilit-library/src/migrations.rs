//! Forward-only embedded SQLite migration runner.

use crate::LibraryError;
use rusqlite::Connection;
use std::time::{SystemTime, UNIX_EPOCH};

struct Migration {
    version: u32,
    name: &'static str,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "0001_initial",
        sql: include_str!("../migrations/0001_initial.sql"),
    },
    Migration {
        version: 2,
        name: "0002_library_scanner_and_likes",
        sql: include_str!("../migrations/0002_library_scanner_and_likes.sql"),
    },
    Migration {
        version: 3,
        name: "0003_provider_configs",
        sql: include_str!("../migrations/0003_provider_configs.sql"),
    },
    Migration {
        version: 4,
        name: "0004_advanced_features",
        sql: include_str!("../migrations/0004_advanced_features.sql"),
    },
    Migration {
        version: 5,
        name: "0005_ux_polish_and_radio",
        sql: include_str!("../migrations/0005_ux_polish_and_radio.sql"),
    },
];

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn ensure_migrations_table(conn: &Connection) -> Result<(), LibraryError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version     INTEGER PRIMARY KEY,
            name        TEXT NOT NULL,
            applied_at  INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

/// Returns the highest applied schema version (`0` if no migrations have run yet).
pub fn current_schema_version(conn: &Connection) -> Result<u32, LibraryError> {
    let table_exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
        [],
        |row| row.get(0),
    )?;
    if table_exists == 0 {
        return Ok(0);
    }

    let version: Option<i64> =
        conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })?;
    match version {
        Some(v) => u32::try_from(v).map_err(|_| LibraryError::Migration {
            version: 0,
            message: format!("invalid negative schema version {v}"),
        }),
        None => Ok(0),
    }
}

/// Applies all pending forward-only migrations idempotently and returns the resulting version.
pub fn run_migrations(conn: &mut Connection) -> Result<u32, LibraryError> {
    ensure_migrations_table(conn)?;
    let mut current = current_schema_version(conn)?;

    for migration in MIGRATIONS {
        if migration.version <= current {
            continue;
        }
        let tx = conn.transaction()?;
        if let Err(err) = tx.execute_batch(migration.sql) {
            return Err(LibraryError::Migration {
                version: migration.version,
                message: format!("{} failed: {err}", migration.name),
            });
        }
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![
                i64::from(migration.version),
                migration.name,
                unix_now_secs()
            ],
        )?;
        tx.commit()?;
        current = migration.version;
    }

    Ok(current)
}
