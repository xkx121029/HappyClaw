//! Core primitives shared by every HappyClaw Rust crate.
//!
//! Scope of this crate (M0):
//! * [`Config`] — bind host / port / log level resolved from the environment and
//!   from `$HAPPYCLAW_HOME/config.json`.
//! * [`PathLayout`] — the `~/.happyclaw` directory contract (home, db, logs).
//! * [`Error`] — one error type for the whole workspace.
//! * [`ids`] — ULID identifiers, matching the id format the Python control plane
//!   writes into `agents.agent_id` / `threads.thread_id`.
//! * [`now_secs`] — epoch-second timestamps, the unit used by every `*_at`
//!   column and by the `started_at` field of `GET /api/health`.

pub mod config;
pub mod error;
pub mod ids;
pub mod paths;
pub mod time;

pub use config::{Config, DEFAULT_BIND_HOST, DEFAULT_PORT};
pub use error::{Error, Result};
pub use paths::PathLayout;

/// Crate version, reported by `hc doctor` and embedded in startup logs.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Current Unix time in seconds (the Python control plane stores `int(time.time())`).
pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
