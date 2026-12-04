//! Unified multi-provider registry, SQLite non-secret config persistence, and lazy `StreamResolver`.

use crate::LocalProvider;
use crate::artwork_proxy::ArtworkProxy;
use crate::audius::{AudiusProvider, DEFAULT_AUDIUS_BASE_URL};
use crate::secrets::SecretStore;
use crate::subsonic::SubsonicProvider;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use twilit_core::{
    CanonicalTrack, CoreError, MusicProvider, ProviderId, ProviderKind, ProviderStatus, QueueItem,
    StreamResolver, StreamSource, SubsonicConfigInput, redact_sensitive_url,
};
use twilit_library::{LibraryDb, LibraryError, ProviderConfigRecord};

/// Coordinates local and opt-in online providers without making outbound calls until enabled.
#[derive(Debug)]
pub struct ProviderRegistry {
    local: LocalProvider,
    audius: RwLock<AudiusProvider>,
    subsonic: RwLock<SubsonicProvider>,
    db: Arc<Mutex<LibraryDb>>,
    health_cache: Mutex<HashMap<String, (bool, Option<String>)>>,
}

impl ProviderRegistry {
    /// Initializes providers from persisted non-secret SQLite settings (zero HTTP/keyring calls).
    pub fn new(
        db: Arc<Mutex<LibraryDb>>,
        secrets: Arc<dyn SecretStore>,
        artwork_cache_dir: PathBuf,
    ) -> Result<Self, CoreError> {
        let artwork = Arc::new(ArtworkProxy::new(artwork_cache_dir));
        let configs = {
            let guard = db
                .lock()
                .map_err(|_| CoreError::Storage("library database lock poisoned".to_owned()))?;
            guard.list_provider_configs().map_err(map_lib_err)?
        };

        let mut audius_enabled = false;
        let mut audius_url = None;
        let mut sub_enabled = false;
        let mut sub_url = None;
        let mut sub_user = None;

        for cfg in configs {
            match cfg.kind {
                ProviderKind::Audius => {
                    audius_enabled = cfg.enabled;
                    audius_url = cfg.base_url;
                }
                ProviderKind::Subsonic => {
                    sub_enabled = cfg.enabled;
                    sub_url = cfg.base_url;
                    sub_user = cfg.username;
                }
                ProviderKind::Local => {}
            }
        }

        Ok(Self {
            local: LocalProvider::new(Arc::clone(&db)),
            audius: RwLock::new(AudiusProvider::new(
                audius_enabled,
                audius_url,
                Arc::clone(&artwork),
            )),
            subsonic: RwLock::new(SubsonicProvider::new(
                sub_enabled,
                sub_url,
                sub_user,
                secrets,
                artwork,
            )),
            db,
            health_cache: Mutex::new(HashMap::new()),
        })
    }

    /// Accesses local provider queue-resolution helpers cleanly.
    #[must_use]
    pub const fn local(&self) -> &LocalProvider {
        &self.local
    }

    /// Lists non-secret status metadata across all compiled providers.
    pub fn list_statuses(&self) -> Result<Vec<ProviderStatus>, CoreError> {
        let health = self
            .health_cache
            .lock()
            .map_err(|_| CoreError::Storage("provider health cache lock poisoned".to_owned()))?;

        let local_status = ProviderStatus {
            id: self.local.id().clone(),
            kind: ProviderKind::Local,
            display_name: self.local.display_name().to_owned(),
            enabled: true,
            requires_network: false,
            configured: true,
            base_url: None,
            username: None,
            connected: true,
            last_error: None,
            capabilities: self.local.capabilities(),
        };

        let audius = self
            .audius
            .read()
            .map_err(|_| CoreError::Storage("audius provider lock poisoned".to_owned()))?;
        let (aud_conn, aud_err) = health.get("audius").cloned().unwrap_or((false, None));
        let audius_status = ProviderStatus {
            id: audius.id().clone(),
            kind: ProviderKind::Audius,
            display_name: audius.display_name().to_owned(),
            enabled: audius.is_enabled(),
            requires_network: true,
            configured: true,
            base_url: Some(audius.base_url().to_owned()),
            username: None,
            connected: audius.is_enabled() && aud_conn,
            last_error: aud_err,
            capabilities: audius.capabilities(),
        };

        let subsonic = self
            .subsonic
            .read()
            .map_err(|_| CoreError::Storage("subsonic provider lock poisoned".to_owned()))?;
        let (sub_conn, sub_err) = health.get("subsonic").cloned().unwrap_or((false, None));
        let subsonic_status = ProviderStatus {
            id: subsonic.id().clone(),
            kind: ProviderKind::Subsonic,
            display_name: subsonic.display_name().to_owned(),
            enabled: subsonic.is_enabled(),
            requires_network: true,
            configured: subsonic.is_configured(),
            base_url: subsonic.server_url().map(ToOwned::to_owned),
            username: subsonic.username().map(ToOwned::to_owned),
            connected: subsonic.is_enabled() && sub_conn,
            last_error: sub_err,
            capabilities: subsonic.capabilities(),
        };

        Ok(vec![local_status, audius_status, subsonic_status])
    }

    /// Enables or disables the opt-in Audius provider and persists setting in SQLite.
    pub fn set_audius_enabled(&self, enabled: bool) -> Result<ProviderStatus, CoreError> {
        let base_url = {
            let mut audius = self
                .audius
                .write()
                .map_err(|_| CoreError::Storage("audius provider lock poisoned".to_owned()))?;
            audius.set_enabled(enabled);
            audius.base_url().to_owned()
        };
        self.save_config(&ProviderConfigRecord {
            provider_id: "audius".to_owned(),
            kind: ProviderKind::Audius,
            enabled,
            base_url: Some(base_url),
            username: None,
            updated_at_unix: 0,
        })?;
        self.record_health("audius", enabled, None)?;
        self.status_for("audius")
    }

    /// Configures Audius base URL & enable state cleanly (used in offline mock HTTP tests).
    pub fn configure_audius(
        &self,
        enabled: bool,
        base_url: &str,
    ) -> Result<ProviderStatus, CoreError> {
        let clean_url = {
            let mut audius = self
                .audius
                .write()
                .map_err(|_| CoreError::Storage("audius provider lock poisoned".to_owned()))?;
            audius.set_base_url(base_url)?;
            audius.set_enabled(enabled);
            audius.base_url().to_owned()
        };
        self.save_config(&ProviderConfigRecord {
            provider_id: "audius".to_owned(),
            kind: ProviderKind::Audius,
            enabled,
            base_url: Some(clean_url),
            username: None,
            updated_at_unix: 0,
        })?;
        self.status_for("audius")
    }

    /// Configures OpenSubsonic / Navidrome server URL + username in SQLite and password in OS keyring.
    pub fn configure_subsonic(
        &self,
        input: &SubsonicConfigInput,
    ) -> Result<ProviderStatus, CoreError> {
        let normalized_url = {
            let mut subsonic = self
                .subsonic
                .write()
                .map_err(|_| CoreError::Storage("subsonic provider lock poisoned".to_owned()))?;
            subsonic.configure(&input.server_url, &input.username, &input.password)?
        };
        self.save_config(&ProviderConfigRecord {
            provider_id: "subsonic".to_owned(),
            kind: ProviderKind::Subsonic,
            enabled: true,
            base_url: Some(normalized_url),
            username: Some(input.username.trim().to_owned()),
            updated_at_unix: 0,
        })?;
        self.record_health("subsonic", false, None)?;
        self.status_for("subsonic")
    }

    /// Disables OpenSubsonic and deletes its secret from the OS keyring.
    pub fn disable_subsonic(&self) -> Result<ProviderStatus, CoreError> {
        let (server_url, username) = {
            let mut subsonic = self
                .subsonic
                .write()
                .map_err(|_| CoreError::Storage("subsonic provider lock poisoned".to_owned()))?;
            subsonic.disable()?;
            (
                subsonic.server_url().map(ToOwned::to_owned),
                subsonic.username().map(ToOwned::to_owned),
            )
        };
        self.save_config(&ProviderConfigRecord {
            provider_id: "subsonic".to_owned(),
            kind: ProviderKind::Subsonic,
            enabled: false,
            base_url: server_url,
            username,
            updated_at_unix: 0,
        })?;
        self.record_health("subsonic", false, None)?;
        self.status_for("subsonic")
    }

    /// Runs an on-demand connectivity & auth probe for `provider_id`.
    pub fn test_connection(&self, provider_id: &ProviderId) -> Result<ProviderStatus, CoreError> {
        match provider_id.as_str() {
            "local" => self.status_for("local"),
            "audius" => {
                let res = {
                    let audius = self.audius.read().map_err(|_| {
                        CoreError::Storage("audius provider lock poisoned".to_owned())
                    })?;
                    if !audius.is_enabled() {
                        Err(CoreError::Provider {
                            provider: "audius".to_owned(),
                            message: "enable Audius before testing".to_owned(),
                        })
                    } else {
                        audius.test_connection()
                    }
                };
                match res {
                    Ok(()) => self.record_health("audius", true, None)?,
                    Err(err) => self.record_health(
                        "audius",
                        false,
                        Some(redact_sensitive_url(&err.to_string())),
                    )?,
                }
                self.status_for("audius")
            }
            "subsonic" => {
                let res = {
                    let subsonic = self.subsonic.read().map_err(|_| {
                        CoreError::Storage("subsonic provider lock poisoned".to_owned())
                    })?;
                    subsonic.ping()
                };
                match res {
                    Ok(()) => self.record_health("subsonic", true, None)?,
                    Err(err) => self.record_health(
                        "subsonic",
                        false,
                        Some(redact_sensitive_url(&err.to_string())),
                    )?,
                }
                self.status_for("subsonic")
            }
            other => Err(CoreError::NotFound(format!("unknown provider '{other}'"))),
        }
    }

    /// Searches tracks on `provider_id`.
    pub fn search_tracks(
        &self,
        provider_id: &ProviderId,
        query: &str,
        limit: usize,
    ) -> Result<Vec<CanonicalTrack>, CoreError> {
        match provider_id.as_str() {
            "local" => self.local.search_tracks(query, limit),
            "audius" => self
                .audius
                .read()
                .map_err(|_| CoreError::Storage("audius provider lock poisoned".to_owned()))?
                .search_tracks(query, limit),
            "subsonic" => self
                .subsonic
                .read()
                .map_err(|_| CoreError::Storage("subsonic provider lock poisoned".to_owned()))?
                .search_tracks(query, limit),
            other => Err(CoreError::NotFound(format!("unknown provider '{other}'"))),
        }
    }

    /// Browses featured or recent tracks exposed by `provider_id`.
    pub fn browse_tracks(
        &self,
        provider_id: &ProviderId,
        limit: usize,
    ) -> Result<Vec<CanonicalTrack>, CoreError> {
        match provider_id.as_str() {
            "local" => {
                let guard = self
                    .db
                    .lock()
                    .map_err(|_| CoreError::Storage("library database lock poisoned".to_owned()))?;
                guard
                    .list_tracks(
                        u32::try_from(limit).unwrap_or(u32::MAX),
                        0,
                        twilit_library::TrackSort::RecentlyAddedDesc,
                    )
                    .map_err(map_lib_err)
            }
            "audius" => self
                .audius
                .read()
                .map_err(|_| CoreError::Storage("audius provider lock poisoned".to_owned()))?
                .browse_tracks(limit),
            "subsonic" => self
                .subsonic
                .read()
                .map_err(|_| CoreError::Storage("subsonic provider lock poisoned".to_owned()))?
                .browse_tracks(limit),
            other => Err(CoreError::NotFound(format!("unknown provider '{other}'"))),
        }
    }

    /// Builds `QueueItem`s directly from canonical online tracks without hitting provider HTTP APIs again.
    pub fn queue_items_from_tracks(
        &self,
        tracks: &[CanonicalTrack],
    ) -> Result<Vec<QueueItem>, CoreError> {
        let mut items = Vec::with_capacity(tracks.len());
        for (idx, track) in tracks.iter().enumerate() {
            if track.provider_id.as_str() == "local" {
                let resolved = self
                    .local
                    .resolve_queue_items(std::slice::from_ref(&track.id))?;
                items.extend(resolved);
            } else {
                // Validate that target online provider is currently enabled before queueing.
                self.ensure_provider_enabled(&track.provider_id)?;
                items.push(QueueItem::from_track(
                    format!("{}:{idx}:{}", track.provider_id.as_str(), track.id.as_str()),
                    track.clone(),
                    true,
                ));
            }
        }
        Ok(items)
    }

    fn ensure_provider_enabled(&self, provider_id: &ProviderId) -> Result<(), CoreError> {
        match provider_id.as_str() {
            "local" => Ok(()),
            "audius" => {
                let audius = self
                    .audius
                    .read()
                    .map_err(|_| CoreError::Storage("audius provider lock poisoned".to_owned()))?;
                if audius.is_enabled() {
                    Ok(())
                } else {
                    Err(CoreError::Provider {
                        provider: "audius".to_owned(),
                        message: "Audius provider is disabled".to_owned(),
                    })
                }
            }
            "subsonic" => {
                let subsonic = self.subsonic.read().map_err(|_| {
                    CoreError::Storage("subsonic provider lock poisoned".to_owned())
                })?;
                if subsonic.is_enabled() {
                    Ok(())
                } else {
                    Err(CoreError::Provider {
                        provider: "subsonic".to_owned(),
                        message: "OpenSubsonic provider is disabled".to_owned(),
                    })
                }
            }
            other => Err(CoreError::NotFound(format!("unknown provider '{other}'"))),
        }
    }

    fn save_config(&self, record: &ProviderConfigRecord) -> Result<(), CoreError> {
        let mut guard = self
            .db
            .lock()
            .map_err(|_| CoreError::Storage("library database lock poisoned".to_owned()))?;
        guard.upsert_provider_config(record).map_err(map_lib_err)?;
        Ok(())
    }

    fn record_health(
        &self,
        provider_id: &str,
        connected: bool,
        last_error: Option<String>,
    ) -> Result<(), CoreError> {
        let mut guard = self
            .health_cache
            .lock()
            .map_err(|_| CoreError::Storage("provider health cache lock poisoned".to_owned()))?;
        guard.insert(provider_id.to_owned(), (connected, last_error));
        Ok(())
    }

    fn status_for(&self, id: &str) -> Result<ProviderStatus, CoreError> {
        self.list_statuses()?
            .into_iter()
            .find(|s| s.id.as_str() == id)
            .ok_or_else(|| CoreError::NotFound(format!("provider '{id}'")))
    }

    /// Default Audius REST API URL used when not overridden.
    #[must_use]
    pub const fn default_audius_url() -> &'static str {
        DEFAULT_AUDIUS_BASE_URL
    }
}

impl StreamResolver for ProviderRegistry {
    fn resolve_stream(
        &self,
        provider_id: &ProviderId,
        external_id: &str,
    ) -> Result<StreamSource, CoreError> {
        match provider_id.as_str() {
            "local" => self.local.resolve_stream(external_id),
            "audius" => self
                .audius
                .read()
                .map_err(|_| CoreError::Storage("audius provider lock poisoned".to_owned()))?
                .resolve_stream(external_id),
            "subsonic" => self
                .subsonic
                .read()
                .map_err(|_| CoreError::Storage("subsonic provider lock poisoned".to_owned()))?
                .resolve_stream(external_id),
            other => Err(CoreError::NotFound(format!("unknown provider '{other}'"))),
        }
    }
}

fn map_lib_err(err: LibraryError) -> CoreError {
    match err {
        LibraryError::Core(core_err) => core_err,
        LibraryError::NotFound(msg) => CoreError::NotFound(msg),
        LibraryError::InvalidInput(msg) => CoreError::InvalidInput(msg),
        LibraryError::Io(io_err) => CoreError::Io(io_err),
        other => CoreError::Storage(other.to_string()),
    }
}
