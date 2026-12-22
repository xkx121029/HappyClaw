//! Cron scheduling shell.
//!
//! The host owns *when* a job fires (this crate); the job body is an agent turn,
//! executed by the Python harness through the sidecar. Moving the trigger out of
//! Python is what makes scheduled work survive a harness restart: a missed slot is
//! recomputed from the durable `cron_jobs.next_run_at`, not from process memory.

pub mod repo;
pub mod schedule;
pub mod scheduler;

use hc_core::Error;
use rusqlite::Error as SqliteError;

pub use repo::CronJob;
pub use schedule::Schedule;
pub use scheduler::{complete, next_run_at, reschedule, tick, ClaimedRun, DEFAULT_LEASE_SECONDS};

/// Map a rusqlite failure onto the host's error type.
pub(crate) fn map_db_err(err: SqliteError) -> Error {
    Error::db(err.to_string())
}
