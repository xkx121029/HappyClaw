//! Migration executor for the HappyClaw control plane.
//!
//! # Why this is a mirror and not a schema definition
//!
//! The schema source of truth is `HappyClaw/src/happyclaw/infra/db/migrations`.
//! This crate embeds byte-identical copies (`data/migrations/`) and records a
//! sha256 per file, so the Rust host applies *the same bytes* the Python
//! runtime applies. There is no second schema definition to drift.
//!
//! # What the runner does
//!
//! 1. Reads the watermark from `_schema_version(version INTEGER NOT NULL)`
//!    (single row, `UPDATE`), exactly like `infra/db/migrate/discovery.py`.
//! 2. Applies every pending `NNN_*.sql` in ascending order. Each version is one
//!    transaction that also advances the watermark, so a failure leaves the
//!    database at the last fully applied version (the Python runner relies on
//!    per-version idempotent helpers for the same guarantee).
//! 3. Files that need `PRAGMA foreign_keys = OFF` around a table rebuild
//!    (005/007/013) cannot run inside a transaction — SQLite ignores the pragma
//!    there — so they run in autocommit mode like Python's `executescript`,
//!    tolerating "already exists" / "duplicate column" so a crash mid-file can
//!    be retried.
//! 4. Runs the declarative repair step ([`repair_sqlite`]) that reproduces the
//!    handful of columns/indexes Python adds through `_ensure_*` helpers rather
//!    than through numbered SQL (029 defers its thread columns to
//!    `_ensure_projects_schema`, for example).
//!
//! # Deliberate deviations
//!
//! * `_reconcile_pre_squash_schema_version` is not reimplemented. It only fires
//!   when the watermark is *higher* than the newest known file (a pre-squash
//!   develop database). Such a database is refused with
//!   `BACKUP_SCHEMA_INCOMPATIBLE` instead of silently clamped.
//! * Repairs that rebuild tables in Python (`_rebuild_knowledge_identity_schema`,
//!   `_ensure_sso_oidc_schema`) are not replayed. A database created by Python
//!   already has their result; a database created here gets the same *columns*
//!   from the repair step, but column order can differ for those two tables.
//!   `db-schema-diff` compares name/type sets rather than byte order and reports
//!   this as a known, harmless delta.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hc_core::{Error, Result};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use tracing::{debug, info, warn};

/// One embedded migration file.
#[derive(Debug)]
pub struct Migration {
    pub version: u32,
    pub name: &'static str,
    pub sha256: &'static str,
    pub sql: &'static str,
}

impl fmt::Display for Migration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:03} ({})", self.version, self.name)
    }
}

include!(concat!(env!("OUT_DIR"), "/migrations.rs"));

/// Name of the advisory lock file created next to the database during a run.
pub const LOCK_FILE_NAME: &str = "happyclaw.db.migrate.lock";

/// A lock file is considered stale after this long without progress.
const STALE_LOCK_AFTER: Duration = Duration::from_secs(600);

/// Outcome of one migration run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub from: u32,
    pub to: u32,
    pub applied: Vec<u32>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.applied.is_empty()
    }
}

/// Read the schema watermark. A missing table or empty table means version 0.
pub fn current_version(conn: &Connection) -> Result<u32> {
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='_schema_version'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map(|value| value == 1)
        .unwrap_or(false);
    if !exists {
        return Ok(0);
    }
    let version: Option<i64> = conn
        .query_row("SELECT version FROM _schema_version LIMIT 1", [], |row| {
            row.get(0)
        })
        .ok();
    Ok(version.unwrap_or(0).max(0) as u32)
}

/// SQLite migrations that are still pending, in ascending version order.
pub fn pending_sqlite(from: u32) -> impl Iterator<Item = &'static Migration> {
    SQLITE_MIGRATIONS.iter().filter(move |m| m.version > from)
}

/// Apply every pending SQLite migration.
pub fn migrate_sqlite(conn: &mut Connection) -> Result<Report> {
    let from = current_version(conn)?;
    if from > MAX_SUPPORTED_VERSION {
        return Err(Error::new(
            "BACKUP_SCHEMA_INCOMPATIBLE",
            format!(
                "database schema version {from} is newer than this host supports \
                 (max {MAX_SUPPORTED_VERSION}); start the matching version instead"
            ),
        ));
    }
    let mut report = Report {
        from,
        to: from,
        applied: Vec::new(),
    };
    for migration in pending_sqlite(from) {
        apply_one(conn, migration)?;
        report.applied.push(migration.version);
        report.to = migration.version;
        info!(
            version = migration.version,
            file = migration.name,
            "applied migration"
        );
    }
    if report.applied.is_empty() {
        debug!(version = from, "schema up to date");
    }
    repair_sqlite(conn)?;
    Ok(report)
}

fn apply_one(conn: &mut Connection, migration: &Migration) -> Result<()> {
    let statements = split_statements(migration.sql);
    let touches_foreign_keys = statements.iter().any(|stmt| {
        stmt.trim_start()
            .get(..6)
            .is_some_and(|head| head.eq_ignore_ascii_case("PRAGMA"))
    });

    if touches_foreign_keys {
        // Table rebuild: PRAGMA foreign_keys is a no-op inside a transaction, so
        // mirror Python's `executescript` (autocommit, tolerate replays).
        for stmt in &statements {
            if let Err(err) = conn.execute_batch(stmt) {
                if is_replay_error(&err) {
                    warn!(
                        version = migration.version,
                        %err,
                        "skipping already-applied statement while replaying"
                    );
                    continue;
                }
                return Err(migration_error(migration, stmt, err));
            }
        }
        set_version(conn, migration.version)?;
        return Ok(());
    }

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(map_db_err)?;
    for stmt in &statements {
        if let Err(err) = tx.execute_batch(stmt) {
            // 032 (and any future ALTER TABLE ADD COLUMN migration) can be
            // replayed after a partial upgrade: SQLite has no
            // `ADD COLUMN IF NOT EXISTS`, so a duplicate column is the replay
            // signal, not a failure. Python applies 032 through the idempotent
            // `_ensure_agent_system_schema` helper for the same reason.
            if is_replay_error(&err) {
                warn!(
                    version = migration.version,
                    %err,
                    "skipping already-applied statement while replaying"
                );
                continue;
            }
            return Err(migration_error(migration, stmt, err));
        }
    }
    tx.execute(
        "UPDATE _schema_version SET version = ?1",
        [migration.version],
    )
    .map_err(map_db_err)?;
    tx.commit().map_err(map_db_err)?;
    Ok(())
}

fn set_version(conn: &Connection, version: u32) -> Result<()> {
    conn.execute("UPDATE _schema_version SET version = ?1", [version])
        .map_err(map_db_err)?;
    Ok(())
}

fn migration_error(migration: &Migration, stmt: &str, err: rusqlite::Error) -> Error {
    let preview: String = stmt.chars().take(160).collect();
    Error::new(
        "DB_ERROR",
        format!(
            "migration {} failed: {err}; statement: {preview}",
            migration.version
        ),
    )
}

fn is_replay_error(err: &rusqlite::Error) -> bool {
    let text = err.to_string().to_ascii_lowercase();
    text.contains("already exists")
        || text.contains("duplicate column name")
        || text.contains("duplicate column")
}

/// Declarative repairs that Python performs with `_ensure_*` helpers.
///
/// Every entry is additive and guarded, so it is safe to run on every boot:
/// the Python runtime does the same on each start (`runner.py` ends with an
/// unconditional list of ensure calls).
pub fn repair_sqlite(conn: &Connection) -> Result<()> {
    // Columns Python adds outside the numbered files. Verified against a
    // reference database produced by `run_migrations()` (see tests/parity.rs).
    const COLUMNS: &[(&str, &str, &str)] = &[
        ("agents", "knowledge_base_ids", "TEXT"),
        ("agents", "mcp_servers", "TEXT"),
        ("agents", "capabilities_json", "TEXT"),
        ("agents", "visibility", "TEXT NOT NULL DEFAULT 'library'"),
        ("agents", "origin", "TEXT NOT NULL DEFAULT 'manual'"),
        ("agents", "bao_scope", "TEXT"),
        ("bao_tasks", "followup_count", "INTEGER NOT NULL DEFAULT 0"),
        ("bao_tasks", "last_followup_at", "INTEGER"),
        ("bao_tasks", "eval_status", "TEXT"),
        ("bao_tasks", "eval_at", "INTEGER"),
        ("bao_tasks", "run_id", "TEXT"),
        ("bao_tasks", "step_role", "TEXT"),
        ("bao_tasks", "step_no", "INTEGER"),
        (
            "knowledge_bases",
            "max_documents",
            "INTEGER NOT NULL DEFAULT 100",
        ),
        ("threads", "project_id", "TEXT"),
        ("threads", "workspace_kind", "TEXT"),
        ("threads", "workspace_dir", "TEXT"),
    ];
    for (table, column, decl) in COLUMNS {
        ensure_column(conn, table, column, decl)?;
    }

    // Indexes that 029 cannot create inline while its thread columns are added
    // by the repair step above.
    const INDEXES: &[&str] = &[
        "CREATE INDEX IF NOT EXISTS idx_threads_project ON threads (project_id, last_active DESC)",
    ];
    for sql in INDEXES {
        conn.execute_batch(sql).map_err(map_db_err)?;
    }

    // 032 (agent system unification): tables and data migration are idempotent
    // and mirror `infra/db/migrate/agent_system.py::_ensure_agent_system_schema`.
    // The numbered SQL file already creates them on a fresh upgrade; this block
    // repairs a database whose watermark is 32 but whose tables/rows are missing
    // (partial upgrade or restore from an older physical schema).
    const AGENT_SYSTEM_TABLES: &[&str] = &[
        "CREATE TABLE IF NOT EXISTS teams (
           team_id TEXT PRIMARY KEY,
           user_id INTEGER NOT NULL,
           name TEXT NOT NULL DEFAULT '',
           leader_agent_id TEXT NOT NULL,
           status TEXT NOT NULL DEFAULT 'saved',
           origin_run_id TEXT,
           created_at INTEGER NOT NULL,
           updated_at INTEGER NOT NULL,
           archived_at INTEGER
         )",
        "CREATE INDEX IF NOT EXISTS idx_teams_user_status
           ON teams (user_id, status, updated_at DESC)",
        "CREATE TABLE IF NOT EXISTS team_members (
           team_id TEXT NOT NULL,
           agent_id TEXT NOT NULL,
           role TEXT NOT NULL DEFAULT 'member',
           joined_at INTEGER NOT NULL,
           left_at INTEGER,
           PRIMARY KEY (team_id, agent_id)
         )",
        "CREATE INDEX IF NOT EXISTS idx_team_members_agent
           ON team_members (agent_id)",
        "CREATE TABLE IF NOT EXISTS runs (
           run_id TEXT PRIMARY KEY,
           user_id INTEGER NOT NULL,
           scope TEXT NOT NULL DEFAULT 'global',
           project_id TEXT,
           requirement TEXT NOT NULL,
           mode TEXT NOT NULL DEFAULT 'single',
           plan_json TEXT NOT NULL DEFAULT '{}',
           team_id TEXT,
           status TEXT NOT NULL DEFAULT 'planning',
           result_text TEXT,
           error_text TEXT,
           created_at INTEGER NOT NULL,
           updated_at INTEGER NOT NULL,
           completed_at INTEGER,
           acknowledged_at INTEGER
         )",
        "CREATE INDEX IF NOT EXISTS idx_runs_user_created
           ON runs (user_id, created_at DESC)",
        "CREATE INDEX IF NOT EXISTS idx_runs_team ON runs (team_id)",
    ];
    for sql in AGENT_SYSTEM_TABLES {
        conn.execute_batch(sql).map_err(map_db_err)?;
    }
    if table_exists(conn, "agents") {
        conn.execute_batch(
            "UPDATE agents SET kind = 'bao', bao_scope = 'team' WHERE kind = 'team';
             INSERT INTO teams(
               team_id, user_id, name, leader_agent_id, status, created_at, updated_at
             )
             SELECT agent_id, COALESCE(user_id, 0), name, agent_id, 'saved', created_at, updated_at
             FROM agents
             WHERE kind = 'bao' AND bao_scope = 'team'
               AND NOT EXISTS (SELECT 1 FROM teams t WHERE t.team_id = agents.agent_id);
             UPDATE agents
             SET capabilities_json = '{\"domains\":[],\"tools\":[],\"skills\":[],\"model_tier\":\"standard\",\"io\":{}}'
             WHERE capabilities_json IS NULL;",
        )
        .map_err(map_db_err)?;
    }
    if table_exists(conn, "bao_tasks") {
        conn.execute_batch(
            "INSERT INTO runs(
               run_id, user_id, scope, project_id, requirement, mode, plan_json, team_id,
               status, result_text, error_text, created_at, updated_at, completed_at,
               acknowledged_at
             )
             SELECT id, user_id, 'global', NULL, task_text, 'single', route_reason_json, NULL,
               CASE status
                 WHEN 'running' THEN 'running'
                 WHEN 'awaiting' THEN 'awaiting'
                 WHEN 'done' THEN 'done'
                 WHEN 'failed' THEN 'failed'
                 ELSE 'running'
               END,
               result_text, error_text, created_at, updated_at, completed_at, acknowledged_at
             FROM bao_tasks
             WHERE NOT EXISTS (SELECT 1 FROM runs r WHERE r.run_id = bao_tasks.id);
             UPDATE bao_tasks SET run_id = id WHERE run_id IS NULL;",
        )
        .map_err(map_db_err)?;
    }

    // 026 already adopts an owner, but on an empty install `users` has no rows
    // yet; `OwnerIdentityService` creates the account later. Re-run the
    // adoption so a database restored with users but without a marker is fixed.
    if table_exists(conn, "users") && table_exists(conn, "local_owner") {
        let has_marker: bool = conn
            .query_row("SELECT 1 FROM local_owner LIMIT 1", [], |row| {
                row.get::<_, i64>(0)
            })
            .is_ok();
        if !has_marker {
            conn.execute_batch(
                "INSERT INTO local_owner(user_id, adopted_at, source)
                 SELECT id, CAST(strftime('%s','now') AS INTEGER),
                        CASE WHEN role = 'admin' THEN 'migration-admin' ELSE 'migration' END
                 FROM users WHERE disabled = 0
                 ORDER BY (role = 'admin') DESC, id ASC LIMIT 1",
            )
            .map_err(map_db_err)?;
        }
    }
    Ok(())
}

/// Add a column when it is missing. SQLite has no `ADD COLUMN IF NOT EXISTS`.
pub fn ensure_column(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<()> {
    if !table_exists(conn, table) {
        debug!(table, column, "table missing; skipping column repair");
        return Ok(());
    }
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(map_db_err)?;
    let present = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?
        .iter()
        .any(|name| name.eq_ignore_ascii_case(column));
    if present {
        return Ok(());
    }
    conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"))
        .map_err(map_db_err)?;
    info!(table, column, "repaired missing column");
    Ok(())
}

pub fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [table],
        |row| row.get::<_, i64>(0),
    )
    .is_ok()
}

/// Snapshot of `sqlite_master` used by `hc db-schema-diff`.
///
/// Keys are `"<type> <name>"`; values are the normalized DDL text.
pub fn schema_snapshot(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn
        .prepare(
            "SELECT type, name, sql FROM sqlite_master
             WHERE name NOT LIKE 'sqlite_%' AND sql IS NOT NULL
             ORDER BY type, name",
        )
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    let mut out = BTreeMap::new();
    for (kind, name, sql) in rows {
        out.insert(format!("{kind} {name}"), normalize_sql(&sql));
    }
    Ok(out)
}

/// Collapse whitespace and drop `--` comments so cosmetic formatting
/// differences do not report as drift.
pub fn normalize_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut last_space = false;
    for line in sql.lines() {
        let line = match line.find("--") {
            Some(index) => &line[..index],
            None => line,
        };
        for ch in line.chars() {
            if ch.is_whitespace() {
                if !last_space {
                    out.push(' ');
                    last_space = true;
                }
            } else {
                out.push(ch);
                last_space = false;
            }
        }
        if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.replace(" ,", ",")
        .trim()
        .trim_end_matches(';')
        .trim()
        .to_string()
}

/// Structural view of one connection: table columns, index columns and the
/// normalized text of views/triggers.
///
/// This is the authoritative parity check. `sqlite_master.sql` preserves column
/// *order* and inline comments, and Python rebuilds four tables through
/// `_ensure_*` helpers, so byte comparison would report false drift on tables
/// whose semantics are identical.
pub fn schema_structure(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();

    let mut tables = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'
             ORDER BY name",
        )
        .map_err(map_db_err)?;
    let table_names = tables
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    for table in table_names {
        let mut info = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(map_db_err)?;
        let mut columns = info
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(map_db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(map_db_err)?;
        columns.sort_by(|a, b| a.0.cmp(&b.0));
        let rendered = columns
            .into_iter()
            .map(|(name, decl, not_null, default, pk)| {
                format!(
                    "{name}:{decl}:notnull={not_null}:default={}:pk={pk}",
                    default.unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("|");
        out.insert(format!("table {table}"), rendered);
    }

    let mut indexes = conn
        .prepare(
            "SELECT name, sql FROM sqlite_master WHERE type='index' AND sql IS NOT NULL
             ORDER BY name",
        )
        .map_err(map_db_err)?;
    let index_rows = indexes
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    for (name, sql) in index_rows {
        let unique = normalize_sql(&sql)
            .to_ascii_uppercase()
            .starts_with("CREATE UNIQUE INDEX");
        let mut info = conn
            .prepare(&format!("PRAGMA index_info({name})"))
            .map_err(map_db_err)?;
        let mut columns = info
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, Option<String>>(2)?))
            })
            .map_err(map_db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(map_db_err)?;
        columns.sort_by_key(|(seqno, _)| *seqno);
        let rendered = columns
            .into_iter()
            .map(|(_, column)| column.unwrap_or_else(|| "<expr>".to_string()))
            .collect::<Vec<_>>()
            .join(",");
        out.insert(
            format!("index {name}"),
            format!("unique={unique} columns={rendered}"),
        );
    }

    let mut others = conn
        .prepare(
            "SELECT type, name, sql FROM sqlite_master
             WHERE type IN ('view','trigger') AND sql IS NOT NULL ORDER BY type, name",
        )
        .map_err(map_db_err)?;
    let other_rows = others
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    for (kind, name, sql) in other_rows {
        out.insert(format!("{kind} {name}"), normalize_sql(&sql));
    }

    Ok(out)
}

/// Differences between two [`schema_structure`] snapshots.
pub fn diff_structure(
    left: &BTreeMap<String, String>,
    right: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (key, value) in left {
        match right.get(key) {
            None => out.push(format!("only in left: {key}")),
            Some(other) if other != value => {
                out.push(format!("changed {key}\n  left : {value}\n  right: {other}"))
            }
            Some(_) => {}
        }
    }
    for key in right.keys() {
        if !left.contains_key(key) {
            out.push(format!("only in right: {key}"));
        }
    }
    out
}

/// Human-readable differences between two schema snapshots.
pub fn diff_snapshots(
    left: &BTreeMap<String, String>,
    right: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (key, sql) in left {
        match right.get(key) {
            None => out.push(format!("only in left: {key}")),
            Some(other) if other != sql => {
                out.push(format!("changed {key}\n  left : {sql}\n  right: {other}"))
            }
            Some(_) => {}
        }
    }
    for key in right.keys() {
        if !left.contains_key(key) {
            out.push(format!("only in right: {key}"));
        }
    }
    out
}

/// Split a migration script into individual statements.
///
/// SQLite's C API takes one statement at a time; `rusqlite::execute_batch` does
/// the splitting internally but stops at the first error, and this crate needs
/// statement-level error reporting and replay tolerance. The splitter is aware
/// of `--` line comments, `/* */` blocks and single/double-quoted literals
/// (including `''` escapes), which is everything the mirrored files use.
pub fn split_statements(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '-' if chars.peek() == Some(&'-') => {
                chars.next();
                for next in chars.by_ref() {
                    if next == '\n' {
                        break;
                    }
                }
                current.push('\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = '\0';
                for next in chars.by_ref() {
                    if prev == '*' && next == '/' {
                        break;
                    }
                    prev = next;
                }
                current.push(' ');
            }
            '\'' | '"' => {
                current.push(ch);
                while let Some(next) = chars.next() {
                    current.push(next);
                    if next == ch {
                        if chars.peek() == Some(&ch) {
                            chars.next();
                            current.push(ch);
                            continue;
                        }
                        break;
                    }
                }
            }
            ';' => {
                let stmt = current.trim().to_string();
                if !stmt.is_empty() {
                    out.push(stmt);
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    let tail = current.trim().to_string();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

/// Best-effort advisory lock around a migration run.
///
/// SQLite already serialises writers, so this only avoids two hosts racing on
/// the same home during a schema upgrade. A lock older than [`STALE_LOCK_AFTER`]
/// is treated as abandoned and replaced.
pub struct MigrationLock {
    path: PathBuf,
    held: bool,
}

impl MigrationLock {
    pub fn acquire(db_path: &Path) -> Result<Self> {
        let dir = db_path.parent().unwrap_or_else(|| Path::new("."));
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|err| Error::io(dir, err))?;
        }
        let path = dir.join(LOCK_FILE_NAME);
        for attempt in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    use std::io::Write as _;
                    let _ = writeln!(
                        file,
                        "pid={} started_at={}",
                        std::process::id(),
                        hc_core::now_secs()
                    );
                    return Ok(MigrationLock { path, held: true });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if attempt == 1 || !is_stale(&path) {
                        return Err(Error::new(
                            "DB_ERROR",
                            format!(
                                "another host is migrating this home ({}); \
                                 remove the file if that process is gone",
                                path.display()
                            ),
                        ));
                    }
                    warn!(path = %path.display(), "removing stale migration lock");
                    let _ = std::fs::remove_file(&path);
                }
                Err(err) => return Err(Error::io(&path, err)),
            }
        }
        Err(Error::new("DB_ERROR", "could not acquire migration lock"))
    }
}

impl Drop for MigrationLock {
    fn drop(&mut self) {
        if self.held {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn is_stale(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .map(|modified| {
            SystemTime::now()
                .duration_since(modified)
                .map(|age| age > STALE_LOCK_AFTER)
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// Open a SQLite database with the pragmas the Python pool sets.
pub fn open_sqlite(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| Error::io(parent, err))?;
        }
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(map_db_err)?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(map_db_err)?;
    // `infra/db/pool.py`: foreign_keys ON, WAL, synchronous NORMAL on Windows.
    conn.execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(map_db_err)?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |row| {
        row.get::<_, String>(0)
    })
    .map_err(map_db_err)?;
    if cfg!(windows) {
        conn.execute_batch("PRAGMA synchronous = NORMAL;")
            .map_err(map_db_err)?;
    }
    Ok(conn)
}

fn map_db_err(err: rusqlite::Error) -> Error {
    Error::db(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().expect("open");
        conn
    }

    #[test]
    fn splitter_ignores_comments_and_keeps_literals() {
        let sql = "-- leading\nCREATE TABLE a (x TEXT DEFAULT 'a;b');\n\
                   /* block ; comment */\nINSERT INTO a VALUES ('it''s');\n";
        let stmts = split_statements(sql);
        assert_eq!(stmts.len(), 2, "{stmts:?}");
        assert!(stmts[0].contains("'a;b'"));
        assert!(stmts[1].contains("'it''s'"));
    }

    #[test]
    fn fresh_database_reaches_latest_version() {
        let mut conn = memory_db();
        let report = migrate_sqlite(&mut conn).expect("migrate");
        assert_eq!(report.from, 0);
        assert_eq!(report.to, MAX_SUPPORTED_VERSION);
        assert!(!report.is_empty());
        assert_eq!(
            current_version(&conn).expect("version"),
            MAX_SUPPORTED_VERSION
        );
        for table in [
            "users",
            "agents",
            "threads",
            "thread_messages",
            "settings",
            "teams",
            "team_members",
            "runs",
        ] {
            assert!(table_exists(&conn, table), "missing table {table}");
        }
        // Repaired columns must exist.
        let cols = schema_snapshot(&conn).expect("snapshot");
        let agents = cols.get("table agents").expect("agents ddl");
        assert!(agents.contains("mcp_servers"), "{agents}");
        assert!(agents.contains("capabilities_json"), "{agents}");
        assert!(agents.contains("visibility"), "{agents}");
        assert!(agents.contains("origin"), "{agents}");
        assert!(agents.contains("bao_scope"), "{agents}");
        let bao_tasks = cols.get("table bao_tasks").expect("bao_tasks ddl");
        assert!(bao_tasks.contains("run_id"), "{bao_tasks}");
        assert!(bao_tasks.contains("step_role"), "{bao_tasks}");
        assert!(bao_tasks.contains("step_no"), "{bao_tasks}");
        let threads = cols.get("table threads").expect("threads ddl");
        assert!(threads.contains("project_id"), "{threads}");
        assert!(threads.contains("workspace_dir"), "{threads}");
        assert!(cols.contains_key("index idx_threads_project"));
    }

    #[test]
    fn migration_032_replays_after_a_partial_upgrade() {
        let mut conn = memory_db();
        migrate_sqlite(&mut conn).expect("migrate");
        // Simulate a crash after the columns were added but before the
        // watermark advanced: rewind to 31 and replay 032.
        conn.execute("UPDATE _schema_version SET version = 31", [])
            .expect("rewind");
        let report = migrate_sqlite(&mut conn).expect("replay 032");
        assert_eq!(report.from, 31);
        assert_eq!(report.to, MAX_SUPPORTED_VERSION);
        assert_eq!(report.applied, vec![32]);
        assert_eq!(
            current_version(&conn).expect("version"),
            MAX_SUPPORTED_VERSION
        );
    }

    #[test]
    fn second_run_is_a_no_op() {
        let mut conn = memory_db();
        migrate_sqlite(&mut conn).expect("first");
        let report = migrate_sqlite(&mut conn).expect("second");
        assert!(report.is_empty(), "{report:?}");
        assert_eq!(report.from, MAX_SUPPORTED_VERSION);
    }

    #[test]
    fn refuses_a_newer_watermark() {
        let mut conn = memory_db();
        migrate_sqlite(&mut conn).expect("migrate");
        conn.execute(
            "UPDATE _schema_version SET version = ?1",
            [MAX_SUPPORTED_VERSION + 1],
        )
        .expect("bump");
        let err = migrate_sqlite(&mut conn).expect_err("must refuse");
        assert_eq!(err.code(), "BACKUP_SCHEMA_INCOMPATIBLE");
    }

    #[test]
    fn ensure_column_is_idempotent() {
        let conn = memory_db();
        conn.execute_batch("CREATE TABLE t (a TEXT)")
            .expect("create");
        ensure_column(&conn, "t", "b", "TEXT").expect("add");
        ensure_column(&conn, "t", "b", "TEXT").expect("add twice");
        ensure_column(&conn, "missing", "c", "TEXT").expect("missing table is a no-op");
    }
}
