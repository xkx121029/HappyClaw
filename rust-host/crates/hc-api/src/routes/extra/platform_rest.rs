//! 平台剩余面补齐：ACP 全局 runner、备份别名、admin 概览/指标、邀请码、
//! 设备链路与内部 MCP。
//!
//! 形状照抄 Python 宿主同方法同路径的响应（`api/routers/{acp,backup,admin,
//! providers,storage_backends,usage,settings,device_link,internal_mcp,
//! agent_mcp}.py`、`infra/users/invites.py`）。两类内容分得很清楚：
//!
//! * **真实现**——只改本进程能真正持有的状态：
//!   * `PUT /api/acp` 与 `GET /api/acp/{runner_name}` 读写 `settings` 的
//!     `acp_runners:user:{id}` 键（与 `extra/admin_writes.rs` 同一把钥匙）；
//!   * `/api/backup/auto*`、`/api/backup/export` 是 `/api/admin/*` 的别名，
//!     直接转发到已有 handler；导出用 `hc_ops::archive::create` 现打一份真归档，
//!     流式回给浏览器后立刻删掉（Python 用的是临时目录，等价语义）；
//!   * `GET /api/admin/overview` / `GET /api/admin/metrics` 读 `users`、`agents`
//!     两张真表；
//!   * `DELETE /api/admin/providers/codex-oauth` 删掉 `<home>/codex_oauth.json`
//!     并把 `openai-codex` 行的 `api_key` 清空（与 Python 同一份文件、同一列）；
//!   * `/api/auth/invite*` 是 `user_invites` 表的真 CRUD（Python 只在 HTTP 层把
//!     `/auth/invite` 前缀下线了，`infra/users/invites.py` 的语义仍是现役的：
//!     11 位字母数字码、失效/已用/已撤销的状态判定、1–90 天有效期）；
//!   * `GET /api/device-link/screenshot/{file}` 读
//!     `<home>/device-link/screenshots/*.png` 真文件；
//!   * `PUT /api/device-link/today` 真写 `<home>/device-link/today-config.json`
//!     （与 Python `today/collector.py` 同一份文件、同一套默认值）。
//!
//! * **运行时绑定**——需要 Python 运行时、外部网络、TLS 链路或 SSE 的东西一律回
//!   `501 HOST_NOT_IMPLEMENTED` 并写明具体原因，绝不假装成功，也不回 404：
//!   设备链路的配对/连接/断开/命令/事件流（要 App 侧的 TLS 长连接）、
//!   内部 MCP 桥（要 Python `ConnectorService` 的 internal token 与 connector 实例）、
//!   `/api/mcp/agents` 的 JSON-RPC 与 SSE（要 agent 运行时与专家网关）、
//!   Laya 安装流（要 venv/pip 与进程托管）、用量 Excel 导出（本宿主不写
//!   `usage_log`，也没有 xlsx 写入器）、存储后端文件读取（要挂载 COS/S3/shell）、
//!   `POST /api/downloads/*`（multipart 上传与桌面 WebView 的"在文件夹中显示"）。
//!
//! 已知跨文件缺口（本文件之外，未改动）：`GET /api/device-link/today` 仍在
//! `extra/admin_misc.rs` 里回静态默认配置，读不到这里写下的 `today-config.json`；
//! `POST /api/admin/backup/export`（`extra/parity.rs`）是 Python 没有的方法
//! （FastAPI 会回 405），本文件只补上真实存在的 `GET`，不动它。

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use hc_ops::archive::{self, AgentSnapshot, CreateOptions};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::routes::compat;
use crate::routes::extra::admin_writes;
use crate::state::AppState;

/// `agents/settings/acp.py::_SETTINGS_PREFIX`。
const ACP_RUNNERS_PREFIX: &str = "acp_runners:user:";
/// `acp.py::_ALLOWED_PARSE_MODES`。
const ACP_PARSE_MODES: [&str; 3] = ["call_title", "update_detail", "call_detail"];
/// `acp.py::_DEFAULT_STDIO_BUFFER`。
const ACP_DEFAULT_STDIO_BUFFER: i64 = 50 * 1024 * 1024;

/// `providers/codex_apply.py::CODEX_PROVIDER_NAME`。
const CODEX_PROVIDER_NAME: &str = "openai-codex";
/// `providers/codex_oauth.py::oauth_token_file`（`paths.root / "codex_oauth.json"`）。
const CODEX_TOKEN_FILE: &str = "codex_oauth.json";

/// `infra/users/invites.py::_CODE_ALPHABET` / `_CODE_LENGTH`（11 位字母数字）。
const INVITE_CODE_LENGTH: usize = 11;
/// `invites.py::DEFAULT_EXPIRES_DAYS` / `MIN_EXPIRES_DAYS` / `MAX_EXPIRES_DAYS`。
const INVITE_DEFAULT_EXPIRES_DAYS: i64 = 7;
const INVITE_MIN_EXPIRES_DAYS: i64 = 1;
const INVITE_MAX_EXPIRES_DAYS: i64 = 90;
/// `invite_status_payload` 读的列（`user_invites` 由迁移 009/018 建好）。
const INVITE_COLUMNS: &str = "id, code, note, created_by, created_at, expires_at, used_at, \
                              used_by_user_id, revoked_at, role_name, role";

/// `today/collector.py::DEFAULT_CONFIG` 的键集——`update_config` 只接受这些键。
const TODAY_CONFIG_KEYS: [&str; 12] = [
    "enabled",
    "intervalSeconds",
    "memoryAgentId",
    "activeHours",
    "minPushGapMinutes",
    "maxPushesPerDay",
    "minImportanceToPush",
    "notificationConsent",
    "notificationStorage",
    "sensitivePackages",
    "denyPackages",
    "allowPackages",
];

pub fn router() -> Router<AppState> {
    Router::new()
        // ── ACP 全局 runner（acp.py）────────────────────────────────────────
        .route("/api/acp", put(put_acp_runners))
        .route("/api/acp/{runner_name}", get(get_acp_runner))
        // ── 备份别名（backup.py 同时挂在 /api 与 /api/admin 下）─────────────
        .route(
            "/api/backup/auto",
            get(backup_auto_get).put(backup_auto_put),
        )
        .route("/api/backup/auto/run", post(backup_auto_run))
        .route("/api/backup/export", get(export_backup))
        .route("/api/admin/backup/export", get(export_backup))
        // ── admin 概览 / 指标（admin.py）───────────────────────────────────
        .route("/api/admin/overview", get(admin_overview))
        .route("/api/admin/metrics", get(admin_metrics))
        // ── Codex 登出（providers.py）──────────────────────────────────────
        .route(
            "/api/admin/providers/codex-oauth",
            delete(codex_oauth_logout),
        )
        // ── 存储后端文件（storage_backends.py）─────────────────────────────
        .route(
            "/api/admin/storage-backends/{backend_id}/download",
            get(storage_backend_download),
        )
        .route(
            "/api/admin/storage-backends/{backend_id}/file",
            get(storage_backend_file),
        )
        // ── 用量导出（usage.py）───────────────────────────────────────────
        .route("/api/usage/export.xlsx", get(usage_export))
        .route("/api/admin/usage/export.xlsx", get(admin_usage_export))
        // ── 邀请码（infra/users/invites.py）────────────────────────────────
        .route(
            "/api/auth/invite",
            get(list_invites)
                .post(create_invite)
                .put(invite_collection_unsupported)
                .patch(invite_collection_unsupported)
                .delete(invite_collection_unsupported),
        )
        .route(
            "/api/auth/invite/{code}",
            get(get_invite)
                .put(put_invite)
                .patch(patch_invite)
                .delete(delete_invite),
        )
        // ── 下载（settings.py）────────────────────────────────────────────
        .route("/api/downloads/link", post(downloads_link_create))
        .route("/api/downloads/link/{token}", get(downloads_link_open))
        .route("/api/downloads/local", post(downloads_local_save))
        // ── 设备链路（device_link.py）──────────────────────────────────────
        .route("/api/device-link/pair", post(device_link_pair))
        .route("/api/device-link/connect", post(device_link_connect))
        .route("/api/device-link/disconnect", post(device_link_disconnect))
        .route("/api/device-link/command", post(device_link_command))
        .route("/api/device-link/events", get(device_link_events))
        .route(
            "/api/device-link/screenshot/{filename}",
            get(device_link_screenshot),
        )
        .route("/api/device-link/today", put(device_link_today_update))
        // ── 内部 MCP 桥（internal_mcp.py）──────────────────────────────────
        .route(
            "/api/internal/mcp/{kind}/{instance_id}",
            post(internal_mcp_post)
                .get(internal_mcp_get)
                .delete(internal_mcp_delete),
        )
        // ── 专家 MCP 网关（agent_mcp.py）───────────────────────────────────
        .route(
            "/api/mcp/agents",
            post(mcp_agents_post)
                .get(mcp_agents_get)
                .delete(mcp_agents_delete),
        )
        // ── Laya 安装流（decision.py）──────────────────────────────────────
        .route("/api/settings/decision/laya/install", post(laya_install))
}

// ── 通用小工具 ──────────────────────────────────────────────────────────────

fn unavailable(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::NOT_IMPLEMENTED, "HOST_NOT_IMPLEMENTED", message)
}

fn bad_args(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("SLASH_BAD_ARGS", message)
}

fn not_found(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("NOT_FOUND", message)
}

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn io_error(err: std::io::Error) -> ApiError {
    ApiError::code_zh("IO_ERROR", err.to_string())
}

fn body_object(body: &Value) -> Result<&Map<String, Value>, ApiError> {
    body.as_object()
        .ok_or_else(|| bad_args("request body must be a JSON object"))
}

fn optional_text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

// ── ACP 全局 runner ─────────────────────────────────────────────────────────

fn acp_settings_key(state: &AppState) -> String {
    format!("{ACP_RUNNERS_PREFIX}{}", state.owner.id)
}

fn acp_runners(state: &AppState) -> Result<Map<String, Value>, ApiError> {
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, &acp_settings_key(state)))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    Ok(stored
        .as_ref()
        .and_then(|value| value.get("runners"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default())
}

fn save_acp_runners(state: &AppState, runners: &Map<String, Value>) -> Result<(), ApiError> {
    let payload = json!({ "runners": Value::Object(runners.clone()) }).to_string();
    state
        .db
        .with(|conn| hc_db::settings::put(conn, &acp_settings_key(state), &payload))?;
    Ok(())
}

/// `ACPRunnerBody`：缺省字段按 Python 的模型默认值补齐，`tool_parse_mode` 校验。
fn normalize_acp_runner(object: &Map<String, Value>) -> Result<Value, ApiError> {
    let mode = object
        .get("tool_parse_mode")
        .and_then(Value::as_str)
        .unwrap_or("update_detail");
    if !ACP_PARSE_MODES.contains(&mode) {
        return Err(bad_args(format!(
            "tool_parse_mode must be one of {ACP_PARSE_MODES:?}"
        )));
    }
    Ok(json!({
        "enabled": object.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        "command": optional_text(object, "command").unwrap_or_default(),
        "args": object
            .get("args")
            .cloned()
            .filter(Value::is_array)
            .unwrap_or_else(|| json!([])),
        "env": object
            .get("env")
            .cloned()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        "trusted": object.get("trusted").and_then(Value::as_bool).unwrap_or(false),
        "tool_parse_mode": mode,
        "stdio_buffer_limit_bytes": object
            .get("stdio_buffer_limit_bytes")
            .and_then(Value::as_i64)
            .unwrap_or(ACP_DEFAULT_STDIO_BUFFER),
    }))
}

/// `PUT /api/acp`——`ACPRunnersBody` 整体替换当前用户的 runner 定义。
pub async fn put_acp_runners(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let incoming = match object.get("runners") {
        Some(Value::Null) | None => Map::new(),
        Some(Value::Object(runners)) => runners.clone(),
        Some(_) => return Err(bad_args("runners must be an object")),
    };
    let mut runners = Map::new();
    for (name, value) in incoming {
        let key = name.trim().to_string();
        if key.is_empty() {
            return Err(bad_args("runner name cannot be empty"));
        }
        let entry = value
            .as_object()
            .ok_or_else(|| bad_args(format!("runner {key:?} must be an object")))?;
        runners.insert(key, normalize_acp_runner(entry)?);
    }
    save_acp_runners(&state, &runners)?;
    Ok(Json(json!({ "runners": runners })))
}

/// `GET /api/acp/{runner_name}`——单个 runner 定义，未定义回 404。
pub async fn get_acp_runner(
    State(state): State<AppState>,
    Path(runner_name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let runners = acp_runners(&state)?;
    runners
        .get(runner_name.as_str())
        .cloned()
        .map(Json)
        .ok_or_else(|| not_found(format!("ACP runner {runner_name:?} not found")))
}

// ── 备份别名与导出 ──────────────────────────────────────────────────────────

/// `GET /api/backup/auto`——转发给 `compat::admin_backup_auto`（同一个 `settings` 键）。
pub async fn backup_auto_get(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    compat::admin_backup_auto(State(state)).await
}

/// `PUT /api/backup/auto`——转发给 `admin_writes::put_backup_auto`。
pub async fn backup_auto_put(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    admin_writes::put_backup_auto(State(state), Json(body)).await
}

/// `POST /api/backup/auto/run`——转发给 `admin_writes::run_backup_auto`。
pub async fn backup_auto_run(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    admin_writes::run_backup_auto(State(state)).await
}

fn home(state: &AppState) -> &std::path::Path {
    state.config.layout.root()
}

fn agent_snapshots(state: &AppState) -> hc_core::Result<Vec<AgentSnapshot>> {
    state.db.with(|conn| {
        Ok(hc_db::agents::list(conn)?
            .into_iter()
            .map(|row| AgentSnapshot {
                agent_id: row.agent_id,
                name: row.name,
            })
            .collect())
    })
}

/// 查询串里的布尔开关：只认 Python 的 `true/false`（以及 `1/0`），缺省取默认。
fn flag(params: &HashMap<String, String>, name: &str, fallback: bool) -> bool {
    match params
        .get(name)
        .map(|value| value.trim().to_ascii_lowercase())
    {
        Some(value) if value == "true" || value == "1" => true,
        Some(value) if value == "false" || value == "0" => false,
        _ => fallback,
    }
}

/// `GET /api/backup/export`（别名 `GET /api/admin/backup/export`）——现打一份真归档
/// 流式返回，不留在 `<home>/backups` 里（Python 用临时目录，这里打完即删）。
pub async fn export_backup(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let agents = agent_snapshots(&state)?;
    let options = CreateOptions {
        include_config: flag(&params, "include_config", true),
        include_workspaces: flag(&params, "include_workspaces", true),
        include_skill_packages: flag(&params, "include_skill_packages", true),
        include_plugins: flag(&params, "include_plugins", true),
        include_knowledge: flag(&params, "include_knowledge", true),
        include_chats: flag(&params, "include_chats", true),
        include_projects: false,
        include_sessions: false,
    };
    let info = archive::create(
        home(&state),
        state.db.schema_version() as i64,
        &agents,
        &options,
    )?;
    let path = archive::resolve_path(home(&state), &info.name)?;
    let bytes = std::fs::read(&path);
    // 临时归档用完即删；删除失败不影响本次响应。
    let _ = archive::delete(home(&state), &info.name);
    let bytes = bytes.map_err(io_error)?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/gzip".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", info.name),
            ),
        ],
        bytes,
    )
        .into_response())
}

// ── admin 概览 / 指标 ───────────────────────────────────────────────────────

/// `GET /api/admin/overview`——`users` / `agents` 两张真表。
pub async fn admin_overview(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let (users, agents) = state.db.with(|conn| {
        let users = hc_db::users::list(conn)?;
        let agents = hc_db::agents::list(conn)?;
        Ok((users, agents))
    })?;
    let user_rows: Vec<Value> = users
        .iter()
        .map(|user| {
            json!({
                "username": user.username,
                "role": user.role,
                // 单用户模式下 agent 是全局的，不再按用户归属。
                "agents": [],
            })
        })
        .collect();
    let agent_rows: Vec<Value> = agents
        .iter()
        .map(|agent| {
            json!({
                "id": agent.id,
                "agent_id": agent.agent_id,
                "name": agent.name,
                "state": agent.last_state.clone().unwrap_or_else(|| "unknown".to_string()),
            })
        })
        .collect();
    Ok(Json(json!({
        "users": user_rows,
        "agents": agent_rows,
        "totals": {
            "users": user_rows.len(),
            "agents": agent_rows.len(),
        },
    })))
}

/// `GET /api/admin/metrics`——`infra/metrics.py::METRICS.snapshot()` 的键集。
///
/// 本宿主没有这些计数器（消息/流错误/cron 都由 Python 运行时累加），所以是真实
/// 的零；`agent_active` 与 Python 一样取当前 agent 行数。
pub async fn admin_metrics(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let agent_active = state
        .db
        .with(|conn| Ok(hc_db::agents::list(conn)?.len() as i64))?;
    Ok(Json(json!({
        "messages_total": 0,
        "stream_errors_total": 0,
        "cron_runs_total": 0,
        "cron_errors_total": 0,
        "agent_active": agent_active,
    })))
}

// ── Codex 登出 ──────────────────────────────────────────────────────────────

/// `DELETE /api/admin/providers/codex-oauth`——删本地 token 文件并清掉
/// `openai-codex` 行的 `api_key`（Python 还要求 agent 重载，本宿主没有运行时）。
pub async fn codex_oauth_logout(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    let token_path = home(&state).join(CODEX_TOKEN_FILE);
    if token_path.is_file() {
        std::fs::remove_file(&token_path).map_err(io_error)?;
    }
    let now = hc_core::now_secs();
    state.db.with(|conn| {
        conn.execute(
            "UPDATE providers SET api_key = NULL, updated_at = ?1 WHERE name = ?2",
            rusqlite::params![now, CODEX_PROVIDER_NAME],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

// ── 存储后端文件 ────────────────────────────────────────────────────────────

fn backend_id(raw: &str) -> Result<i64, ApiError> {
    raw.trim()
        .parse::<i64>()
        .map_err(|_| bad_args(format!("{raw:?} is not a storage backend id")))
}

fn backend_exists(state: &AppState, id: i64) -> Result<bool, ApiError> {
    Ok(state.db.with(|conn| {
        conn.query_row("SELECT 1 FROM storage_backends WHERE id = ?1", [id], |_| {
            Ok(())
        })
        .optional()
        .map_err(db_err)
        .map(|row| row.is_some())
    })?)
}

/// 读取预览/下载需要的 `path` 查询参数（Python 的 `Query(..., min_length=1)`）。
fn required_path(params: &HashMap<String, String>) -> Result<String, ApiError> {
    params
        .get("path")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| bad_args("path query parameter is required"))
}

fn backend_browse_unavailable() -> ApiError {
    unavailable(
        "存储后端的目录浏览/文件读取要先按行内的凭据挂载（COS/S3/rclone/Docker），\
         本宿主没有挂载层，无法读取远端文件",
    )
}

/// `GET /api/admin/storage-backends/{id}/download?path=&preview=`——行存在才 501。
pub async fn storage_backend_download(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let id = backend_id(&raw_id)?;
    let _path = required_path(&params)?;
    if !backend_exists(&state, id)? {
        return Err(not_found("storage backend not found"));
    }
    Err(backend_browse_unavailable())
}

/// `GET /api/admin/storage-backends/{id}/file?path=`——同上，预览用 UTF-8 文本。
pub async fn storage_backend_file(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let id = backend_id(&raw_id)?;
    let _path = required_path(&params)?;
    if !backend_exists(&state, id)? {
        return Err(not_found("storage backend not found"));
    }
    Err(backend_browse_unavailable())
}

// ── 用量导出 ────────────────────────────────────────────────────────────────

fn usage_export_unavailable() -> ApiError {
    unavailable(
        "用量明细导出要读 Python 的 usage_log 台账并写 xlsx（openpyxl）；\
         本宿主既不写用量行，也没有 xlsx 写入器",
    )
}

/// `GET /api/usage/export.xlsx`。
pub async fn usage_export() -> Result<Json<Value>, ApiError> {
    Err(usage_export_unavailable())
}

/// `GET /api/admin/usage/export.xlsx`。
pub async fn admin_usage_export() -> Result<Json<Value>, ApiError> {
    Err(usage_export_unavailable())
}

// ── 邀请码 ──────────────────────────────────────────────────────────────────

/// `infra/db/repos/invites.py::InviteRow`。
struct InviteRow {
    id: i64,
    code: String,
    note: Option<String>,
    created_by: i64,
    created_at: i64,
    expires_at: i64,
    used_at: Option<i64>,
    used_by_user_id: Option<i64>,
    revoked_at: Option<i64>,
    role_name: Option<String>,
    role: Option<String>,
}

fn invite_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<InviteRow> {
    Ok(InviteRow {
        id: row.get(0)?,
        code: row.get(1)?,
        note: row.get(2)?,
        created_by: row.get(3)?,
        created_at: row.get(4)?,
        expires_at: row.get(5)?,
        used_at: row.get(6)?,
        used_by_user_id: row.get(7)?,
        revoked_at: row.get(8)?,
        role_name: row.get(9)?,
        role: row.get(10)?,
    })
}

/// `InviteRow.status`。
fn invite_status(row: &InviteRow, now: i64) -> &'static str {
    if row.revoked_at.is_some() {
        "revoked"
    } else if row.used_at.is_some() {
        "used"
    } else if row.expires_at <= now {
        "expired"
    } else {
        "pending"
    }
}

/// `invite_status_payload`。
fn invite_payload(row: &InviteRow, now: i64) -> Value {
    json!({
        "id": row.id,
        "code": row.code,
        "note": row.note,
        "created_by": row.created_by,
        "created_at": row.created_at,
        "expires_at": row.expires_at,
        "used_at": row.used_at,
        "used_by_user_id": row.used_by_user_id,
        "revoked_at": row.revoked_at,
        "status": invite_status(row, now),
        "role_name": row.role_name,
        "role": row.role,
    })
}

fn invite_by_code(conn: &Connection, code: &str) -> hc_core::Result<Option<InviteRow>> {
    conn.query_row(
        &format!("SELECT {INVITE_COLUMNS} FROM user_invites WHERE code = ?1"),
        [code],
        invite_from,
    )
    .optional()
    .map_err(db_err)
}

/// `generate_invite_code`：11 位字母数字。用 ULID（Crockford base32）取前缀，
/// 与本仓库其他一次性令牌（`admin_writes::new_access_token`）同一套熵源。
fn new_invite_code() -> String {
    let raw = format!(
        "{}{}",
        hc_core::ids::new_ulid(),
        hc_core::ids::new_ulid().to_lowercase()
    );
    raw.chars().take(INVITE_CODE_LENGTH).collect()
}

fn invite_invalid(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("INVITE_INVALID", message)
}

/// `GET /api/auth/invite`——`InviteRow[]`，最新在前（`InviteRepo.list_all`）。
pub async fn list_invites(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {INVITE_COLUMNS} FROM user_invites ORDER BY created_at DESC, id DESC"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], invite_from)
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows)
    })?;
    let now = hc_core::now_secs();
    Ok(Json(Value::Array(
        rows.iter().map(|row| invite_payload(row, now)).collect(),
    )))
}

/// `POST /api/auth/invite`——建一张一次性邀请码（`InviteService.create`）。
pub async fn create_invite(
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let object = match body {
        Some(Json(value)) => body_object(&value)?.clone(),
        None => Map::new(),
    };
    let days = object
        .get("expires_in_days")
        .and_then(Value::as_i64)
        .unwrap_or(INVITE_DEFAULT_EXPIRES_DAYS);
    if !(INVITE_MIN_EXPIRES_DAYS..=INVITE_MAX_EXPIRES_DAYS).contains(&days) {
        // Python 用 `FORBIDDEN` 码 + 显式 400 状态（`InviteService.create`）。
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "FORBIDDEN",
            format!(
                "expires_in_days must be between {INVITE_MIN_EXPIRES_DAYS} \
                 and {INVITE_MAX_EXPIRES_DAYS}"
            ),
        ));
    }
    let note = optional_text(&object, "note");
    let role_name = optional_text(&object, "role_name");
    let role = optional_text(&object, "role");
    let created_by = state.owner.id;
    let now = hc_core::now_secs();
    let expires_at = now + days * 86_400;
    let created = state.db.with(|conn| {
        for _ in 0..8 {
            let code = new_invite_code();
            if invite_by_code(conn, &code)?.is_some() {
                continue;
            }
            conn.execute(
                "INSERT INTO user_invites(code, created_by, note, created_at, expires_at, \
                                          role_name, role)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![&code, created_by, &note, now, expires_at, &role_name, &role],
            )
            .map_err(db_err)?;
            return invite_by_code(conn, &code)?
                .ok_or_else(|| hc_core::Error::new("INTERNAL_ERROR", "failed to read new invite"));
        }
        Err(hc_core::Error::new(
            "INTERNAL_ERROR",
            "failed to allocate invite code",
        ))
    })?;
    Ok((StatusCode::CREATED, Json(invite_payload(&created, now))))
}

/// `GET /api/auth/invite/{code}`——兑换前校验（`InviteService.validate`）：
/// 可用时回 `{ok, expires_at}`，已用/过期/撤销分别是 409/410/410。
pub async fn get_invite(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let cleaned = code.trim().to_string();
    if cleaned.is_empty() {
        return Err(invite_invalid("invite code required"));
    }
    let row = state
        .db
        .with(|conn| invite_by_code(conn, &cleaned))?
        .ok_or_else(|| invite_invalid("invite not found"))?;
    let now = hc_core::now_secs();
    match invite_status(&row, now) {
        "used" => Err(ApiError::new(
            StatusCode::CONFLICT,
            "INVITE_USED",
            "invite already used",
        )),
        "expired" => Err(ApiError::new(
            StatusCode::GONE,
            "INVITE_EXPIRED",
            "invite expired",
        )),
        "revoked" => Err(ApiError::new(
            StatusCode::GONE,
            "INVITE_REVOKED",
            "invite revoked",
        )),
        _ => Ok(Json(json!({ "ok": true, "expires_at": row.expires_at }))),
    }
}

/// 邀请码可变的只有 `note` / `expires_at` / `revoked_at`，且只对 `pending` 生效。
fn update_invite(state: &AppState, code: &str, body: &Value) -> Result<Json<Value>, ApiError> {
    let object = body_object(body)?;
    let cleaned = code.trim().to_string();
    let row = state
        .db
        .with(|conn| invite_by_code(conn, &cleaned))?
        .ok_or_else(|| not_found("invite not found"))?;
    let now = hc_core::now_secs();
    let status = invite_status(&row, now);
    if status != "pending" {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "INVITE_INVALID",
            format!("invite cannot be modified (status={status})"),
        ));
    }
    let note = match object.get("note") {
        Some(Value::Null) => None,
        Some(value) => value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string),
        None => row.note.clone(),
    };
    let mut expires_at = row.expires_at;
    if let Some(days) = object.get("expires_in_days") {
        let days = days
            .as_i64()
            .ok_or_else(|| bad_args("expires_in_days must be an integer"))?;
        if !(INVITE_MIN_EXPIRES_DAYS..=INVITE_MAX_EXPIRES_DAYS).contains(&days) {
            return Err(bad_args(format!(
                "expires_in_days must be between {INVITE_MIN_EXPIRES_DAYS} \
                 and {INVITE_MAX_EXPIRES_DAYS}"
            )));
        }
        expires_at = now + days * 86_400;
    }
    let revoked_at = if object
        .get("revoked")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        Some(now)
    } else {
        row.revoked_at
    };
    let updated = state.db.with(|conn| {
        conn.execute(
            "UPDATE user_invites SET note = ?1, expires_at = ?2, revoked_at = ?3 WHERE code = ?4",
            rusqlite::params![&note, expires_at, revoked_at, &cleaned],
        )
        .map_err(db_err)?;
        invite_by_code(conn, &cleaned)?
            .ok_or_else(|| hc_core::Error::new("NOT_FOUND", "invite not found"))
    })?;
    Ok(Json(invite_payload(&updated, now)))
}

/// `PUT /api/auth/invite/{code}`——与 PATCH 同一份可变字段（幂等写入）。
pub async fn put_invite(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    update_invite(&state, &code, &body)
}

/// `PATCH /api/auth/invite/{code}`——`note` / `expires_in_days` / `revoked`。
pub async fn patch_invite(
    State(state): State<AppState>,
    Path(code): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    update_invite(&state, &code, &body)
}

/// `DELETE /api/auth/invite/{code}`——真删一行，未找到回 404。
pub async fn delete_invite(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<StatusCode, ApiError> {
    let cleaned = code.trim().to_string();
    let removed = state.db.with(|conn| {
        conn.execute("DELETE FROM user_invites WHERE code = ?1", [&cleaned])
            .map_err(db_err)
    })?;
    if removed == 0 {
        return Err(not_found("invite not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// 集合本身只有 GET/POST；PUT/PATCH/DELETE 没有意义，回 405 而不是 404。
pub async fn invite_collection_unsupported() -> Result<Json<Value>, ApiError> {
    Err(ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "METHOD_NOT_ALLOWED",
        "the invite collection accepts GET and POST; address a single invite by code",
    ))
}

// ── 下载 ────────────────────────────────────────────────────────────────────

fn downloads_upload_unavailable() -> ApiError {
    unavailable(
        "下载端点收的是 multipart/form-data 的文件上传；本宿主的 axum 构建没有 multipart \
         解析器，无法接收请求体里的字节",
    )
}

/// `POST /api/downloads/link`——把 dashboard 已取到的字节存成短链。
pub async fn downloads_link_create() -> Result<Json<Value>, ApiError> {
    Err(downloads_upload_unavailable())
}

/// `GET /api/downloads/link/{token}`——短链只在 `POST /api/downloads/link` 建过之后
/// 才存在；这里连创建都收不了，所以没有任何可用的 token。
pub async fn downloads_link_open(Path(_token): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "短链由 POST /api/downloads/link 创建（multipart 上传），本宿主收不了该请求，\
         因此不存在任何有效 token",
    ))
}

/// `POST /api/downloads/local`——写系统下载目录并在文件管理器里显示。
pub async fn downloads_local_save() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "本地保存既需要 multipart 上传，也需要桌面 WebView 的“在文件夹中显示”\
         （Python 的 reveal_download）；本宿主两者都没有",
    ))
}

// ── 设备链路 ────────────────────────────────────────────────────────────────

fn device_link_runtime_unavailable(action: &str) -> ApiError {
    unavailable(format!(
        "设备链路{action}要连手机 App 的跨局域网 TLS 长连接（DeviceLinkClient），\
         本宿主没有该客户端与配对状态机"
    ))
}

/// `POST /api/device-link/pair`。
pub async fn device_link_pair() -> Result<Json<Value>, ApiError> {
    Err(device_link_runtime_unavailable("配对"))
}

/// `POST /api/device-link/connect`。
pub async fn device_link_connect() -> Result<Json<Value>, ApiError> {
    Err(device_link_runtime_unavailable("连接"))
}

/// `POST /api/device-link/disconnect`。
pub async fn device_link_disconnect() -> Result<Json<Value>, ApiError> {
    Err(device_link_runtime_unavailable("断开"))
}

/// `POST /api/device-link/command`。
pub async fn device_link_command() -> Result<Json<Value>, ApiError> {
    Err(device_link_runtime_unavailable("命令执行"))
}

/// `GET /api/device-link/events`——SSE 实时事件流。
pub async fn device_link_events() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "设备链路事件是 SSE 长连接，由 device_link 客户端的订阅队列驱动；\
         本宿主没有该客户端，没有事件可推",
    ))
}

/// `GET /api/device-link/screenshot/{filename}`——`screenshots/*.png` 的真文件。
pub async fn device_link_screenshot(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Result<Response, ApiError> {
    let missing = || {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "DEVICE_LINK_SCREENSHOT_NOT_FOUND",
            "screenshot not found",
        )
    };
    // `manager.screenshot_path` 只取 basename，并只接受 `.png`。
    let name = filename
        .rsplit(|ch| ch == '/' || ch == '\\')
        .next()
        .unwrap_or("")
        .to_string();
    if name.is_empty() || name == ".." || !name.ends_with(".png") {
        return Err(missing());
    }
    let path = home(&state)
        .join("device-link")
        .join("screenshots")
        .join(&name);
    if !path.is_file() {
        return Err(missing());
    }
    let bytes = std::fs::read(&path).map_err(io_error)?;
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/png".to_string())],
        bytes,
    )
        .into_response())
}

/// `today/collector.py::DEFAULT_CONFIG`（与 `extra/admin_misc.rs` 的只读形状一致；
/// 那个模块的默认值不公开，所以这里各自持有一份）。
fn today_default_config() -> Value {
    json!({
        "enabled": true,
        "intervalSeconds": 300,
        "memoryAgentId": null,
        "activeHours": { "start": "08:00", "end": "22:00" },
        "minPushGapMinutes": 60,
        "maxPushesPerDay": 6,
        "minImportanceToPush": 2,
        "notificationConsent": false,
        "notificationStorage": "none",
        "sensitivePackages": [
            "com.android.mms",
            "com.google.android.apps.messaging",
            "com.android.vending",
            "com.google.android.apps.authenticator2",
            "com.android.settings",
        ],
        "denyPackages": [],
        "allowPackages": [],
    })
}

/// `TodayCollector.config()`：默认值 + 落盘值（只认已知键，`activeHours` 逐字段合并）。
fn today_config_from(stored: &Map<String, Value>) -> Value {
    let mut config = today_default_config();
    let Some(target) = config.as_object_mut() else {
        return config;
    };
    for (key, value) in stored {
        if key == "activeHours" {
            if let (Value::Object(incoming), Some(Value::Object(current))) =
                (value, target.get_mut("activeHours"))
            {
                for (field, field_value) in incoming {
                    if let Some(text) = field_value.as_str() {
                        current.insert(field.clone(), Value::String(text.to_string()));
                    }
                }
            }
        } else if TODAY_CONFIG_KEYS.contains(&key.as_str()) {
            target.insert(key.clone(), value.clone());
        }
    }
    let storage = target
        .get("notificationStorage")
        .and_then(Value::as_str)
        .unwrap_or("none")
        .to_string();
    if !matches!(storage.as_str(), "none" | "digest" | "memory") {
        target.insert("notificationStorage".into(), json!("none"));
    }
    config
}

/// `PUT /api/device-link/today`——部分更新 `<home>/device-link/today-config.json`。
pub async fn device_link_today_update(
    State(state): State<AppState>,
    body: Option<Json<Value>>,
) -> Result<Json<Value>, ApiError> {
    let patch = match body {
        Some(Json(value)) => body_object(&value)?.clone(),
        None => Map::new(),
    };
    let dir = home(&state).join("device-link");
    let path = dir.join("today-config.json");
    let mut stored = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    for (key, value) in &patch {
        if !TODAY_CONFIG_KEYS.contains(&key.as_str()) {
            continue;
        }
        if key == "activeHours" {
            let mut merged = stored
                .get("activeHours")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if let Value::Object(incoming) = value {
                for (field, field_value) in incoming {
                    let text = match field_value {
                        Value::String(text) => Some(text.clone()),
                        Value::Null => None,
                        other => Some(other.to_string()),
                    };
                    match text {
                        Some(text) => {
                            merged.insert(field.clone(), Value::String(text));
                        }
                        None => {
                            merged.remove(field);
                        }
                    }
                }
            }
            stored.insert(key.clone(), Value::Object(merged));
        } else {
            stored.insert(key.clone(), value.clone());
        }
    }
    std::fs::create_dir_all(&dir).map_err(io_error)?;
    let text = Value::Object(stored.clone()).to_string();
    std::fs::write(&path, text).map_err(io_error)?;
    Ok(Json(json!({ "config": today_config_from(&stored) })))
}

// ── 内部 MCP 桥 ─────────────────────────────────────────────────────────────

fn internal_mcp_unavailable(kind: &str) -> ApiError {
    unavailable(format!(
        "内部 MCP 桥（{kind}）服务的是 Python 侧 connector gateway：实例行、internal \
         token 都由 ConnectorService 的仓库与 secret repo 维护，本宿主没有这两张表，\
         也没有 MCP 协议的 JSON-RPC 处理器"
    ))
}

/// `POST /api/internal/mcp/{kind}/{instance_id}`——connector 的 JSON-RPC 入口。
pub async fn internal_mcp_post(
    Path((_kind, _instance_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    Err(internal_mcp_unavailable("POST"))
}

/// `GET /api/internal/mcp/{kind}/{instance_id}`——streamable HTTP 的 SSE 通道。
pub async fn internal_mcp_get(
    Path((_kind, _instance_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "内部 MCP 桥（GET）是 streamable HTTP 的 SSE 长通道，依赖 connector 实例与 \
         internal token 校验；本宿主两者都没有",
    ))
}

/// `DELETE /api/internal/mcp/{kind}/{instance_id}`——结束会话。
pub async fn internal_mcp_delete(
    Path((_kind, _instance_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    Err(internal_mcp_unavailable("DELETE"))
}

// ── 专家 MCP 网关 ───────────────────────────────────────────────────────────

/// `POST /api/mcp/agents`——MCP `initialize` / `tools/list` / `tools/call`。
pub async fn mcp_agents_post() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "专家 MCP 网关把 MCP 的 JSON-RPC 调用翻译成 agent 回合（AgentMcpGatewayService），\
         本宿主没有 agent 运行时与工具注册表",
    ))
}

/// `GET /api/mcp/agents`——streamable HTTP 的 SSE 通道。
pub async fn mcp_agents_get() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "专家 MCP 网关的 GET 是 SSE 长通道，需要 agent 运行时的事件总线",
    ))
}

/// `DELETE /api/mcp/agents`——协议约定：删会话只是确认，没有任何服务端状态。
pub async fn mcp_agents_delete() -> StatusCode {
    StatusCode::NO_CONTENT
}

// ── Laya 安装 ───────────────────────────────────────────────────────────────

/// `POST /api/settings/decision/laya/install`——装包并流式回日志。
pub async fn laya_install() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "Laya 安装要创建 venv、执行 pip 安装并托管进程，日志还是 SSE 流；\
         本宿主不托管 Python 运行时",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use hc_db::agents::NewAgent;

    /// 每个测试一个独立的临时 home，避免归档/配置互相踩。
    fn test_state(tag: &str) -> AppState {
        let home = std::env::temp_dir().join(format!(
            "hc-platform-rest-{tag}-{}",
            hc_core::ids::new_ulid()
        ));
        let config = hc_core::Config::default()
            .with_bind(Some("127.0.0.1".to_string()), Some(0))
            .with_home(hc_core::PathLayout::new(home));
        AppState::in_memory(config).expect("in-memory app state")
    }

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        )
    }

    fn error_code<T>(result: Result<T, ApiError>) -> (StatusCode, String) {
        let err = result.err().expect("expected an error");
        (err.status, err.code)
    }

    fn insert_agent(state: &AppState, agent_id: &str) {
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id,
                        user_id: Some(owner_id),
                        name: "平台测试",
                        ..NewAgent::default()
                    },
                )
            })
            .expect("insert agent");
    }

    async fn read_json(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
            .await
            .expect("body");
        let payload = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    #[tokio::test]
    async fn acp_runners_replace_read_back_and_validate() {
        let state = test_state("acp");
        let saved = put_acp_runners(
            State(state.clone()),
            Json(json!({
                "runners": {
                    " my-runner ": { "enabled": true, "command": "my-acp" },
                    "other": { "tool_parse_mode": "call_title", "args": ["--x"] },
                }
            })),
        )
        .await
        .expect("put runners")
        .0;
        assert_eq!(saved["runners"]["my-runner"]["enabled"], true);
        assert_eq!(saved["runners"]["my-runner"]["command"], "my-acp");
        // 缺省字段按 ACPRunnerBody 的默认值补齐。
        assert_eq!(saved["runners"]["my-runner"]["trusted"], false);
        assert_eq!(
            saved["runners"]["my-runner"]["tool_parse_mode"],
            "update_detail"
        );
        assert_eq!(
            saved["runners"]["my-runner"]["stdio_buffer_limit_bytes"],
            ACP_DEFAULT_STDIO_BUFFER
        );
        assert_eq!(saved["runners"]["other"]["args"], json!(["--x"]));

        let one = get_acp_runner(State(state.clone()), Path("my-runner".to_string()))
            .await
            .expect("get runner")
            .0;
        assert_eq!(one["command"], "my-acp");

        let missing =
            error_code(get_acp_runner(State(state.clone()), Path("nope".to_string())).await);
        assert_eq!(missing.0, StatusCode::NOT_FOUND);
        assert_eq!(missing.1, "NOT_FOUND");

        let bad_mode = error_code(
            put_acp_runners(
                State(state.clone()),
                Json(json!({ "runners": { "r": { "tool_parse_mode": "nope" } } })),
            )
            .await,
        );
        assert_eq!(bad_mode.0, StatusCode::BAD_REQUEST);

        let empty_name = error_code(
            put_acp_runners(
                State(state.clone()),
                Json(json!({ "runners": { "  ": {} } })),
            )
            .await,
        );
        assert_eq!(empty_name.0, StatusCode::BAD_REQUEST);

        // `runners` 缺省即清空（Python 的 ACPRunnersBody 默认空字典）。
        let cleared = put_acp_runners(State(state.clone()), Json(json!({})))
            .await
            .expect("clear")
            .0;
        assert_eq!(cleared["runners"], json!({}));
    }

    #[tokio::test]
    async fn backup_aliases_share_the_admin_settings_and_write_real_archives() {
        let state = test_state("backup-alias");
        let before = backup_auto_get(State(state.clone()))
            .await
            .expect("get auto")
            .0;
        assert_eq!(before["auto_enabled"], false);
        assert_eq!(before["schedule"], "cron:0 4 * * *");
        assert_eq!(before["retention_count"], 7);

        let saved = backup_auto_put(
            State(state.clone()),
            Json(json!({ "auto_enabled": true, "retention_count": 5 })),
        )
        .await
        .expect("put auto")
        .0;
        assert_eq!(saved["auto_enabled"], true);
        let after = backup_auto_get(State(state.clone()))
            .await
            .expect("re-read")
            .0;
        assert_eq!(after["retention_count"], 5);

        let run = backup_auto_run(State(state.clone())).await.expect("run").0;
        assert_eq!(run["ok"], true);
        let name = run["item"]["name"].as_str().expect("archive name");
        assert!(name.ends_with(".tar.gz"));
    }

    #[tokio::test]
    async fn export_backup_streams_a_real_archive_and_leaves_nothing_behind() {
        let state = test_state("backup-export");
        let response = export_backup(State(state.clone()), query(&[("include_chats", "false")]))
            .await
            .expect("export");
        assert_eq!(response.status(), StatusCode::OK);
        let header_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert_eq!(header_type, "application/gzip");
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024 * 1024)
            .await
            .expect("body");
        assert!(bytes.len() > 16);
        // gzip 魔数，证明是现打的真归档。
        assert_eq!(&bytes[..2], &[0x1f, 0x8b]);
        // 临时归档已删除，`backups` 目录里没有残留。
        let leftovers = archive::list(home(&state)).expect("list backups");
        assert!(leftovers.is_empty(), "leftovers={leftovers:?}");
    }

    #[tokio::test]
    async fn admin_overview_and_metrics_read_real_rows() {
        let state = test_state("overview");
        insert_agent(&state, "overview-agent");

        let overview = admin_overview(State(state.clone()))
            .await
            .expect("overview")
            .0;
        assert_eq!(overview["totals"]["users"], 1);
        assert_eq!(overview["totals"]["agents"], 1);
        assert_eq!(overview["users"][0]["username"], "local-owner");
        assert_eq!(overview["users"][0]["agents"], json!([]));
        assert_eq!(overview["agents"][0]["agent_id"], "overview-agent");
        assert_eq!(overview["agents"][0]["state"], "created");

        let metrics = admin_metrics(State(state.clone()))
            .await
            .expect("metrics")
            .0;
        assert_eq!(metrics["agent_active"], 1);
        assert_eq!(metrics["messages_total"], 0);
        assert_eq!(metrics["cron_errors_total"], 0);
    }

    #[tokio::test]
    async fn codex_logout_deletes_the_token_file_and_clears_the_api_key() {
        let state = test_state("codex");
        let token_path = home(&state).join(CODEX_TOKEN_FILE);
        std::fs::create_dir_all(home(&state)).expect("home dir");
        std::fs::write(&token_path, "{\"access\":\"a\"}").expect("seed token");
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO providers (name, kind, base_url, api_key, extra_json, \
                                            models_json, note, enabled, created_at, updated_at)
                     VALUES (?1, 'openai', 'https://api.example.test/v1', 'sk-oauth', NULL, \
                             '[]', NULL, 1, 0, 0)",
                    [CODEX_PROVIDER_NAME],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("seed provider");

        let status = codex_oauth_logout(State(state.clone()))
            .await
            .expect("logout");
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(!token_path.exists());
        let row = state
            .db
            .with(|conn| hc_db::providers::get_by_name(conn, CODEX_PROVIDER_NAME))
            .expect("provider lookup")
            .expect("provider row");
        assert!(row.api_key.is_none());

        // 幂等：再调一次仍然是 204。
        assert_eq!(
            codex_oauth_logout(State(state.clone()))
                .await
                .expect("second logout"),
            StatusCode::NO_CONTENT
        );
    }

    #[tokio::test]
    async fn storage_backend_reads_check_the_row_before_reporting_no_mount() {
        let state = test_state("storage");
        let bad_id = error_code(
            storage_backend_file(
                State(state.clone()),
                Path("abc".to_string()),
                query(&[("path", "a.txt")]),
            )
            .await,
        );
        assert_eq!(bad_id.0, StatusCode::BAD_REQUEST);

        let missing_path = error_code(
            storage_backend_file(State(state.clone()), Path("1".to_string()), query(&[])).await,
        );
        assert_eq!(missing_path.0, StatusCode::BAD_REQUEST);

        let unknown = error_code(
            storage_backend_download(
                State(state.clone()),
                Path("7".to_string()),
                query(&[("path", "dir/a.bin")]),
            )
            .await,
        );
        assert_eq!(unknown.0, StatusCode::NOT_FOUND);
        assert_eq!(unknown.1, "NOT_FOUND");

        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO storage_backends (name, kind, enabled, created_at, updated_at)
                     VALUES ('local', 'filesystem', 1, 0, 0)",
                    [],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("seed backend");

        let download = error_code(
            storage_backend_download(
                State(state.clone()),
                Path("1".to_string()),
                query(&[("path", "dir/a.bin"), ("preview", "false")]),
            )
            .await,
        );
        assert_eq!(download.0, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(download.1, "HOST_NOT_IMPLEMENTED");

        let file = error_code(
            storage_backend_file(
                State(state.clone()),
                Path("1".to_string()),
                query(&[("path", "dir/a.txt")]),
            )
            .await,
        );
        assert_eq!(file.0, StatusCode::NOT_IMPLEMENTED);
    }

    #[tokio::test]
    async fn usage_exports_report_not_implemented() {
        for (status, code) in [
            error_code(usage_export().await),
            error_code(admin_usage_export().await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[tokio::test]
    async fn invite_crud_round_trip_covers_every_status() {
        let state = test_state("invites");
        let (status, created) = create_invite(
            State(state.clone()),
            Some(Json(
                json!({ "note": "  第一个邀请 ", "expires_in_days": 3 }),
            )),
        )
        .await
        .expect("create invite");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["note"], "第一个邀请");
        assert_eq!(created["status"], "pending");
        assert_eq!(created["created_by"], state.owner.id);
        let code = created["code"].as_str().expect("code").to_string();
        assert_eq!(code.chars().count(), INVITE_CODE_LENGTH);
        let expires_at = created["expires_at"].as_i64().expect("expires_at");
        assert_eq!(
            expires_at,
            created["created_at"].as_i64().unwrap() + 3 * 86_400
        );

        let listed = list_invites(State(state.clone())).await.expect("list").0;
        assert_eq!(listed.as_array().expect("array").len(), 1);

        let valid = get_invite(State(state.clone()), Path(code.clone()))
            .await
            .expect("validate")
            .0;
        assert_eq!(valid["ok"], true);
        assert_eq!(valid["expires_at"], expires_at);

        let unknown =
            error_code(get_invite(State(state.clone()), Path("missing".to_string())).await);
        assert_eq!(unknown.0, StatusCode::BAD_REQUEST);
        assert_eq!(unknown.1, "INVITE_INVALID");

        let patched = patch_invite(
            State(state.clone()),
            Path(code.clone()),
            Json(json!({ "note": "改过", "expires_in_days": 10 })),
        )
        .await
        .expect("patch")
        .0;
        assert_eq!(patched["note"], "改过");
        assert!(patched["expires_at"].as_i64().unwrap() > expires_at);

        let bad_days = error_code(
            patch_invite(
                State(state.clone()),
                Path(code.clone()),
                Json(json!({ "expires_in_days": 500 })),
            )
            .await,
        );
        assert_eq!(bad_days.0, StatusCode::BAD_REQUEST);

        let put = put_invite(
            State(state.clone()),
            Path(code.clone()),
            Json(json!({ "revoked": true })),
        )
        .await
        .expect("put revoke")
        .0;
        assert_eq!(put["status"], "revoked");
        assert!(put["revoked_at"].as_i64().is_some());

        let revoked = error_code(get_invite(State(state.clone()), Path(code.clone())).await);
        assert_eq!(revoked.0, StatusCode::GONE);
        assert_eq!(revoked.1, "INVITE_REVOKED");

        let after_revoke = error_code(
            patch_invite(
                State(state.clone()),
                Path(code.clone()),
                Json(json!({ "note": "x" })),
            )
            .await,
        );
        assert_eq!(after_revoke.0, StatusCode::CONFLICT);
        assert_eq!(after_revoke.1, "INVITE_INVALID");

        assert_eq!(
            delete_invite(State(state.clone()), Path(code.clone()))
                .await
                .expect("delete"),
            StatusCode::NO_CONTENT
        );
        let gone = error_code(delete_invite(State(state.clone()), Path(code.clone())).await);
        assert_eq!(gone.0, StatusCode::NOT_FOUND);

        let collection = error_code(invite_collection_unsupported().await);
        assert_eq!(collection.0, StatusCode::METHOD_NOT_ALLOWED);

        // 有效期超出 1..=90 天 → Python 的 400。
        let bad_create = error_code(
            create_invite(
                State(state.clone()),
                Some(Json(json!({ "expires_in_days": 0 }))),
            )
            .await,
        );
        assert_eq!(bad_create.0, StatusCode::BAD_REQUEST);
        assert_eq!(bad_create.1, "FORBIDDEN");
    }

    #[tokio::test]
    async fn download_endpoints_report_not_implemented() {
        for (status, code) in [
            error_code(downloads_link_create().await),
            error_code(downloads_link_open(Path("token".to_string())).await),
            error_code(downloads_local_save().await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[tokio::test]
    async fn device_link_runtime_operations_report_not_implemented() {
        for (status, code) in [
            error_code(device_link_pair().await),
            error_code(device_link_connect().await),
            error_code(device_link_disconnect().await),
            error_code(device_link_command().await),
            error_code(device_link_events().await),
            error_code(laya_install().await),
            error_code(mcp_agents_post().await),
            error_code(mcp_agents_get().await),
            error_code(internal_mcp_post(Path(("qcc".to_string(), "i".to_string()))).await),
            error_code(internal_mcp_get(Path(("qcc".to_string(), "i".to_string()))).await),
            error_code(internal_mcp_delete(Path(("qcc".to_string(), "i".to_string()))).await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
        // 协议约定：删会话只是确认，没有服务端状态。
        assert_eq!(mcp_agents_delete().await, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn device_link_screenshot_serves_the_real_png_only() {
        let state = test_state("screenshot");
        let dir = home(&state).join("device-link").join("screenshots");
        std::fs::create_dir_all(&dir).expect("screenshots dir");
        let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        std::fs::write(dir.join("shot.png"), png).expect("write png");

        let response = device_link_screenshot(State(state.clone()), Path("shot.png".to_string()))
            .await
            .expect("screenshot");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("image/png")
        );
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .expect("body");
        assert_eq!(&body[..], &png);

        // 带目录的名字只取 basename（与 `manager.screenshot_path` 一致），
        // 但 `..` 与非 `.png` 一律 404。
        let nested = device_link_screenshot(State(state.clone()), Path("sub/shot.png".to_string()))
            .await
            .expect("basename only");
        assert_eq!(nested.status(), StatusCode::OK);
        let parent =
            error_code(device_link_screenshot(State(state.clone()), Path("..".to_string())).await);
        assert_eq!(parent.0, StatusCode::NOT_FOUND);

        let missing = error_code(
            device_link_screenshot(State(state.clone()), Path("nope.png".to_string())).await,
        );
        assert_eq!(missing.0, StatusCode::NOT_FOUND);
        assert_eq!(missing.1, "DEVICE_LINK_SCREENSHOT_NOT_FOUND");

        let not_png = error_code(
            device_link_screenshot(State(state.clone()), Path("shot.txt".to_string())).await,
        );
        assert_eq!(not_png.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn today_update_writes_the_python_config_file() {
        let state = test_state("today");
        let payload = device_link_today_update(
            State(state.clone()),
            Some(Json(json!({
                "notificationConsent": true,
                "notificationStorage": "weird",
                "activeHours": { "start": "07:30" },
                "unknownKey": 1,
            }))),
        )
        .await
        .expect("put today")
        .0;
        assert_eq!(payload["config"]["notificationConsent"], true);
        // 非法 storage 回落成 none（`TodayCollector.config`）。
        assert_eq!(payload["config"]["notificationStorage"], "none");
        assert_eq!(payload["config"]["activeHours"]["start"], "07:30");
        // 未给的 activeHours.end 保留默认值。
        assert_eq!(payload["config"]["activeHours"]["end"], "22:00");
        assert!(payload["config"].get("unknownKey").is_none());

        let path = home(&state).join("device-link").join("today-config.json");
        let stored: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("config file"))
                .expect("json");
        assert_eq!(stored["notificationStorage"], "weird");
        assert!(stored.get("unknownKey").is_none());

        // 没有请求体时仍返回完整配置。
        let empty = device_link_today_update(State(state.clone()), None)
            .await
            .expect("no body")
            .0;
        assert_eq!(empty["config"]["intervalSeconds"], 300);
    }

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        use tower::ServiceExt;

        let builder = axum::http::Request::builder().method(method).uri(uri);
        let request = match body {
            Some(value) => builder
                .header("content-type", "application/json")
                .body(Body::from(value.to_string()))
                .expect("request"),
            None => builder.body(Body::empty()).expect("request"),
        };
        let response = app.clone().oneshot(request).await.expect("router call");
        read_json(response).await
    }

    /// 合并后的应用真的挂上了这些方法+路径（同时验证没有重复路由）。
    #[tokio::test]
    async fn routes_are_mounted_on_the_merged_app() {
        let app = crate::build_router(test_state("mounted"));

        let (status, body) = call(
            &app,
            "PUT",
            "/api/acp",
            Some(json!({ "runners": { "r": { "command": "c" } } })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert_eq!(body["runners"]["r"]["command"], "c");

        let (status, body) = call(&app, "GET", "/api/acp/r", None).await;
        assert_eq!(status, StatusCode::OK, "body={body}");

        let (status, body) = call(&app, "GET", "/api/admin/overview", None).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert_eq!(body["totals"]["agents"], 0);

        let (status, _) = call(&app, "GET", "/api/backup/auto", None).await;
        assert_eq!(status, StatusCode::OK);

        // Python 的 backup 路由只在 GET 上提供导出；POST 对齐为 405，不再假装 501。
        let (status, _) = call(&app, "POST", "/api/admin/backup/export", None).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);

        let (status, body) = call(&app, "GET", "/api/usage/export.xlsx", None).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "body={body}");

        let (status, body) = call(&app, "GET", "/api/auth/invite", None).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert_eq!(body, json!([]));

        let (status, _) = call(&app, "PUT", "/api/auth/invite", Some(json!({}))).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);

        let (status, _) = call(&app, "POST", "/api/device-link/pair", None).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED);

        let (status, _) = call(&app, "DELETE", "/api/mcp/agents", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        let (status, _) = call(&app, "POST", "/api/internal/mcp/qcc/inst", None).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    }
}
