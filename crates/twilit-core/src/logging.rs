//! Structured `tracing` logging initialization with non-panicking fallback.

use tracing_subscriber::EnvFilter;

/// Initializes global structured logging using `RUST_LOG` or `default_filter` (`"info"` default).
///
/// Returns `true` if this call installed the global subscriber, or `false` if a subscriber
/// was already registered or initialization fell back gracefully without panicking.
pub fn init_tracing(default_filter: Option<&str>) -> bool {
    let fallback_spec = default_filter.unwrap_or("info");
    let env_filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(fallback_spec))
        .unwrap_or_default();

    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(true)
        .with_thread_ids(false)
        .try_init()
        .is_ok()
}
