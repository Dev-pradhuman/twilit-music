//! Credential storage boundary backed by OS keyring with an isolated in-memory test implementation.

use keyring::{Entry, Error as KeyringError};
use std::collections::HashMap;
use std::sync::Mutex;
use twilit_core::CoreError;

/// Abstract OS credential store avoiding plaintext secrets in SQLite, logs, or JSON files.
pub trait SecretStore: Send + Sync + std::fmt::Debug {
    /// Stores or overwrites a secret under `(service, key)`.
    fn set_secret(&self, service: &str, key: &str, secret: &str) -> Result<(), CoreError>;

    /// Retrieves a stored secret if present (`Ok(None)` when missing).
    fn get_secret(&self, service: &str, key: &str) -> Result<Option<String>, CoreError>;

    /// Removes a stored secret cleanly (`Ok(())` when already absent).
    fn delete_secret(&self, service: &str, key: &str) -> Result<(), CoreError>;
}

/// Cross-platform OS keyring adapter (Linux Secret Service, Windows Credential Manager, macOS Keychain).
#[derive(Debug, Default, Clone, Copy)]
pub struct OsKeyringSecretStore;

impl SecretStore for OsKeyringSecretStore {
    fn set_secret(&self, service: &str, key: &str, secret: &str) -> Result<(), CoreError> {
        let entry = Entry::new(service, key)
            .map_err(|err| CoreError::Storage(format!("OS keyring entry init failed: {err}")))?;
        entry
            .set_password(secret)
            .map_err(|err| CoreError::Storage(format!("OS keyring write failed: {err}")))
    }

    fn get_secret(&self, service: &str, key: &str) -> Result<Option<String>, CoreError> {
        let entry = Entry::new(service, key)
            .map_err(|err| CoreError::Storage(format!("OS keyring entry init failed: {err}")))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(err) => Err(CoreError::Storage(format!("OS keyring read failed: {err}"))),
        }
    }

    fn delete_secret(&self, service: &str, key: &str) -> Result<(), CoreError> {
        let entry = Entry::new(service, key)
            .map_err(|err| CoreError::Storage(format!("OS keyring entry init failed: {err}")))?;
        match entry.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(err) => Err(CoreError::Storage(format!(
                "OS keyring delete failed: {err}"
            ))),
        }
    }
}

/// Deterministic thread-safe in-memory secret store for headless tests without D-Bus Secret Service.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<(String, String), String>>,
}

impl std::fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemorySecretStore").finish_non_exhaustive()
    }
}

impl MemorySecretStore {
    /// Creates an empty in-memory credential store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl SecretStore for MemorySecretStore {
    fn set_secret(&self, service: &str, key: &str, secret: &str) -> Result<(), CoreError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| CoreError::Storage("memory secret store lock poisoned".to_owned()))?;
        guard.insert((service.to_owned(), key.to_owned()), secret.to_owned());
        Ok(())
    }

    fn get_secret(&self, service: &str, key: &str) -> Result<Option<String>, CoreError> {
        let guard = self
            .entries
            .lock()
            .map_err(|_| CoreError::Storage("memory secret store lock poisoned".to_owned()))?;
        Ok(guard.get(&(service.to_owned(), key.to_owned())).cloned())
    }

    fn delete_secret(&self, service: &str, key: &str) -> Result<(), CoreError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| CoreError::Storage("memory secret store lock poisoned".to_owned()))?;
        guard.remove(&(service.to_owned(), key.to_owned()));
        Ok(())
    }
}
