//! Debounced live filesystem watcher (`notify` + `notify-debouncer-mini`) for enabled library roots.

use crate::LibraryError;
use crate::db::LibraryDb;
use crate::metadata::is_supported_audio_extension;
use crate::scanner::{scan_library, scan_roots, scan_single_file};
use crossbeam_channel::{Receiver, Sender};
use notify_debouncer_mini::notify::RecursiveMode;
use notify_debouncer_mini::{DebounceEventResult, DebouncedEventBatch, new_debouncer};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use twilit_core::DomainEvent;

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(400);

enum WatcherCommand {
    Events(DebounceEventResult),
    SyncRoots(Vec<PathBuf>),
    Shutdown,
}

/// Background debounced filesystem watcher updating SQLite incrementally on local media edits.
pub struct LibraryWatcher {
    cmd_tx: Sender<WatcherCommand>,
    worker: Option<JoinHandle<()>>,
}

impl LibraryWatcher {
    /// Starts watching `initial_roots` in a background thread using an independent WAL DB connection.
    pub fn start(
        db_path: PathBuf,
        artwork_cache_dir: PathBuf,
        initial_roots: Vec<PathBuf>,
        event_tx: Option<Sender<DomainEvent>>,
    ) -> Result<Self, LibraryError> {
        let (cmd_tx, cmd_rx) = crossbeam_channel::bounded::<WatcherCommand>(256);
        let events_tx = cmd_tx.clone();

        let debouncer = new_debouncer(DEBOUNCE_WINDOW, move |res: DebounceEventResult| {
            let _ = events_tx.try_send(WatcherCommand::Events(res));
        })
        .map_err(|err| LibraryError::Watcher(format!("failed to create debouncer: {err}")))?;

        let worker = thread::Builder::new()
            .name("twilit-library-watcher".to_owned())
            .spawn(move || {
                run_watcher_loop(
                    debouncer,
                    cmd_rx,
                    db_path,
                    artwork_cache_dir,
                    initial_roots,
                    event_tx,
                );
            })?;

        Ok(Self {
            cmd_tx,
            worker: Some(worker),
        })
    }

    /// Synchronizes watched directory roots when user adds or removes library folders.
    pub fn sync_roots(&self, roots: Vec<PathBuf>) -> Result<(), LibraryError> {
        self.cmd_tx
            .send(WatcherCommand::SyncRoots(roots))
            .map_err(|_| LibraryError::Watcher("watcher thread is no longer running".to_owned()))
    }

    /// Stops the filesystem watcher and joins its worker thread cleanly.
    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(WatcherCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LibraryWatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn run_watcher_loop<W>(
    mut debouncer: notify_debouncer_mini::Debouncer<W>,
    cmd_rx: Receiver<WatcherCommand>,
    db_path: PathBuf,
    artwork_cache_dir: PathBuf,
    initial_roots: Vec<PathBuf>,
    event_tx: Option<Sender<DomainEvent>>,
) where
    W: notify_debouncer_mini::notify::Watcher,
{
    let mut db = match LibraryDb::open(&db_path) {
        Ok(mut opened) => {
            if let Err(err) = opened.migrate() {
                tracing::warn!(error = %err, "watcher DB migration check failed");
            }
            opened
        }
        Err(err) => {
            tracing::warn!(error = %err, "watcher failed to open SQLite connection");
            return;
        }
    };

    let mut watched = HashSet::new();
    apply_root_sync(&mut debouncer, &mut watched, initial_roots);

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            WatcherCommand::Shutdown => break,
            WatcherCommand::SyncRoots(roots) => {
                apply_root_sync(&mut debouncer, &mut watched, roots);
            }
            WatcherCommand::Events(res) => match res {
                Ok(DebouncedEventBatch::Events(events)) => {
                    handle_debounced_events(
                        &mut db,
                        &artwork_cache_dir,
                        &watched,
                        &events,
                        event_tx.as_ref(),
                    );
                }
                Ok(DebouncedEventBatch::Rescan) => {
                    if let Err(err) = scan_library(&mut db, &artwork_cache_dir, event_tx.as_ref()) {
                        tracing::warn!(error = %err, "watcher fallback rescan failed");
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(error = ?err, "filesystem watcher reported error");
                }
            },
        }
    }
}

fn apply_root_sync<W>(
    debouncer: &mut notify_debouncer_mini::Debouncer<W>,
    watched: &mut HashSet<PathBuf>,
    desired: Vec<PathBuf>,
) where
    W: notify_debouncer_mini::notify::Watcher,
{
    let desired_set: HashSet<PathBuf> = desired
        .into_iter()
        .filter(|p| p.exists() && p.is_dir())
        .map(|p| fs::canonicalize(&p).unwrap_or(p))
        .collect();

    let to_remove: Vec<PathBuf> = watched.difference(&desired_set).cloned().collect();
    for old in to_remove {
        let _ = debouncer.watcher().unwatch(&old);
        watched.remove(&old);
    }

    for next in desired_set {
        if watched.contains(&next) {
            continue;
        }
        if let Err(err) = debouncer.watcher().watch(&next, RecursiveMode::Recursive) {
            tracing::warn!(path = %next.display(), error = %err, "failed to watch library root");
        } else {
            watched.insert(next);
        }
    }
}

fn handle_debounced_events(
    db: &mut LibraryDb,
    artwork_cache_dir: &Path,
    watched_roots: &HashSet<PathBuf>,
    events: &[notify_debouncer_mini::DebouncedEvent],
    event_tx: Option<&Sender<DomainEvent>>,
) {
    let mut unique_paths = HashSet::new();
    let mut added: u32 = 0;
    let mut updated: u32 = 0;
    let mut removed: u32 = 0;

    for ev in events {
        if !unique_paths.insert(ev.path.clone()) {
            continue;
        }

        let path = &ev.path;
        if path.is_file() {
            if is_supported_audio_extension(path) {
                match scan_single_file(db, path, artwork_cache_dir) {
                    Ok((a, u)) => {
                        added = added.saturating_add(a);
                        updated = updated.saturating_add(u);
                    }
                    Err(err) => {
                        tracing::debug!(path = %path.display(), error = %err, "watcher scan failed");
                    }
                }
            }
        } else if path.is_dir() {
            // Index audio inside newly moved or pasted directories without waiting for manual rescan.
            match scan_roots(
                db,
                std::slice::from_ref(path),
                artwork_cache_dir,
                false,
                None,
            ) {
                Ok(summary) => {
                    added = added.saturating_add(summary.added);
                    updated = updated.saturating_add(summary.updated);
                }
                Err(err) => {
                    tracing::debug!(path = %path.display(), error = %err, "watcher dir scan failed");
                }
            }
        } else if !path.exists() {
            // Handle deleted or moved-away file or directory cleanly.
            let raw_str = path.to_string_lossy().into_owned();
            if let Ok(true) = db.delete_track_by_path(&raw_str) {
                removed = removed.saturating_add(1);
                continue;
            }
            if let Ok(existing) = db.list_track_fingerprints() {
                let mut delete_ids = Vec::new();
                for (db_path, fp) in existing {
                    let candidate = Path::new(&db_path);
                    let under_event_or_root = candidate.starts_with(path)
                        || watched_roots.iter().any(|r| candidate.starts_with(r));
                    if under_event_or_root && !candidate.exists() {
                        delete_ids.push(fp.id);
                    }
                }
                if !delete_ids.is_empty() {
                    let count = u32::try_from(delete_ids.len()).unwrap_or(u32::MAX);
                    if db.apply_scan_batch(&[], &delete_ids).is_ok() {
                        removed = removed.saturating_add(count);
                    }
                }
            }
        }
    }

    if (added > 0 || updated > 0 || removed > 0)
        && let Some(tx) = event_tx
    {
        let _ = tx.try_send(DomainEvent::LibraryUpdated {
            added,
            updated,
            removed,
        });
    }
}
