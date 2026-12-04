//! Progressive HTTP audio streaming `MediaSource` backed by bounded disk caching and HTTP Range seeking.

use crate::AudioError;
use crate::stream_cache::StreamCache;
use reqwest::blocking::{Client, Response};
use reqwest::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_TYPE, RANGE};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use symphonia::core::io::MediaSource;
use twilit_core::redact_sensitive_url;

const STREAM_CHUNK_SIZE: usize = 32 * 1024;
const FORWARD_WAIT_THRESHOLD: u64 = 256 * 1024;
const PROGRESS_WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct DownloadState {
    downloaded: u64,
    total_len: Option<u64>,
    finished: bool,
    completed_cleanly: bool,
    error: Option<String>,
    aborted: bool,
    keep_partial_for_cache: bool,
}

#[derive(Debug)]
struct SharedDownload {
    state: Mutex<DownloadState>,
    cv: Condvar,
}

/// Progressive `MediaSource` capable of local cache hit reuse, incremental download, and Range seeks.
pub struct HttpMediaSource {
    format_hint: Option<String>,
    inner: HttpSourceInner,
}

enum HttpSourceInner {
    Cached { file: File, len: u64 },
    Progressive(Box<ProgressiveSource>),
}

struct ProgressiveSource {
    url: String,
    headers: Vec<(String, String)>,
    client: Client,
    read_file: Option<File>,
    part_path: PathBuf,
    cache: Option<StreamCache>,
    cache_key: String,
    cursor: u64,
    total_len: Option<u64>,
    accept_ranges: bool,
    shared: Arc<SharedDownload>,
    range_stream: Option<(u64, Response)>,
    worker: Option<JoinHandle<()>>,
}

impl HttpMediaSource {
    /// Opens an HTTP/HTTPS audio stream or immediately reuses a completed local `.cache` file.
    pub fn open(
        url: &str,
        headers: &[(String, String)],
        cache: Option<&StreamCache>,
        cache_key: Option<&str>,
    ) -> Result<Self, AudioError> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(AudioError::InvalidInput(redact_sensitive_url(&format!(
                "invalid HTTP stream URL scheme: {url}"
            ))));
        }

        let resolved_key = cache_key.map_or_else(
            || StreamCache::key_for_track("http", url),
            ToOwned::to_owned,
        );
        let url_hint = hint_from_url(url);

        if let Some(c) = cache
            && let Some(cached_path) = c.get_cached(&resolved_key)
        {
            let file = File::open(&cached_path)?;
            let len = file.metadata()?.len();
            return Ok(Self {
                format_hint: url_hint,
                inner: HttpSourceInner::Cached { file, len },
            });
        }

        let client = Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|err| {
                AudioError::Decode(format!("failed to initialize HTTP client: {err}"))
            })?;

        let mut req = client.get(url);
        for (name, val) in headers {
            req = req.header(name.as_str(), val.as_str());
        }

        let response = req.send().map_err(|err| {
            AudioError::Decode(redact_sensitive_url(&format!(
                "HTTP stream request failed: {err}"
            )))
        })?;

        if !response.status().is_success() {
            return Err(AudioError::Decode(format!(
                "HTTP stream returned status {}",
                response.status()
            )));
        }

        let resp_headers = response.headers();
        let total_len = resp_headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());
        let accept_ranges = resp_headers
            .get(ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.to_ascii_lowercase().contains("bytes"));
        let content_type_hint = resp_headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(hint_from_content_type);
        let format_hint = content_type_hint.or(url_hint);

        let fallback_cache = cache
            .cloned()
            .unwrap_or_else(StreamCache::default_ephemeral);
        let part_path = fallback_cache.allocate_part_path(&resolved_key)?;
        let writer_file = File::create(&part_path)?;
        let read_file = File::open(&part_path)?;

        let shared = Arc::new(SharedDownload {
            state: Mutex::new(DownloadState {
                downloaded: 0,
                total_len,
                finished: false,
                completed_cleanly: false,
                error: None,
                aborted: false,
                keep_partial_for_cache: cache.is_some(),
            }),
            cv: Condvar::new(),
        });

        let worker_shared = Arc::clone(&shared);
        let worker_part = part_path.clone();

        let worker = thread::Builder::new()
            .name("twilit-http-reader".to_owned())
            .spawn(move || {
                run_http_download(response, writer_file, worker_part, worker_shared);
            })?;

        Ok(Self {
            format_hint,
            inner: HttpSourceInner::Progressive(Box::new(ProgressiveSource {
                url: url.to_owned(),
                headers: headers.to_vec(),
                client,
                read_file: Some(read_file),
                part_path,
                cache: cache.cloned(),
                cache_key: resolved_key,
                cursor: 0,
                total_len,
                accept_ranges,
                shared,
                range_stream: None,
                worker: Some(worker),
            })),
        })
    }

    /// Optional demuxer container extension inferred from HTTP `Content-Type` or URL path.
    #[must_use]
    pub fn format_hint(&self) -> Option<&str> {
        self.format_hint.as_deref()
    }
}

fn run_http_download(
    mut response: Response,
    mut writer: File,
    part_path: PathBuf,
    shared: Arc<SharedDownload>,
) {
    let mut buf = vec![0_u8; STREAM_CHUNK_SIZE];
    let mut completed_cleanly = false;

    loop {
        if let Ok(guard) = shared.state.lock()
            && guard.aborted
        {
            break;
        }

        match response.read(&mut buf) {
            Ok(0) => {
                let _ = writer.flush();
                completed_cleanly = true;
                if let Ok(mut guard) = shared.state.lock() {
                    guard.finished = true;
                    guard.completed_cleanly = true;
                    if guard.total_len.is_none() {
                        guard.total_len = Some(guard.downloaded);
                    }
                    shared.cv.notify_all();
                }
                break;
            }
            Ok(n) => {
                if let Some(chunk) = buf.get(..n) {
                    if let Err(err) = writer.write_all(chunk) {
                        mark_download_error(&shared, format!("stream cache write failed: {err}"));
                        break;
                    }
                    let _ = writer.flush();
                }
                if let Ok(mut guard) = shared.state.lock() {
                    guard.downloaded = guard.downloaded.saturating_add(n as u64);
                    shared.cv.notify_all();
                }
            }
            Err(err) => {
                mark_download_error(
                    &shared,
                    redact_sensitive_url(&format!("HTTP stream read failed: {err}")),
                );
                break;
            }
        }
    }

    drop(writer);

    let keep_partial =
        completed_cleanly && shared.state.lock().is_ok_and(|g| g.keep_partial_for_cache);

    if !keep_partial {
        let _ = fs::remove_file(&part_path);
    }
}

fn mark_download_error(shared: &Arc<SharedDownload>, message: String) {
    if let Ok(mut guard) = shared.state.lock() {
        guard.error = Some(message);
        guard.finished = true;
        shared.cv.notify_all();
    }
}

impl Drop for ProgressiveSource {
    fn drop(&mut self) {
        let completed_cleanly = self.shared.state.lock().is_ok_and(|mut guard| {
            if !guard.finished {
                guard.aborted = true;
            }
            self.shared.cv.notify_all();
            guard.completed_cleanly && guard.keep_partial_for_cache
        });
        self.range_stream = None;
        self.read_file = None;
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        if completed_cleanly
            && self.part_path.is_file()
            && let Some(c) = self.cache.as_ref()
        {
            if let Err(err) = c.commit_part(&self.part_path, &self.cache_key) {
                tracing::warn!(error = %err, "failed to promote streamed cache entry");
                let _ = fs::remove_file(&self.part_path);
            }
        } else {
            let _ = fs::remove_file(&self.part_path);
        }
    }
}

impl Read for HttpMediaSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match &mut self.inner {
            HttpSourceInner::Cached { file, .. } => file.read(buf),
            HttpSourceInner::Progressive(src) => src.read(buf),
        }
    }
}

impl Seek for HttpMediaSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        match &mut self.inner {
            HttpSourceInner::Cached { file, .. } => file.seek(pos),
            HttpSourceInner::Progressive(src) => src.seek(pos),
        }
    }
}

impl MediaSource for HttpMediaSource {
    fn is_seekable(&self) -> bool {
        match &self.inner {
            HttpSourceInner::Cached { .. } => true,
            HttpSourceInner::Progressive(src) => src.accept_ranges && src.total_len.is_some(),
        }
    }

    fn byte_len(&self) -> Option<u64> {
        match &self.inner {
            HttpSourceInner::Cached { len, .. } => Some(*len),
            HttpSourceInner::Progressive(src) => {
                if let Some(total) = src.total_len {
                    return Some(total);
                }
                src.shared.state.lock().ok().and_then(|g| g.total_len)
            }
        }
    }
}

impl ProgressiveSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // Serve directly from active HTTP Range connection if cursor bypassed downloaded buffer.
        if let Some((ref mut stream_pos, ref mut resp)) = self.range_stream {
            if *stream_pos == self.cursor {
                let n = resp.read(buf)?;
                *stream_pos = stream_pos.saturating_add(n as u64);
                self.cursor = *stream_pos;
                return Ok(n);
            }
            self.range_stream = None;
        }

        let mut guard = self
            .shared
            .state
            .lock()
            .map_err(|_| io::Error::other("HTTP stream state lock poisoned"))?;

        loop {
            if self.cursor < guard.downloaded {
                let avail = usize::try_from(guard.downloaded - self.cursor).unwrap_or(buf.len());
                let to_read = buf.len().min(avail);
                drop(guard);

                let read_handle = self
                    .read_file
                    .as_mut()
                    .ok_or_else(|| io::Error::other("HTTP stream reader handle closed"))?;
                read_handle.seek(SeekFrom::Start(self.cursor))?;
                let slice = buf
                    .get_mut(..to_read)
                    .ok_or_else(|| io::Error::other("buffer slice out of bounds"))?;
                let n = read_handle.read(slice)?;
                self.cursor = self.cursor.saturating_add(n as u64);
                return Ok(n);
            }

            if let Some(err) = guard.error.as_ref() {
                return Err(io::Error::other(err.clone()));
            }

            if guard.finished {
                return Ok(0);
            }

            if let Some(total) = guard.total_len
                && self.cursor >= total
            {
                return Ok(0);
            }

            if self.accept_ranges
                && self.cursor.saturating_sub(guard.downloaded) > FORWARD_WAIT_THRESHOLD
            {
                drop(guard);
                return self.read_via_http_range(buf);
            }

            let (next_guard, wait_res) = self
                .shared
                .cv
                .wait_timeout(guard, PROGRESS_WAIT_TIMEOUT)
                .map_err(|_| io::Error::other("HTTP stream condvar poisoned"))?;
            guard = next_guard;
            if wait_res.timed_out() && self.cursor >= guard.downloaded && !guard.finished {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "timed out waiting for HTTP audio stream chunk",
                ));
            }
        }
    }

    fn read_via_http_range(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut req = self
            .client
            .get(&self.url)
            .header(RANGE, format!("bytes={}-", self.cursor));
        for (name, val) in &self.headers {
            req = req.header(name.as_str(), val.as_str());
        }

        let mut resp = req.send().map_err(|err| {
            io::Error::other(redact_sensitive_url(&format!(
                "HTTP Range request failed: {err}"
            )))
        })?;

        if !resp.status().is_success() {
            return Err(io::Error::other(format!(
                "HTTP Range request failed with status {}",
                resp.status()
            )));
        }

        let n = resp.read(buf)?;
        let next_pos = self.cursor.saturating_add(n as u64);
        self.cursor = next_pos;
        self.range_stream = Some((next_pos, resp));
        Ok(n)
    }

    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let guard = self
            .shared
            .state
            .lock()
            .map_err(|_| io::Error::other("HTTP stream state lock poisoned"))?;
        let known_total = guard.total_len.or(self.total_len);
        let downloaded = guard.downloaded;
        drop(guard);

        let target_i64: i64 = match pos {
            SeekFrom::Start(offset) => i64::try_from(offset)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "seek offset overflow"))?,
            SeekFrom::Current(delta) => i64::try_from(self.cursor)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "cursor overflow"))?
                .saturating_add(delta),
            SeekFrom::End(delta) => {
                let end_len = known_total.ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::Unsupported,
                        "cannot seek from end when HTTP Content-Length is unknown",
                    )
                })?;
                i64::try_from(end_len)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "length overflow"))?
                    .saturating_add(delta)
            }
        };

        if target_i64 < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cannot seek before byte 0",
            ));
        }
        let target = target_i64 as u64;

        if target > downloaded && (!self.accept_ranges || known_total.is_none()) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "HTTP stream does not support unbuffered forward seeking",
            ));
        }

        self.cursor = target;
        if let Some((stream_pos, _)) = &self.range_stream
            && *stream_pos != target
        {
            self.range_stream = None;
        }
        Ok(target)
    }
}

fn hint_from_url(url: &str) -> Option<String> {
    let without_query = url.split(['?', '#']).next()?;
    let ext = without_query.rsplit('.').next()?;
    let lower = ext.to_ascii_lowercase();
    match lower.as_str() {
        "mp3" | "flac" | "wav" | "ogg" | "oga" | "opus" | "m4a" | "mp4" | "aac" => Some(lower),
        _ => None,
    }
}

fn hint_from_content_type(content_type: &str) -> Option<String> {
    let mime = content_type.split(';').next()?.trim().to_ascii_lowercase();
    match mime.as_str() {
        "audio/mpeg" | "audio/mp3" => Some("mp3".to_owned()),
        "audio/flac" | "audio/x-flac" => Some("flac".to_owned()),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("wav".to_owned()),
        "audio/ogg" | "application/ogg" => Some("ogg".to_owned()),
        "audio/mp4" | "audio/aac" | "audio/x-m4a" => Some("m4a".to_owned()),
        _ => None,
    }
}
