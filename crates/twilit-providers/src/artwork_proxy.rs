//! Privacy-preserving remote artwork downloader feeding local BLAKE3 WebP cache.

use reqwest::blocking::Client;
use std::collections::HashMap;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use twilit_core::redact_sensitive_url;
use twilit_library::cache_artwork_thumbnail;

const MAX_ARTWORK_BYTES: usize = 10 * 1024 * 1024;
const ARTWORK_TIMEOUT: Duration = Duration::from_secs(10);

/// Downloads remote provider cover art inside Rust, converts it via the BLAKE3 thumbnail cache,
/// and exposes only local BLAKE3 hashes to the WebView so CSP never permits external `img-src`.
#[derive(Debug)]
pub struct ArtworkProxy {
    cache_dir: PathBuf,
    dedup: Mutex<HashMap<String, String>>,
    client: Mutex<Option<Client>>,
}

impl ArtworkProxy {
    /// Creates an `ArtworkProxy` writing thumbnails into `cache_dir` (zero HTTP work until called).
    #[must_use]
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            dedup: Mutex::new(HashMap::new()),
            client: Mutex::new(None),
        }
    }

    /// Downloads `fetch_url` (deduplicated by `dedup_key`), converts to WebP thumbnail, and returns BLAKE3 hash.
    pub fn cache_remote_artwork(&self, dedup_key: &str, fetch_url: &str) -> Option<String> {
        if !fetch_url.starts_with("http://") && !fetch_url.starts_with("https://") {
            return None;
        }
        if let Ok(guard) = self.dedup.lock()
            && let Some(existing) = guard.get(dedup_key)
        {
            return Some(existing.clone());
        }

        let client = self.get_or_init_client()?;
        let response = match client.get(fetch_url).send() {
            Ok(resp) if resp.status().is_success() => resp,
            Ok(resp) => {
                let safe_url = redact_sensitive_url(fetch_url);
                tracing::debug!(status = %resp.status(), url = %safe_url, "remote artwork fetch non-2xx");
                return None;
            }
            Err(err) => {
                let safe_url = redact_sensitive_url(fetch_url);
                let safe_err = redact_sensitive_url(&err.to_string());
                tracing::debug!(error = %safe_err, url = %safe_url, "remote artwork fetch failed");
                return None;
            }
        };

        let mut bytes = Vec::new();
        if response
            .take((MAX_ARTWORK_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .is_err()
        {
            return None;
        }
        if bytes.is_empty() || bytes.len() > MAX_ARTWORK_BYTES {
            return None;
        }

        match cache_artwork_thumbnail(&self.cache_dir, &bytes) {
            Ok(hash) => {
                if let Ok(mut guard) = self.dedup.lock() {
                    guard.insert(dedup_key.to_owned(), hash.clone());
                }
                Some(hash)
            }
            Err(err) => {
                tracing::debug!(error = %err, "failed to cache remote artwork thumbnail");
                None
            }
        }
    }

    fn get_or_init_client(&self) -> Option<Client> {
        let mut guard = self.client.lock().ok()?;
        if let Some(existing) = guard.as_ref() {
            return Some(existing.clone());
        }
        let built = Client::builder()
            .connect_timeout(ARTWORK_TIMEOUT)
            .timeout(ARTWORK_TIMEOUT)
            .build()
            .ok()?;
        *guard = Some(built.clone());
        Some(built)
    }
}
