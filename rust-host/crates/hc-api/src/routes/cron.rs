//! Cron job management (`/api/agents/{agent_id}/cron`).
//!
//! The host owns the schedule (`hc-cron`); the job body is an agent turn executed
//! through the pipeline. Job JSON mirrors `cron` router fields.

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::Json;
use hc_cron::repo::{self, NewCronJob};
use hc_cron::{next_run_at, reschedule, Schedule};
use hc_db::{agents, sessions};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

fn locale(headers: &HeaderMap) -> &'static str {
    hc_auth::owner::resolve_locale_from_header(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

fn agent_or_404(state: &AppState, agent_id: &str, lang: &'static str) -> Result<(), ApiError> {
    let present = state.db.with(|conn| agents::get(conn, agent_id))?.is_some();
    if present {
        Ok(())
    } else {
        Err(ApiError::code(lang, "AGENT_NOT_FOUND", "agent not found"))
    }
}

pub async fn list_jobs(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Vec<Value>>, ApiError> {
    let lang = locale(&headers);
    agent_or_404(&state, &agent_id, lang)?;
    let jobs = state
        .db
        .with(|conn| repo::list_for_agent(conn, &agent_id))?;
    Ok(Json(
        jobs.iter().map(hc_cron::scheduler::job_json).collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct CreateJobBody {
    pub name: String,
    pub schedule_spec: String,
    pub prompt: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub fresh_thread: Option<bool>,
    #[serde(default)]
    pub task_type: Option<String>,
}

pub async fn create_job(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<CreateJobBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let lang = locale(&headers);
    agent_or_404(&state, &agent_id, lang)?;
    // Validate the expression before inserting: a bad spec must not become a row
    // the scheduler has to skip forever.
    Schedule::parse(&body.schedule_spec)?;
    let timezone = body
        .timezone
        .clone()
        .unwrap_or_else(|| state.config.default_timezone.clone());
    let owner_id = state.owner.id;
    let session_key = sessions::dashboard_key(&agent_id, owner_id);
    let cron_id = hc_core::ids::new_ulid();
    let next = next_run_at(&body.schedule_spec, &timezone, hc_core::now_secs())?;
    let task_type = match body.task_type.as_deref() {
        Some("text") => "text",
        _ => "agent",
    };
    state.db.with(|conn| {
        repo::create(
            conn,
            &NewCronJob {
                cron_id: &cron_id,
                agent_id: &agent_id,
                user_id: owner_id,
                name: body.name.trim(),
                schedule_spec: body.schedule_spec.trim(),
                prompt: &body.prompt,
                session_key: &session_key,
                model: body.model.as_deref(),
                timezone: &timezone,
                next_run_at: next,
                fresh_thread: body.fresh_thread.unwrap_or(false),
                task_type,
            },
        )?;
        Ok(())
    })?;
    let job = state
        .db
        .with(|conn| repo::get(conn, &cron_id))?
        .ok_or_else(|| ApiError::code(lang, "NOT_FOUND", "job vanished"))?;
    Ok((
        StatusCode::CREATED,
        Json(hc_cron::scheduler::job_json(&job)),
    ))
}

#[derive(Debug, Default, Deserialize)]
pub struct PatchJobBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub schedule_spec: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub timezone: Option<String>,
}

pub async fn patch_job(
    State(state): State<AppState>,
    Path((_agent_id, cron_id)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<PatchJobBody>,
) -> Result<Json<Value>, ApiError> {
    let lang = locale(&headers);
    let job = state
        .db
        .with(|conn| repo::get(conn, &cron_id))?
        .ok_or_else(|| ApiError::code(lang, "NOT_FOUND", "cron job not found"))?;
    if let Some(spec) = &body.schedule_spec {
        Schedule::parse(spec)?;
    }
    state.db.with(|conn| {
        let mut sets: Vec<&str> = Vec::new();
        let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(name) = &body.name {
            sets.push("name = ?");
            values.push(Box::new(name.clone()));
        }
        if let Some(spec) = &body.schedule_spec {
            sets.push("schedule_spec = ?");
            values.push(Box::new(spec.trim().to_string()));
        }
        if let Some(prompt) = &body.prompt {
            sets.push("prompt = ?");
            values.push(Box::new(prompt.clone()));
        }
        if let Some(model) = &body.model {
            sets.push("model = ?");
            values.push(Box::new(model.clone()));
        }
        if let Some(timezone) = &body.timezone {
            sets.push("timezone = ?");
            values.push(Box::new(timezone.clone()));
        }
        if let Some(enabled) = body.enabled {
            sets.push("enabled = ?");
            values.push(Box::new(i64::from(enabled)));
        }
        if sets.is_empty() {
            return Ok(());
        }
        sets.push("updated_at = ?");
        values.push(Box::new(hc_core::now_secs()));
        values.push(Box::new(cron_id.clone()));
        let sql = format!("UPDATE cron_jobs SET {} WHERE cron_id = ?", sets.join(", "));
        let params: Vec<&dyn rusqlite::ToSql> = values.iter().map(|v| v.as_ref()).collect();
        conn.execute(&sql, params.as_slice())
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        Ok(())
    })?;
    // Recompute the next fire when the rule or the zone changed.
    if body.schedule_spec.is_some() || body.timezone.is_some() {
        let refreshed = state
            .db
            .with(|conn| repo::get(conn, &cron_id))?
            .unwrap_or(job);
        state
            .db
            .with(|conn| reschedule(conn, &refreshed, hc_core::now_secs()))?;
    }
    let updated = state
        .db
        .with(|conn| repo::get(conn, &cron_id))?
        .ok_or_else(|| ApiError::code(lang, "NOT_FOUND", "cron job not found"))?;
    Ok(Json(hc_cron::scheduler::job_json(&updated)))
}

pub async fn delete_job(
    State(state): State<AppState>,
    Path((_agent_id, cron_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let lang = locale(&headers);
    let removed = state.db.with(|conn| repo::delete(conn, &cron_id))?;
    if removed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::code(lang, "NOT_FOUND", "cron job not found"))
    }
}

/// `POST /cron/{cron_id}/run` — pull the next fire to "now" and let the scheduler
/// claim it on the next tick, so manual runs share the same dedupe path.
pub async fn run_now(
    State(state): State<AppState>,
    Path((_agent_id, cron_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let lang = locale(&headers);
    let now = hc_core::now_secs();
    let present = state
        .db
        .with(|conn| repo::set_next_run(conn, &cron_id, Some(now)))?;
    let _ = present;
    let job = state
        .db
        .with(|conn| repo::get(conn, &cron_id))?
        .ok_or_else(|| ApiError::code(lang, "NOT_FOUND", "cron job not found"))?;
    Ok(Json(json!({
        "ok": true,
        "cron_id": job.cron_id,
        "next_run_at": job.next_run_at,
    })))
}

/// Runs history for one job (`cron_runs`), newest first.
pub async fn list_runs(
    State(state): State<AppState>,
    Path((_agent_id, cron_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT run_id, status, attempt, started_at, finished_at, duration_ms, error,
                        trigger_kind
                 FROM cron_runs WHERE cron_id = ?1 ORDER BY started_at DESC LIMIT 50",
            )
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        let items = stmt
            .query_map([&cron_id], |row| {
                Ok(json!({
                    "run_id": row.get::<_, String>(0)?,
                    "status": row.get::<_, String>(1)?,
                    "attempt": row.get::<_, i64>(2)?,
                    "started_at": row.get::<_, i64>(3)?,
                    "finished_at": row.get::<_, Option<i64>>(4)?,
                    "duration_ms": row.get::<_, Option<i64>>(5)?,
                    "error": row.get::<_, Option<String>>(6)?,
                    "trigger_kind": row.get::<_, Option<String>>(7)?,
                }))
            })
            .map_err(|err| hc_core::Error::db(err.to_string()))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        Ok(items)
    })?;
    Ok(Json(json!({ "ok": true, "items": rows })))
}

/// Counters for `/api/agents/{id}/status` (`cron_jobs`).
pub fn job_count(conn: &rusqlite::Connection, agent_id: &str) -> hc_core::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM cron_jobs WHERE agent_id = ?1 AND enabled = 1",
        [agent_id],
        |row| row.get(0),
    )
    .map_err(|err| hc_core::Error::db(err.to_string()))
}

/// Shape used by `agent_status.cron_jobs`.
pub fn status_jobs(conn: &rusqlite::Connection, agent_id: &str) -> hc_core::Result<Vec<Value>> {
    let jobs = repo::list_for_agent(conn, agent_id)?;
    Ok(jobs
        .iter()
        .map(|job| {
            json!({
                "cron_id": job.cron_id,
                "name": job.name,
                "schedule_spec": job.schedule_spec,
                "enabled": job.enabled,
                "next_run_at": job.next_run_at,
                "last_status": job.last_status,
            })
        })
        .collect())
}
