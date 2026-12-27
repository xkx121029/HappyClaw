//! 内容与市场写面：plugins 安装/重载、skill-packages 增删与导入、experts 安装、
//! teams/projects CRUD、subagent-catalog、dsh-compat、connector 配对
//!
//! 形状照抄 Python 宿主（`api/routers/projects.py`、`teams.py`、
//! `skill_packages.py`、`plugins.py`、`dsh_compat.py`、`connector.py`）。能落库的
//! 一律走真实存储：
//!
//! * 项目落在 `projects` 表，删除时把 `threads.project_id` 解绑；
//! * 团队就是 `agents.kind = 'team'` 的行，名单写进团队工作区的
//!   `.happyclaw/manifest.json`（`infra/agents/teams/service.py`）；
//! * 技能包元数据落在 `skill_packages` 表，内容落在
//!   `{HAPPYCLAW_HOME}/skill-packages/<id>/skills/<slug>/`
//!   （`infra/skills/skill_package_store.py`）；
//! * 手机连接器设备清单落在 `{HAPPYCLAW_HOME}/connector/devices.json`。
//!
//! 插件运行时、DSH 市场、SkillHub/专家市场都是 Python 进程内的联网能力，本宿主
//! 没有对应实现，因此返回 `HOST_NOT_IMPLEMENTED`，不返回 404，也不伪造成功。

use std::collections::{HashMap, HashSet};
use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use hc_db::agents::{AgentRow, NewAgent};
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `teams/service.py::TEAM_KIND` / `TEAM_TEMPLATE_NAME` / `TEAM_AVATAR_URL`.
const TEAM_KIND: &str = "team";
const TEAM_TEMPLATE_NAME: &str = "team-host";
const TEAM_AVATAR_URL: &str = "/experts/avatars/team-host.svg";
/// `teams/service.py::TEAM_MIN_MEMBERS`.
const TEAM_MIN_MEMBERS: usize = 2;
/// `projects.py::_NAME_MAX`.
const PROJECT_NAME_MAX: usize = 80;

pub fn router() -> Router<AppState> {
    Router::new()
        // 项目
        .route("/api/projects", post(create_project))
        .route(
            "/api/projects/{project_id}",
            patch(rename_project).delete(delete_project),
        )
        // 团队
        .route("/api/teams", post(create_team))
        .route(
            "/api/teams/{team_id}",
            patch(patch_team).delete(delete_team),
        )
        // 技能包
        .route("/api/skill-packages", post(create_skill_package))
        .route(
            "/api/skill-packages/from-skillhub",
            post(create_package_from_skillhub),
        )
        .route(
            "/api/skill-packages/{package_id}",
            patch(update_skill_package).delete(delete_skill_package),
        )
        .route(
            "/api/skill-packages/{package_id}/avatar",
            delete(delete_package_avatar),
        )
        .route(
            "/api/skill-packages/{package_id}/skills",
            post(create_package_skill),
        )
        .route(
            "/api/skill-packages/{package_id}/skills/import",
            post(import_package_skill),
        )
        .route(
            "/api/skill-packages/{package_id}/skills/hub/install",
            post(hub_install_package_skill),
        )
        .route(
            "/api/skill-packages/{package_id}/skills/{slug}",
            get(get_package_skill)
                .put(update_package_skill)
                .delete(delete_package_skill),
        )
        // 专家市场
        .route(
            "/api/experts/hub/{expert_id}/install",
            post(install_hub_expert),
        )
        // 子代理目录
        .route("/api/subagent-catalog/{slug}", get(subagent_catalog_item))
        // 插件
        .route("/api/plugins/install", post(install_plugin))
        .route("/api/plugins/reload", post(reload_plugins))
        .route(
            "/api/plugins/market/dsh/sources",
            post(add_dsh_source).delete(remove_dsh_source),
        )
        .route("/api/plugins/market/dsh/install", post(install_dsh_release))
        .route("/api/plugins/market/dsh/upgrade", post(upgrade_dsh_release))
        .route(
            "/api/plugins/market/dsh/plugin",
            delete(uninstall_dsh_release),
        )
        .route("/api/plugins/agents/{agent_id}", patch(patch_agent_plugins))
        .route(
            "/api/plugins/agents/{agent_id}/tools",
            patch(patch_agent_plugin_tools),
        )
        .route(
            "/api/plugins/{plugin_id}",
            patch(patch_plugin).delete(uninstall_plugin),
        )
        // DSH 兼容适配器
        .route("/api/dsh-compat/{plugin_id}/start", post(start_dsh_plugin))
        .route("/api/dsh-compat/{plugin_id}/stop", post(stop_dsh_plugin))
        .route(
            "/api/dsh-compat/{plugin_id}/tools/{tool_name}",
            post(call_dsh_tool),
        )
        // 手机连接器
        .route(
            "/api/connector/devices/{device_id}",
            delete(revoke_connector_device),
        )
        .route("/api/connector/messages", post(push_connector_message))
        .route(
            "/api/connector/pair/{request_id}/approve",
            post(approve_pairing),
        )
        .route(
            "/api/connector/pair/{request_id}/reject",
            post(reject_pairing),
        )
}

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn not_found(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("NOT_FOUND", message)
}

fn bad_request(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, "SLASH_BAD_ARGS", message)
}

/// 本宿主缺少 Python 侧运行时/联网能力时的唯一诚实答复。
fn not_implemented(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::NOT_IMPLEMENTED, "HOST_NOT_IMPLEMENTED", message)
}

fn non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|text| !text.is_empty())
}

/// `infra/utils/host_dirs.py::host_path_text` — 正斜杠，两个宿主报同一串。
fn slashed(path: &FsPath) -> String {
    path.to_string_lossy().replace('\\', "/")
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

#[derive(Debug, Deserialize)]
pub struct CreateProjectBody {
    pub name: String,
    #[serde(default)]
    pub root_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RenameProjectBody {
    pub name: String,
}

/// `projects.py::_clean_name` — 折叠空白，1..=80 字。
fn clean_project_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err(bad_request("project name must not be blank"));
    }
    if name.chars().count() > PROJECT_NAME_MAX {
        return Err(bad_request(format!(
            "project name must be at most {PROJECT_NAME_MAX} characters"
        )));
    }
    Ok(name)
}

/// `projects.py::_clean_root_dir` — 空串即“未绑定”，否则必须是绝对路径。
fn clean_root_dir(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(text) = non_empty(raw) else {
        return Ok(None);
    };
    if !FsPath::new(text).is_absolute() {
        return Err(bad_request("project root_dir must be an absolute path"));
    }
    Ok(Some(text.to_string()))
}

fn load_project(state: &AppState, project_id: &str) -> Result<Option<ProjectRow>, ApiError> {
    let owner_id = state.owner.id;
    Ok(state.db.with(|conn| {
        conn.query_row(
            &format!(
                "SELECT {PROJECT_COLUMNS} FROM projects WHERE project_id = ?1 AND user_id = ?2"
            ),
            rusqlite::params![project_id, owner_id],
            project_from,
        )
        .optional()
        .map_err(db_err)
    })?)
}

/// `POST /api/projects` — 建一个命名项目，可绑定一个绝对路径的根目录。
pub async fn create_project(
    State(state): State<AppState>,
    Json(body): Json<CreateProjectBody>,
) -> Result<Json<Value>, ApiError> {
    let name = clean_project_name(&body.name)?;
    let root_dir = clean_root_dir(body.root_dir.as_deref())?;
    let owner_id = state.owner.id;
    let project_id = hc_core::ids::new_ulid();
    let now = hc_core::now_secs();
    state.db.with(|conn| {
        if let Some(root) = root_dir.as_deref() {
            let linked: Option<String> = conn
                .query_row(
                    "SELECT name FROM projects WHERE user_id = ?1 AND root_dir = ?2",
                    rusqlite::params![owner_id, root],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_err)?;
            if let Some(linked) = linked {
                return Err(hc_core::Error::new(
                    "SLASH_BAD_ARGS",
                    format!("root_dir is already linked to project {linked:?}"),
                ));
            }
        }
        conn.execute(
            "INSERT INTO projects(project_id, user_id, name, root_dir, is_default, origin,
                                  created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, 'manual', ?5, ?5)",
            rusqlite::params![project_id, owner_id, name, root_dir, now],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    let row = load_project(&state, &project_id)?.ok_or_else(|| not_found("project vanished"))?;
    Ok(Json(project_json(&row)))
}

/// `PATCH /api/projects/{project_id}` — 只改名，会话的 `project_id` 绑定不变。
pub async fn rename_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Json(body): Json<RenameProjectBody>,
) -> Result<Json<Value>, ApiError> {
    let name = clean_project_name(&body.name)?;
    let existing = load_project(&state, &project_id)?
        .ok_or_else(|| not_found(format!("project {project_id:?} not found")))?;
    let now = hc_core::now_secs();
    state.db.with(|conn| {
        conn.execute(
            "UPDATE projects SET name = ?1, updated_at = ?2 WHERE project_id = ?3",
            rusqlite::params![name, now, project_id],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    let mut row = existing;
    row.name = name;
    row.updated_at = now;
    Ok(Json(project_json(&row)))
}

/// `DELETE /api/projects/{project_id}` — 默认项目不可删；其余项目删掉后把
/// 会话解绑（`threads.project_id = NULL`），工作区快照留在磁盘上。
pub async fn delete_project(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = load_project(&state, &project_id)?
        .ok_or_else(|| not_found(format!("project {project_id:?} not found")))?;
    if row.is_default {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "PROJECT_DEFAULT_UNDELETABLE",
            "the default project cannot be deleted",
        ));
    }
    let unbound = state.db.with(|conn| {
        let unbound = conn
            .execute(
                "UPDATE threads SET project_id = NULL WHERE project_id = ?1",
                [&project_id],
            )
            .map_err(db_err)?;
        conn.execute("DELETE FROM projects WHERE project_id = ?1", [&project_id])
            .map_err(db_err)?;
        Ok(unbound)
    })?;
    Ok(Json(json!({ "ok": true, "threads_unbound": unbound })))
}

// ── 团队 ────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct TeamCreateBody {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon_name: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub welcome_message: Option<String>,
    #[serde(default)]
    pub member_ids: Vec<String>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub config: Option<Value>,
}

#[derive(Debug, Default, Deserialize)]
pub struct TeamPatchBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon_name: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub welcome_message: Option<String>,
    #[serde(default)]
    pub member_ids: Option<Vec<String>>,
}

fn failed(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "IO_ERROR", message)
}

fn team_not_found(team_id: &str) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "TEAM_NOT_FOUND",
        format!("team {team_id:?} not found"),
    )
}

/// `teams/service.py::team_icon_url` — 空值和历史内建图都回落到团队卡通图。
fn team_icon_url(stored: Option<&str>) -> String {
    match non_empty(stored) {
        Some(text) if text != "/experts/avatars/multi-agent-orchestrator.svg" => text.to_string(),
        _ => TEAM_AVATAR_URL.to_string(),
    }
}

/// `infra/agents/workspace/dir.py::workspace_dir_from_config` 的可读子集。
fn agent_workspace_dir(state: &AppState, row: &AgentRow) -> PathBuf {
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

fn manifest_member_ids(workspace: &FsPath) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(workspace.join(".happyclaw").join("manifest.json")) else {
        return Vec::new();
    };
    let Ok(Value::Object(manifest)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(Value::Array(items)) = manifest.get("members").or_else(|| manifest.get("member"))
    else {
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

/// `teams/service.py::TeamService._write_manifest` — 保留 manifest 其余键。
fn write_team_manifest(workspace: &FsPath, member_ids: &[String]) -> Result<(), ApiError> {
    let happyclaw = workspace.join(".happyclaw");
    std::fs::create_dir_all(&happyclaw)
        .map_err(|err| failed(format!("cannot create {}: {err}", slashed(&happyclaw))))?;
    let path = happyclaw.join("manifest.json");
    let mut manifest = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    manifest.insert("kind".into(), json!(TEAM_KIND));
    manifest.insert("members".into(), json!(member_ids));
    let body = format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(manifest)).unwrap_or_else(|_| "{}".into())
    );
    std::fs::write(&path, body)
        .map_err(|err| failed(format!("cannot write {}: {err}", slashed(&path))))?;
    Ok(())
}

/// `teams/service.py::validate_member_ids` — 整份名单，至少两个可用专家。
fn validate_member_ids(state: &AppState, member_ids: &[String]) -> Result<Vec<String>, ApiError> {
    let owner_id = state.owner.id;
    let rows = state.db.with(|conn| hc_db::agents::list(conn))?;
    let by_id: HashMap<&str, &AgentRow> = rows
        .iter()
        .map(|row| (row.agent_id.as_str(), row))
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    let mut invalid: Vec<String> = Vec::new();
    for raw in member_ids {
        let member_id = raw.trim().to_string();
        if member_id.is_empty() || !seen.insert(member_id.clone()) {
            continue;
        }
        let usable = by_id.get(member_id.as_str()).is_some_and(|row| {
            row.kind != TEAM_KIND
                && (row.user_id == Some(owner_id) || row.user_id.is_none() || row.is_shared)
        });
        if usable {
            out.push(member_id);
        } else {
            invalid.push(member_id);
        }
    }
    if !invalid.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "TEAM_MEMBER_INVALID",
            format!("one or more team members cannot be used: {invalid:?}"),
        ));
    }
    if out.len() < TEAM_MIN_MEMBERS {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "TEAM_MEMBERS_TOO_FEW",
            format!("a team needs at least {TEAM_MIN_MEMBERS} members"),
        ));
    }
    Ok(out)
}

fn team_payload(state: &AppState, row: &AgentRow, rows: &[AgentRow]) -> Value {
    let by_id: HashMap<&str, &AgentRow> = rows
        .iter()
        .map(|member| (member.agent_id.as_str(), member))
        .collect();
    let workspace = agent_workspace_dir(state, row);
    let roster: Vec<String> = manifest_member_ids(&workspace)
        .into_iter()
        .filter(|member_id| {
            by_id
                .get(member_id.as_str())
                .is_some_and(|member| member.kind != TEAM_KIND)
        })
        .collect();
    let members: Vec<Value> = roster
        .iter()
        .filter_map(|member_id| by_id.get(member_id.as_str()))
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
        "kind": TEAM_KIND,
        "member_ids": roster,
        "members": members,
    })
}

fn load_team(state: &AppState, team_id: &str) -> Result<Option<AgentRow>, ApiError> {
    let owner_id = state.owner.id;
    let row = state.db.with(|conn| hc_db::agents::get(conn, team_id))?;
    Ok(row.filter(|row| row.kind == TEAM_KIND && row.user_id == Some(owner_id)))
}

fn team_response(state: &AppState, row: &AgentRow) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(|conn| hc_db::agents::list(conn))?;
    Ok(Json(team_payload(state, row, &rows)))
}

#[allow(clippy::too_many_arguments)]
fn write_team_profile(
    state: &AppState,
    agent_id: &str,
    name: Option<&str>,
    description: Option<&str>,
    default_model: Option<&str>,
    color: Option<&str>,
    icon_name: Option<&str>,
    icon_url: Option<&str>,
    welcome_message: Option<&str>,
    template_name: Option<&str>,
) -> Result<(), ApiError> {
    state.db.with(|conn| {
        let mut sets: Vec<&str> = Vec::new();
        let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        macro_rules! text {
            ($value:expr, $column:literal) => {
                if let Some(value) = $value {
                    sets.push(concat!($column, " = ?"));
                    values.push(Box::new(value.to_string()));
                }
            };
        }
        text!(name, "name");
        text!(description, "description");
        text!(default_model, "default_model");
        text!(color, "color");
        text!(icon_name, "icon_name");
        text!(icon_url, "icon_url");
        text!(welcome_message, "welcome_message");
        text!(template_name, "template_name");
        if sets.is_empty() {
            return Ok(());
        }
        sets.push("updated_at = ?");
        values.push(Box::new(hc_core::now_secs()));
        values.push(Box::new(agent_id.to_string()));
        let sql = format!("UPDATE agents SET {} WHERE agent_id = ?", sets.join(", "));
        let params: Vec<&dyn rusqlite::ToSql> = values.iter().map(|value| value.as_ref()).collect();
        conn.execute(&sql, params.as_slice()).map_err(db_err)?;
        Ok(())
    })?;
    Ok(())
}

/// `POST /api/teams` — 团队宿主就是 `agents.kind = 'team'` 的行，名单写进工作区
/// 的 `.happyclaw/manifest.json`。
pub async fn create_team(
    State(state): State<AppState>,
    Json(body): Json<TeamCreateBody>,
) -> Result<Json<Value>, ApiError> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(bad_request("team name is required"));
    }
    let member_ids = validate_member_ids(&state, &body.member_ids)?;
    let owner_id = state.owner.id;
    let requested_id = body.agent_id.as_deref().map(str::trim).unwrap_or("");
    let agent_id = if requested_id.is_empty() {
        hc_core::ids::new_ulid()
    } else {
        requested_id.to_string()
    };
    let existing = state.db.with(|conn| hc_db::agents::get(conn, &agent_id))?;
    if existing.is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "AGENT_ID_TAKEN",
            format!("agent id already exists: {agent_id}"),
        ));
    }
    let config_json = serde_json::to_string(&body.config.unwrap_or_else(|| json!({})))
        .unwrap_or_else(|_| "{}".to_string());
    state.db.with(|conn| {
        if hc_db::agents::name_taken(conn, Some(owner_id), &name, None)? {
            return Err(hc_core::Error::new(
                "AGENT_NAME_TAKEN",
                format!("agent name already exists: {name}"),
            ));
        }
        hc_db::agents::create(
            conn,
            &NewAgent {
                agent_id: &agent_id,
                user_id: Some(owner_id),
                name: &name,
                description: body.description.as_deref(),
                default_model: body.default_model.as_deref(),
                config_json: Some(&config_json),
                kind: Some(TEAM_KIND),
                ..NewAgent::default()
            },
        )
    })?;
    write_team_profile(
        &state,
        &agent_id,
        None,
        None,
        None,
        body.color.as_deref(),
        Some(body.icon_name.as_deref().unwrap_or("users")),
        Some(&team_icon_url(body.icon_url.as_deref())),
        body.welcome_message.as_deref(),
        Some(TEAM_TEMPLATE_NAME),
    )?;
    let row = load_team(&state, &agent_id)?
        .ok_or_else(|| not_found(format!("team {agent_id:?} not found")))?;
    let workspace = agent_workspace_dir(&state, &row);
    write_team_manifest(&workspace, &member_ids)?;
    team_response(&state, &row)
}

/// `PATCH /api/teams/{team_id}` — 元数据与名单都可改；名单是整份替换。
pub async fn patch_team(
    State(state): State<AppState>,
    Path(team_id): Path<String>,
    Json(body): Json<TeamPatchBody>,
) -> Result<Json<Value>, ApiError> {
    let row = load_team(&state, &team_id)?.ok_or_else(|| team_not_found(&team_id))?;
    let owner_id = state.owner.id;
    let name = match body.name.as_deref() {
        Some(raw) => {
            let name = raw.trim().to_string();
            if name.is_empty() {
                return Err(bad_request("team name is required"));
            }
            let taken = state.db.with(|conn| {
                hc_db::agents::name_taken(conn, Some(owner_id), &name, Some(&team_id))
            })?;
            if taken {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "AGENT_NAME_TAKEN",
                    format!("agent name already exists: {name}"),
                ));
            }
            Some(name)
        }
        None => None,
    };
    if let Some(member_ids) = body.member_ids.as_deref() {
        let next = validate_member_ids(&state, member_ids)?;
        let workspace = agent_workspace_dir(&state, &row);
        write_team_manifest(&workspace, &next)?;
    }
    let icon_url = body.icon_url.as_deref().map(|raw| team_icon_url(Some(raw)));
    write_team_profile(
        &state,
        &team_id,
        name.as_deref(),
        body.description.as_deref(),
        body.default_model.as_deref(),
        body.color.as_deref(),
        body.icon_name.as_deref(),
        icon_url.as_deref(),
        body.welcome_message.as_deref(),
        None,
    )?;
    let updated = load_team(&state, &team_id)?.ok_or_else(|| team_not_found(&team_id))?;
    team_response(&state, &updated)
}

/// `DELETE /api/teams/{team_id}` — 删掉团队宿主行（`teams.py` 返回 204）。
pub async fn delete_team(
    State(state): State<AppState>,
    Path(team_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    load_team(&state, &team_id)?.ok_or_else(|| team_not_found(&team_id))?;
    state.db.with(|conn| {
        conn.execute(
            "DELETE FROM profile_avatars WHERE owner_kind = 'agent' AND owner_id = ?1",
            [&team_id],
        )
        .map_err(db_err)?;
        hc_db::agents::delete(conn, &team_id)
    })?;
    Ok(StatusCode::NO_CONTENT)
}

// ── 技能包 ──────────────────────────────────────────────────────────────────

/// `infra/utils/paths.py::skill_packages_dir` — 包内容的磁盘根。
fn packages_root(state: &AppState) -> PathBuf {
    state.config.layout.root().join("skill-packages")
}

fn package_skills_dir(state: &AppState, package_id: &str) -> PathBuf {
    packages_root(state).join(package_id).join("skills")
}

#[derive(Debug, Clone)]
struct PackageRow {
    id: String,
    name: String,
    description: String,
    created_by: String,
    skill_count: i64,
    icon_name: String,
    icon_url: String,
    copy_policy: String,
    allow_download: bool,
    shared: bool,
    created_at: String,
    updated_at: String,
}

const PACKAGE_COLUMNS: &str = "skill_package_id, name, description, created_by, skill_count, \
                               icon_name, icon_url, copy_policy, allow_download, shared, \
                               created_at, updated_at";

fn package_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<PackageRow> {
    Ok(PackageRow {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        created_by: row.get(3)?,
        skill_count: row.get(4)?,
        icon_name: row.get(5)?,
        icon_url: row.get(6)?,
        copy_policy: row
            .get::<_, Option<String>>(7)?
            .unwrap_or_else(|| "snapshot".to_string()),
        allow_download: row.get::<_, Option<i64>>(8)?.unwrap_or(1) != 0,
        shared: row.get::<_, Option<i64>>(9)?.unwrap_or(0) != 0,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn load_package(state: &AppState, package_id: &str) -> Result<Option<PackageRow>, ApiError> {
    Ok(state.db.with(|conn| {
        conn.query_row(
            &format!("SELECT {PACKAGE_COLUMNS} FROM skill_packages WHERE skill_package_id = ?1"),
            [package_id],
            package_from,
        )
        .optional()
        .map_err(db_err)
    })?)
}

fn package_not_found(package_id: &str) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "SKILL_PACKAGE_NOT_FOUND",
        format!("skill package {package_id} not found"),
    )
}

fn package_or_404(state: &AppState, package_id: &str) -> Result<PackageRow, ApiError> {
    load_package(state, package_id)?.ok_or_else(|| package_not_found(package_id))
}

/// `SkillPackageStore.can_mutate` — 单机所有者即创建者；只读共享包一律 403。
fn assert_can_mutate(state: &AppState, row: &PackageRow) -> Result<(), ApiError> {
    if row.created_by == state.owner.id.to_string() {
        return Ok(());
    }
    Err(ApiError::new(
        StatusCode::FORBIDDEN,
        "FORBIDDEN",
        "skill package can only be modified by its creator",
    ))
}

fn visible_package(state: &AppState, package_id: &str) -> Result<PackageRow, ApiError> {
    let row = package_or_404(state, package_id)?;
    if row.created_by == state.owner.id.to_string() || row.shared {
        Ok(row)
    } else {
        Err(package_not_found(package_id))
    }
}

/// `skill_packages.py::_icon_url` — 只接受 HTTP(S) 或包自身头像路径。
fn clean_icon_url(raw: &str, package_id: Option<&str>) -> Result<String, ApiError> {
    let value = raw.trim();
    if value.chars().count() > 2048 {
        return Err(bad_request("icon_url is too long"));
    }
    if value.is_empty() {
        return Ok(String::new());
    }
    let avatar_path = package_id.map(|id| format!("/api/skill-packages/{id}/avatar"));
    let is_http = value.starts_with("http://") || value.starts_with("https://");
    if is_http || avatar_path.as_deref() == Some(value) {
        return Ok(value.to_string());
    }
    Err(bad_request(
        "icon_url must be an HTTP(S) URL or package avatar path",
    ))
}

fn clean_copy_policy(raw: &str) -> Result<String, ApiError> {
    match raw.trim() {
        "" => Ok("snapshot".to_string()),
        value @ ("snapshot" | "lock" | "deny") => Ok(value.to_string()),
        _ => Err(bad_request("unknown copy_policy")),
    }
}

/// 用户组可见性需要 `user_group_grants` 授权表，本宿主没有这条写入路径。
fn reject_group_visibility(visibility: Option<&str>) -> Result<(), ApiError> {
    match visibility {
        Some("groups") => Err(not_implemented(
            "按用户组共享技能包需要 Python 侧的用户组授权表（user_group_grants），本宿主未实现；请改用 all/owner",
        )),
        Some(value) if value != "all" && value != "owner" => Err(bad_request("unknown visibility")),
        _ => Ok(()),
    }
}

fn apply_visibility_shared(shared: bool, visibility: Option<&str>) -> bool {
    match visibility {
        Some("owner") => false,
        Some("all") | Some("groups") => true,
        _ => shared,
    }
}

fn display_icon_url(state: &AppState, row: &PackageRow) -> String {
    let api = format!("/api/skill-packages/{}/avatar", row.id);
    if row.icon_url.split('?').next() != Some(api.as_str()) {
        return row.icon_url.clone();
    }
    state
        .db
        .with(|conn| hc_db::avatars::url(conn, "skill_package", &row.id, &api))
        .ok()
        .flatten()
        .unwrap_or(api)
}

/// `infra/utils/frontmatter.py::parse_frontmatter` 的可读子集：只取顶层标量，
/// 嵌套块（`metadata:`）保留在正文语义之外，不臆造结构。
fn parse_frontmatter(text: &str) -> (serde_json::Map<String, Value>, String) {
    let stripped = text.strip_prefix('\u{feff}').unwrap_or(text);
    let normalized = stripped.replace("\r\n", "\n");
    let mut lines = normalized.lines();
    let Some(first) = lines.next() else {
        return (serde_json::Map::new(), normalized);
    };
    if first.trim() != "---" {
        return (serde_json::Map::new(), normalized);
    }
    let mut meta = serde_json::Map::new();
    let mut consumed = first.len() + 1;
    let mut closed = false;
    for line in lines {
        consumed += line.len() + 1;
        if line.trim() == "---" {
            closed = true;
            break;
        }
        if line.starts_with(' ') || line.starts_with('\t') || line.trim().is_empty() {
            continue;
        }
        let Some((key, raw)) = line.split_once(':') else {
            continue;
        };
        let value = raw.trim().trim_matches('"').trim_matches('\'').trim();
        meta.insert(key.trim().to_string(), json!(value));
    }
    if !closed {
        return (serde_json::Map::new(), normalized);
    }
    let body = normalized
        .get(consumed..)
        .unwrap_or("")
        .trim_start_matches('\n')
        .to_string();
    (meta, body)
}

/// 技能摘要（`SkillPackageStore.list_skill_summaries` 的形状）。
fn skill_summary(package_id: &str, slug: &str, raw: &str) -> Option<Value> {
    let (meta, _) = parse_frontmatter(raw);
    let removed = match meta.get("removed") {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => text.trim() == "true",
        _ => false,
    };
    if removed {
        return None;
    }
    let name = non_empty(meta.get("name").and_then(Value::as_str)).unwrap_or(slug);
    let description = meta
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(json!({
        "slug": slug,
        "name": name,
        "description": description,
        "path": format!("skills/{slug}/SKILL.md"),
        "kind": "package",
        "package_id": package_id,
    }))
}

fn list_skill_summaries(state: &AppState, package_id: &str) -> Vec<Value> {
    let dir = package_skills_dir(state, package_id);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            Some((name, entry.path()))
        })
        .collect();
    dirs.sort_by(|left, right| left.0.cmp(&right.0));
    dirs.iter()
        .filter_map(|(slug, path)| {
            let raw = std::fs::read_to_string(path.join("SKILL.md")).ok()?;
            skill_summary(package_id, slug, &raw)
        })
        .collect()
}

fn package_json(state: &AppState, row: &PackageRow) -> Value {
    let creator = row.created_by.parse::<i64>().ok().and_then(|id| {
        state
            .db
            .with(|conn| hc_db::users::get(conn, id))
            .ok()
            .flatten()
    });
    json!({
        "id": row.id,
        "name": row.name,
        "description": row.description,
        "created_by": row.created_by,
        "skill_count": row.skill_count,
        "icon_name": row.icon_name,
        "icon_url": display_icon_url(state, row),
        "copy_policy": row.copy_policy,
        "allow_download": row.allow_download,
        "shared": row.shared,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "skills": list_skill_summaries(state, &row.id),
        "creator_username": creator.as_ref().map(|user| user.username.clone()),
        "creator_display_name": creator.as_ref().map(|user| {
            non_empty(user.display_name.as_deref())
                .map(str::to_string)
                .unwrap_or_else(|| user.username.clone())
        }),
        "visibility": if row.shared { "all" } else { "owner" },
        "group_ids": [],
    })
}

fn refresh_skill_count(state: &AppState, package_id: &str) -> Result<(), ApiError> {
    let count = list_skill_summaries(state, package_id).len() as i64;
    state.db.with(|conn| {
        conn.execute(
            "UPDATE skill_packages SET skill_count = ?1, updated_at = ?2 \
             WHERE skill_package_id = ?3",
            rusqlite::params![count, hc_core::now_secs().to_string(), package_id],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    Ok(())
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct CreateSkillPackageBody {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon_name: String,
    #[serde(default)]
    pub icon_url: String,
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub copy_policy: Option<String>,
    #[serde(default)]
    pub allow_download: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSkillPackageBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub icon_name: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub shared: Option<bool>,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub copy_policy: Option<String>,
    #[serde(default)]
    pub allow_download: Option<bool>,
}

fn allocate_package_id(state: &AppState) -> Result<String, ApiError> {
    for _ in 0..16 {
        let candidate = hc_core::ids::new_short_id(6);
        if load_package(state, &candidate)?.is_none() {
            return Ok(candidate);
        }
    }
    Err(failed("failed to allocate unique skill package id"))
}

/// `POST /api/skill-packages` — 元数据进 `skill_packages`，内容目录先建好。
pub async fn create_skill_package(
    State(state): State<AppState>,
    Json(body): Json<CreateSkillPackageBody>,
) -> Result<Json<Value>, ApiError> {
    reject_group_visibility(body.visibility.as_deref())?;
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(bad_request("name is required"));
    }
    let icon_url = clean_icon_url(&body.icon_url, None)?;
    let copy_policy = clean_copy_policy(body.copy_policy.as_deref().unwrap_or("snapshot"))?;
    let shared = apply_visibility_shared(body.shared, body.visibility.as_deref());
    let package_id = allocate_package_id(&state)?;
    let now = hc_core::now_secs().to_string();
    let owner_id = state.owner.id.to_string();
    let created = state.db.with(|conn| {
        let taken: Option<String> = conn
            .query_row(
                "SELECT skill_package_id FROM skill_packages WHERE name = ?1",
                [&name],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        if taken.is_some() {
            return Err(hc_core::Error::new(
                "SKILL_PACKAGE_NAME_TAKEN",
                format!("skill package name already exists: {name}"),
            ));
        }
        conn.execute(
            "INSERT INTO skill_packages(skill_package_id, name, description, created_by,
                                        skill_count, icon_name, icon_url, copy_policy,
                                        allow_download, shared, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
            rusqlite::params![
                package_id,
                name,
                body.description.trim(),
                owner_id,
                body.icon_name.trim(),
                icon_url,
                copy_policy,
                i64::from(body.allow_download.unwrap_or_else(default_true)),
                i64::from(shared),
                now
            ],
        )
        .map_err(db_err)?;
        Ok(())
    });
    if let Err(err) = created {
        if err.code() == "SKILL_PACKAGE_NAME_TAKEN" {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "SKILL_PACKAGE_NAME_TAKEN",
                err.to_string(),
            ));
        }
        return Err(err.into());
    }
    let dir = package_skills_dir(&state, &package_id);
    std::fs::create_dir_all(&dir)
        .map_err(|err| failed(format!("cannot create {}: {err}", slashed(&dir))))?;
    let row = package_or_404(&state, &package_id)?;
    Ok(Json(package_json(&state, &row)))
}

/// `PATCH /api/skill-packages/{package_id}` — 改名/描述/图标/分享策略。
pub async fn update_skill_package(
    State(state): State<AppState>,
    Path(package_id): Path<String>,
    Json(body): Json<UpdateSkillPackageBody>,
) -> Result<Json<Value>, ApiError> {
    let row = package_or_404(&state, &package_id)?;
    assert_can_mutate(&state, &row)?;
    reject_group_visibility(body.visibility.as_deref())?;
    let name = match body.name.as_deref() {
        Some(raw) => {
            let name = raw.trim().to_string();
            if name.is_empty() {
                return Err(bad_request("name is required"));
            }
            let taken: Option<String> = state.db.with(|conn| {
                conn.query_row(
                    "SELECT skill_package_id FROM skill_packages \
                     WHERE name = ?1 AND skill_package_id <> ?2",
                    rusqlite::params![name, package_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_err)
            })?;
            if taken.is_some() {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "SKILL_PACKAGE_NAME_TAKEN",
                    format!("skill package name already exists: {name}"),
                ));
            }
            Some(name)
        }
        None => None,
    };
    let icon_url = match body.icon_url.as_deref() {
        Some(raw) => Some(clean_icon_url(raw, Some(&package_id))?),
        None => None,
    };
    let copy_policy = match body.copy_policy.as_deref() {
        Some(raw) => Some(clean_copy_policy(raw)?),
        None => None,
    };
    let shared = body
        .visibility
        .as_deref()
        .map(|visibility| apply_visibility_shared(row.shared, Some(visibility)))
        .or(body.shared);
    let description = body.description.as_deref().map(str::trim);
    let icon_name = body.icon_name.as_deref().map(str::trim);
    state.db.with(|conn| {
        let mut sets: Vec<&str> = Vec::new();
        let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        macro_rules! set {
            ($value:expr, $column:literal) => {
                if let Some(value) = $value {
                    sets.push(concat!($column, " = ?"));
                    values.push(Box::new(value));
                }
            };
        }
        set!(name, "name");
        set!(description, "description");
        set!(icon_name, "icon_name");
        set!(icon_url, "icon_url");
        set!(copy_policy, "copy_policy");
        if let Some(allow_download) = body.allow_download {
            sets.push("allow_download = ?");
            values.push(Box::new(i64::from(allow_download)));
        }
        if let Some(shared) = shared {
            sets.push("shared = ?");
            values.push(Box::new(i64::from(shared)));
        }
        if sets.is_empty() {
            return Ok(());
        }
        sets.push("updated_at = ?");
        values.push(Box::new(hc_core::now_secs().to_string()));
        values.push(Box::new(package_id.clone()));
        let sql = format!(
            "UPDATE skill_packages SET {} WHERE skill_package_id = ?",
            sets.join(", ")
        );
        let params: Vec<&dyn rusqlite::ToSql> = values.iter().map(|value| value.as_ref()).collect();
        conn.execute(&sql, params.as_slice()).map_err(db_err)?;
        Ok(())
    })?;
    // 换成外部图标后，旧的自定义头像不再生效（`skill_packages.py` 同样清理）。
    let avatar_api = format!("/api/skill-packages/{package_id}/avatar");
    if body
        .icon_url
        .as_deref()
        .is_some_and(|raw| raw.trim() != avatar_api)
    {
        let _ = state
            .db
            .with(|conn| hc_db::avatars::delete(conn, "skill_package", &package_id));
    }
    let updated = package_or_404(&state, &package_id)?;
    Ok(Json(package_json(&state, &updated)))
}

/// `DELETE /api/skill-packages/{package_id}` — 行、内容目录、头像一起清理。
pub async fn delete_skill_package(
    State(state): State<AppState>,
    Path(package_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let row = package_or_404(&state, &package_id)?;
    assert_can_mutate(&state, &row)?;
    state.db.with(|conn| {
        conn.execute(
            "DELETE FROM skill_packages WHERE skill_package_id = ?1",
            [&package_id],
        )
        .map_err(db_err)?;
        hc_db::avatars::delete(conn, "skill_package", &package_id)
    })?;
    let dir = packages_root(&state).join(&package_id);
    std::fs::remove_dir_all(&dir).ok();
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/skill-packages/{package_id}/avatar`.
pub async fn delete_package_avatar(
    State(state): State<AppState>,
    Path(package_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let row = package_or_404(&state, &package_id)?;
    assert_can_mutate(&state, &row)?;
    state.db.with(|conn| {
        hc_db::avatars::delete(conn, "skill_package", &package_id)?;
        conn.execute(
            "UPDATE skill_packages SET icon_url = '', updated_at = ?1 \
             WHERE skill_package_id = ?2",
            rusqlite::params![hc_core::now_secs().to_string(), package_id],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct SkillFilePart {
    pub path: String,
    pub content_base64: String,
}

#[derive(Debug, Deserialize)]
pub struct CreatePackageSkillBody {
    pub name: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub files: Option<Vec<SkillFilePart>>,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePackageSkillBody {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub files: Option<Vec<SkillFilePart>>,
}

/// `skill_packages.py::validate_skill_slug`.
fn clean_skill_slug(raw: &str) -> Result<String, ApiError> {
    let slug = raw.trim();
    if slug.is_empty()
        || slug.starts_with('.')
        || slug.contains('/')
        || slug.contains('\\')
        || slug.contains('\0')
    {
        return Err(bad_request("invalid skill name"));
    }
    Ok(slug.to_string())
}

/// RFC 4648 基础解码（只接受标准字母表，`=`/换行忽略）。
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(input.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// `skill_packages.py::_normalize_relative_path` — 拒绝绝对路径与 `..`。
fn clean_skill_path(raw: &str) -> Result<String, ApiError> {
    if raw.is_empty() || raw.contains('\\') || raw.contains('\0') {
        return Err(bad_request(format!("invalid skill package path: {raw}")));
    }
    let is_dir_marker = raw.ends_with('/');
    let trimmed = raw.trim_end_matches('/');
    let unsafe_path = trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.split('/').any(|part| part == ".." || part == ".")
        || trimmed
            .split('/')
            .next()
            .is_some_and(|part| part.ends_with(':'));
    if unsafe_path {
        return Err(bad_request(format!("unsafe skill package path: {raw}")));
    }
    Ok(if is_dir_marker {
        format!("{trimmed}/")
    } else {
        trimmed.to_string()
    })
}

/// `skill_packages.py::_files_from_package_skill_body`.
fn files_from_body(
    content: &str,
    files: Option<&[SkillFilePart]>,
) -> Result<Vec<(String, Vec<u8>)>, ApiError> {
    let parts = files.unwrap_or_default();
    if !parts.is_empty() {
        let mut out: Vec<(String, Vec<u8>)> = Vec::with_capacity(parts.len());
        let mut seen: HashSet<String> = HashSet::new();
        for part in parts {
            let path = clean_skill_path(&part.path)?;
            if !seen.insert(path.clone()) {
                return Err(bad_request(format!("duplicate skill package path: {path}")));
            }
            let decoded = decode_base64(&part.content_base64).ok_or_else(|| {
                bad_request(format!("invalid base64 content for {:?}", part.path))
            })?;
            out.push((path, decoded));
        }
        if !seen.contains("SKILL.md") {
            return Err(bad_request(
                "skill package does not contain a root SKILL.md",
            ));
        }
        return Ok(out);
    }
    if content.is_empty() {
        return Err(bad_request("content or files is required"));
    }
    Ok(vec![("SKILL.md".to_string(), content.as_bytes().to_vec())])
}

fn write_skill_dir(
    state: &AppState,
    package_id: &str,
    slug: &str,
    files: &[(String, Vec<u8>)],
) -> Result<(), ApiError> {
    let dir = package_skills_dir(state, package_id).join(slug);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir)
        .map_err(|err| failed(format!("cannot create {}: {err}", slashed(&dir))))?;
    for (relative, bytes) in files {
        if let Some(folder) = relative.strip_suffix('/') {
            let path = dir.join(folder);
            std::fs::create_dir_all(&path)
                .map_err(|err| failed(format!("cannot create {}: {err}", slashed(&path))))?;
            continue;
        }
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| failed(format!("cannot create {}: {err}", slashed(parent))))?;
        }
        std::fs::write(&path, bytes)
            .map_err(|err| failed(format!("cannot write {}: {err}", slashed(&path))))?;
    }
    Ok(())
}

fn skill_manifest(state: &AppState, package_id: &str, slug: &str) -> Option<String> {
    std::fs::read_to_string(
        package_skills_dir(state, package_id)
            .join(slug)
            .join("SKILL.md"),
    )
    .ok()
}

fn skill_or_404(
    state: &AppState,
    package_id: &str,
    slug: &str,
) -> Result<(String, Value), ApiError> {
    let raw = skill_manifest(state, package_id, slug)
        .ok_or_else(|| not_found(format!("skill {slug:?} not found")))?;
    let summary = skill_summary(package_id, slug, &raw)
        .ok_or_else(|| not_found(format!("skill {slug:?} not found")))?;
    Ok((raw, summary))
}

/// `GET /api/skill-packages/{package_id}/skills/{slug}` — 摘要 + frontmatter + 正文。
pub async fn get_package_skill(
    State(state): State<AppState>,
    Path((package_id, slug)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    visible_package(&state, &package_id)?;
    let (raw, summary) = skill_or_404(&state, &package_id, &slug)?;
    let (frontmatter, body) = parse_frontmatter(&raw);
    let mut payload = summary;
    if let Some(object) = payload.as_object_mut() {
        object.insert("frontmatter".into(), Value::Object(frontmatter));
        object.insert("body".into(), json!(body));
        object.insert("raw".into(), json!(raw));
    }
    Ok(Json(payload))
}

/// `POST /api/skill-packages/{package_id}/skills` — 写入一个技能目录。
pub async fn create_package_skill(
    State(state): State<AppState>,
    Path(package_id): Path<String>,
    Json(body): Json<CreatePackageSkillBody>,
) -> Result<Json<Value>, ApiError> {
    let row = package_or_404(&state, &package_id)?;
    assert_can_mutate(&state, &row)?;
    let slug = clean_skill_slug(&body.name)?;
    let exists = skill_manifest(&state, &package_id, &slug).is_some();
    if exists && !body.overwrite {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "SKILL_ALREADY_EXISTS",
            format!("skill already exists: {slug}"),
        ));
    }
    let files = files_from_body(&body.content, body.files.as_deref())?;
    write_skill_dir(&state, &package_id, &slug, &files)?;
    refresh_skill_count(&state, &package_id)?;
    let (_, summary) = skill_or_404(&state, &package_id, &slug)?;
    Ok(Json(summary))
}

/// `PUT /api/skill-packages/{package_id}/skills/{slug}` — 只给 `content` 时原地改写
/// SKILL.md（保留同级文件）；带 `files` 时整目录替换。
pub async fn update_package_skill(
    State(state): State<AppState>,
    Path((package_id, slug)): Path<(String, String)>,
    Json(body): Json<UpdatePackageSkillBody>,
) -> Result<Json<Value>, ApiError> {
    let row = package_or_404(&state, &package_id)?;
    assert_can_mutate(&state, &row)?;
    skill_or_404(&state, &package_id, &slug)?;
    if let Some(files) = body.files.as_deref().filter(|files| !files.is_empty()) {
        let files = files_from_body(&body.content, Some(files))?;
        write_skill_dir(&state, &package_id, &slug, &files)?;
    } else {
        if body.content.trim().is_empty() {
            return Err(bad_request("content or files is required"));
        }
        let dir = package_skills_dir(&state, &package_id).join(&slug);
        std::fs::create_dir_all(&dir).map_err(|err| bad_request(err.to_string()))?;
        std::fs::write(dir.join("SKILL.md"), body.content.as_bytes())
            .map_err(|err| bad_request(err.to_string()))?;
    }
    refresh_skill_count(&state, &package_id)?;
    let (_, summary) = skill_or_404(&state, &package_id, &slug)?;
    Ok(Json(summary))
}

/// `DELETE /api/skill-packages/{package_id}/skills/{slug}`.
pub async fn delete_package_skill(
    State(state): State<AppState>,
    Path((package_id, slug)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let row = package_or_404(&state, &package_id)?;
    assert_can_mutate(&state, &row)?;
    skill_or_404(&state, &package_id, &slug)?;
    let dir = package_skills_dir(&state, &package_id).join(&slug);
    std::fs::remove_dir_all(&dir).ok();
    refresh_skill_count(&state, &package_id)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/skill-packages/from-skillhub` — 需要联网访问 SkillHub 市场。
pub async fn create_package_from_skillhub() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "从 SkillHub 技能集创建技能包需要联网访问 SkillHub 市场（Python skillhub_market），本宿主未实现",
    ))
}

/// `POST /api/skill-packages/{package_id}/skills/import` — 拉取远端技能包。
pub async fn import_package_skill(Path(package_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "把远端 URL 的技能导入技能包 {package_id} 需要联网下载并解包（Python resolve_url_import），本宿主未实现"
    )))
}

/// `POST /api/skill-packages/{package_id}/skills/hub/install` — 走 SkillHub。
pub async fn hub_install_package_skill(
    Path(package_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "从 SkillHub 安装技能到技能包 {package_id} 需要联网访问市场，本宿主未实现"
    )))
}

// ── 专家市场 ────────────────────────────────────────────────────────────────

/// `POST /api/experts/hub/{expert_id}/install` — 专家卡片由远端市场提供，安装要把
/// 快照写进工作区；本宿主不代理市场，所以明确未实现。
pub async fn install_hub_expert(Path(expert_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "从专家市场安装 {expert_id} 需要联网下载市场快照（Python experts/hub），本宿主未实现"
    )))
}

// ── 子代理目录 ──────────────────────────────────────────────────────────────

/// `GET /api/subagent-catalog/{slug}` — 目录随 Python 包分发，本宿主没有任何条目，
/// 因此任何 slug 都是真实的“查不到”。
pub async fn subagent_catalog_item(Path(slug): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_found(format!("subagent {slug:?} not found")))
}

// ── 插件 ────────────────────────────────────────────────────────────────────

/// `POST /api/plugins/install` — 从 URL 下载并加载插件。
pub async fn install_plugin() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "安装插件需要从 URL 下载、解包并加载 Python 插件运行时（plugin manager），本宿主未实现",
    ))
}

/// `POST /api/plugins/reload` — 重新扫描 `~/.happyclaw/plugins` 并重载 agent。
pub async fn reload_plugins() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "重载插件需要 Python 插件注册表与 agent 重载，本宿主没有插件运行时，未实现",
    ))
}

/// `POST /api/plugins/market/dsh/sources` — 改动 DSH 索引源清单。
pub async fn add_dsh_source() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "新增 DSH 索引源属于插件市场配置，本宿主没有 plugin manager，未实现",
    ))
}

/// `DELETE /api/plugins/market/dsh/sources`.
pub async fn remove_dsh_source() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "移除 DSH 索引源属于插件市场配置，本宿主没有 plugin manager，未实现",
    ))
}

/// `POST /api/plugins/market/dsh/install` — 安装 DSH 目录里的发布版本。
pub async fn install_dsh_release() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "安装 DSH 发布需要联网拉取市场索引并启动 Node 兼容运行时，本宿主未实现",
    ))
}

/// `POST /api/plugins/market/dsh/upgrade`.
pub async fn upgrade_dsh_release() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "升级/切换 DSH 发布需要联网拉取市场索引并重启兼容运行时，本宿主未实现",
    ))
}

/// `DELETE /api/plugins/market/dsh/plugin`.
pub async fn uninstall_dsh_release() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "卸载 DSH 发布属于插件运行时操作，本宿主没有对应安装记录与运行时，未实现",
    ))
}

/// `PATCH /api/plugins/{plugin_id}` — 写插件自带设置并重载。
pub async fn patch_plugin(Path(plugin_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "修改插件 {plugin_id} 的设置由 Python 插件运行时接管（写入插件设置并重载），本宿主未实现"
    )))
}

/// `DELETE /api/plugins/{plugin_id}` — 卸载插件。
pub async fn uninstall_plugin(Path(plugin_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "卸载插件 {plugin_id} 需要插件管理器移除安装目录并重载 agent，本宿主未实现"
    )))
}

/// `PATCH /api/plugins/agents/{agent_id}` — 按已安装插件校验后写 agent 启用表。
pub async fn patch_agent_plugins(Path(agent_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "agent {agent_id} 的插件启用状态需要已安装插件目录（Python plugin manager）作为校验依据，本宿主未实现"
    )))
}

/// `PATCH /api/plugins/agents/{agent_id}/tools`.
pub async fn patch_agent_plugin_tools(
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "agent {agent_id} 的插件工具开关需要已安装插件的工具清单，本宿主未实现"
    )))
}

// ── DSH 兼容适配器 ──────────────────────────────────────────────────────────

/// `POST /api/dsh-compat/{plugin_id}/start` — 启动插件的 Node 兼容进程。
pub async fn start_dsh_plugin(Path(plugin_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "启动 DSH 插件 {plugin_id} 要拉起 Node 兼容运行时（dsh/compat registry），本宿主未实现"
    )))
}

/// `POST /api/dsh-compat/{plugin_id}/stop`.
pub async fn stop_dsh_plugin(Path(plugin_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "停止 DSH 插件 {plugin_id} 属于兼容运行时操作，本宿主未实现"
    )))
}

/// `POST /api/dsh-compat/{plugin_id}/tools/{tool_name}` — 调用插件工具。
pub async fn call_dsh_tool(
    Path((plugin_id, tool_name)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(format!(
        "调用 DSH 插件 {plugin_id} 的工具 {tool_name} 需要兼容运行时在跑，本宿主未实现"
    )))
}

// ── 手机连接器 ──────────────────────────────────────────────────────────────

/// `infra/control/connector/state.py::connector_store` — 设备清单落盘位置。
fn connector_devices_path(state: &AppState) -> PathBuf {
    state
        .config
        .layout
        .root()
        .join("connector")
        .join("devices.json")
}

/// `DELETE /api/connector/devices/{device_id}` — 从设备清单里移除并回答是否命中。
pub async fn revoke_connector_device(
    State(state): State<AppState>,
    Path(device_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let path = connector_devices_path(&state);
    let mut store = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or_else(|| json!({ "devices": [] }));
    let mut removed = false;
    if let Some(devices) = store.get_mut("devices").and_then(Value::as_array_mut) {
        let before = devices.len();
        devices
            .retain(|device| device.get("id").and_then(Value::as_str) != Some(device_id.as_str()));
        removed = devices.len() != before;
    }
    if removed {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| failed(format!("cannot create {}: {err}", slashed(parent))))?;
        }
        let body = format!(
            "{}\n",
            serde_json::to_string_pretty(&store).unwrap_or_else(|_| "{}".into())
        );
        std::fs::write(&path, body)
            .map_err(|err| failed(format!("cannot write {}: {err}", slashed(&path))))?;
    }
    Ok(Json(json!({ "ok": removed, "deviceId": device_id })))
}

/// `POST /api/connector/messages` — 推给已配对的手机；本宿主没有 WebSocket 连接，
/// 投递数与在线数都是 0。
pub async fn push_connector_message() -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({ "ok": true, "delivered": 0, "online": 0 })))
}

/// 配对请求只存在 Python 进程内存里（`ConnectorStore._requests`），本宿主没有
/// 创建请求的入口，因此任何 request_id 都查不到——与 Python 的未知 id 回执一致。
fn pair_not_found(request_id: &str) -> Json<Value> {
    Json(json!({
        "ok": false,
        "code": "PAIR_NOT_FOUND",
        "message": format!("配对请求 {request_id:?} 不存在或已过期"),
    }))
}

/// `POST /api/connector/pair/{request_id}/approve`.
pub async fn approve_pairing(Path(request_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Ok(pair_not_found(&request_id))
}

/// `POST /api/connector/pair/{request_id}/reject`.
pub async fn reject_pairing(Path(request_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Ok(pair_not_found(&request_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_agent(state: &AppState, agent_id: &str, name: &str) -> AgentRow {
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
                        kind: Some("expert"),
                        ..NewAgent::default()
                    },
                )?;
                hc_db::agents::get(conn, agent_id)
            })
            .expect("seed agent")
            .expect("agent row")
    }

    fn package_body(name: &str) -> CreateSkillPackageBody {
        CreateSkillPackageBody {
            name: name.to_string(),
            description: String::new(),
            icon_name: String::new(),
            icon_url: String::new(),
            shared: false,
            visibility: None,
            copy_policy: None,
            allow_download: None,
        }
    }

    fn skill_body(slug: &str, content: &str) -> CreatePackageSkillBody {
        CreatePackageSkillBody {
            name: slug.to_string(),
            content: content.to_string(),
            files: None,
            overwrite: false,
        }
    }

    #[tokio::test]
    async fn projects_are_created_renamed_and_deleted_for_real() {
        let state = AppState::for_tests();
        let created = create_project(
            State(state.clone()),
            Json(CreateProjectBody {
                name: "  我的   项目 ".to_string(),
                root_dir: None,
            }),
        )
        .await
        .expect("create")
        .0;
        assert_eq!(created["name"], "我的 项目");
        assert_eq!(created["is_default"], false);
        assert_eq!(created["origin"], "manual");
        assert_eq!(created["root_dir"], Value::Null);
        let project_id = created["project_id"].as_str().expect("id").to_string();

        let renamed = rename_project(
            State(state.clone()),
            Path(project_id.clone()),
            Json(RenameProjectBody {
                name: "改过的名字".to_string(),
            }),
        )
        .await
        .expect("rename")
        .0;
        assert_eq!(renamed["name"], "改过的名字");
        assert_eq!(renamed["project_id"], project_id);

        let deleted = delete_project(State(state.clone()), Path(project_id.clone()))
            .await
            .expect("delete")
            .0;
        assert_eq!(deleted["ok"], true);
        assert_eq!(deleted["threads_unbound"], 0);

        let err = rename_project(
            State(state),
            Path(project_id),
            Json(RenameProjectBody {
                name: "again".to_string(),
            }),
        )
        .await
        .expect_err("deleted project must 404");
        assert_eq!(err.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn default_project_cannot_be_deleted_and_names_are_validated() {
        let state = AppState::for_tests();
        let owner_id = state.owner.id;
        let now = hc_core::now_secs();
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO projects(project_id, user_id, name, root_dir, is_default, origin,
                                          created_at, updated_at)
                     VALUES ('default-proj', ?1, '默认项目', NULL, 1, 'default', ?2, ?2)",
                    rusqlite::params![owner_id, now],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("seed default project");
        let err = delete_project(State(state.clone()), Path("default-proj".to_string()))
            .await
            .expect_err("default project is protected");
        assert_eq!(err.code, "PROJECT_DEFAULT_UNDELETABLE");
        assert_eq!(err.status, StatusCode::CONFLICT);

        let blank = create_project(
            State(state.clone()),
            Json(CreateProjectBody {
                name: "   ".to_string(),
                root_dir: None,
            }),
        )
        .await
        .expect_err("blank name");
        assert_eq!(blank.code, "SLASH_BAD_ARGS");

        let relative = create_project(
            State(state.clone()),
            Json(CreateProjectBody {
                name: "relative".to_string(),
                root_dir: Some("some/where".to_string()),
            }),
        )
        .await
        .expect_err("relative root_dir");
        assert_eq!(relative.status, StatusCode::BAD_REQUEST);

        let long = create_project(
            State(state),
            Json(CreateProjectBody {
                name: "x".repeat(PROJECT_NAME_MAX + 1),
                root_dir: None,
            }),
        )
        .await
        .expect_err("too long");
        assert_eq!(long.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn teams_keep_their_roster_in_the_workspace_manifest() {
        let state = AppState::for_tests();
        seed_agent(&state, "member-a", "成员甲");
        seed_agent(&state, "member-b", "成员乙");
        let created = create_team(
            State(state.clone()),
            Json(TeamCreateBody {
                name: "研究小队".to_string(),
                description: Some("两个人".to_string()),
                default_model: None,
                color: None,
                icon_name: None,
                icon_url: None,
                welcome_message: None,
                member_ids: vec!["member-a".to_string(), "member-b".to_string()],
                agent_id: None,
                config: None,
            }),
        )
        .await
        .expect("create team")
        .0;
        assert_eq!(created["kind"], TEAM_KIND);
        assert_eq!(created["name"], "研究小队");
        assert_eq!(created["icon_url"], TEAM_AVATAR_URL);
        assert_eq!(created["member_ids"], json!(["member-a", "member-b"]));
        assert_eq!(created["members"][0]["agent_id"], "member-a");
        let team_id = created["team_id"].as_str().expect("team id").to_string();

        let row = load_team(&state, &team_id).expect("load").expect("row");
        let manifest =
            std::fs::read_to_string(agent_workspace_dir(&state, &row).join(".happyclaw/manifest.json"))
                .expect("manifest on disk");
        let manifest: Value = serde_json::from_str(&manifest).expect("manifest json");
        assert_eq!(manifest["kind"], TEAM_KIND);
        assert_eq!(manifest["members"], json!(["member-a", "member-b"]));

        let patched = patch_team(
            State(state.clone()),
            Path(team_id.clone()),
            Json(TeamPatchBody {
                name: Some("改名小队".to_string()),
                member_ids: Some(vec!["member-b".to_string(), "member-a".to_string()]),
                ..TeamPatchBody::default()
            }),
        )
        .await
        .expect("patch team")
        .0;
        assert_eq!(patched["name"], "改名小队");
        assert_eq!(patched["member_ids"], json!(["member-b", "member-a"]));

        let status = delete_team(State(state.clone()), Path(team_id.clone()))
            .await
            .expect("delete team");
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(load_team(&state, &team_id).expect("load").is_none());
    }

    #[tokio::test]
    async fn team_roster_rules_and_unknown_ids_are_reported() {
        let state = AppState::for_tests();
        seed_agent(&state, "solo", "独苗");
        let too_few = create_team(
            State(state.clone()),
            Json(TeamCreateBody {
                name: "一人队".to_string(),
                description: None,
                default_model: None,
                color: None,
                icon_name: None,
                icon_url: None,
                welcome_message: None,
                member_ids: vec!["solo".to_string()],
                agent_id: None,
                config: None,
            }),
        )
        .await
        .expect_err("needs two members");
        assert_eq!(too_few.code, "TEAM_MEMBERS_TOO_FEW");

        let invalid = create_team(
            State(state.clone()),
            Json(TeamCreateBody {
                name: "幽灵队".to_string(),
                description: None,
                default_model: None,
                color: None,
                icon_name: None,
                icon_url: None,
                welcome_message: None,
                member_ids: vec!["solo".to_string(), "ghost".to_string()],
                agent_id: None,
                config: None,
            }),
        )
        .await
        .expect_err("unknown member");
        assert_eq!(invalid.code, "TEAM_MEMBER_INVALID");

        let missing = patch_team(
            State(state),
            Path("no-such-team".to_string()),
            Json(TeamPatchBody::default()),
        )
        .await
        .expect_err("unknown team");
        assert_eq!(missing.code, "TEAM_NOT_FOUND");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn skill_packages_roundtrip_metadata_and_content() {
        let state = AppState::for_tests();
        let created = create_skill_package(State(state.clone()), Json(package_body("写作包")))
            .await
            .expect("create package")
            .0;
        let package_id = created["id"].as_str().expect("id").to_string();
        assert_eq!(created["name"], "写作包");
        assert_eq!(created["skill_count"], 0);
        assert_eq!(created["shared"], false);
        assert_eq!(created["visibility"], "owner");
        assert_eq!(created["skills"], json!([]));
        assert_eq!(created["creator_username"], "local-owner");
        assert!(package_skills_dir(&state, &package_id).is_dir());

        let duplicate = create_skill_package(State(state.clone()), Json(package_body("写作包")))
            .await
            .expect_err("duplicate name");
        assert_eq!(duplicate.code, "SKILL_PACKAGE_NAME_TAKEN");
        assert_eq!(duplicate.status, StatusCode::CONFLICT);

        let grouped = CreateSkillPackageBody {
            visibility: Some("groups".to_string()),
            ..package_body("组内包")
        };
        let unsupported = create_skill_package(State(state.clone()), Json(grouped))
            .await
            .expect_err("group visibility");
        assert_eq!(unsupported.status, StatusCode::NOT_IMPLEMENTED);

        let created_skill = create_package_skill(
            State(state.clone()),
            Path(package_id.clone()),
            Json(skill_body(
                "outline",
                "---\nname: 大纲\ndescription: 写大纲\n---\n\n# 大纲\n",
            )),
        )
        .await
        .expect("create skill")
        .0;
        assert_eq!(created_skill["slug"], "outline");
        assert_eq!(created_skill["name"], "大纲");
        assert_eq!(created_skill["description"], "写大纲");
        assert_eq!(created_skill["kind"], "package");
        assert_eq!(created_skill["package_id"], package_id);

        let again = create_package_skill(
            State(state.clone()),
            Path(package_id.clone()),
            Json(skill_body("outline", "# 覆盖")),
        )
        .await
        .expect_err("no overwrite flag");
        assert_eq!(again.code, "SKILL_ALREADY_EXISTS");
        assert_eq!(again.status, StatusCode::CONFLICT);

        let detail = get_package_skill(
            State(state.clone()),
            Path((package_id.clone(), "outline".to_string())),
        )
        .await
        .expect("get skill")
        .0;
        assert_eq!(detail["frontmatter"]["name"], "大纲");
        assert_eq!(detail["body"], "# 大纲\n");
        assert!(detail["raw"].as_str().expect("raw").contains("写大纲"));

        let patched = update_skill_package(
            State(state.clone()),
            Path(package_id.clone()),
            Json(UpdateSkillPackageBody {
                name: None,
                description: Some("  共享写作包 ".to_string()),
                icon_name: None,
                icon_url: None,
                shared: Some(true),
                visibility: None,
                copy_policy: None,
                allow_download: None,
            }),
        )
        .await
        .expect("patch package")
        .0;
        assert_eq!(patched["description"], "共享写作包");
        assert_eq!(patched["shared"], true);
        assert_eq!(patched["visibility"], "all");
        assert_eq!(patched["skill_count"], 1);

        let status = delete_package_skill(
            State(state.clone()),
            Path((package_id.clone(), "outline".to_string())),
        )
        .await
        .expect("delete skill");
        assert_eq!(status, StatusCode::NO_CONTENT);
        let missing = get_package_skill(
            State(state.clone()),
            Path((package_id.clone(), "outline".to_string())),
        )
        .await
        .expect_err("skill gone");
        assert_eq!(missing.code, "NOT_FOUND");

        let status = delete_package_avatar(State(state.clone()), Path(package_id.clone()))
            .await
            .expect("delete avatar");
        assert_eq!(status, StatusCode::NO_CONTENT);

        let status = delete_skill_package(State(state.clone()), Path(package_id.clone()))
            .await
            .expect("delete package");
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(!package_skills_dir(&state, &package_id).exists());
        assert!(load_package(&state, &package_id).expect("load").is_none());
    }

    #[tokio::test]
    async fn skill_files_accept_base64_and_reject_traversal() {
        let state = AppState::for_tests();
        let created = create_skill_package(State(state.clone()), Json(package_body("多文件包")))
            .await
            .expect("create package")
            .0;
        let package_id = created["id"].as_str().expect("id").to_string();

        let multi = CreatePackageSkillBody {
            name: "multi".to_string(),
            content: String::new(),
            files: Some(vec![
                SkillFilePart {
                    path: "SKILL.md".to_string(),
                    // "# t" 的 base64
                    content_base64: "IyB0".to_string(),
                },
                SkillFilePart {
                    path: "docs/".to_string(),
                    content_base64: String::new(),
                },
            ]),
            overwrite: false,
        };
        create_package_skill(State(state.clone()), Path(package_id.clone()), Json(multi))
            .await
            .expect("write multi-file skill");
        let dir = package_skills_dir(&state, &package_id).join("multi");
        assert_eq!(
            std::fs::read_to_string(dir.join("SKILL.md")).expect("manifest"),
            "# t"
        );
        assert!(dir.join("docs").is_dir());

        let traversal = CreatePackageSkillBody {
            name: "escape".to_string(),
            content: String::new(),
            files: Some(vec![
                SkillFilePart {
                    path: "SKILL.md".to_string(),
                    content_base64: "IyB0".to_string(),
                },
                SkillFilePart {
                    path: "../escape.txt".to_string(),
                    content_base64: "IyB0".to_string(),
                },
            ]),
            overwrite: false,
        };
        let err = create_package_skill(
            State(state.clone()),
            Path(package_id.clone()),
            Json(traversal),
        )
        .await
        .expect_err("unsafe path");
        assert_eq!(err.code, "SLASH_BAD_ARGS");
        assert!(!package_skills_dir(&state, &package_id)
            .join("escape")
            .exists());
    }

    #[tokio::test]
    async fn hub_and_market_writes_are_explicitly_not_implemented() {
        let from_hub = create_package_from_skillhub().await.expect_err("network");
        assert_eq!(from_hub.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(from_hub.code, "HOST_NOT_IMPLEMENTED");

        let imported = import_package_skill(Path("pkg".to_string()))
            .await
            .expect_err("network");
        assert_eq!(imported.code, "HOST_NOT_IMPLEMENTED");
        let installed = hub_install_package_skill(Path("pkg".to_string()))
            .await
            .expect_err("network");
        assert_eq!(installed.code, "HOST_NOT_IMPLEMENTED");
        let expert = install_hub_expert(Path("expert-1".to_string()))
            .await
            .expect_err("network");
        assert_eq!(expert.code, "HOST_NOT_IMPLEMENTED");
    }

    #[tokio::test]
    async fn plugin_and_dsh_runtime_writes_report_not_implemented() {
        let tool_path = Path(("plugin-1".to_string(), "echo".to_string()));
        let calls: Vec<ApiError> = vec![
            install_plugin().await.expect_err("install"),
            reload_plugins().await.expect_err("reload"),
            add_dsh_source().await.expect_err("add source"),
            remove_dsh_source().await.expect_err("remove source"),
            install_dsh_release().await.expect_err("dsh install"),
            upgrade_dsh_release().await.expect_err("dsh upgrade"),
            uninstall_dsh_release().await.expect_err("dsh uninstall"),
            patch_plugin(Path("plugin-1".to_string()))
                .await
                .expect_err("patch"),
            uninstall_plugin(Path("plugin-2".to_string()))
                .await
                .expect_err("delete"),
            patch_agent_plugins(Path("agent-1".to_string()))
                .await
                .expect_err("agent plugins"),
            patch_agent_plugin_tools(Path("agent-1".to_string()))
                .await
                .expect_err("agent tools"),
            start_dsh_plugin(Path("plugin-1".to_string()))
                .await
                .expect_err("start"),
            stop_dsh_plugin(Path("plugin-1".to_string()))
                .await
                .expect_err("stop"),
            call_dsh_tool(tool_path).await.expect_err("tool call"),
        ];
        for err in calls {
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[tokio::test]
    async fn subagent_catalog_has_no_bundled_entries() {
        let err = subagent_catalog_item(Path("writer".to_string()))
            .await
            .expect_err("empty catalog");
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn connector_devices_come_from_the_json_store() {
        let state = AppState::for_tests();
        let path = connector_devices_path(&state);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("connector dir");
        std::fs::write(
            &path,
            r#"{"devices":[{"id":"dev-1","name":"手机","platform":"ios","appVersion":"1.0","tokenHash":"h","createdAt":1.0,"lastSeenAt":1.0,"userId":1}]}"#,
        )
        .expect("seed devices");

        let revoked = revoke_connector_device(State(state.clone()), Path("dev-1".to_string()))
            .await
            .expect("revoke")
            .0;
        assert_eq!(revoked["ok"], true);
        assert_eq!(revoked["deviceId"], "dev-1");
        let stored: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
        assert_eq!(stored["devices"], json!([]));

        let unknown = revoke_connector_device(State(state.clone()), Path("dev-2".to_string()))
            .await
            .expect("revoke unknown")
            .0;
        assert_eq!(unknown["ok"], false);

        let pushed = push_connector_message().await.expect("push").0;
        assert_eq!(pushed["ok"], true);
        assert_eq!(pushed["delivered"], 0);
        assert_eq!(pushed["online"], 0);

        let approved = approve_pairing(Path("req-1".to_string()))
            .await
            .expect("approve")
            .0;
        assert_eq!(approved["ok"], false);
        assert_eq!(approved["code"], "PAIR_NOT_FOUND");
        let rejected = reject_pairing(Path("req-1".to_string()))
            .await
            .expect("reject")
            .0;
        assert_eq!(rejected["code"], "PAIR_NOT_FOUND");
    }

    #[test]
    fn router_registers_every_path_without_conflicting_methods() {
        // `/skills/import`、`/skills/hub/install` 与 `/skills/{slug}` 同层，
        // 注册期就能发现冲突；构建一次即校验整张路由表。
        let _ = router();
    }

    #[test]
    fn helper_parsers_match_the_python_contract() {
        assert_eq!(decode_base64("aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(decode_base64("IyB0"), Some(b"# t".to_vec()));
        assert_eq!(decode_base64("not base64!"), None);

        let (meta, body) =
            parse_frontmatter("---\nname: 大纲\ndescription: \"写大纲\"\n---\n\n# 大纲\n");
        assert_eq!(meta.get("name").and_then(Value::as_str), Some("大纲"));
        assert_eq!(
            meta.get("description").and_then(Value::as_str),
            Some("写大纲")
        );
        assert_eq!(body, "# 大纲\n");
        let (no_meta, same) = parse_frontmatter("# 没有 frontmatter");
        assert!(no_meta.is_empty());
        assert_eq!(same, "# 没有 frontmatter");

        assert!(clean_skill_path("../escape.txt").is_err());
        assert!(clean_skill_path("/abs/SKILL.md").is_err());
        assert_eq!(clean_skill_path("docs/").expect("dir marker"), "docs/");
        assert!(clean_skill_slug(".hidden").is_err());
        assert_eq!(clean_skill_slug(" ok ").expect("slug"), "ok");
        assert_eq!(clean_copy_policy("lock").expect("policy"), "lock");
        assert!(clean_copy_policy("everything").is_err());
    }
}
