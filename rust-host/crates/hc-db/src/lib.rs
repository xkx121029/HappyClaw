//! SQLite control plane (`<home>/happyclaw.db`).
//!
//! The schema is **not** defined here: it is applied by [`hc_migrate`] from the
//! byte-identical mirror of `HappyClaw/src/happyclaw/infra/db/migrations`. This
//! crate only owns the connection, the repositories, and the row shapes the
//! HTTP layer serializes.
//!
//! Concurrency model: one connection behind a `Mutex`, exactly like Python's
//! `SqlitePool` (a single shared connection guarded by an `RLock`). WAL +
//! `busy_timeout(5s)` are set by `hc_migrate::open_sqlite`, so a second process
//! waiting on a write does not fail immediately.

pub mod agents;
pub mod avatars;
pub mod providers;
pub mod sessions;
pub mod settings;
pub mod threads;
pub mod users;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use hc_core::{Error, Result};
use hc_migrate::{MigrationLock, Report};
use rusqlite::Connection;
use tracing::info;

/// The control-plane database handle.
pub struct Db {
    conn: Mutex<Connection>,
    path: PathBuf,
    schema_version: u32,
}

/// Open result that also reports what the migration runner did.
pub struct Opened {
    pub db: Db,
    pub migration: Report,
}

impl Db {
    /// Open (creating and migrating if needed) the database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self::open_with_report(path)?.db)
    }

    /// Same as [`Db::open`], but returns the migration report for `hc run` logs.
    pub fn open_with_report(path: impl AsRef<Path>) -> Result<Opened> {
        let path = path.as_ref().to_path_buf();
        let _lock = MigrationLock::acquire(&path)?;
        let mut conn = hc_migrate::open_sqlite(&path)?;
        let report = hc_migrate::migrate_sqlite(&mut conn)?;
        let schema_version = hc_migrate::current_version(&conn)?;
        info!(
            path = %path.display(),
            schema_version,
            applied = report.applied.len(),
            "sqlite control plane ready"
        );
        Ok(Opened {
            db: Db {
                conn: Mutex::new(conn),
                path,
                schema_version,
            },
            migration: report,
        })
    }

    /// In-memory database with the full migrated schema (tests).
    pub fn open_in_memory() -> Result<Self> {
        let mut conn = Connection::open_in_memory().map_err(map_db_err)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(map_db_err)?;
        hc_migrate::migrate_sqlite(&mut conn)?;
        let schema_version = hc_migrate::current_version(&conn)?;
        Ok(Db {
            conn: Mutex::new(conn),
            path: PathBuf::from(":memory:"),
            schema_version,
        })
    }

    /// Re-run migrations on the live connection.
    ///
    /// Only the restore path needs this: a backup written by an older schema is
    /// copied into `main`, then upgraded before any current-version query runs
    /// (`system_archive.py` does the same).
    pub fn migrate_now(&self) -> Result<u32> {
        let mut conn = self.conn()?;
        hc_migrate::migrate_sqlite(&mut conn)?;
        hc_migrate::current_version(&conn)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `_schema_version` read at open time.
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    pub fn conn(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| Error::db("sqlite connection mutex poisoned"))
    }

    /// Run `f` against the shared connection.
    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.conn()?;
        f(&conn)
    }

    /// Run `f` inside `BEGIN IMMEDIATE` / `COMMIT` (Python's `db.transaction()`).
    pub fn transaction<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.conn()?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(map_db_err)?;
        let value = f(&tx)?;
        tx.commit().map_err(map_db_err)?;
        Ok(value)
    }

    /// Does the database file exist on disk? (`hc doctor`)
    pub fn file_exists(&self) -> bool {
        self.path.is_file()
    }

    pub fn count_users(&self) -> Result<i64> {
        self.with(users::count)
    }

    pub fn count_agents(&self) -> Result<i64> {
        self.with(agents::count)
    }

    pub fn list_agents(&self) -> Result<Vec<agents::AgentRow>> {
        self.with(agents::list)
    }

    pub fn get_agent(&self, agent_id: &str) -> Result<Option<agents::AgentRow>> {
        self.with(|conn| agents::get(conn, agent_id))
    }
}

/// Resolve the default database path from a home layout.
pub fn default_db_path(layout: &hc_core::PathLayout) -> PathBuf {
    layout.db()
}

pub(crate) fn map_db_err(err: rusqlite::Error) -> Error {
    Error::db(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_a_file_database_under_a_home() {
        let dir = std::env::temp_dir().join(format!("hc-db-{}", hc_core::ids::new_ulid()));
        let path = dir.join("happyclaw.db");
        {
            let opened = Db::open_with_report(&path).expect("open file db");
            assert!(opened.db.file_exists());
            assert_eq!(opened.db.path(), path.as_path());
            assert_eq!(
                opened.db.schema_version(),
                hc_migrate::MAX_SUPPORTED_VERSION
            );
            assert_eq!(opened.db.count_users().expect("users"), 0);
            opened
                .db
                .with(|conn| agents::insert(conn, "01JD3ZK8Q9V6M2WQ4S7T1B5XHC", "A", None, None))
                .expect("insert");
            assert_eq!(opened.db.count_agents().expect("count"), 1);
        }
        // Re-open: migrations are a no-op and the row survives.
        let opened = Db::open_with_report(&path).expect("reopen");
        assert!(opened.migration.is_empty());
        assert_eq!(opened.db.count_agents().expect("count"), 1);
        drop(opened);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn in_memory_database_has_the_full_schema() {
        let db = Db::open_in_memory().expect("open memory");
        assert_eq!(db.schema_version(), hc_migrate::MAX_SUPPORTED_VERSION);
        for table in ["users", "agents", "threads", "settings", "local_owner"] {
            let present: bool = db
                .with(|conn| Ok(hc_migrate::table_exists(conn, table)))
                .expect("probe");
            assert!(present, "missing table {table}");
        }
    }
}
