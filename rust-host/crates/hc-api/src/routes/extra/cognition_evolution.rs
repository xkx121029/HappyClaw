//! 认知层、进化层、宝计划/台账与专家能力登记的路由。
//!
//! 形状照抄 Python 宿主（`api/routers/cognition.py`、`evolution.py`、
//! `bao/routes_plan.py`、`agent_capabilities.py`）。能真实读写控制面 SQLite 的
//! 一律真实现：
//!
//! * `GET/POST /api/bao/runs`、`GET /api/bao/runs/{run_id}`、
//!   `POST /api/bao/runs/ack` 直接读写 `runs` 表；
//! * `GET/PATCH /api/agents/{agent_id}/capabilities`、
//!   `POST /api/agents/{agent_id}/{promote,demote}`、
//!   `POST /api/agents/promotion/scan` 读写 `agents` 的
//!   `capabilities_json` / `visibility` / `origin`。
//!
//! 认知与进化子系统的引擎（`infra/cognition/*`、`infra/evolution/*`）是
//! Python 智能核心，本宿主没有对应实现，以及宝的计划生成与派发
//! （`POST /api/bao/{plan,runs,teams/from-plan}`）需要 harness 运行时，
//! 一律返回明确的 `HOST_NOT_IMPLEMENTED`，不返回 404、不伪造数据。

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_db::agents::AgentPatch;
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::routes::agent_extras::agent_row;
use crate::state::AppState;

/// `db.with()` 闭包要求 `hc_core::Error`，SQLite 错误统一走这里映射。
fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

pub fn router() -> Router<AppState> {
    Router::new()
        // ── 认知层（infra/cognition/*，Python 智能核心）────────────────────
        .route("/api/cognition/status", get(cognition_not_implemented))
        .route(
            "/api/cognition/capabilities",
            get(cognition_not_implemented),
        )
        .route("/api/cognition/think", post(cognition_not_implemented))
        .route("/api/cognition/plan", post(cognition_not_implemented))
        .route("/api/cognition/plans", get(cognition_not_implemented))
        .route(
            "/api/cognition/plans/{plan_id}",
            get(cognition_not_implemented),
        )
        .route("/api/cognition/plan/track", post(cognition_not_implemented))
        .route(
            "/api/cognition/plan/replan",
            post(cognition_not_implemented),
        )
        .route("/api/cognition/remember", post(cognition_not_implemented))
        .route("/api/cognition/recall", post(cognition_not_implemented))
        .route(
            "/api/cognition/memory/reinforce",
            post(cognition_not_implemented),
        )
        .route("/api/cognition/learn", post(cognition_not_implemented))
        .route(
            "/api/cognition/consolidate",
            post(cognition_not_implemented),
        )
        .route("/api/cognition/knowledge", get(cognition_not_implemented))
        .route(
            "/api/cognition/knowledge/conflicts",
            get(cognition_not_implemented),
        )
        .route(
            "/api/cognition/knowledge/resolve",
            post(cognition_not_implemented),
        )
        .route(
            "/api/cognition/knowledge/revalidate",
            post(cognition_not_implemented),
        )
        .route(
            "/api/cognition/knowledge/questions",
            get(cognition_not_implemented),
        )
        .route(
            "/api/cognition/knowledge/rules",
            get(cognition_not_implemented),
        )
        .route(
            "/api/cognition/fusion/trust",
            get(cognition_not_implemented),
        )
        .route("/api/cognition/causal", post(cognition_not_implemented))
        .route("/api/cognition/memory", get(cognition_not_implemented))
        .route("/api/cognition/benchmarks", get(cognition_not_implemented))
        .route(
            "/api/cognition/benchmarks/trend",
            get(cognition_not_implemented),
        )
        .route("/api/cognition/benchmark", post(cognition_not_implemented))
        // ── 进化层（infra/evolution/*，Python 智能核心）────────────────────
        .route("/api/evolution/status", get(evolution_not_implemented))
        .route("/api/evolution/targets", get(evolution_not_implemented))
        .route(
            "/api/evolution/targets/content",
            get(evolution_not_implemented),
        )
        .route("/api/evolution/signals", get(evolution_not_implemented))
        .route(
            "/api/evolution/proposals",
            get(evolution_not_implemented).post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/proposals/{proposal_id}",
            get(evolution_not_implemented),
        )
        .route(
            "/api/evolution/proposals/{proposal_id}/evaluate",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/proposals/{proposal_id}/apply",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/proposals/{proposal_id}/revert",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/proposals/{proposal_id}/reject",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs",
            get(evolution_not_implemented).post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}",
            get(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/files",
            get(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/file",
            get(evolution_not_implemented).put(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/checks",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/diff",
            get(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/approve",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/discard",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/policy",
            get(evolution_not_implemented).patch(evolution_not_implemented),
        )
        .route("/api/evolution/issues", get(evolution_not_implemented))
        .route(
            "/api/evolution/issues/{issue_id}/claim",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/issues/{issue_id}/dismiss",
            post(evolution_not_implemented),
        )
        .route("/api/evolution/run-once", post(evolution_not_implemented))
        .route(
            "/api/evolution/eval/{proposal_id}",
            get(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/merge",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/build",
            post(evolution_not_implemented),
        )
        .route(
            "/api/evolution/code/jobs/{job_id}/promote",
            post(evolution_not_implemented),
        )
        .route("/api/evolution/versions", get(evolution_not_implemented))
        .route(
            "/api/evolution/versions/{version}/rollback",
            post(evolution_not_implemented),
        )
        // ── 宝计划与台账（bao/routes_plan.py）──────────────────────────────
        .route("/api/bao/plan", post(bao_plan))
        .route("/api/bao/teams/from-plan", post(bao_team_from_plan))
        .route("/api/bao/runs", get(list_runs).post(bao_run_create))
        .route("/api/bao/runs/{run_id}", get(get_run))
        .route("/api/bao/runs/ack", post(acknowledge_runs))
        // ── 专家能力登记（agent_capabilities.py）──────────────────────────
        .route(
            "/api/agents/{agent_id}/capabilities",
            get(get_capabilities).patch(update_capabilities),
        )
        .route("/api/agents/{agent_id}/promote", post(promote_agent))
        .route("/api/agents/{agent_id}/demote", post(demote_agent))
        .route("/api/agents/promotion/scan", post(scan_promotion))
}

async fn cognition_not_implemented() -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "认知层由 Python 智能核心提供（infra/cognition），本宿主未实现，请使用 Python 宿主或等待 sidecar 代理接入",
    ))
}

async fn evolution_not_implemented() -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "进化层由 Python 智能核心提供（infra/evolution），本宿主未实现，请使用 Python 宿主或等待 sidecar 代理接入",
    ))
}

async fn bao_plan() -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "宝计划生成需要 Python harness 运行时（能力打分与派发），本宿主未实现",
    ))
}

async fn bao_run_create() -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "宝执行计划需要 Python harness 运行时（真实执行一轮对话），本宿主未实现",
    ))
}

async fn bao_team_from_plan() -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "宝组建团队需要 Python harness 运行时（智能体注册与派发），本宿主未实现",
    ))
}

#[derive(Debug, Deserialize)]
pub struct RunAckBody {
    #[serde(default)]
    ids: Vec<String>,
}

/// `runs.py::RunRow::to_dict`。
fn run_to_json(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let plan_json: String = row.get("plan_json")?;
    let plan: Value = serde_json::from_str(&plan_json).unwrap_or_else(|_| json!({}));
    Ok(json!({
        "run_id": row.get::<_, String>("run_id")?,
        "user_id": row.get::<_, i64>("user_id")?,
        "scope": row.get::<_, String>("scope")?,
        "project_id": row.get::<_, Option<String>>("project_id")?,
        "requirement": row.get::<_, String>("requirement")?,
        "mode": row.get::<_, String>("mode")?,
        "plan": plan,
        "team_id": row.get::<_, Option<String>>("team_id")?,
        "status": row.get::<_, String>("status")?,
        "result_text": row.get::<_, Option<String>>("result_text")?,
        "error_text": row.get::<_, Option<String>>("error_text")?,
        "created_at": row.get::<_, i64>("created_at")?,
        "updated_at": row.get::<_, i64>("updated_at")?,
        "completed_at": row.get::<_, Option<i64>>("completed_at")?,
        "acknowledged_at": row.get::<_, Option<i64>>("acknowledged_at")?,
    }))
}

pub async fn list_runs(
    State(state): State<AppState>,
    Query(params): Query<RunListQuery>,
) -> Result<Json<Value>, ApiError> {
    let user_id = state.owner.id;
    let limit = params.limit.clamp(1, 200);
    let rows: Vec<Value> = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT * FROM runs WHERE user_id = ?1 \
                 ORDER BY created_at DESC, run_id DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(rusqlite::params![user_id, limit], run_to_json)
            .map_err(db_err)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)
    })?;
    let unread: i64 = state.db.with(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM runs WHERE user_id = ?1 \
             AND status IN ('done', 'failed') AND acknowledged_at IS NULL",
            [user_id],
            |row| row.get(0),
        )
        .map_err(db_err)
    })?;
    Ok(Json(json!({
        "updated_at": hc_core::now_secs(),
        "runs": rows,
        "unread": unread,
    })))
}

#[derive(Debug, Deserialize)]
pub struct RunListQuery {
    #[serde(default = "default_run_limit")]
    limit: i64,
}

fn default_run_limit() -> i64 {
    50
}

pub async fn get_run(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let user_id = state.owner.id;
    let run = state.db.with(|conn| {
        conn.query_row(
            "SELECT * FROM runs WHERE run_id = ?1 AND user_id = ?2",
            rusqlite::params![run_id, user_id],
            run_to_json,
        )
        .optional()
        .map_err(db_err)
    })?;
    let Some(run) = run else {
        return Err(ApiError::code_zh("NOT_FOUND", "run not found"));
    };
    Ok(Json(run))
}

pub async fn acknowledge_runs(
    State(state): State<AppState>,
    Json(body): Json<RunAckBody>,
) -> Result<Json<Value>, ApiError> {
    let user_id = state.owner.id;
    let ids: Vec<String> = body.ids.into_iter().filter(|id| !id.is_empty()).collect();
    let acknowledged = state.db.with(|conn| {
        if ids.is_empty() {
            return Ok(0);
        }
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!(
            "UPDATE runs SET acknowledged_at = ?1 \
             WHERE user_id = ?2 AND run_id IN ({placeholders}) \
             AND status IN ('done', 'failed') AND acknowledged_at IS NULL"
        );
        let mut params: Vec<Box<dyn rusqlite::ToSql>> =
            vec![Box::new(hc_core::now_secs()), Box::new(user_id)];
        for id in &ids {
            params.push(Box::new(id.clone()));
        }
        let refs: Vec<&dyn rusqlite::ToSql> = params.iter().map(|value| value.as_ref()).collect();
        conn.execute(&sql, refs.as_slice()).map_err(db_err)
    })?;
    Ok(Json(json!({ "ok": true, "acknowledged": acknowledged })))
}

// ── 专家能力登记 ──────────────────────────────────────────────────────────

fn capabilities_payload(row: &hc_db::agents::AgentRow) -> Value {
    json!({
        "agent_id": row.agent_id,
        "name": row.name,
        "capabilities": hc_db::agents::capabilities_for_row(row),
        "visibility": row
            .visibility
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("library"),
        "origin": row
            .origin
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("manual"),
        "kind": row.kind,
        "bao_scope": row.bao_scope,
    })
}

pub async fn get_capabilities(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(capabilities_payload(&row)))
}

#[derive(Debug, Deserialize)]
pub struct CapabilitiesBody {
    #[serde(default)]
    domains: Vec<String>,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default)]
    skills: Vec<String>,
    #[serde(default = "default_tier")]
    model_tier: String,
    #[serde(default)]
    io: Option<Map<String, Value>>,
    visibility: Option<String>,
    origin: Option<String>,
}

fn default_tier() -> String {
    "standard".to_string()
}

pub async fn update_capabilities(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<CapabilitiesBody>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    if body.domains.is_empty() {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "capabilities need at least one domain",
        ));
    }
    let raw = json!({
        "domains": body.domains,
        "tools": body.tools,
        "skills": body.skills,
        "model_tier": if matches!(body.model_tier.as_str(), "cheap" | "standard" | "strong") {
            body.model_tier.clone()
        } else {
            "standard".to_string()
        },
        "io": body.io.unwrap_or_else(|| Map::new()),
    });
    let capabilities_json = serde_json::to_string(&raw)
        .map_err(|err| ApiError::code_zh("INTERNAL_ERROR", err.to_string()))?;
    let updated = state.db.with(|conn| {
        hc_db::agents::update(
            conn,
            &agent_id,
            &AgentPatch {
                capabilities_json: Some(capabilities_json),
                visibility: body.visibility.clone(),
                origin: body.origin.clone(),
                ..AgentPatch::default()
            },
        )?;
        hc_db::agents::get(conn, &agent_id)
    })?;
    let Some(row) = updated else {
        return Err(ApiError::code_zh(
            "AGENT_NOT_FOUND",
            format!("agent {agent_id:?} not found"),
        ));
    };
    Ok(Json(capabilities_payload(&row)))
}

/// `promotion.py::set_visibility`：promote → library/promoted，demote → run/generated。
pub async fn promote_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    set_visibility(&state, &agent_id, "library", "promoted")?;
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(capabilities_payload(&row)))
}

pub async fn demote_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    set_visibility(&state, &agent_id, "run", "generated")?;
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(capabilities_payload(&row)))
}

fn set_visibility(
    state: &AppState,
    agent_id: &str,
    visibility: &str,
    origin: &str,
) -> hc_core::Result<()> {
    state.db.with(|conn| {
        conn.execute(
            "UPDATE agents SET visibility = ?1, origin = ?2, updated_at = ?3 WHERE agent_id = ?4",
            rusqlite::params![visibility, origin, hc_core::now_secs(), agent_id],
        )
        .map_err(db_err)?;
        Ok(())
    })
}

/// `promotion.py::scan_promotions` + `scan_demotions`。
pub async fn scan_promotion(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let user_id = state.owner.id;
    let (promoted, demoted) = state.db.with(|conn| {
        let now = hc_core::now_secs();
        let since = now - 30 * 86400;
        let mut promoted: Vec<String> = Vec::new();
        let mut stmt = conn
            .prepare(
                "SELECT agent_id FROM agents WHERE origin = 'generated' AND visibility = 'run' \
                 AND user_id = ?1",
            )
            .map_err(db_err)?;
        let candidates: Vec<String> = stmt
            .query_map([user_id], |row| row.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        for agent_id in candidates {
            let (runs, done): (i64, i64) = conn
                .query_row(
                    "SELECT COUNT(DISTINCT COALESCE(run_id, id)) AS runs, \
                     SUM(CASE WHEN status = 'done' THEN 1 ELSE 0 END) AS done \
                     FROM bao_tasks WHERE agent_id = ?1 AND dispatched_at >= ?2",
                    rusqlite::params![agent_id, since],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?.unwrap_or(0))),
                )
                .map_err(db_err)
                .unwrap_or((0, 0));
            if runs >= 3 && runs > 0 && (done as f64 / runs as f64) >= 0.8 {
                conn.execute(
                    "UPDATE agents SET visibility = 'library', origin = 'promoted', updated_at = ?1 \
                     WHERE agent_id = ?2",
                    rusqlite::params![now, agent_id],
                )
                .map_err(db_err)?;
                promoted.push(agent_id);
            }
        }
        let cutoff = now - 90 * 86400;
        let mut demoted: Vec<String> = Vec::new();
        let mut stmt = conn
            .prepare(
                "SELECT agent_id FROM agents WHERE origin = 'promoted' AND visibility = 'library' \
                 AND user_id = ?1",
            )
            .map_err(db_err)?;
        let candidates: Vec<String> = stmt
            .query_map([user_id], |row| row.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        for agent_id in candidates {
            let last_used: i64 = conn
                .query_row(
                    "SELECT MAX(dispatched_at) AS last FROM bao_tasks WHERE agent_id = ?1",
                    [&agent_id],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .unwrap_or(None)
                .unwrap_or(0);
            if last_used < cutoff {
                conn.execute(
                    "UPDATE agents SET visibility = 'run', origin = 'generated', updated_at = ?1 \
                     WHERE agent_id = ?2",
                    rusqlite::params![now, agent_id],
                )
                .map_err(db_err)?;
                demoted.push(agent_id);
            }
        }
        Ok((promoted, demoted))
    })?;
    Ok(Json(json!({ "promoted": promoted, "demoted": demoted })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::Db;

    #[test]
    fn cognition_and_evolution_explicitly_report_the_missing_engine() {
        let cognition = futures::executor::block_on(cognition_not_implemented());
        assert_eq!(cognition.err().expect("error").code, "HOST_NOT_IMPLEMENTED");
        let evolution = futures::executor::block_on(evolution_not_implemented());
        assert_eq!(evolution.err().expect("error").code, "HOST_NOT_IMPLEMENTED");
    }

    #[test]
    fn bao_write_plan_routes_are_explicit() {
        let plan = futures::executor::block_on(bao_plan());
        assert_eq!(plan.err().expect("error").code, "HOST_NOT_IMPLEMENTED");
        let run = futures::executor::block_on(bao_run_create());
        assert_eq!(run.err().expect("error").code, "HOST_NOT_IMPLEMENTED");
        let team = futures::executor::block_on(bao_team_from_plan());
        assert_eq!(team.err().expect("error").code, "HOST_NOT_IMPLEMENTED");
    }

    #[test]
    fn run_ledger_roundtrip() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            conn.execute(
                "INSERT INTO runs(run_id, user_id, scope, requirement, mode, plan_json, status, \
                 created_at, updated_at) VALUES ('r1', 7, 'global', 'req', 'single', '{}', 'done', \
                 100, 100)",
                [],
            )
            .map_err(db_err)?;
            conn.execute(
                "INSERT INTO runs(run_id, user_id, scope, requirement, mode, plan_json, status, \
                 created_at, updated_at) VALUES ('r2', 7, 'global', 'req2', 'single', '{}', \
                 'failed', 101, 101)",
                [],
            )
            .map_err(db_err)?;
            Ok(())
        })
        .expect("insert");
        let runs = db
            .with(|conn| {
                let mut stmt = conn
                    .prepare(
                        "SELECT * FROM runs WHERE user_id = ?1 ORDER BY created_at DESC, run_id DESC LIMIT 50",
                    )
                    .map_err(db_err)?;
                let rows = stmt.query_map([7], run_to_json).map_err(db_err)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()
                    .map_err(db_err)
            })
            .expect("list");
        assert_eq!(runs.len(), 2);
        let unread: i64 = db
            .with(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM runs WHERE user_id = ?1 \
                     AND status IN ('done', 'failed') AND acknowledged_at IS NULL",
                    [7],
                    |row| row.get(0),
                )
                .map_err(db_err)
            })
            .expect("count");
        assert_eq!(unread, 2);
        let acknowledged = db
            .with(|conn| {
                let placeholders = "?, ?";
                let sql = format!(
                    "UPDATE runs SET acknowledged_at = ?1 WHERE user_id = ?2 AND run_id IN ({placeholders}) \
                     AND status IN ('done', 'failed') AND acknowledged_at IS NULL"
                );
                conn.execute(&sql, rusqlite::params![1000, 7, "r1", "r2"]).map_err(db_err)
            })
            .expect("ack");
        assert_eq!(acknowledged, 2);
    }

    #[test]
    fn capabilities_payload_falls_back_to_inferred_domains() {
        let row = hc_db::agents::AgentRow {
            agent_id: "a1".to_string(),
            name: "代码专家".to_string(),
            description: None,
            template_name: None,
            capabilities_json: None,
            visibility: None,
            origin: None,
            bao_scope: None,
            ..test_row()
        };
        let payload = capabilities_payload(&row);
        assert_eq!(payload["visibility"], "library");
        assert_eq!(payload["origin"], "manual");
        assert_eq!(payload["capabilities"]["domains"][0], "coding");
    }

    fn test_row() -> hc_db::agents::AgentRow {
        hc_db::agents::AgentRow {
            id: 1,
            agent_id: String::new(),
            user_id: Some(1),
            name: String::new(),
            description: None,
            persona_mbti: None,
            default_model: None,
            system_prompt: None,
            enabled: true,
            config_json: None,
            last_state: None,
            last_error: None,
            icon: None,
            template_name: None,
            icon_name: None,
            icon_url: None,
            color: None,
            skill_package_ids: None,
            knowledge_base_ids: None,
            mcp_servers: None,
            published_expert_id: None,
            welcome_message: None,
            is_shared: false,
            kind: "expert".to_string(),
            capabilities_json: None,
            visibility: None,
            origin: None,
            bao_scope: None,
            created_at: 0,
            updated_at: 0,
        }
    }
}
