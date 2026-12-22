//! `cron_jobs` / `cron_runs` repository.
//!
//! The columns are the ones migration 031/032 left behind: `next_run_at`,
//! `run_lease_owner`/`run_lease_token`/`run_lease_until`, `consecutive_failures`,
//! `max_retries`, `retry_backoff_seconds`, `catch_up_misses`.

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};

use crate::map_db_err;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronJob {
    pub cron_id: String,
    pub agent_id: String,
    pub user_id: i64,
    pub name: String,
    pub schedule_spec: String,
    pub prompt: String,
    pub session_key: String,
    pub model: Option<String>,
    pub timezone: String,
    pub fresh_thread: bool,
    pub task_type: String,
    pub enabled: bool,
    pub last_run_at: Option<i64>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub next_run_at: Option<i64>,
    pub max_retries: i64,
    pub retry_backoff_seconds: i64,
    pub catch_up_misses: bool,
    pub consecutive_failures: i64,
    pub mcp_servers: String,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLUMNS: &str =
    "cron_id, agent_id, user_id, name, schedule_spec, prompt, session_key, model, \
                       timezone, fresh_thread, task_type, enabled, last_run_at, last_status, \
                       last_error, next_run_at, max_retries, retry_backoff_seconds, \
                       catch_up_misses, consecutive_failures, mcp_servers, created_at, updated_at";

fn row_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<CronJob> {
    Ok(CronJob {
        cron_id: row.get(0)?,
        agent_id: row.get(1)?,
        user_id: row.get(2)?,
        name: row.get(3)?,
        schedule_spec: row.get(4)?,
        prompt: row.get(5)?,
        session_key: row.get(6)?,
        model: row.get(7)?,
        timezone: row.get::<_, Option<String>>(8)?.unwrap_or_default(),
        fresh_thread: row.get::<_, Option<i64>>(9)?.unwrap_or(0) != 0,
        task_type: row
            .get::<_, Option<String>>(10)?
            .unwrap_or_else(|| "agent".to_string()),
        enabled: row.get::<_, Option<i64>>(11)?.unwrap_or(1) != 0,
        last_run_at: row.get(12)?,
        last_status: row.get(13)?,
        last_error: row.get(14)?,
        next_run_at: row.get(15)?,
        max_retries: row.get::<_, Option<i64>>(16)?.unwrap_or(0),
        retry_backoff_seconds: row.get::<_, Option<i64>>(17)?.unwrap_or(60),
        catch_up_misses: row.get::<_, Option<i64>>(18)?.unwrap_or(0) != 0,
        consecutive_failures: row.get::<_, Option<i64>>(19)?.unwrap_or(0),
        mcp_servers: row
            .get::<_, Option<String>>(20)?
            .unwrap_or_else(|| "[]".to_string()),
        created_at: row.get(21)?,
        updated_at: row.get(22)?,
    })
}

pub fn list_for_agent(conn: &Connection, agent_id: &str) -> Result<Vec<CronJob>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM cron_jobs WHERE agent_id = ?1 ORDER BY created_at ASC"
        ))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([agent_id], |row| row_from(row))
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

pub fn get(conn: &Connection, cron_id: &str) -> Result<Option<CronJob>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM cron_jobs WHERE cron_id = ?1"),
        [cron_id],
        |row| row_from(row),
    )
    .optional()
    .map_err(map_db_err)
}

pub struct NewCronJob<'a> {
    pub cron_id: &'a str,
    pub agent_id: &'a str,
    pub user_id: i64,
    pub name: &'a str,
    pub schedule_spec: &'a str,
    pub prompt: &'a str,
    pub session_key: &'a str,
    pub model: Option<&'a str>,
    pub timezone: &'a str,
    pub next_run_at: Option<i64>,
    pub fresh_thread: bool,
    pub task_type: &'a str,
}

pub fn create(conn: &Connection, job: &NewCronJob<'_>) -> Result<()> {
    let now = hc_core::now_secs();
    conn.execute(
        "INSERT INTO cron_jobs (cron_id, agent_id, user_id, name, schedule_spec, prompt,
                                session_key, model, timezone, fresh_thread, task_type, enabled,
                                next_run_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12, ?13, ?13)",
        rusqlite::params![
            job.cron_id,
            job.agent_id,
            job.user_id,
            job.name,
            job.schedule_spec,
            job.prompt,
            job.session_key,
            job.model,
            job.timezone,
            i64::from(job.fresh_thread),
            job.task_type,
            job.next_run_at,
            now
        ],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn set_enabled(conn: &Connection, cron_id: &str, enabled: bool) -> Result<bool> {
    let changed = conn
        .execute(
            "UPDATE cron_jobs SET enabled = ?1, updated_at = ?2 WHERE cron_id = ?3",
            rusqlite::params![i64::from(enabled), hc_core::now_secs(), cron_id],
        )
        .map_err(map_db_err)?;
    Ok(changed > 0)
}

pub fn set_next_run(conn: &Connection, cron_id: &str, next_run_at: Option<i64>) -> Result<()> {
    conn.execute(
        "UPDATE cron_jobs SET next_run_at = ?1, updated_at = ?2 WHERE cron_id = ?3",
        rusqlite::params![next_run_at, hc_core::now_secs(), cron_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn delete(conn: &Connection, cron_id: &str) -> Result<bool> {
    let removed = conn
        .execute("DELETE FROM cron_jobs WHERE cron_id = ?1", [cron_id])
        .map_err(map_db_err)?;
    Ok(removed > 0)
}

/// Jobs whose `next_run_at` has passed and whose lease is free.
pub fn due(conn: &Connection, now: i64, limit: u32) -> Result<Vec<CronJob>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM cron_jobs
             WHERE enabled = 1
               AND (next_run_at IS NULL OR next_run_at <= ?1)
               AND (run_lease_until IS NULL OR run_lease_until <= ?1)
             ORDER BY COALESCE(next_run_at, 0) ASC
             LIMIT ?2"
        ))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![now, limit.clamp(1, 100)], |row| {
            row_from(row)
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

/// Take the run lease. Returns false when another host won the race.
pub fn claim(
    conn: &Connection,
    cron_id: &str,
    owner: &str,
    token: &str,
    lease_until: i64,
) -> Result<bool> {
    let changed = conn
        .execute(
            "UPDATE cron_jobs
             SET run_lease_owner = ?1, run_lease_token = ?2, run_lease_until = ?3
             WHERE cron_id = ?4
               AND (run_lease_until IS NULL OR run_lease_until <= ?5)",
            rusqlite::params![owner, token, lease_until, cron_id, hc_core::now_secs()],
        )
        .map_err(map_db_err)?;
    Ok(changed > 0)
}

pub fn release(conn: &Connection, cron_id: &str, token: &str) -> Result<()> {
    conn.execute(
        "UPDATE cron_jobs SET run_lease_owner = NULL, run_lease_token = NULL,
                             run_lease_until = NULL
         WHERE cron_id = ?1 AND run_lease_token = ?2",
        rusqlite::params![cron_id, token],
    )
    .map_err(map_db_err)?;
    Ok(())
}

/// Record the outcome of a run and schedule the next one.
pub fn finish_run(
    conn: &Connection,
    job: &CronJob,
    status: &str,
    error: Option<&str>,
    next_run_at: Option<i64>,
) -> Result<()> {
    let now = hc_core::now_secs();
    let failures = if status == "succeeded" {
        0
    } else {
        job.consecutive_failures + 1
    };
    conn.execute(
        "UPDATE cron_jobs
         SET last_run_at = ?1, last_status = ?2, last_error = ?3, next_run_at = ?4,
             consecutive_failures = ?5, updated_at = ?1,
             run_lease_owner = NULL, run_lease_token = NULL, run_lease_until = NULL
         WHERE cron_id = ?6",
        rusqlite::params![now, status, error, next_run_at, failures, job.cron_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

/// Insert the `cron_runs` audit row for a claim.
pub fn insert_run(
    conn: &Connection,
    run_id: &str,
    cron_id: &str,
    scheduled_for: Option<i64>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO cron_runs(run_id, cron_id, trigger_kind, scheduled_for, status,
                               attempt, started_at, created_at)
         VALUES (?1, ?2, 'schedule', ?3, 'running', 1, ?4, ?4)",
        rusqlite::params![run_id, cron_id, scheduled_for, hc_core::now_secs()],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn finish_run_row(
    conn: &Connection,
    run_id: &str,
    status: &str,
    error: Option<&str>,
    duration_ms: i64,
) -> Result<()> {
    conn.execute(
        "UPDATE cron_runs SET status = ?1, error = ?2, finished_at = ?3, duration_ms = ?4
         WHERE run_id = ?5",
        rusqlite::params![status, error, hc_core::now_secs(), duration_ms, run_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn run_count(conn: &Connection, cron_id: &str) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM cron_runs WHERE cron_id = ?1",
        [cron_id],
        |row| row.get(0),
    )
    .map_err(map_db_err)
}
