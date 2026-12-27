//! 内容侧元数据：专家、团队、项目、子代理目录、Bao 概览与派发
//!
//! 形状照抄 Python 宿主（`api/routers/experts.py`、`teams.py`、`projects.py`、
//! `subagents.py`、`api/routers/bao/*`）。能读库的一律读库：
//!
//! * 项目来自 `projects` 表，项目内会话来自 `threads.project_id`；
//! * 已发布专家来自 `published_experts` 表；
//! * 团队就是 `agents.kind = 'team'` 的行，成员名单来自团队工作区的
//!   `.happyclaw/manifest.json`（`infra/agents/teams/service.py`）；
//! * Bao 概览按真实 agent 行 + 该 agent 的真实会话拼出，`totals` 由数组求和。
//!
//! 本宿主没有的东西（远端专家市场、随包分发的子代理目录、团队模板文件、
//! Bao 的任务台账与派发器）返回空集合或明确的 `HOST_NOT_IMPLEMENTED`，
//! 不编造条目。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_db::agents::AgentRow;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::routes::compat::bao_settings;
use crate::state::AppState;

/// `bao/constants.py::DEFAULT_SESSION_LIMIT` / `MAX_SESSION_LIMIT`.
const DEFAULT_SESSION_LIMIT: u32 = 20;
const MAX_SESSION_LIMIT: u32 = 100;

/// `projects.py::list_project_threads` 的 `limit` 上界。
const PROJECT_THREAD_LIMIT: u32 = 500;

/// `infra/agents/teams/service.py::TEAM_AVATAR_URL`.
const TEAM_AVATAR_URL: &str = "/experts/avatars/team-host.svg";

/// `bao/constants.py::_BUSY_STATES`.
const BUSY_STATES: &[&str] = &["running", "working"];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/experts/hub", get(expert_hub))
        .route("/api/experts/hub/{expert_id}", get(expert_hub_item))
        .route("/api/experts/published/{expert_id}", get(published_expert))
        .route("/api/teams", get(list_teams))
        .route("/api/teams/template", get(team_template_files))
        .route("/api/teams/{team_id}", get(get_team))
        .route("/api/projects", get(list_projects))
        .route("/api/projects/{project_id}", get(get_project))
        .route("/api/projects/{project_id}/threads", get(project_threads))
        .route("/api/subagent-catalog", get(subagent_catalog))
        .route("/api/subagent-catalog/divisions", get(subagent_divisions))
        .route("/api/bao/overview", get(bao_overview))
        .route("/api/bao/route", post(bao_route))
        .route("/api/bao/dispatch", post(bao_dispatch))
        .route("/api/bao/chat", get(bao_chat))
        .route("/api/bao/tasks/ack", post(bao_tasks_ack))
}

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn not_found(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("NOT_FOUND", message)
}

/// `infra/utils/host_dirs.py::host_path_text` — 正斜杠，两个宿主报同一串。
fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|text| !text.is_empty())
}

fn is_team(row: &AgentRow) -> bool {
    row.kind == "team"
}

/// `snapshot.py::_visible_agent_rows` 的单用户版本：本人拥有的 + 共享的。
fn agent_visible(row: &AgentRow, owner_id: i64) -> bool {
    row.user_id == Some(owner_id) || row.user_id.is_none() || row.is_shared
}

/// `infra/agents/workspace/dir.py::workspace_dir_from_config` 的可读子集：
/// `config_json.workspace_dir` 优先，否则是创建时的默认 `{HAPPYCLAW_HOME}/agents/<id>`。
fn workspace_dir(state: &AppState, row: &AgentRow) -> PathBuf {
    let configured = row
        .config_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| {
            value
                .get("workspace_dir")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    match configured {
        Some(text) => PathBuf::from(text),
        None => state
            .config
            .layout
            .root()
            .join("agents")
            .join(&row.agent_id),
    }
}

// ── 专家市场 ────────────────────────────────────────────────────────────────

/// `GET /api/experts/hub`。卡片由远端市场提供，本宿主不代理市场，
/// 因此返回空列表而不是伪造商品。
pub async fn expert_hub() -> Json<Value> {
    Json(json!({ "items": [], "scenes": [] }))
}

/// `GET /api/experts/hub/{expert_id}`。没有市场就没有详情。
pub async fn expert_hub_item(
    AxumPath(expert_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    Err(not_found(format!(
        "专家市场由 Python 宿主代理，本宿主没有专家 {expert_id:?}"
    )))
}

#[derive(Debug)]
struct PublishedExpertRow {
    published_expert_id: String,
    slug: String,
    name: String,
    description: String,
    created_by: String,
    source_agent_id: Option<String>,
    icon_name: String,
    color: String,
    created_at: i64,
    updated_at: i64,
}

/// `GET /api/experts/published/{expert_id}` — 元数据是库里的真实行。
///
/// 快照文件（`files` / `file_contents` / `skill_count`）存放在 Python 侧的
/// control-file 存储里，本宿主读不到，所以按"没有快照文件"的形态回答。
pub async fn published_expert(
    State(state): State<AppState>,
    AxumPath(expert_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let found = state.db.with(|conn| {
        conn.query_row(
            "SELECT published_expert_id, slug, name, description, created_by, source_agent_id, \
                    icon_name, color, created_at, updated_at
             FROM published_experts WHERE published_expert_id = ?1",
            [&expert_id],
            |row| {
                Ok(PublishedExpertRow {
                    published_expert_id: row.get(0)?,
                    slug: row.get(1)?,
                    name: row.get(2)?,
                    description: row.get(3)?,
                    created_by: row.get(4)?,
                    source_agent_id: row.get(5)?,
                    icon_name: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                    color: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    created_at: row.get(8)?,
                    updated_at: row.get(9)?,
                })
            },
        )
        .optional()
        .map_err(db_err)
    })?;
    let Some(row) = found else {
        return Err(not_found(format!(
            "published expert {expert_id:?} not found"
        )));
    };
    let creator_username = match row.created_by.trim().parse::<i64>() {
        Ok(user_id) => state
            .db
            .with(|conn| hc_db::users::get(conn, user_id))?
            .map(|user| user.username),
        Err(_) => None,
    };
    Ok(Json(json!({
        "id": row.published_expert_id,
        "slug": row.slug,
        "name": row.name,
        "description": row.description,
        "created_by": row.created_by,
        "creator_username": creator_username,
        "source_agent_id": row.source_agent_id,
        "icon_name": non_empty(Some(row.icon_name.as_str())),
        "icon_url": Value::Null,
        "color": non_empty(Some(row.color.as_str())),
        "skill_count": 0,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "welcome_message": { "zh": "", "en": "" },
        "quick_prompts": [],
        "files": [],
        "file_contents": {},
    })))
}

// ── 团队 ────────────────────────────────────────────────────────────────────

/// `infra/agents/teams/service.py::_member_ids_from_manifest`：
/// 名单存在团队工作区的 `.happyclaw/manifest.json`，不在数据库里。
fn manifest_member_ids(workspace: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(workspace.join(".happyclaw").join("manifest.json")) else {
        return Vec::new();
    };
    let Ok(Value::Object(manifest)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let raw_list = manifest.get("members").or_else(|| manifest.get("member"));
    let Some(Value::Array(items)) = raw_list else {
        return Vec::new();
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let Some(member_id) = item.as_str().map(str::trim).filter(|id| !id.is_empty()) else {
            continue;
        };
        if seen.insert(member_id.to_string()) {
            out.push(member_id.to_string());
        }
    }
    out
}

/// 已删除的成员和团队宿主本身都不算可派发成员。
fn visible_member_ids(by_id: &HashMap<String, AgentRow>, workspace: &Path) -> Vec<String> {
    manifest_member_ids(workspace)
        .into_iter()
        .filter(|member_id| by_id.get(member_id).is_some_and(|row| !is_team(row)))
        .collect()
}

fn team_icon_url(stored: Option<&str>) -> String {
    match non_empty(stored) {
        Some(text) => text.to_string(),
        None => TEAM_AVATAR_URL.to_string(),
    }
}

/// `teams/service.py::team_payload`.
fn team_payload(row: &AgentRow, roster: &[String], by_id: &HashMap<String, AgentRow>) -> Value {
    let members: Vec<Value> = roster
        .iter()
        .filter_map(|member_id| by_id.get(member_id))
        .map(|member| {
            json!({
                "agent_id": member.agent_id,
                "name": member.name,
                "color": member.color,
                "icon_name": member.icon_name,
                "icon_url": member.icon_url,
                "state": non_empty(member.last_state.as_deref()).unwrap_or("unknown"),
                "is_shared": member.is_shared,
                "user_id": member.user_id,
            })
        })
        .collect();
    json!({
        "team_id": row.agent_id,
        "agent_id": row.agent_id,
        "name": row.name,
        "description": row.description,
        "default_model": row.default_model,
        "color": row.color,
        "icon_name": row.icon_name,
        "icon_url": team_icon_url(row.icon_url.as_deref()),
        "welcome_message": row.welcome_message,
        "state": non_empty(row.last_state.as_deref()).unwrap_or("unknown"),
        "kind": "team",
        "member_ids": roster,
        "members": members,
    })
}

/// `GET /api/teams` — `agents.kind = 'team'` 的真实行。
pub async fn list_teams(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let items = state.db.with(|conn| {
        let rows = hc_db::agents::list(conn)?;
        let by_id: HashMap<String, AgentRow> = rows
            .iter()
            .map(|row| (row.agent_id.clone(), row.clone()))
            .collect();
        let mut out = Vec::new();
        for row in rows
            .iter()
            .filter(|row| is_team(row) && row.user_id == Some(owner_id))
        {
            let roster = visible_member_ids(&by_id, &workspace_dir(&state, row));
            out.push(team_payload(row, &roster, &by_id));
        }
        Ok(out)
    })?;
    Ok(Json(Value::Array(items)))
}

/// `GET /api/teams/template` — 模板文件随 Python 包分发，本宿主没有。
pub async fn team_template_files() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/teams/{team_id}`.
pub async fn get_team(
    State(state): State<AppState>,
    AxumPath(team_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let payload = state.db.with(|conn| {
        let rows = hc_db::agents::list(conn)?;
        let by_id: HashMap<String, AgentRow> = rows
            .iter()
            .map(|row| (row.agent_id.clone(), row.clone()))
            .collect();
        let Some(row) = rows
            .iter()
            .find(|row| row.agent_id == team_id && is_team(row) && row.user_id == Some(owner_id))
        else {
            return Ok(None);
        };
        let roster = visible_member_ids(&by_id, &workspace_dir(&state, row));
        Ok(Some(team_payload(row, &roster, &by_id)))
    })?;
    match payload {
        Some(payload) => Ok(Json(payload)),
        None => Err(not_found(format!("team {team_id:?} not found"))),
    }
}

// ── 项目 ────────────────────────────────────────────────────────────────────

#[derive(Debug)]
struct ProjectRow {
    project_id: String,
    name: String,
    root_dir: Option<String>,
    is_default: bool,
    origin: String,
    created_at: i64,
    updated_at: i64,
}

const PROJECT_COLUMNS: &str =
    "project_id, name, root_dir, is_default, origin, created_at, updated_at";

fn project_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectRow> {
    Ok(ProjectRow {
        project_id: row.get(0)?,
        name: row.get(1)?,
        root_dir: row.get(2)?,
        is_default: row.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0,
        origin: row
            .get::<_, Option<String>>(4)?
            .unwrap_or_else(|| "manual".to_string()),
        created_at: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn project_json(row: &ProjectRow) -> Value {
    json!({
        "project_id": row.project_id,
        "name": row.name,
        "root_dir": row.root_dir,
        "is_default": row.is_default,
        "origin": row.origin,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
    })
}

/// `projects.py::list_projects` — 默认项目在前，其余按更新时间倒序。
pub async fn list_projects(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let items = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {PROJECT_COLUMNS} FROM projects WHERE user_id = ?1 \
                 ORDER BY is_default DESC, updated_at DESC, id DESC"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map([owner_id], project_from)
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows)
    })?;
    Ok(Json(Value::Array(items.iter().map(project_json).collect())))
}

/// `GET /api/projects/{project_id}` — Python 宿主只在 PATCH/DELETE 上使用这个
/// 路径；这里补一个只读 GET，返回同一行真实元数据（不存在则 404）。
pub async fn get_project(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let found = state.db.with(|conn| {
        conn.query_row(
            &format!(
                "SELECT {PROJECT_COLUMNS} FROM projects WHERE project_id = ?1 AND user_id = ?2"
            ),
            rusqlite::params![project_id, owner_id],
            project_from,
        )
        .optional()
        .map_err(db_err)
    })?;
    match found {
        Some(row) => Ok(Json(project_json(&row))),
        None => Err(not_found(format!("project {project_id:?} not found"))),
    }
}

/// `GET /api/projects/{project_id}/threads` — 项目下跨 agent 的真实会话。
pub async fn project_threads(
    State(state): State<AppState>,
    AxumPath(project_id): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let limit = params
        .get("limit")
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or(100)
        .clamp(1, PROJECT_THREAD_LIMIT);
    let owner = state
        .db
        .with(|conn| hc_db::threads::project_owner(conn, &project_id))?;
    if owner != Some(owner_id) {
        return Err(not_found(format!("project {project_id:?} not found")));
    }
    let untitled =
        crate::i18n::lookup("threads.new_chat_title", "zh").unwrap_or_else(|| "新对话".to_string());
    let items = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT thread_id, agent_id, title, channel_type, last_active, created_at, \
                        pinned, project_id, workspace_kind, workspace_dir
                 FROM threads WHERE project_id = ?1
                 ORDER BY pinned DESC, last_active DESC LIMIT ?2",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(rusqlite::params![project_id, limit], |row| {
                let title: Option<String> = row.get(2)?;
                Ok(json!({
                    "thread_id": row.get::<_, String>(0)?,
                    "agent_id": row.get::<_, String>(1)?,
                    "title": non_empty(title.as_deref())
                        .map(str::to_string)
                        .unwrap_or_else(|| untitled.clone()),
                    "channel_type": row.get::<_, String>(3)?,
                    "last_active": row.get::<_, i64>(4)?,
                    "created_at": row.get::<_, i64>(5)?,
                    "pinned": row.get::<_, Option<i64>>(6)?.unwrap_or(0) != 0,
                    "project_id": row.get::<_, Option<String>>(7)?,
                    "workspace_kind": row.get::<_, Option<String>>(8)?,
                    "workspace_dir": row.get::<_, Option<String>>(9)?,
                }))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows)
    })?;
    Ok(Json(Value::Array(items)))
}

// ── 子代理目录 ──────────────────────────────────────────────────────────────

/// `GET /api/subagent-catalog` — 目录随 Python 包分发，本宿主没有条目。
pub async fn subagent_catalog() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/subagent-catalog/divisions` — 同上。
pub async fn subagent_divisions() -> Json<Value> {
    Json(json!([]))
}

// ── Bao ─────────────────────────────────────────────────────────────────────

struct ProjectEntry {
    key: String,
    name: String,
    workspace_dir: String,
    agents: Vec<Value>,
    sessions: Vec<(i64, Value)>,
}

/// `bao/snapshot.py::_overview_payload` 的真实子集：一个工作区一个项目，
/// agent 名字/状态来自 `agents` 行，`sessions` 只放真有消息行的会话。
pub async fn bao_overview(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let session_limit = params
        .get("session_limit")
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or(DEFAULT_SESSION_LIMIT)
        .clamp(1, MAX_SESSION_LIMIT);
    let owner_id = state.owner.id;

    let payload = state.db.with(|conn| {
        let rows = hc_db::agents::list(conn)?;
        let by_id: HashMap<String, AgentRow> = rows
            .iter()
            .map(|row| (row.agent_id.clone(), row.clone()))
            .collect();
        // 团队宿主的名单决定了哪些 agent 不能直接派活。
        let mut team_hosts: HashMap<String, String> = HashMap::new();
        for row in rows.iter().filter(|row| is_team(row)) {
            for member_id in visible_member_ids(&by_id, &workspace_dir(&state, row)) {
                team_hosts
                    .entry(member_id)
                    .or_insert_with(|| row.name.clone());
            }
        }

        let mut projects: BTreeMap<String, ProjectEntry> = BTreeMap::new();
        for row in rows.iter().filter(|row| agent_visible(row, owner_id)) {
            let workspace = workspace_dir(&state, row);
            let workspace_text = slashed(&workspace);
            let key = format!("ws:{}", workspace_text.to_lowercase());
            let name = workspace
                .file_name()
                .map(|part| part.to_string_lossy().to_string())
                .filter(|part| !part.is_empty())
                .unwrap_or_else(|| row.agent_id.clone());
            let project = projects.entry(key.clone()).or_insert_with(|| ProjectEntry {
                key,
                name,
                workspace_dir: workspace_text,
                agents: Vec::new(),
                sessions: Vec::new(),
            });

            let agent_state = non_empty(row.last_state.as_deref()).unwrap_or("stopped");
            let team_name = team_hosts.get(&row.agent_id);
            project.agents.push(json!({
                "agent_id": row.agent_id,
                "name": row.name,
                "state": agent_state,
                "last_error": non_empty(row.last_error.as_deref()),
                "model_ready": non_empty(row.default_model.as_deref()).is_some(),
                "direct_dispatchable": team_name.is_none(),
                "direct_dispatch_hint": team_name.map(|_| "team_member"),
                "team_name": team_name,
            }));

            let awaiting: HashSet<String> = state
                .hitl
                .list_pending_for_agent(&row.agent_id)
                .into_iter()
                .map(|record| record.thread_id)
                .collect();
            let threads =
                hc_db::threads::list_visible(conn, &row.agent_id, owner_id, session_limit)?;
            for thread in threads {
                let has_messages: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM thread_messages WHERE thread_id = ?1)",
                        [&thread.thread_id],
                        |probe| probe.get::<_, i64>(0),
                    )
                    .map(|value| value != 0)
                    .unwrap_or(false);
                if !has_messages {
                    continue;
                }
                let title = non_empty(thread.title.as_deref()).map(str::to_string);
                project.sessions.push((
                    thread.last_active,
                    json!({
                        "agent_id": row.agent_id,
                        "agent_name": row.name,
                        "thread_id": thread.thread_id,
                        "title": title,
                        "last_active": thread.last_active,
                        "created_at": thread.created_at,
                        "turn_active": state.hub.is_active(&thread.thread_id),
                        "awaiting_user": awaiting.contains(&thread.thread_id),
                        "contributed": false,
                    }),
                ));
            }
        }

        let mut entries: Vec<(i64, String, Value)> = Vec::new();
        let mut totals = (0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
        for mut entry in projects.into_values() {
            entry.sessions.sort_by(|left, right| right.0.cmp(&left.0));
            entry.agents.sort_by_key(|agent| {
                agent
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase()
            });
            let running_agents = entry
                .agents
                .iter()
                .filter(|agent| {
                    agent
                        .get("state")
                        .and_then(Value::as_str)
                        .is_some_and(|state| BUSY_STATES.contains(&state))
                })
                .count() as i64;
            let active_turns = entry
                .sessions
                .iter()
                .filter(|(_, session)| {
                    session
                        .get("turn_active")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                })
                .count() as i64;
            let awaiting_user = entry
                .sessions
                .iter()
                .filter(|(_, session)| {
                    session
                        .get("awaiting_user")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                })
                .count() as i64;
            let failed_agents = entry
                .agents
                .iter()
                .filter(|agent| {
                    agent
                        .get("last_error")
                        .is_some_and(|value| !value.is_null())
                })
                .count() as i64;
            let newest = entry.sessions.first().map(|(ts, _)| *ts).unwrap_or(0);
            let sessions: Vec<Value> = entry
                .sessions
                .iter()
                .take(session_limit as usize)
                .map(|(_, session)| session.clone())
                .collect();
            let agents = std::mem::take(&mut entry.agents);
            totals.0 += 1;
            totals.1 += agents.len() as i64;
            totals.2 += running_agents;
            totals.3 += active_turns;
            totals.4 += awaiting_user;
            totals.5 += failed_agents;
            entries.push((
                newest,
                entry.name.clone(),
                json!({
                    "key": entry.key,
                    "name": entry.name,
                    "is_default": false,
                    "workspace_dir": entry.workspace_dir,
                    "agents": agents,
                    "sessions": sessions,
                    "running_agents": running_agents,
                    "active_turns": active_turns,
                    "awaiting_user": awaiting_user,
                    "failed_agents": failed_agents,
                }),
            ));
        }
        entries.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.to_lowercase().cmp(&right.1.to_lowercase()))
        });
        Ok(json!({
            "updated_at": hc_core::now_secs(),
            "projects": entries.into_iter().map(|(_, _, value)| value).collect::<Vec<_>>(),
            "totals": {
                "projects": totals.0,
                "agents": totals.1,
                "running_agents": totals.2,
                "active_turns": totals.3,
                "awaiting_user": totals.4,
                "failed_agents": totals.5,
            },
        }))
    })?;
    Ok(Json(payload))
}

/// `POST /api/bao/route` — 路由要读 harness 运行时与模型兜底，本宿主没有，
/// 所以明确告知而不是编一个落点。
pub async fn bao_route() -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "Bao 路由需要 Python harness 运行时（会话与模型兜底），本宿主未实现；请先在 Python 宿主完成路由",
    ))
}

/// `POST /api/bao/dispatch` — 派发同样走 harness，不在本宿主伪造派发记录。
pub async fn bao_dispatch() -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "Bao 派发需要 Python harness 运行时（真实执行一轮对话），本宿主未实现，不会伪造派发记录",
    ))
}

/// `GET /api/bao/chat` — 本宿主没有 Bao 对话台账，历史为空；
/// 设置沿用 `GET /api/bao/settings` 的同一份默认值。
pub async fn bao_chat(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let settings = bao_settings(State(state)).await?.0;
    Ok(Json(json!({
        "updated_at": hc_core::now_secs(),
        "messages": [],
        "settings": settings,
    })))
}

/// `POST /api/bao/tasks/ack` — 本宿主没有 `bao_tasks` 台账，没有可确认的行。
pub async fn bao_tasks_ack() -> Json<Value> {
    Json(json!({ "ok": true, "acknowledged": 0 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::agents::NewAgent;
    use hc_db::threads::NewThread;

    fn seed_agent(state: &AppState, agent_id: &str, name: &str, kind: &str) {
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id,
                        user_id: Some(owner_id),
                        name,
                        kind: Some(kind),
                        ..NewAgent::default()
                    },
                )
            })
            .expect("seed agent");
    }

    fn seed_project(state: &AppState, project_id: &str, name: &str) {
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO projects (project_id, user_id, name, root_dir, is_default, \
                                           origin, created_at, updated_at)
                     VALUES (?1, ?2, ?3, NULL, 1, 'manual', ?4, ?4)",
                    rusqlite::params![project_id, owner_id, name, 1_700_000_000i64],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("seed project");
    }

    fn seed_thread(
        state: &AppState,
        agent_id: &str,
        thread_id: &str,
        with_message: bool,
    ) -> String {
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::threads::create(
                    conn,
                    &NewThread {
                        thread_id,
                        agent_id,
                        user_id: owner_id,
                        channel_type: "dashboard",
                        session_key: "dashboard:1",
                        title: Some("查一下天气"),
                    },
                )?;
                if with_message {
                    hc_db::threads::append_message(
                        conn,
                        thread_id,
                        "user",
                        r#"{"text":"hi"}"#,
                        None,
                    )?;
                }
                Ok(())
            })
            .expect("seed thread");
        thread_id.to_string()
    }

    #[tokio::test]
    async fn expert_market_is_empty_and_honest() {
        assert_eq!(expert_hub().await.0, json!({ "items": [], "scenes": [] }));
        let err = expert_hub_item(AxumPath("nope".to_string()))
            .await
            .expect_err("no market");
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.status, axum::http::StatusCode::NOT_FOUND);
        assert_eq!(subagent_catalog().await.0, json!([]));
        assert_eq!(subagent_divisions().await.0, json!([]));
        assert_eq!(team_template_files().await.0, json!([]));
    }

    #[tokio::test]
    async fn published_expert_reads_the_real_row() {
        let state = AppState::for_tests();
        let missing = published_expert(State(state.clone()), AxumPath("missing".to_string()))
            .await
            .expect_err("unknown expert");
        assert_eq!(missing.code, "NOT_FOUND");

        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO published_experts (published_expert_id, slug, name, description, \
                            created_by, source_agent_id, icon_name, color, created_at, updated_at)
                     VALUES ('pe_1', 'pe-1', '调研专家', '描述', ?1, NULL, '', '', 10, 20)",
                    rusqlite::params![state.owner.id.to_string()],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("seed published expert");
        let payload = published_expert(State(state.clone()), AxumPath("pe_1".to_string()))
            .await
            .expect("published expert")
            .0;
        assert_eq!(payload["id"], "pe_1");
        assert_eq!(payload["slug"], "pe-1");
        assert_eq!(payload["name"], "调研专家");
        assert_eq!(payload["creator_username"], state.owner.username);
        assert_eq!(payload["icon_name"], Value::Null);
        assert_eq!(payload["color"], Value::Null);
        assert_eq!(payload["skill_count"], 0);
        assert_eq!(payload["welcome_message"], json!({ "zh": "", "en": "" }));
        assert_eq!(payload["files"], json!([]));
        assert_eq!(payload["file_contents"], json!({}));
    }

    #[tokio::test]
    async fn teams_come_from_team_kind_agents() {
        let state = AppState::for_tests();
        assert_eq!(
            list_teams(State(state.clone())).await.expect("teams").0,
            json!([])
        );

        seed_agent(&state, "expert-1", "写手", "expert");
        seed_agent(&state, "team-1", "内容组", "team");
        let teams = list_teams(State(state.clone())).await.expect("teams").0;
        assert_eq!(teams.as_array().unwrap().len(), 1);
        assert_eq!(teams[0]["team_id"], "team-1");
        assert_eq!(teams[0]["kind"], "team");
        assert_eq!(teams[0]["name"], "内容组");
        // 没有 manifest 就没有名单，不编造成员。
        assert_eq!(teams[0]["member_ids"], json!([]));
        assert_eq!(teams[0]["members"], json!([]));
        assert_eq!(teams[0]["icon_url"], TEAM_AVATAR_URL);

        let one = get_team(State(state.clone()), AxumPath("team-1".to_string()))
            .await
            .expect("team")
            .0;
        assert_eq!(one["team_id"], "team-1");
        // 普通专家不是团队。
        let err = get_team(State(state.clone()), AxumPath("expert-1".to_string()))
            .await
            .expect_err("expert is not a team");
        assert_eq!(err.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn projects_and_their_threads_are_real_rows() {
        let state = AppState::for_tests();
        assert_eq!(
            list_projects(State(state.clone()))
                .await
                .expect("projects")
                .0,
            json!([])
        );

        seed_project(&state, "proj_1", "落地页");
        let projects = list_projects(State(state.clone()))
            .await
            .expect("projects")
            .0;
        assert_eq!(projects.as_array().unwrap().len(), 1);
        assert_eq!(projects[0]["project_id"], "proj_1");
        assert_eq!(projects[0]["is_default"], true);
        assert_eq!(projects[0]["origin"], "manual");
        assert_eq!(projects[0]["root_dir"], Value::Null);

        let one = get_project(State(state.clone()), AxumPath("proj_1".to_string()))
            .await
            .expect("project")
            .0;
        assert_eq!(one["name"], "落地页");

        assert_eq!(
            project_threads(
                State(state.clone()),
                AxumPath("proj_1".to_string()),
                Query(HashMap::new())
            )
            .await
            .expect("threads")
            .0,
            json!([])
        );

        seed_agent(&state, "agent-1", "写手", "expert");
        let thread_id = seed_thread(&state, "agent-1", "thr_1", true);
        state
            .db
            .with(|conn| {
                hc_db::threads::set_workspace(conn, &thread_id, Some("proj_1"), "project", None)
            })
            .expect("bind project");

        let threads = project_threads(
            State(state.clone()),
            AxumPath("proj_1".to_string()),
            Query(HashMap::new()),
        )
        .await
        .expect("threads")
        .0;
        assert_eq!(threads.as_array().unwrap().len(), 1);
        assert_eq!(threads[0]["thread_id"], "thr_1");
        assert_eq!(threads[0]["agent_id"], "agent-1");
        assert_eq!(threads[0]["project_id"], "proj_1");
        assert_eq!(threads[0]["title"], "查一下天气");

        let err = project_threads(
            State(state),
            AxumPath("proj_missing".to_string()),
            Query(HashMap::new()),
        )
        .await
        .expect_err("unknown project");
        assert_eq!(err.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn bao_overview_uses_real_agents_and_threads() {
        let state = AppState::for_tests();
        let empty = bao_overview(State(state.clone()), Query(HashMap::new()))
            .await
            .expect("overview")
            .0;
        assert!(empty["updated_at"].as_i64().unwrap() > 0);
        assert_eq!(empty["projects"], json!([]));
        assert_eq!(empty["totals"]["projects"], 0);
        assert_eq!(empty["totals"]["agents"], 0);

        seed_agent(&state, "main", "HappyClaw", "expert");
        seed_thread(&state, "main", "thr_1", true);
        // 没有消息行的会话不算会话。
        seed_thread(&state, "main", "thr_2", false);

        let overview = bao_overview(State(state.clone()), Query(HashMap::new()))
            .await
            .expect("overview")
            .0;
        let projects = overview["projects"].as_array().unwrap();
        assert_eq!(projects.len(), 1);
        assert!(projects[0]["key"].as_str().unwrap().starts_with("ws:"));
        assert!(projects[0]["key"]
            .as_str()
            .unwrap()
            .ends_with("agents/main"));
        assert_eq!(projects[0]["name"], "main");
        let agents = projects[0]["agents"].as_array().unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0]["agent_id"], "main");
        assert_eq!(agents[0]["name"], "HappyClaw");
        assert_eq!(agents[0]["state"], "created");
        // 没有模型时不算 model_ready，与注册表规则一致。
        assert_eq!(agents[0]["model_ready"], false);
        assert_eq!(agents[0]["direct_dispatchable"], true);
        let sessions = projects[0]["sessions"].as_array().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0]["thread_id"], "thr_1");
        assert_eq!(sessions[0]["agent_name"], "HappyClaw");
        assert_eq!(sessions[0]["turn_active"], false);
        assert_eq!(sessions[0]["awaiting_user"], false);

        assert_eq!(overview["totals"]["projects"], 1);
        assert_eq!(overview["totals"]["agents"], 1);
        assert_eq!(overview["totals"]["active_turns"], 0);
        assert_eq!(overview["totals"]["failed_agents"], 0);
    }

    #[tokio::test]
    async fn bao_chat_reports_empty_history_with_the_settings_defaults() {
        let state = AppState::for_tests();
        let payload = bao_chat(State(state.clone()))
            .await
            .expect("chat history")
            .0;
        assert!(payload["updated_at"].as_i64().unwrap() > 0);
        assert_eq!(payload["messages"], json!([]));
        let settings = bao_settings(State(state)).await.expect("settings").0;
        assert_eq!(payload["settings"], settings);
        assert_eq!(payload["settings"]["name"], "宝");
    }

    #[tokio::test]
    async fn bao_route_dispatch_and_ack_are_explicit_about_their_limits() {
        let route = bao_route().await.expect_err("route needs harness");
        assert_eq!(route.code, "HOST_NOT_IMPLEMENTED");
        assert!(route.message.contains("harness"));
        let dispatch = bao_dispatch().await.expect_err("dispatch needs harness");
        assert_eq!(dispatch.code, "HOST_NOT_IMPLEMENTED");
        assert_eq!(
            bao_tasks_ack().await.0,
            json!({ "ok": true, "acknowledged": 0 })
        );
    }
}
