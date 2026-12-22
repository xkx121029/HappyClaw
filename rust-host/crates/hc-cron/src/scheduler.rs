//! Scheduling shell: decide *which* jobs are due, claim them exactly once, and
//! record the outcome. The job body (an agent turn) is executed by the host.
//!
//! # Nodes and coordination
//!
//! Claiming is a single `UPDATE ... WHERE run_lease_until IS NULL OR <= now`, so
//! two hosts sharing a home cannot fire the same job twice. The lease has an
//! explicit expiry so a crashed host cannot wedge a job forever.
//!
//! # Missed runs
//!
//! When `catch_up_misses = 0` a job that was missed (host offline) fires once and
//! reschedules from *now*; when it is 1 the next run is computed from the slot that
//! was missed, so a daily job resumes its normal phase.

use hc_core::Result;
use hc_db::Db;
use rusqlite::Connection;
use tracing::{debug, warn};

use crate::repo::{self, CronJob};
use crate::schedule::{fixed_offset_seconds, Schedule};

/// Lease duration for a claimed run.
pub const DEFAULT_LEASE_SECONDS: i64 = 300;

/// One claimed run, ready to execute.
#[derive(Debug, Clone)]
pub struct ClaimedRun {
    pub run_id: String,
    pub job: CronJob,
    pub scheduled_for: Option<i64>,
    pub started_at_ms: i64,
}

/// Compute the next fire time for a job, honouring its timezone offset.
pub fn next_run_at(spec: &str, timezone: &str, from_ts: i64) -> Result<Option<i64>> {
    let schedule = Schedule::parse(spec)?;
    let offset = fixed_offset_seconds(timezone).unwrap_or(0);
    Ok(schedule
        .next_after(from_ts + offset)
        .map(|local_next| local_next - offset))
}

/// Claim every due job. `owner` identifies this host in `run_lease_owner`.
pub fn tick(db: &Db, owner: &str, now: i64, limit: u32) -> Result<Vec<ClaimedRun>> {
    let candidates = db.with(|conn| repo::due(conn, now, limit))?;
    let mut claimed = Vec::new();
    for job in candidates {
        let run_id = hc_core::ids::new_ulid();
        let token = hc_core::ids::new_ulid();
        let won = db.with(|conn| {
            repo::claim(
                conn,
                &job.cron_id,
                owner,
                &token,
                now + DEFAULT_LEASE_SECONDS,
            )
        })?;
        if !won {
            debug!(cron_id = %job.cron_id, "another host holds the cron lease");
            continue;
        }
        let scheduled_for = job.next_run_at;
        db.with(|conn| repo::insert_run(conn, &run_id, &job.cron_id, scheduled_for))?;
        claimed.push(ClaimedRun {
            run_id,
            job,
            scheduled_for,
            started_at_ms: now * 1000,
        });
    }
    Ok(claimed)
}

/// Record a finished run and schedule the next fire.
pub fn complete(
    db: &Db,
    run: &ClaimedRun,
    status: &str,
    error: Option<&str>,
    finished_at: i64,
) -> Result<()> {
    let duration_ms = (finished_at - run.started_at_ms / 1000).max(0) * 1000;
    let succeeded = status == "succeeded";
    let base = if run.job.catch_up_misses {
        run.scheduled_for.unwrap_or_else(|| finished_at)
    } else {
        finished_at
    };
    let next = if !succeeded
        && run.job.max_retries > 0
        && run.job.consecutive_failures < run.job.max_retries
    {
        // Retry sooner than the schedule: exponential in the failure count.
        let factor = 1i64 << run.job.consecutive_failures.min(6);
        Some(finished_at + run.job.retry_backoff_seconds.max(1) * factor)
    } else {
        next_run_at(&run.job.schedule_spec, &run.job.timezone, base)?
    };
    db.with(|conn| {
        repo::finish_run_row(conn, &run.run_id, status, error, duration_ms)?;
        repo::finish_run(conn, &run.job, status, error, next)
    })?;
    if !succeeded {
        warn!(
            cron_id = %run.job.cron_id,
            consecutive_failures = run.job.consecutive_failures + 1,
            "cron run failed"
        );
    }
    Ok(())
}

/// Recompute `next_run_at` for one job (after a create/edit).
pub fn reschedule(conn: &Connection, job: &CronJob, from_ts: i64) -> Result<Option<i64>> {
    let next = next_run_at(&job.schedule_spec, &job.timezone, from_ts)?;
    repo::set_next_run(conn, &job.cron_id, next)?;
    Ok(next)
}

/// JSON projection used by `/api/agents/{id}/cron` and `agent_status`.
pub fn job_json(job: &CronJob) -> serde_json::Value {
    serde_json::json!({
        "cron_id": job.cron_id,
        "agent_id": job.agent_id,
        "name": job.name,
        "schedule_spec": job.schedule_spec,
        "prompt": job.prompt,
        "session_key": job.session_key,
        "model": job.model,
        "timezone": job.timezone,
        "fresh_thread": job.fresh_thread,
        "task_type": job.task_type,
        "enabled": job.enabled,
        "last_run_at": job.last_run_at,
        "last_status": job.last_status,
        "last_error": job.last_error,
        "next_run_at": job.next_run_at,
        "max_retries": job.max_retries,
        "consecutive_failures": job.consecutive_failures,
        "mcp_servers": serde_json::from_str::<serde_json::Value>(&job.mcp_servers)
            .unwrap_or_else(|_| serde_json::Value::Array(Vec::new())),
        "created_at": job.created_at,
        "updated_at": job.updated_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::NewCronJob;
    use hc_db::{agents, users};

    fn seed(db: &Db, spec: &str, next_run_at: Option<i64>) -> String {
        db.with(|conn| {
            let user_id = users::create(conn, "u", "admin", None, "zh", "[]")?;
            agents::insert(conn, "a1", "A", None, None)?;
            let cron_id = "cron-1".to_string();
            repo::create(
                conn,
                &NewCronJob {
                    cron_id: &cron_id,
                    agent_id: "a1",
                    user_id,
                    name: "日报",
                    schedule_spec: spec,
                    prompt: "总结今天",
                    session_key: "a1:dashboard:1:dm",
                    model: None,
                    timezone: "Asia/Shanghai",
                    next_run_at,
                    fresh_thread: true,
                    task_type: "agent",
                },
            )?;
            Ok(cron_id)
        })
        .expect("seed")
    }

    #[test]
    fn next_run_uses_the_job_timezone() {
        // 2026-11-27T00:00:00Z → 08:00 in Shanghai; `0 9 * * *` fires at 09:00 local
        // which is 01:00Z the same day.
        let ts = 1_795_737_600;
        let next = next_run_at("0 9 * * *", "Asia/Shanghai", ts)
            .expect("parse")
            .expect("next");
        assert_eq!(next, ts + 3600);
        // UTC fires an hour later than Shanghai for the same wall-clock rule.
        let utc = next_run_at("0 9 * * *", "", ts)
            .expect("parse")
            .expect("next");
        assert_eq!(utc - next, 8 * 3600);
    }

    #[test]
    fn tick_claims_a_due_job_exactly_once() {
        let db = Db::open_in_memory().expect("open");
        let now = hc_core::now_secs();
        let cron_id = seed(&db, "*/5 * * * *", Some(now - 10));
        let first = tick(&db, "host-a", now, 10).expect("tick");
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].job.cron_id, cron_id);
        // Lease is held: a second tick (even from another owner) must not claim it.
        let second = tick(&db, "host-b", now + 1, 10).expect("tick");
        assert!(second.is_empty(), "{second:?}");
        // Complete the run: the lease is released and the next fire is scheduled.
        complete(&db, &first[0], "succeeded", None, now + 2).expect("complete");
        let job = db
            .with(|conn| repo::get(conn, &cron_id))
            .expect("get")
            .expect("job");
        assert_eq!(job.last_status.as_deref(), Some("succeeded"));
        assert_eq!(job.consecutive_failures, 0);
        assert!(job.next_run_at.expect("next") > now);
        assert_eq!(
            db.with(|conn| repo::run_count(conn, &cron_id))
                .expect("runs"),
            1
        );
        // Not due yet, so a tick one second before the next slot stays empty.
        let next_slot = job.next_run_at.expect("next");
        assert!(tick(&db, "host-a", next_slot - 1, 10)
            .expect("tick")
            .is_empty());
    }

    #[test]
    fn failure_retries_with_backoff_then_reschedules() {
        let db = Db::open_in_memory().expect("open");
        let now = hc_core::now_secs();
        let cron_id = seed(&db, "0 9 * * *", Some(now - 10));
        db.with(|conn| {
            conn.execute(
                "UPDATE cron_jobs SET max_retries = 1, retry_backoff_seconds = 30 WHERE cron_id = ?1",
                [&cron_id],
            )
            .map_err(crate::map_db_err)?;
            Ok(())
        })
        .expect("max_retries");
        let run = tick(&db, "host", now, 10).expect("tick");
        assert_eq!(run.len(), 1);
        complete(&db, &run[0], "failed", Some("provider down"), now).expect("complete");
        let job = db
            .with(|conn| repo::get(conn, &cron_id))
            .expect("get")
            .expect("job");
        assert_eq!(job.last_error.as_deref(), Some("provider down"));
        assert_eq!(job.consecutive_failures, 1);
        // Retry is scheduled 30 s out, not at the next 09:00.
        assert_eq!(job.next_run_at, Some(now + 30));
    }

    #[test]
    fn disabled_jobs_are_never_claimed() {
        let db = Db::open_in_memory().expect("open");
        let now = hc_core::now_secs();
        let cron_id = seed(&db, "* * * * *", Some(now - 5));
        db.with(|conn| repo::set_enabled(conn, &cron_id, false))
            .expect("disable");
        assert!(tick(&db, "host", now, 10).expect("tick").is_empty());
    }
}
