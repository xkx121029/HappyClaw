//! Python 路由表剩余面补齐（dashboard 未调用，但 Python 提供——保持无 404）。
//!
//! 本文件覆盖 `/api/agents/{agent_id}/*` 下最后一批缺口，按实现来源分三类：
//!
//! * **真实读写**：ACP 配置（`settings` 表 `acp_runners:user:<id>` + agent
//!   `config_json["acp"]`）、心跳配置（`config_json["heartbeat"]`）、记忆抽取配置
//!   （`config_json["memory"]`）、`memory/user`（工作区 `USER.md`）、
//!   `memory/daily/{filename}`（工作区 `daily/YYYY-MM-DD.md`）、技能启用/禁用
//!   （`config_json["skills_disabled"]`）、技能跨 agent 复制、工作区
//!   glob/grep/download/mkdir/move/delete/upload、聊天附件上传（`inbound/`）。
//! * **501 `HOST_NOT_IMPLEMENTED`**：需要本宿主没有的运行时——记忆引擎
//!   （atoms/candidates/entities/episodes/journal/raw_events/terminal/portable/
//!   stats/atom_kinds/storage maintenance/manual-review）、SkillHub 市场网络
//!   （search/rankings/install）、ZIP 打包（workspace archive、技能导出）、
//!   文档转换（workspace doc）、媒体预览、网关渠道 bot-creator 轮询。
//! * **400/403/404/405**：参数与所有权错误，与 Python 同码。
//!
//! 路径参数里的 `{id}:action` 两种写法（`memory/atoms/{atom_id}:deprecate` 等）
//! 在 axum/matchit 里无法直接声明（参数必须占满整段），因此注册成
//! `.../atoms/{atom_id}` 的 POST，由 handler 解析 `:deprecate` / `:replace`
//! 后缀——URL 匹配结果与 Python 完全一致。

use std::collections::{HashMap, HashSet};
use std::path::{Path as FsPath, PathBuf};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use hc_db::agents::{AgentPatch, AgentRow};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::routes::agent_extras::agent_row;
use crate::state::AppState;

/// `infra/agents/settings/acp.py::_SETTINGS_PREFIX`：runner 定义按用户全局存一份。
const ACP_SETTINGS_PREFIX: &str = "acp_runners:user:";
/// `acp.py::_BUILTIN_RUNNERS`：内置 runner 不允许删除。
const ACP_BUILTIN_RUNNERS: [&str; 7] = [
    "opencode",
    "codebuddy",
    "claude_code",
    "codex",
    "kimi_code",
    "cursor_cli",
    "pi",
];
/// `acp.py::_ALLOWED_PARSE_MODES`。
const ACP_PARSE_MODES: [&str; 3] = ["call_title", "update_detail", "call_detail"];
/// `acp.py::_DEFAULT_STDIO_BUFFER`。
const ACP_DEFAULT_STDIO_BUFFER: i64 = 50 * 1024 * 1024;

/// `agent_files.py::_HEARTBEAT_DEFAULT`。
const HEARTBEAT_DEFAULTS: [(&str, &str); 6] = [
    ("enabled", "false"),
    ("every", "30m"),
    ("target", "main"),
    ("active_hours_enabled", "false"),
    ("active_hours_start", "08:00"),
    ("active_hours_end", "22:00"),
];

/// `skills/read.py::_SKILLS_ROOT`。
const SKILLS_DIR: &str = "skills";
/// 技能清单文件名。
const SKILL_MANIFEST: &str = "SKILL.md";
/// `workspace.py::_PROTECTED_PREFIX`：内置技能目录不允许被工作区接口改写。
const PROTECTED_PREFIX: &str = "_builtin_skills";
/// glob/grep 的遍历上限，与 `mention_index.py` 的文件数上限同量级。
const WORKSPACE_WALK_LIMIT: usize = 4000;

pub fn router() -> Router<AppState> {
    Router::new()
        // ── ACP（acp.py）────────────────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/acp",
            get(get_acp_config).put(put_acp_config),
        )
        .route("/api/agents/{agent_id}/acp/tool", put(put_acp_tool))
        .route(
            "/api/agents/{agent_id}/acp/{runner_name}",
            get(get_acp_runner)
                .put(put_acp_runner)
                .delete(delete_acp_runner),
        )
        // ── 渠道 bot-creator 轮询（channels.py）：需要网关运行时 ─────────────
        .route(
            "/api/agents/{agent_id}/channels/feishu/bot-creator/poll",
            post(feishu_bot_poll),
        )
        .route(
            "/api/agents/{agent_id}/channels/yuanbao/bot-creator/poll",
            post(yuanbao_bot_poll),
        )
        // ── cron（cron.py）──────────────────────────────────────────────────
        .route("/api/agents/{agent_id}/cron/examples", get(cron_examples))
        .route("/api/agents/{agent_id}/cron/{cron_id}", get(get_cron_job))
        // ── 心跳配置（agent_files.py）────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/heartbeat-config",
            get(get_heartbeat_config).put(put_heartbeat_config),
        )
        // ── 媒体预览（workspace.py）：需要媒体运行时 ─────────────────────────
        .route("/api/agents/{agent_id}/media/preview", get(media_preview))
        // ── 记忆引擎读写面（memory.py）───────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/memory/atoms",
            post(create_atom).get(method_not_allowed),
        )
        .route("/api/agents/{agent_id}/memory/atoms/list", post(list_atoms))
        .route(
            "/api/agents/{agent_id}/memory/atoms/{atom_id}",
            get(get_atom).post(atom_action),
        )
        .route(
            "/api/agents/{agent_id}/memory/candidates/list",
            post(list_candidates),
        )
        .route(
            "/api/agents/{agent_id}/memory/candidates/{candidate_id}",
            get(get_candidate).post(candidate_action),
        )
        .route(
            "/api/agents/{agent_id}/memory/entities/list",
            post(list_entities),
        )
        .route(
            "/api/agents/{agent_id}/memory/entities/{entity_id}",
            get(get_entity),
        )
        .route(
            "/api/agents/{agent_id}/memory/episodes/list",
            post(list_episodes),
        )
        .route(
            "/api/agents/{agent_id}/memory/episodes/{episode_id}",
            get(get_episode),
        )
        .route(
            "/api/agents/{agent_id}/memory/journal/list",
            post(list_journal),
        )
        .route(
            "/api/agents/{agent_id}/memory/journal/recent",
            get(recent_journal),
        )
        .route(
            "/api/agents/{agent_id}/memory/raw_events/list",
            post(list_raw_events),
        )
        .route(
            "/api/agents/{agent_id}/memory/raw_events/{event_id}",
            get(get_raw_event),
        )
        .route(
            "/api/agents/{agent_id}/memory/stats/atom_kinds",
            get(stats_atom_kinds),
        )
        .route(
            "/api/agents/{agent_id}/memory/storage/maintenance",
            get(storage_maintenance),
        )
        .route(
            "/api/agents/{agent_id}/memory/manual-review",
            post(manual_review),
        )
        .route(
            "/api/agents/{agent_id}/memory/portable/pack",
            post(portable_pack),
        )
        .route(
            "/api/agents/{agent_id}/memory/portable/adopt",
            post(portable_adopt),
        )
        .route(
            "/api/agents/{agent_id}/memory/terminal/about_me",
            get(terminal_about_me),
        )
        .route(
            "/api/agents/{agent_id}/memory/terminal/current_focus",
            get(terminal_current_focus),
        )
        .route(
            "/api/agents/{agent_id}/memory/terminal/entities",
            get(terminal_entities),
        )
        .route(
            "/api/agents/{agent_id}/memory/terminal/recent_stories",
            get(terminal_recent_stories),
        )
        .route(
            "/api/agents/{agent_id}/memory/terminal/things_you_told_me",
            get(terminal_things_you_told_me),
        )
        .route(
            "/api/agents/{agent_id}/memory/extract-config",
            get(get_extract_config).put(put_extract_config),
        )
        .route("/api/agents/{agent_id}/memory/user", get(get_user_profile))
        .route(
            "/api/agents/{agent_id}/memory/daily/{filename}",
            get(read_daily_memory).delete(delete_daily_memory),
        )
        // ── 技能（skills/{read,write,hub,toggle}.py）─────────────────────────
        .route("/api/agents/{agent_id}/skills/copy", post(copy_skill))
        .route("/api/agents/{agent_id}/skills/export", post(export_skills))
        .route(
            "/api/agents/{agent_id}/skills/hub/install",
            post(hub_install),
        )
        .route(
            "/api/agents/{agent_id}/skills/hub/rankings",
            get(hub_rankings),
        )
        .route("/api/agents/{agent_id}/skills/hub/search", get(hub_search))
        .route(
            "/api/agents/{agent_id}/skills/{name}/enable",
            post(enable_skill),
        )
        .route(
            "/api/agents/{agent_id}/skills/{name}/disable",
            post(disable_skill),
        )
        .route(
            "/api/agents/{agent_id}/skills/{name}/export",
            get(export_skill),
        )
        // ── 上传 / 工作区（uploads.py、workspace.py）─────────────────────────
        .route("/api/agents/{agent_id}/upload", post(upload_attachment))
        .route(
            "/api/agents/{agent_id}/workspace/archive",
            get(export_archive).post(import_archive),
        )
        .route(
            "/api/agents/{agent_id}/workspace/doc",
            get(read_doc).put(write_doc),
        )
        .route(
            "/api/agents/{agent_id}/workspace/download",
            get(download_file),
        )
        .route(
            "/api/agents/{agent_id}/workspace/file",
            delete(delete_workspace_file),
        )
        .route("/api/agents/{agent_id}/workspace/glob", get(glob_files))
        .route("/api/agents/{agent_id}/workspace/grep", get(grep_files))
        .route("/api/agents/{agent_id}/workspace/mkdir", post(mkdir_dir))
        .route("/api/agents/{agent_id}/workspace/move", post(move_file))
        .route("/api/agents/{agent_id}/workspace/upload", post(upload_file))
}

// ── 通用小工具 ──────────────────────────────────────────────────────────────

fn unavailable(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::NOT_IMPLEMENTED, "HOST_NOT_IMPLEMENTED", message)
}

fn not_found(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("NOT_FOUND", message)
}

fn bad_request(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("SLASH_BAD_ARGS", message)
}

fn forbidden(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("FORBIDDEN", message)
}

fn io_err(err: std::io::Error) -> ApiError {
    ApiError::code_zh("IO_ERROR", err.to_string())
}

fn non_empty(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

/// `infra/agents/workspace/dir.py::workspace_dir_from_config` 的可读子集：
/// `config_json.workspace_dir` 优先，否则 `{HAPPYCLAW_HOME}/agents/<agent_id>`
/// （与 `agent_ops` / `parity` / `agents_writes` 报的是同一个目录）。
fn workspace_dir(state: &AppState, row: &AgentRow) -> PathBuf {
    let configured = hc_tools::agent_config(row)
        .get("workspace_dir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(PathBuf::from);
    configured.unwrap_or_else(|| {
        state
            .config
            .layout
            .root()
            .join("agents")
            .join(&row.agent_id)
    })
}

/// 工作区相对路径 → 绝对路径。Python 的工作区接口把 `/docs/a.md` 当作工作区内路径
/// （前导 `/` 表示工作区根），只拒绝 Windows 盘符/UNC 与 `..` 越界。
fn scoped_path(root: &FsPath, requested: &str) -> Result<PathBuf, ApiError> {
    let trimmed = requested.trim();
    let bytes = trimmed.as_bytes();
    let windows_absolute = (bytes.len() > 1 && bytes[1] == b':') || trimmed.starts_with("\\\\");
    if windows_absolute {
        return Err(forbidden("path escapes workspace"));
    }
    let mut out = root.to_path_buf();
    for part in trimmed.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(forbidden("path escapes workspace")),
            other => out.push(other),
        }
    }
    Ok(out)
}

/// `workspace.py::_assert_workspace_mutable`：工作区根与内置技能目录不可改名/删除。
fn mutable_rel(requested: &str) -> Result<String, ApiError> {
    let text = requested.trim();
    if text.is_empty() {
        return Err(bad_request("path query parameter is required"));
    }
    let posix = text.replace('\\', "/").trim_matches('/').to_string();
    if posix.is_empty() || posix == "." {
        return Err(forbidden("cannot modify workspace root"));
    }
    if posix == PROTECTED_PREFIX
        || posix.starts_with(&format!("{PROTECTED_PREFIX}/"))
        || posix == format!(".octop/{PROTECTED_PREFIX}")
        || posix.starts_with(&format!(".octop/{PROTECTED_PREFIX}/"))
    {
        return Err(forbidden(format!(
            "cannot modify {PROTECTED_PREFIX:?} paths"
        )));
    }
    Ok(posix)
}

fn epoch_secs(time: Option<std::time::SystemTime>) -> i64 {
    time.and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0)
}

fn config_map(row: &AgentRow) -> Map<String, Value> {
    hc_tools::settings::parse_config_json(row.config_json.as_deref())
}

fn save_config(
    state: &AppState,
    row: &AgentRow,
    config: Map<String, Value>,
) -> Result<(), ApiError> {
    let patch = AgentPatch {
        config_json: Some(Value::Object(config).to_string()),
        ..AgentPatch::default()
    };
    state
        .db
        .with(|conn| hc_db::agents::update(conn, &row.agent_id, &patch))?;
    Ok(())
}

/// GET 到只读路径时用的 405（Python 对不存在的 method 组合回 405）。
pub async fn method_not_allowed() -> Result<Json<Value>, ApiError> {
    Err(ApiError::new(
        StatusCode::METHOD_NOT_ALLOWED,
        "METHOD_NOT_ALLOWED",
        "method not allowed for this path",
    ))
}

// ── ACP（acp.py）───────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct AcpRunnerBody {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Map<String, Value>,
    #[serde(default)]
    pub trusted: bool,
    #[serde(default = "default_parse_mode")]
    pub tool_parse_mode: String,
    #[serde(default = "default_stdio_buffer")]
    pub stdio_buffer_limit_bytes: i64,
}

fn default_parse_mode() -> String {
    "update_detail".to_string()
}

fn default_stdio_buffer() -> i64 {
    ACP_DEFAULT_STDIO_BUFFER
}

#[derive(Debug, Deserialize)]
pub struct AcpConfigBody {
    #[serde(default)]
    pub tool_enabled: bool,
    #[serde(default)]
    pub runners: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
pub struct AcpToolBody {
    #[serde(default)]
    pub tool_enabled: bool,
}

fn acp_settings_key(state: &AppState) -> String {
    format!("{ACP_SETTINGS_PREFIX}{}", state.owner.id)
}

/// `ACPSettingsStore.load_runners`：只回已保存的定义（`settings` 表的真实内容），
/// 不替用户补出内置 runner 的命令行——那些随 harness 分发，本宿主没有。
fn load_acp_runners(state: &AppState) -> Result<Map<String, Value>, ApiError> {
    let raw = state
        .db
        .with(|conn| hc_db::settings::get(conn, &acp_settings_key(state)))?;
    let Some(raw) = raw else {
        return Ok(Map::new());
    };
    let parsed: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let object = match &parsed {
        Value::Object(map) => map
            .get("runners")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_else(|| map.clone()),
        _ => Map::new(),
    };
    Ok(object)
}

fn save_acp_runners(state: &AppState, runners: Map<String, Value>) -> Result<(), ApiError> {
    let payload = json!({ "runners": Value::Object(runners) }).to_string();
    state
        .db
        .with(|conn| hc_db::settings::put(conn, &acp_settings_key(state), &payload))?;
    Ok(())
}

/// 校验并补全一个 runner 定义（`acp.py::_validate_runner` + `ACPRunnerBody` 默认值）。
fn normalize_runner(name: &str, raw: &Value) -> Result<Value, ApiError> {
    let body: AcpRunnerBody = serde_json::from_value(raw.clone())
        .map_err(|err| bad_request(format!("runner {name:?}: {err}")))?;
    if !ACP_PARSE_MODES.contains(&body.tool_parse_mode.as_str()) {
        return Err(bad_request(format!(
            "runner {name:?}: tool_parse_mode must be one of {ACP_PARSE_MODES:?}"
        )));
    }
    Ok(json!({
        "enabled": body.enabled,
        "command": body.command,
        "args": body.args,
        "env": body.env,
        "trusted": body.trusted,
        "tool_parse_mode": body.tool_parse_mode,
        "stdio_buffer_limit_bytes": body.stdio_buffer_limit_bytes,
    }))
}

/// `config_json["acp"]["tool_enabled"]`。
fn acp_tool_enabled(row: &AgentRow) -> bool {
    config_map(row)
        .get("acp")
        .and_then(Value::as_object)
        .and_then(|acp| acp.get("tool_enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// `acp.py::_persist_agent_tool_enabled`：只动 `acp.tool_enabled`，并把历史遗留的
/// `acp.runners` 摘掉（runner 定义现在按用户全局保存）。
fn persist_acp_tool(state: &AppState, row: &AgentRow, tool_enabled: bool) -> Result<(), ApiError> {
    let mut config = config_map(row);
    let mut slim: Map<String, Value> = config
        .get("acp")
        .and_then(Value::as_object)
        .map(|acp| {
            acp.iter()
                .filter(|(key, _)| key.as_str() != "runners")
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    if tool_enabled {
        slim.insert("tool_enabled".into(), json!(true));
    } else {
        slim.remove("tool_enabled");
    }
    if slim.is_empty() {
        config.remove("acp");
    } else {
        config.insert("acp".into(), Value::Object(slim));
    }
    save_config(state, row, config)
}

fn acp_payload(state: &AppState, row: &AgentRow) -> Result<Value, ApiError> {
    Ok(json!({
        "tool_enabled": acp_tool_enabled(row),
        "runners": Value::Object(load_acp_runners(state)?),
    }))
}

/// `GET /api/agents/{agent_id}/acp`。
pub async fn get_acp_config(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    acp_payload(&state, &row).map(Json)
}

/// `PUT /api/agents/{agent_id}/acp`：可选地整份替换全局 runner，再写本 agent 的开关。
pub async fn put_acp_config(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<AcpConfigBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    if let Some(raw) = body.runners {
        save_acp_runners(&state, normalize_runners(raw)?)?;
    }
    persist_acp_tool(&state, &row, body.tool_enabled)?;
    let refreshed = agent_row(&state, &agent_id)?;
    acp_payload(&state, &refreshed).map(Json)
}

fn normalize_runners(raw: Map<String, Value>) -> Result<Map<String, Value>, ApiError> {
    let mut out = Map::new();
    for (name, value) in raw {
        let key = non_empty(&name).ok_or_else(|| bad_request("runner name cannot be empty"))?;
        let normalized = normalize_runner(&key, &value)?;
        out.insert(key, normalized);
    }
    Ok(out)
}

/// `PUT /api/agents/{agent_id}/acp/tool`。
pub async fn put_acp_tool(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<AcpToolBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    persist_acp_tool(&state, &row, body.tool_enabled)?;
    let refreshed = agent_row(&state, &agent_id)?;
    Ok(Json(
        json!({ "tool_enabled": acp_tool_enabled(&refreshed) }),
    ))
}

/// `GET /api/agents/{agent_id}/acp/{runner_name}`。
pub async fn get_acp_runner(
    State(state): State<AppState>,
    Path((agent_id, runner_name)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let runners = load_acp_runners(&state)?;
    runners
        .get(&runner_name)
        .cloned()
        .map(Json)
        .ok_or_else(|| not_found(format!("ACP runner {runner_name:?} not found")))
}

/// `PUT /api/agents/{agent_id}/acp/{runner_name}`。
pub async fn put_acp_runner(
    State(state): State<AppState>,
    Path((agent_id, runner_name)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let key = non_empty(&runner_name).ok_or_else(|| bad_request("runner name cannot be empty"))?;
    let normalized = normalize_runner(&key, &body)?;
    let mut runners = load_acp_runners(&state)?;
    runners.insert(key, normalized.clone());
    save_acp_runners(&state, runners)?;
    Ok(Json(normalized))
}

/// `DELETE /api/agents/{agent_id}/acp/{runner_name}`：内置 runner 回 403，未知回 404。
pub async fn delete_acp_runner(
    State(state): State<AppState>,
    Path((agent_id, runner_name)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    agent_row(&state, &agent_id)?;
    if ACP_BUILTIN_RUNNERS.contains(&runner_name.as_str()) {
        return Err(forbidden(format!(
            "built-in runner {runner_name:?} cannot be deleted"
        )));
    }
    let mut runners = load_acp_runners(&state)?;
    if runners.remove(&runner_name).is_none() {
        return Err(not_found(format!("ACP runner {runner_name:?} not found")));
    }
    save_acp_runners(&state, runners)?;
    Ok(StatusCode::NO_CONTENT)
}

// ── 渠道 bot-creator 轮询（channels.py）：需要网关运行时 ─────────────────────

/// `POST /api/agents/{agent_id}/channels/feishu/bot-creator/poll`：轮询飞书
/// 应用创建流程要连 open.feishu.cn 并用会话态（`bot-creator/start` 建的 app id），
/// 本宿主没有网关渠道运行时。
pub async fn feishu_bot_poll(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "飞书机器人创建轮询需要 happyclaw-gateway 的渠道工厂持有 open.feishu.cn 会话态，本宿主没有 IM 网关运行时",
    ))
}

/// `POST /api/agents/{agent_id}/channels/yuanbao/bot-creator/poll`——同理。
pub async fn yuanbao_bot_poll(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "元宝机器人创建轮询需要 happyclaw-gateway 的渠道工厂持有元宝平台会话态，本宿主没有 IM 网关运行时",
    ))
}

// ── cron（cron.py）──────────────────────────────────────────────────────────

/// `GET /api/agents/{agent_id}/cron/examples`（`cron.py::cron_examples`）。
/// 与 `GET …/chat/welcome` 同源：从工作区 `.octop/manifest.json` 读
/// `task_examples`；清单不存在时回 `null`，与 Python 的无示例口径一致。
pub async fn cron_examples(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(json!({
        "task_examples": crate::routes::agent_extras::manifest_task_examples(&state, &row)
    })))
}

/// `GET /api/agents/{agent_id}/cron/{cron_id}`（`cron.py::get_cron`）：真实读
/// `cron_jobs`；job 不属于该 agent 或不存在都回 `NOT_FOUND`。
pub async fn get_cron_job(
    State(state): State<AppState>,
    Path((agent_id, cron_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let job = state
        .db
        .with(|conn| hc_cron::repo::get(conn, &cron_id))?
        .filter(|job| job.agent_id == agent_id)
        .ok_or_else(|| not_found("cron job not found"))?;
    Ok(Json(hc_cron::scheduler::job_json(&job)))
}

// ── 心跳配置（agent_files.py）───────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct HeartbeatBody {
    pub enabled: bool,
    pub every: String,
    pub target: String,
    pub active_hours_enabled: bool,
    pub active_hours_start: String,
    pub active_hours_end: String,
}

fn heartbeat_defaults() -> Map<String, Value> {
    HEARTBEAT_DEFAULTS
        .iter()
        .map(|(key, raw)| match *raw {
            "false" => ((*key).to_string(), json!(false)),
            other => ((*key).to_string(), json!(other)),
        })
        .collect()
}

/// `GET /api/agents/{agent_id}/heartbeat-config`：默认值打底、`config_json
/// ["heartbeat"]` 的已存 key 覆盖。
pub async fn get_heartbeat_config(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let stored = config_map(&row)
        .get("heartbeat")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut payload = heartbeat_defaults();
    for (key, value) in stored {
        payload.insert(key, value);
    }
    Ok(Json(Value::Object(payload)))
}

/// `PUT /api/agents/{agent_id}/heartbeat-config`：整段替换 `heartbeat`，其它
/// `config_json` key（`skills_disabled`、`channels` 等）原样保留。
pub async fn put_heartbeat_config(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<HeartbeatBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let saved = json!({
        "enabled": body.enabled,
        "every": body.every,
        "target": body.target,
        "active_hours_enabled": body.active_hours_enabled,
        "active_hours_start": body.active_hours_start,
        "active_hours_end": body.active_hours_end,
    });
    let mut config = config_map(&row);
    config.insert("heartbeat".into(), saved.clone());
    save_config(&state, &row, config)?;
    Ok(Json(saved))
}

// ── 媒体预览（workspace.py）─────────────────────────────────────────────────

/// `GET /api/agents/{agent_id}/media/preview`：Python 走
/// `resolve_preview_payload`（读工作区/主机的二进制并按嗅探结果定 MIME、对视频做
/// 转码预览）。本宿主没有媒体运行时，不伪造图片/视频字节。
pub async fn media_preview(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let source = params.get("source").map(String::as_str).unwrap_or("");
    if source.trim().is_empty() {
        return Err(bad_request("source query parameter is required"));
    }
    Err(unavailable(
        "媒体预览需要 happyclaw 的媒体运行时（resolve_preview_payload：二进制嗅探、视频转码、file:// 解析），本宿主未内置；可用 /workspace/download 取原始字节",
    ))
}

// ── 记忆引擎（memory.py）：本宿主没有 happyclaw-memory，一律 501 ─────────────

/// `memory.py` 的每个 handler 都是一次 `call_memory_rpc`。本宿主没有该引擎
/// （没有它的 sqlite 库、schema 与 bridge），所以这些面统一回 501 并说清是哪一种
/// 记忆操作，绝不返回空数组冒充「没有记忆」。
fn memory_engine_gap(operation: &str) -> ApiError {
    unavailable(format!(
        "{operation} 由 happyclaw-memory 的 JSON-RPC bridge 提供（atom/entity/episode/journal 存储与语义检索），本宿主未内置记忆引擎；请用 POST /memory/atoms 之外的 Python 宿主完成"
    ))
}

async fn agent_gap(
    state: &AppState,
    agent_id: &str,
    operation: &str,
) -> Result<Json<Value>, ApiError> {
    agent_row(state, agent_id)?;
    Err(memory_engine_gap(operation))
}

/// `POST /api/agents/{agent_id}/memory/atoms`（`memory.py::create_atom`）。
pub async fn create_atom(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "创建长期记忆（create_atom）").await
}

/// `POST /api/agents/{agent_id}/memory/atoms/list`。
pub async fn list_atoms(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "记忆列表（list_atoms）").await
}

/// `GET /api/agents/{agent_id}/memory/atoms/{atom_id}`。
pub async fn get_atom(
    State(state): State<AppState>,
    Path((agent_id, _atom_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "记忆详情（get_atom）").await
}

/// `POST /api/agents/{agent_id}/memory/atoms/{atom_id}:deprecate` /
/// `:replace`。matchit 不支持参数后缀，因此注册在 `{atom_id}` 上再解析后缀；
/// 无法识别的后缀按 Python 的 405 处理。
pub async fn atom_action(
    State(state): State<AppState>,
    Path((agent_id, atom_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let suffix = atom_action_suffix(&atom_id).ok_or_else(|| {
        ApiError::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "METHOD_NOT_ALLOWED",
            "method not allowed for this memory atom path",
        )
    })?;
    let operation = match suffix {
        "deprecate" => "废弃记忆（deprecate_atom）",
        _ => "纠正记忆（replace_atom）",
    };
    agent_gap(&state, &agent_id, operation).await
}

fn atom_action_suffix(raw: &str) -> Option<&'static str> {
    if raw.ends_with(":deprecate") && raw.len() > ":deprecate".len() {
        Some("deprecate")
    } else if raw.ends_with(":replace") && raw.len() > ":replace".len() {
        Some("replace")
    } else {
        None
    }
}

/// `POST /api/agents/{agent_id}/memory/candidates/list`。
pub async fn list_candidates(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "候选记忆列表（list_candidates）").await
}

/// `GET /api/agents/{agent_id}/memory/candidates/{candidate_id}`。
pub async fn get_candidate(
    State(state): State<AppState>,
    Path((agent_id, _candidate_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "候选记忆详情（get_candidate）").await
}

/// `POST /api/agents/{agent_id}/memory/candidates/{id}:promote` / `:reject`。
pub async fn candidate_action(
    State(state): State<AppState>,
    Path((agent_id, candidate_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let operation = if candidate_id.ends_with(":promote") && candidate_id.len() > ":promote".len() {
        "采纳候选记忆（promote_candidate）"
    } else if candidate_id.ends_with(":reject") && candidate_id.len() > ":reject".len() {
        "拒绝候选记忆（reject_candidate）"
    } else {
        return Err(ApiError::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "METHOD_NOT_ALLOWED",
            "method not allowed for this memory candidate path",
        ));
    };
    agent_gap(&state, &agent_id, operation).await
}

/// `POST /api/agents/{agent_id}/memory/entities/list`。
pub async fn list_entities(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "实体列表（list_entities）").await
}

/// `GET /api/agents/{agent_id}/memory/entities/{entity_id}`。
pub async fn get_entity(
    State(state): State<AppState>,
    Path((agent_id, _entity_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "实体详情（get_entity）").await
}

/// `POST /api/agents/{agent_id}/memory/episodes/list`。
pub async fn list_episodes(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "经历列表（list_episodes）").await
}

/// `GET /api/agents/{agent_id}/memory/episodes/{episode_id}`。
pub async fn get_episode(
    State(state): State<AppState>,
    Path((agent_id, _episode_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "经历详情（get_episode）").await
}

/// `POST /api/agents/{agent_id}/memory/journal/list`。
pub async fn list_journal(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "记忆变更日志列表（list_journal）").await
}

/// `GET /api/agents/{agent_id}/memory/journal/recent`。
pub async fn recent_journal(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "最近记忆变更（recent_journal）").await
}

/// `POST /api/agents/{agent_id}/memory/raw_events/list`。
pub async fn list_raw_events(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "原始事件列表（list_raw_events）").await
}

/// `GET /api/agents/{agent_id}/memory/raw_events/{event_id}`。
pub async fn get_raw_event(
    State(state): State<AppState>,
    Path((agent_id, _event_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "原始事件详情（get_raw_event）").await
}

/// `GET /api/agents/{agent_id}/memory/stats/atom_kinds`。
pub async fn stats_atom_kinds(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_gap(&state, &agent_id, "记忆类型统计（stats_atom_kinds）").await
}

/// `GET /api/agents/{agent_id}/memory/storage/maintenance`：
/// `memory_storage.py::maintenance_status` 读的是 `memory_slim` 的维护作业状态，
/// 本宿主没有记忆库也没有维护器，因此不发一份「空闲/完成」的假状态。
pub async fn storage_maintenance(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "记忆存储维护状态由 memory_slim 的维护作业提供（备份 + VACUUM + checkpoint 清理），本宿主没有记忆库文件与维护器；GET /memory/storage/check 报的是真实的空库体检",
    ))
}

/// `POST /api/agents/{agent_id}/memory/manual-review`：要拿 `USER.md`/`MEMORY.md`
/// 与普通记忆做语义比对并生成冲突候选，需要记忆引擎与模型调用。
pub async fn manual_review(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "手工记忆体检（review_manual_memory_documents）要把 USER.md/MEMORY.md 与普通记忆做语义比对并生成冲突候选，需要 happyclaw-memory 与模型调用，本宿主未内置",
    ))
}

/// `POST /api/agents/{agent_id}/memory/portable/pack`：打包记忆库为 `.hmpkg`。
pub async fn portable_pack(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "记忆打包（portable pack）要读出 agent 的 happyclaw-memory sqlite 并写成 .hmpkg，本宿主没有记忆引擎与记忆库文件",
    ))
}

/// `POST /api/agents/{agent_id}/memory/portable/adopt`：把 `.hmpkg` 导入记忆库。
pub async fn portable_adopt(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "记忆导入（portable adopt）要校验 .hmpkg 并写入 happyclaw-memory 的库表，本宿主没有记忆引擎，无法落地任何记忆行",
    ))
}

async fn terminal_gap(
    state: &AppState,
    agent_id: &str,
    operation: &str,
) -> Result<Json<Value>, ApiError> {
    agent_gap(state, agent_id, operation).await
}

/// `GET /api/agents/{agent_id}/memory/terminal/about_me`。
pub async fn terminal_about_me(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    terminal_gap(&state, &agent_id, "终端卡片「关于我」（terminal_about_me）").await
}

/// `GET /api/agents/{agent_id}/memory/terminal/current_focus`。
pub async fn terminal_current_focus(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    terminal_gap(
        &state,
        &agent_id,
        "终端卡片「当前关注」（terminal_current_focus）",
    )
    .await
}

/// `GET /api/agents/{agent_id}/memory/terminal/entities`。
pub async fn terminal_entities(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    terminal_gap(
        &state,
        &agent_id,
        "终端卡片「人物与实体」（terminal_entities）",
    )
    .await
}

/// `GET /api/agents/{agent_id}/memory/terminal/recent_stories`。
pub async fn terminal_recent_stories(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    terminal_gap(
        &state,
        &agent_id,
        "终端卡片「最近的故事」（terminal_recent_stories）",
    )
    .await
}

/// `GET /api/agents/{agent_id}/memory/terminal/things_you_told_me`。
pub async fn terminal_things_you_told_me(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    terminal_gap(
        &state,
        &agent_id,
        "终端卡片「你告诉我的事」（terminal_things_you_told_me）",
    )
    .await
}

// ── 记忆抽取配置（memory.py::_EXTRACT_DEFAULTS）──────────────────────────────

/// `memory.py::_EXTRACT_DEFAULTS`，逐 key 照抄（含 `None` 表示「跟随 harness 默认」）。
fn extract_defaults() -> Map<String, Value> {
    json!({
        "memory_enabled": true,
        "memory_capture_enabled": true,
        "memory_recall_inject_enabled": true,
        "extract_on_session_end": true,
        "extract_trigger_mode": "idle",
        "extract_idle_seconds": 300.0,
        "extract_interval_seconds": 21600.0,
        "aux_model": Value::Null,
        "extract_light_timeout_s": Value::Null,
        "extract_heavy_timeout_s": Value::Null,
        "extract_max_tokens": Value::Null,
        "extract_extra_body": Value::Null,
        "extract_thinking": "auto",
        "extract_max_retries": 2,
        "extract_retry_backoff_s": 1.0,
    })
    .as_object()
    .cloned()
    .expect("object literal")
}

/// `memory.py::_read_extract_config`：默认值打底、`config_json["memory"]` 的已存
/// key 覆盖。
fn read_extract_config(row: &AgentRow) -> Map<String, Value> {
    let stored = config_map(row)
        .get("memory")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let defaults = extract_defaults();
    let mut out = defaults.clone();
    for key in defaults.keys() {
        if let Some(value) = stored.get(key) {
            out.insert(key.clone(), value.clone());
        }
    }
    out
}

/// `memory.py::_MAX_SECONDS` / `_MIN_IDLE_SECONDS` / `_MIN_INTERVAL_SECONDS`。
const EXTRACT_MAX_SECONDS: f64 = 7.0 * 24.0 * 3600.0;
const EXTRACT_MIN_IDLE_SECONDS: f64 = 60.0;
const EXTRACT_MIN_INTERVAL_SECONDS: f64 = 300.0;
/// `memory.py::_MIN_AUX_TIMEOUT_SECONDS` 与 1 小时上界。
const EXTRACT_MIN_AUX_TIMEOUT: f64 = 30.0;
const EXTRACT_MAX_AUX_TIMEOUT: f64 = 3600.0;
/// `memory.py::_MAX_AUX_TOKENS`。
const EXTRACT_MAX_AUX_TOKENS: i64 = 65536;

fn clamp_seconds(value: f64, minimum: f64) -> f64 {
    value.clamp(minimum, EXTRACT_MAX_SECONDS)
}

fn as_number(value: &Value, field: &str) -> Result<f64, ApiError> {
    match value {
        Value::Number(number) => number
            .as_f64()
            .ok_or_else(|| bad_request(format!("{field} must be a number"))),
        Value::String(text) => text
            .trim()
            .parse::<f64>()
            .map_err(|_| bad_request(format!("{field} must be a number"))),
        _ => Err(bad_request(format!("{field} must be a number"))),
    }
}

fn as_bool_field(value: &Value, field: &str) -> Result<bool, ApiError> {
    value
        .as_bool()
        .ok_or_else(|| bad_request(format!("{field} must be a boolean")))
}

/// `GET /api/agents/{agent_id}/memory/extract-config`。`supported_call_options` 是
/// harness 真正支持的调用选项清单；本宿主没有 harness 的记忆字段，因此是空数组。
pub async fn get_extract_config(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let mut payload = read_extract_config(&row);
    payload.insert("supported_call_options".into(), json!([]));
    Ok(Json(Value::Object(payload)))
}

/// `PUT /api/agents/{agent_id}/memory/extract-config`：省略的字段保留已存值，秒数
/// 与 token 预算按 Python 的上下界夹紧，然后整段写回 `config_json["memory"]`。
pub async fn put_extract_config(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let patch = body
        .as_object()
        .ok_or_else(|| bad_request("body must be a JSON object"))?;
    let mut merged = read_extract_config(&row);

    for key in [
        "memory_enabled",
        "memory_capture_enabled",
        "memory_recall_inject_enabled",
        "extract_on_session_end",
    ] {
        if let Some(value) = patch.get(key) {
            merged.insert(key.to_string(), json!(as_bool_field(value, key)?));
        }
    }
    if let Some(value) = patch.get("extract_trigger_mode") {
        let mode = value
            .as_str()
            .map(str::trim)
            .ok_or_else(|| bad_request("extract_trigger_mode must be 'idle' or 'interval'"))?;
        if mode != "idle" && mode != "interval" {
            return Err(bad_request(
                "extract_trigger_mode must be 'idle' or 'interval'",
            ));
        }
        merged.insert("extract_trigger_mode".into(), json!(mode));
    }
    if let Some(value) = patch.get("extract_idle_seconds") {
        let seconds = as_number(value, "extract_idle_seconds")?;
        merged.insert(
            "extract_idle_seconds".into(),
            json!(clamp_seconds(seconds, EXTRACT_MIN_IDLE_SECONDS)),
        );
    }
    if let Some(value) = patch.get("extract_interval_seconds") {
        let seconds = as_number(value, "extract_interval_seconds")?;
        merged.insert(
            "extract_interval_seconds".into(),
            json!(clamp_seconds(seconds, EXTRACT_MIN_INTERVAL_SECONDS)),
        );
    }
    if let Some(value) = patch.get("aux_model") {
        let text = value
            .as_str()
            .map(str::trim)
            .ok_or_else(|| bad_request("aux_model must be a string"))?;
        let normalized = if text.is_empty() || text.eq_ignore_ascii_case("auto") {
            Value::Null
        } else {
            json!(text)
        };
        merged.insert("aux_model".into(), normalized);
    }
    for key in ["extract_light_timeout_s", "extract_heavy_timeout_s"] {
        if let Some(value) = patch.get(key) {
            let seconds = as_number(value, key)?;
            let normalized = if seconds <= 0.0 {
                Value::Null
            } else {
                json!(clamp_seconds(seconds, EXTRACT_MIN_AUX_TIMEOUT).min(EXTRACT_MAX_AUX_TIMEOUT))
            };
            merged.insert(key.to_string(), normalized);
        }
    }
    if let Some(value) = patch.get("extract_max_tokens") {
        let tokens = as_number(value, "extract_max_tokens")? as i64;
        let normalized = if tokens <= 0 {
            Value::Null
        } else {
            json!(tokens.clamp(128, EXTRACT_MAX_AUX_TOKENS))
        };
        merged.insert("extract_max_tokens".into(), normalized);
    }
    if let Some(value) = patch.get("extract_extra_body") {
        let object = value
            .as_object()
            .ok_or_else(|| bad_request("extract_extra_body must be a JSON object"))?;
        let normalized = if object.is_empty() {
            Value::Null
        } else {
            Value::Object(object.clone())
        };
        merged.insert("extract_extra_body".into(), normalized);
    }
    for key in [
        "extract_thinking",
        "extract_max_retries",
        "extract_retry_backoff_s",
    ] {
        if let Some(value) = patch.get(key) {
            merged.insert(key.to_string(), value.clone());
        }
    }

    let mut config = config_map(&row);
    config.insert("memory".into(), Value::Object(merged.clone()));
    save_config(&state, &row, config)?;
    merged.insert("supported_call_options".into(), json!([]));
    Ok(Json(Value::Object(merged)))
}

// ── 手工记忆文档（agent_files.py：USER.md / daily/*.md）─────────────────────

/// `GET /api/agents/{agent_id}/memory/user`：真实读 `<workspace>/USER.md`，
/// 文件不存在时 `content:""` + `exists:false`（与 `memory/strong` 同口径）。
pub async fn get_user_profile(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let path = workspace_dir(&state, &row).join("USER.md");
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Json(json!({
            "content": String::from_utf8_lossy(&bytes),
            "exists": true,
        }))),
        Err(_) => Ok(Json(json!({ "content": "", "exists": false }))),
    }
}

/// `agent_files.py::_DAILY_RE`：只认 `YYYY-MM-DD.md`，返回日期段。
fn daily_date(filename: &str) -> Option<String> {
    let bytes = filename.as_bytes();
    if bytes.len() != 13 || &bytes[10..] != b".md" {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(u8::is_ascii_digit);
    if bytes[4] != b'-' || bytes[7] != b'-' || !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return None;
    }
    Some(filename[..10].to_string())
}

/// `GET /api/agents/{agent_id}/memory/daily/{filename}`：真实读盘，文件名格式不对
/// 或文件不存在都是 `NOT_FOUND`（`agent_files.py::_validate_filename`）。
pub async fn read_daily_memory(
    State(state): State<AppState>,
    Path((agent_id, filename)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let date = daily_date(&filename).ok_or_else(|| {
        not_found(format!(
            "invalid daily memory filename {filename:?} (expected YYYY-MM-DD.md)"
        ))
    })?;
    let row = agent_row(&state, &agent_id)?;
    let target = workspace_dir(&state, &row).join("daily").join(&filename);
    let bytes =
        std::fs::read(&target).map_err(|_| not_found(format!("cannot read {filename:?}")))?;
    Ok(Json(json!({
        "date": date,
        "filename": filename,
        "content": String::from_utf8_lossy(&bytes),
    })))
}

/// `DELETE /api/agents/{agent_id}/memory/daily/{filename}`：删掉真实存在的日志文件，
/// 回 204；格式不对或文件不存在回 404。
pub async fn delete_daily_memory(
    State(state): State<AppState>,
    Path((agent_id, filename)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    daily_date(&filename).ok_or_else(|| {
        not_found(format!(
            "invalid daily memory filename {filename:?} (expected YYYY-MM-DD.md)"
        ))
    })?;
    let row = agent_row(&state, &agent_id)?;
    let target = workspace_dir(&state, &row).join("daily").join(&filename);
    if !target.is_file() {
        return Err(not_found(format!("daily memory {filename:?} not found")));
    }
    std::fs::remove_file(&target).map_err(io_err)?;
    Ok(StatusCode::NO_CONTENT)
}

// ── 技能（skills/{read,write,hub,toggle}.py）───────────────────────────────

/// `skill_packages.py::validate_skill_slug` 的可读子集：非空、无路径分隔符、不以
/// `.` 开头（也不会包含 `..`）。
fn skill_slug(raw: &str) -> Result<String, ApiError> {
    let slug = raw.trim();
    if slug.is_empty() || slug.starts_with('.') || slug.contains('/') || slug.contains('\\') {
        return Err(bad_request(
            "skill name is required and must not contain path separators or start with .",
        ));
    }
    Ok(slug.to_string())
}

/// `config_json.skills_disabled`（`skills/read.py::_disabled_set`）。
fn disabled_skills(row: &AgentRow) -> HashSet<String> {
    config_map(row)
        .get("skills_disabled")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `skills/context.py::_persist_disabled`：整份禁用清单写回 `config_json`。
fn save_disabled(
    state: &AppState,
    row: &AgentRow,
    disabled: HashSet<String>,
) -> Result<(), ApiError> {
    let mut names: Vec<String> = disabled.into_iter().collect();
    names.sort();
    let mut config = config_map(row);
    config.insert("skills_disabled".into(), json!(names));
    save_config(state, row, config)
}

fn skills_root(state: &AppState, row: &AgentRow) -> PathBuf {
    workspace_dir(state, row).join(SKILLS_DIR)
}

#[derive(Debug, Deserialize)]
pub struct CopySkillBody {
    pub source_agent_id: String,
    pub slug: String,
    #[serde(default)]
    pub overwrite: bool,
}

/// 递归复制目录（技能包只含文件与子目录）。
fn copy_dir(from: &FsPath, to: &FsPath) -> Result<(), ApiError> {
    std::fs::create_dir_all(to).map_err(io_err)?;
    let entries = std::fs::read_dir(from).map_err(io_err)?;
    for entry in entries.flatten() {
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(io_err)?;
        }
    }
    Ok(())
}

/// `POST /api/agents/{agent_id}/skills/copy`（`skills/write.py::copy_skill_from_agent`）：
/// 把另一个 agent 工作区里的同名技能整目录复制过来，并解除禁用。
pub async fn copy_skill(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<CopySkillBody>,
) -> Result<Json<Value>, ApiError> {
    let dest_row = agent_row(&state, &agent_id)?;
    let source_row = agent_row(&state, &body.source_agent_id)?;
    let slug = skill_slug(&body.slug)?;
    let source = skills_root(&state, &source_row).join(&slug);
    if !source.join(SKILL_MANIFEST).is_file() {
        return Err(not_found(format!("source skill {slug:?} not found")));
    }
    let dest = skills_root(&state, &dest_row).join(&slug);
    if dest.join(SKILL_MANIFEST).is_file() && !body.overwrite {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "SKILL_ALREADY_EXISTS",
            format!("skill already exists: {slug}"),
        ));
    }
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(io_err)?;
    }
    copy_dir(&source, &dest)?;
    let mut disabled = disabled_skills(&dest_row);
    if disabled.remove(&slug) {
        save_disabled(&state, &dest_row, disabled)?;
    }
    Ok(Json(json!({ "slug": slug, "copied": true })))
}

/// `POST /api/agents/{agent_id}/skills/export`：把选中的技能打成 ZIP。打包需要 zip
/// 编码器，本宿主没有（也不新增依赖）。
pub async fn export_skills(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "技能导出要把选中的技能目录打成 ZIP（skills/read.py::build_skills_zip），本宿主没有 zip 编码器；可直接按文件读取 /workspace/file 取技能清单",
    ))
}

/// `GET /api/agents/{agent_id}/skills/{name}/export`——同上，单个技能的 ZIP。
pub async fn export_skill(
    State(state): State<AppState>,
    Path((agent_id, name)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    skill_slug(&name)?;
    Err(unavailable(
        "单个技能导出要把技能目录打成 ZIP（skills/read.py::build_skill_zip），本宿主没有 zip 编码器；可用 /workspace/file?path=skills/<slug>/SKILL.md 读取清单",
    ))
}

/// `GET /api/agents/{agent_id}/skills/hub/search`（`skills/hub.py::hub_search_skills`）：
/// 搜索走 SkillHub 上游 HTTP（`SKILL_MARKET_ORIGIN`）。
pub async fn hub_search(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "技能市场搜索要打 SkillHub 上游 HTTP 接口（skillhub_market.search_skillhub），本宿主没有该网络服务",
    ))
}

/// `GET /api/agents/{agent_id}/skills/hub/rankings`——同理，榜单来自上游市场。
pub async fn hub_rankings(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "技能市场榜单要打 SkillHub 上游 HTTP 接口（skillhub_market.fetch_skillhub_rankings），本宿主没有该网络服务",
    ))
}

/// `POST /api/agents/{agent_id}/skills/hub/install`：要先下载校验上游技能包再落盘。
pub async fn hub_install(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "从技能市场安装要先下载并校验 SkillHub 技能包（download_skillhub_package），本宿主没有该网络服务；可用 POST /skills 或 /skills/import 直接写入技能目录",
    ))
}

/// `POST /api/agents/{agent_id}/skills/{name}/enable`（`skills/toggle.py::enable_skill`）：
/// 从 `config_json.skills_disabled` 移除该 slug，回 204。
pub async fn enable_skill(
    State(state): State<AppState>,
    Path((agent_id, name)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let slug = skill_slug(&name)?;
    let mut disabled = disabled_skills(&row);
    if disabled.remove(&slug) {
        save_disabled(&state, &row, disabled)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/agents/{agent_id}/skills/{name}/disable`（`skills/toggle.py::disable_skill`）。
pub async fn disable_skill(
    State(state): State<AppState>,
    Path((agent_id, name)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let slug = skill_slug(&name)?;
    let mut disabled = disabled_skills(&row);
    if disabled.insert(slug) {
        save_disabled(&state, &row, disabled)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ── 上传（uploads.py / workspace.py）───────────────────────────────────────

/// multipart 部件的文件名（`Content-Disposition: form-data; name="file";
/// filename="x.png"`）。没有 multipart 头时返回 `None`。
fn multipart_filename(headers: &HeaderMap, body: &[u8]) -> Option<String> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())?;
    if !content_type.starts_with("multipart/form-data") {
        return None;
    }
    let text = String::from_utf8_lossy(body);
    let head = &text[..text.len().min(2048)];
    let start = head.find("filename=\"")? + "filename=\"".len();
    let rest = &head[start..];
    let end = rest.find('"')?;
    let name = rest[..end].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.rsplit(['/', '\\']).next().unwrap_or(name).to_string())
    }
}

/// `uploads.py::_resolve_media_type` 的可读子集：已知扩展名优先，否则
/// `application/octet-stream`（Python 还会嗅探魔数，本宿主不做嗅探）。
fn media_type_for(filename: &str) -> &'static str {
    let ext = filename
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" => "text/plain",
        "json" => "application/json",
        "csv" => "text/csv",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

/// `POST /api/agents/{agent_id}/upload`（`uploads.py::upload_attachment`）：附件落
/// 在 `<workspace>/inbound/`，返回 `{path, workspace_path, url, access_url,
/// filename, media_type}`。同一文件名已存在时加一个 ULID 前缀（不覆盖旧附件）。
pub async fn upload_attachment(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let payload = crate::routes::auth::multipart_file(&headers, &body)?;
    let filename = multipart_filename(&headers, &body).unwrap_or_else(|| "upload.bin".to_string());
    let media_type = media_type_for(&filename);
    let root = workspace_dir(&state, &row).join("inbound");
    std::fs::create_dir_all(&root).map_err(io_err)?;
    let name = if root.join(&filename).exists() {
        format!("{}-{filename}", hc_core::ids::new_ulid())
    } else {
        filename.clone()
    };
    std::fs::write(root.join(&name), payload).map_err(io_err)?;
    let path = format!("inbound/{name}");
    let url = format!("/api/agents/{agent_id}/media/preview?source={path}");
    Ok(Json(json!({
        "path": path,
        "workspace_path": path,
        "url": url,
        "access_url": url,
        "filename": name,
        "media_type": media_type,
    })))
}

/// `POST /api/agents/{agent_id}/workspace/upload`（`workspace.py::upload_file`）：
/// 目标路径取查询串 `path`，缺省用部件文件名落到工作区根。
pub async fn upload_file(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let payload = crate::routes::auth::multipart_file(&headers, &body)?;
    let filename = multipart_filename(&headers, &body).unwrap_or_else(|| "upload.bin".to_string());
    let target = params
        .get("path")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("/{filename}"));
    let root = workspace_dir(&state, &row);
    let file = scoped_path(&root, &target)?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(io_err)?;
    }
    std::fs::write(&file, payload).map_err(io_err)?;
    Ok(Json(json!({ "path": target, "size": payload.len() })))
}

// ── 工作区（workspace.py）───────────────────────────────────────────────────

/// `GET /api/agents/{agent_id}/workspace/download`：以 `application/octet-stream`
/// 回真实文件字节（Python 用 StreamingResponse + 同样的 Content-Disposition）。
pub async fn download_file(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let requested = params.get("path").map(String::as_str).unwrap_or("");
    if requested.trim().is_empty() {
        return Err(bad_request("path query parameter is required"));
    }
    let root = workspace_dir(&state, &row);
    let file = scoped_path(&root, requested)?;
    let bytes =
        std::fs::read(&file).map_err(|_| not_found(format!("cannot download {requested:?}")))?;
    let name = file
        .file_name()
        .map(|value| value.to_string_lossy().to_string())
        .unwrap_or_else(|| "download.bin".to_string());
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// `DELETE /api/agents/{agent_id}/workspace/file?path=`：删文件或整棵目录，回 204；
/// 工作区根与内置技能目录禁止修改（`FORBIDDEN`）。
pub async fn delete_workspace_file(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<StatusCode, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let requested = params.get("path").map(String::as_str).unwrap_or("");
    let rel = mutable_rel(requested)?;
    let root = workspace_dir(&state, &row);
    let target = scoped_path(&root, &rel)?;
    if target.is_dir() {
        std::fs::remove_dir_all(&target)
            .map_err(|_| not_found(format!("cannot delete {requested:?}")))?;
    } else if target.is_file() {
        std::fs::remove_file(&target)
            .map_err(|_| not_found(format!("cannot delete {requested:?}")))?;
    } else {
        return Err(not_found(format!("cannot delete {requested:?}: not found")));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/agents/{agent_id}/workspace/mkdir?path=`：建目录（含父目录），回 201
/// `{path, is_dir:true}`。
pub async fn mkdir_dir(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let requested = params.get("path").map(String::as_str).unwrap_or("");
    let rel = mutable_rel(requested)?;
    let root = workspace_dir(&state, &row);
    let target = scoped_path(&root, &rel)?;
    std::fs::create_dir_all(&target).map_err(io_err)?;
    let api_path = if requested.starts_with('/') {
        requested.to_string()
    } else {
        format!("/{requested}")
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({ "path": api_path, "is_dir": true })),
    ))
}

#[derive(Debug, Deserialize)]
pub struct MoveFileBody {
    pub destination: String,
}

/// `POST /api/agents/{agent_id}/workspace/move?path=`：`std::fs::rename`（同盘时就是
/// 重命名），目标父目录自动创建；源不存在回 404，目标已存在回 400。
pub async fn move_file(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    Json(body): Json<MoveFileBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let requested = params.get("path").map(String::as_str).unwrap_or("");
    let rel = mutable_rel(requested)?;
    let dest_rel = mutable_rel(&body.destination)?;
    let root = workspace_dir(&state, &row);
    let source = scoped_path(&root, &rel)?;
    let dest = scoped_path(&root, &dest_rel)?;
    if !source.exists() {
        return Err(not_found(format!("cannot move {requested:?}: not found")));
    }
    if dest.exists() {
        return Err(bad_request(format!(
            "cannot move {requested:?}: destination exists"
        )));
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(io_err)?;
    }
    std::fs::rename(&source, &dest).map_err(io_err)?;
    let dest_api = if body.destination.starts_with('/') {
        body.destination.clone()
    } else {
        format!("/{}", body.destination)
    };
    Ok(Json(json!({ "path": dest_api })))
}

/// 单段通配：`*` 匹配任意长度，`?` 匹配单个字符（`glob` 的段内语义）。
fn segment_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut table = vec![vec![false; text.len() + 1]; pattern.len() + 1];
    table[0][0] = true;
    for i in 1..=pattern.len() {
        if pattern[i - 1] == '*' {
            table[i][0] = table[i - 1][0];
        }
    }
    for i in 1..=pattern.len() {
        for j in 1..=text.len() {
            table[i][j] = match pattern[i - 1] {
                '*' => table[i - 1][j] || table[i][j - 1],
                '?' => table[i - 1][j - 1],
                literal => literal == text[j - 1] && table[i - 1][j - 1],
            };
        }
    }
    table[pattern.len()][text.len()]
}

/// Python `Path.match`/`glob` 的段语义：`**` 跨目录，其余按段匹配。
fn glob_match(pattern: &str, path: &str) -> bool {
    fn walk(pattern: &[&str], path: &[&str]) -> bool {
        match pattern.split_first() {
            None => path.is_empty(),
            Some((head, rest)) if *head == "**" => {
                if walk(rest, path) {
                    return true;
                }
                match path.split_first() {
                    Some((_, tail)) => walk(pattern, tail),
                    None => false,
                }
            }
            Some((head, rest)) => match path.split_first() {
                Some((first, tail)) => segment_match(head, first) && walk(rest, tail),
                None => false,
            },
        }
    }
    let pattern: Vec<&str> = pattern.trim_matches('/').split('/').collect();
    let path: Vec<&str> = path.trim_matches('/').split('/').collect();
    walk(&pattern, &path)
}

/// 有界递归遍历，返回 `(相对路径, 绝对路径, 是否目录)`（与 `mention_index.py`
/// 的文件数上限同量级，超出即停止）。
fn walk_workspace(root: &FsPath) -> Vec<(String, PathBuf, bool)> {
    let mut out: Vec<(String, PathBuf, bool)> = Vec::new();
    let mut stack: Vec<String> = vec![String::new()];
    while let Some(current) = stack.pop() {
        let dir = if current.is_empty() {
            root.to_path_buf()
        } else {
            root.join(&current)
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let relative = if current.is_empty() {
                name
            } else {
                format!("{current}/{name}")
            };
            let path = entry.path();
            let is_dir = path.is_dir();
            out.push((relative.clone(), path, is_dir));
            if is_dir {
                stack.push(relative);
            }
            if out.len() >= WORKSPACE_WALK_LIMIT {
                return out;
            }
        }
    }
    out
}

/// 文件信息行：`path` 相对查询根，字段集与 `file_info_to_dict` 一致。
fn workspace_row(relative: &str, path: &FsPath, is_dir: bool) -> Value {
    let meta = std::fs::metadata(path).ok();
    let size = meta
        .as_ref()
        .map(|meta| if is_dir { 0 } else { meta.len() })
        .unwrap_or(0);
    let modified_at = meta
        .as_ref()
        .and_then(|meta| meta.modified().ok())
        .map(|stamp| hc_core::time::format_utc(epoch_secs(Some(stamp))))
        .unwrap_or_default();
    json!({
        "path": relative,
        "is_dir": is_dir,
        "size": size,
        "modified_at": modified_at,
    })
}

/// `GET /api/agents/{agent_id}/workspace/glob?pattern=&path=`：真实遍历工作区并按
/// glob 语义过滤（`*` 段内通配、`**` 跨目录），返回 `file_info_to_dict` 行。
pub async fn glob_files(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let pattern = non_empty(params.get("pattern").map(String::as_str).unwrap_or(""))
        .ok_or_else(|| bad_request("pattern query parameter is required"))?;
    let requested = params.get("path").map(String::as_str).unwrap_or("/");
    let root = workspace_dir(&state, &row);
    let base = scoped_path(&root, requested)?;
    if !base.is_dir() {
        return Err(not_found(format!(
            "glob failed: {requested:?} is not a directory"
        )));
    }
    let mut matches: Vec<Value> = walk_workspace(&base)
        .into_iter()
        .filter(|(relative, _, is_dir)| !*is_dir && glob_match(&pattern, relative))
        .map(|(relative, path, is_dir)| workspace_row(&relative, &path, is_dir))
        .collect();
    matches.sort_by(|left, right| left["path"].as_str().cmp(&right["path"].as_str()));
    Ok(Json(Value::Array(matches)))
}

/// `GET /api/agents/{agent_id}/workspace/grep?pattern=&path=`。Python 走 backend 的
/// `agrep`（ripgrep 语义）；本宿主没有该运行时，只做**字面量**子串匹配（每个命中
/// 行输出 `{path, line, text}`），返回结构一致但不支持正则。
pub async fn grep_files(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let pattern = non_empty(params.get("pattern").map(String::as_str).unwrap_or(""))
        .ok_or_else(|| bad_request("pattern query parameter is required"))?;
    let requested = params.get("path").map(String::as_str).unwrap_or("/");
    let root = workspace_dir(&state, &row);
    let base = scoped_path(&root, requested)?;
    if !base.is_dir() {
        return Err(not_found(format!(
            "grep failed: {requested:?} is not a directory"
        )));
    }
    let mut matches: Vec<Value> = Vec::new();
    for (relative, path, is_dir) in walk_workspace(&base) {
        if is_dir || matches.len() >= 200 {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        for (index, line) in text.lines().enumerate() {
            if line.contains(&pattern) {
                matches.push(json!({
                    "path": relative,
                    "line": index as i64 + 1,
                    "text": line,
                }));
                if matches.len() >= 200 {
                    break;
                }
            }
        }
    }
    matches.sort_by(|left, right| {
        (left["path"].as_str(), left["line"].as_i64())
            .cmp(&(right["path"].as_str(), right["line"].as_i64()))
    });
    Ok(Json(Value::Array(matches)))
}

/// `GET /api/agents/{agent_id}/workspace/archive`：把工作区打成 ZIP。zip 编码器不在
/// 本宿主依赖里（Python 用 `export_workspace_zip`）。
pub async fn export_archive(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "工作区打包下载要生成 ZIP（infra/backup/workspace_archive.export_workspace_zip），本宿主没有 zip 编码器；可逐个文件用 /workspace/download 取回",
    ))
}

/// `POST /api/agents/{agent_id}/workspace/archive`：导入 ZIP（merge/replace）。
pub async fn import_archive(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "工作区 ZIP 导入要解包并按 merge/replace 落地（import_workspace_zip），本宿主没有 zip 解码器；可用 /workspace/upload 或 /workspace/file 逐个写入",
    ))
}

/// `GET /api/agents/{agent_id}/workspace/doc`：可编辑文档（docx 等）转 Markdown。
pub async fn read_doc(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "在线文档编辑要把 docx/odt 等二进制转成 Markdown（infra/utils/doc_edit.DocConverter），本宿主未内置文档转换器",
    ))
}

/// `PUT /api/agents/{agent_id}/workspace/doc`：Markdown 转回文档格式。
pub async fn write_doc(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "在线文档保存要把 Markdown 写成 docx/odt 等文档包（infra/utils/doc_edit.DocConverter），本宿主未内置文档转换器；纯文本请用 PUT /workspace/file",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::agents::NewAgent;

    fn state_with_agent(agent_id: &str, config_json: Option<&str>) -> AppState {
        let state = AppState::for_tests();
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id,
                        user_id: Some(owner_id),
                        name: "agents-rest",
                        config_json,
                        ..NewAgent::default()
                    },
                )
            })
            .expect("insert agent");
        state
    }

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        )
    }

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hc-agents-rest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("workspace dir");
        dir
    }

    fn state_in(dir: &FsPath, agent_id: &str) -> AppState {
        let config = json!({ "workspace_dir": dir.to_string_lossy() }).to_string();
        state_with_agent(agent_id, Some(&config))
    }

    fn multipart(filename: &str, payload: &str) -> (HeaderMap, Bytes) {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            "multipart/form-data; boundary=XBOUND"
                .parse()
                .expect("content type"),
        );
        let body = format!(
            "--XBOUND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\r\n{payload}\r\n--XBOUND--\r\n"
        );
        (headers, Bytes::from(body))
    }

    #[tokio::test]
    async fn acp_config_roundtrip_persists_runners_and_toggle() {
        let state = state_with_agent("acp", None);
        let initial = get_acp_config(State(state.clone()), Path("acp".to_string()))
            .await
            .expect("get")
            .0;
        assert_eq!(initial["tool_enabled"], false);
        assert_eq!(initial["runners"], json!({}));

        let runner = json!({
            "enabled": true,
            "command": "kimi",
            "args": ["acp"],
            "tool_parse_mode": "call_title",
        });
        let saved = put_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "my_runner".to_string())),
            Json(runner),
        )
        .await
        .expect("put runner")
        .0;
        assert_eq!(saved["command"], "kimi");
        assert_eq!(saved["tool_parse_mode"], "call_title");
        assert_eq!(saved["stdio_buffer_limit_bytes"], ACP_DEFAULT_STDIO_BUFFER);

        let fetched = get_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "my_runner".to_string())),
        )
        .await
        .expect("get runner")
        .0;
        assert_eq!(fetched["args"], json!(["acp"]));

        let error = get_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "missing".to_string())),
        )
        .await
        .expect_err("missing runner");
        assert_eq!(error.code, "NOT_FOUND");

        let bad = put_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "bad".to_string())),
            Json(json!({ "tool_parse_mode": "nope" })),
        )
        .await
        .expect_err("invalid parse mode");
        assert_eq!(bad.code, "SLASH_BAD_ARGS");

        // 整份替换 + 打开工具开关。
        let combined = put_acp_config(
            State(state.clone()),
            Path("acp".to_string()),
            Json(AcpConfigBody {
                tool_enabled: true,
                runners: Some(
                    json!({ "opencode": { "enabled": true, "command": "opencode" } })
                        .as_object()
                        .cloned()
                        .expect("object"),
                ),
            }),
        )
        .await
        .expect("put config")
        .0;
        assert_eq!(combined["tool_enabled"], true);
        assert_eq!(combined["runners"]["opencode"]["command"], "opencode");
        assert!(combined["runners"].get("my_runner").is_none());

        let toggled = put_acp_tool(
            State(state.clone()),
            Path("acp".to_string()),
            Json(AcpToolBody {
                tool_enabled: false,
            }),
        )
        .await
        .expect("put tool")
        .0;
        assert_eq!(toggled["tool_enabled"], false);
        let row = agent_row(&state, "acp").expect("row");
        assert!(config_map(&row).get("acp").is_none());

        let builtin = delete_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "codex".to_string())),
        )
        .await
        .expect_err("builtin");
        assert_eq!(builtin.code, "FORBIDDEN");

        let _ = put_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "tmp_runner".to_string())),
            Json(json!({ "command": "tmp" })),
        )
        .await
        .expect("put tmp runner");
        let removed = delete_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "tmp_runner".to_string())),
        )
        .await
        .expect("delete runner");
        assert_eq!(removed, StatusCode::NO_CONTENT);
        let error = delete_acp_runner(
            State(state.clone()),
            Path(("acp".to_string(), "tmp_runner".to_string())),
        )
        .await
        .expect_err("already gone");
        assert_eq!(error.code, "NOT_FOUND");

        let unknown = get_acp_config(State(state), Path("missing".to_string()))
            .await
            .expect_err("unknown agent");
        assert_eq!(unknown.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn bot_creator_polls_are_explicit_host_gaps() {
        let state = state_with_agent("bot", None);
        for err in [
            feishu_bot_poll(State(state.clone()), Path("bot".to_string()))
                .await
                .expect_err("feishu"),
            yuanbao_bot_poll(State(state.clone()), Path("bot".to_string()))
                .await
                .expect_err("yuanbao"),
        ] {
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        }
        let err = feishu_bot_poll(State(state), Path("missing".to_string()))
            .await
            .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn cron_examples_is_null_and_get_job_reads_the_real_row() {
        let state = state_with_agent("cron", None);
        let examples = cron_examples(State(state.clone()), Path("cron".to_string()))
            .await
            .expect("examples")
            .0;
        assert_eq!(examples["task_examples"], Value::Null);

        let owner = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_cron::repo::create(
                    conn,
                    &hc_cron::repo::NewCronJob {
                        cron_id: "cron_1",
                        agent_id: "cron",
                        user_id: owner,
                        name: "每日摘要",
                        schedule_spec: "0 9 * * *",
                        prompt: "总结今天",
                        session_key: "dashboard",
                        model: None,
                        timezone: "Asia/Shanghai",
                        next_run_at: Some(1_800_000_000),
                        fresh_thread: false,
                        task_type: "text",
                    },
                )?;
                Ok(())
            })
            .expect("create job");

        let job = get_cron_job(
            State(state.clone()),
            Path(("cron".to_string(), "cron_1".to_string())),
        )
        .await
        .expect("job")
        .0;
        assert_eq!(job["cron_id"], "cron_1");
        assert_eq!(job["name"], "每日摘要");

        // 别的 agent 读同一个 cron_id：按 Python 的 NOT_FOUND 处理。
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id: "cron2",
                        user_id: Some(owner_id),
                        name: "cron2",
                        ..NewAgent::default()
                    },
                )
            })
            .expect("second agent");
        let err = get_cron_job(
            State(state.clone()),
            Path(("cron2".to_string(), "cron_1".to_string())),
        )
        .await
        .expect_err("other agent");
        assert_eq!(err.code, "NOT_FOUND");

        let err = get_cron_job(State(state), Path(("cron".to_string(), "nope".to_string())))
            .await
            .expect_err("missing job");
        assert_eq!(err.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn heartbeat_config_merges_defaults_and_persists() {
        let state = state_with_agent("hb", Some(r#"{"skills_disabled":["a"]}"#));
        let defaults = get_heartbeat_config(State(state.clone()), Path("hb".to_string()))
            .await
            .expect("defaults")
            .0;
        assert_eq!(defaults["enabled"], false);
        assert_eq!(defaults["every"], "30m");
        assert_eq!(defaults["target"], "main");
        assert_eq!(defaults["active_hours_start"], "08:00");
        assert_eq!(defaults["active_hours_end"], "22:00");

        let saved = put_heartbeat_config(
            State(state.clone()),
            Path("hb".to_string()),
            Json(HeartbeatBody {
                enabled: true,
                every: "15m".into(),
                target: "main".into(),
                active_hours_enabled: true,
                active_hours_start: "09:30".into(),
                active_hours_end: "21:00".into(),
            }),
        )
        .await
        .expect("put")
        .0;
        assert_eq!(saved["enabled"], true);
        assert_eq!(saved["every"], "15m");

        let row = agent_row(&state, "hb").expect("row");
        let cfg = config_map(&row);
        assert_eq!(cfg["heartbeat"]["active_hours_end"], "21:00");
        // 其它 config key 不被覆盖。
        assert_eq!(cfg["skills_disabled"], json!(["a"]));

        let reloaded = get_heartbeat_config(State(state), Path("hb".to_string()))
            .await
            .expect("reload")
            .0;
        assert_eq!(reloaded["active_hours_start"], "09:30");
    }

    #[tokio::test]
    async fn media_preview_requires_a_source_and_a_media_runtime() {
        let state = state_with_agent("media", None);
        let err = media_preview(State(state.clone()), Path("media".to_string()), query(&[]))
            .await
            .expect_err("no source");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        let err = media_preview(
            State(state),
            Path("media".to_string()),
            query(&[("source", "inbound/a.png")]),
        )
        .await
        .expect_err("no runtime");
        assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
    }

    #[tokio::test]
    async fn memory_engine_surfaces_are_explicit_gaps() {
        let state = state_with_agent("mem", None);
        let agent = || Path("mem".to_string());
        let two = |second: &str| Path(("mem".to_string(), second.to_string()));
        let errors = vec![
            create_atom(State(state.clone()), agent())
                .await
                .expect_err("create atom"),
            list_atoms(State(state.clone()), agent())
                .await
                .expect_err("atoms list"),
            get_atom(State(state.clone()), two("atom_1"))
                .await
                .expect_err("atom get"),
            atom_action(State(state.clone()), two("atom_1:deprecate"))
                .await
                .expect_err("deprecate"),
            atom_action(State(state.clone()), two("atom_1:replace"))
                .await
                .expect_err("replace"),
            list_candidates(State(state.clone()), agent())
                .await
                .expect_err("candidates"),
            get_candidate(State(state.clone()), two("cand_1"))
                .await
                .expect_err("candidate get"),
            candidate_action(State(state.clone()), two("cand_1:promote"))
                .await
                .expect_err("promote"),
            candidate_action(State(state.clone()), two("cand_1:reject"))
                .await
                .expect_err("reject"),
            list_entities(State(state.clone()), agent())
                .await
                .expect_err("entities"),
            get_entity(State(state.clone()), two("ent_1"))
                .await
                .expect_err("entity get"),
            list_episodes(State(state.clone()), agent())
                .await
                .expect_err("episodes"),
            get_episode(State(state.clone()), two("ep_1"))
                .await
                .expect_err("episode get"),
            list_journal(State(state.clone()), agent())
                .await
                .expect_err("journal"),
            recent_journal(State(state.clone()), agent())
                .await
                .expect_err("recent"),
            list_raw_events(State(state.clone()), agent())
                .await
                .expect_err("raw list"),
            get_raw_event(State(state.clone()), two("evt_1"))
                .await
                .expect_err("raw get"),
            stats_atom_kinds(State(state.clone()), agent())
                .await
                .expect_err("kinds"),
            storage_maintenance(State(state.clone()), agent())
                .await
                .expect_err("maintenance"),
            manual_review(State(state.clone()), agent())
                .await
                .expect_err("review"),
            portable_pack(State(state.clone()), agent())
                .await
                .expect_err("pack"),
            portable_adopt(State(state.clone()), agent())
                .await
                .expect_err("adopt"),
            terminal_about_me(State(state.clone()), agent())
                .await
                .expect_err("about"),
            terminal_current_focus(State(state.clone()), agent())
                .await
                .expect_err("focus"),
            terminal_entities(State(state.clone()), agent())
                .await
                .expect_err("terminal ent"),
            terminal_recent_stories(State(state.clone()), agent())
                .await
                .expect_err("stories"),
            terminal_things_you_told_me(State(state.clone()), agent())
                .await
                .expect_err("told"),
        ];
        for err in errors {
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED", "{}", err.message);
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        }

        // 未知 agent 先 404（与 Python 的所有权检查同序）。
        let err = list_atoms(State(state.clone()), Path("missing".to_string()))
            .await
            .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        // 无法识别的后缀按 405 处理。
        let err = atom_action(State(state.clone()), two("atom_1"))
            .await
            .expect_err("no action");
        assert_eq!(err.status, StatusCode::METHOD_NOT_ALLOWED);
        let err = candidate_action(State(state.clone()), two("cand_1"))
            .await
            .expect_err("no action");
        assert_eq!(err.status, StatusCode::METHOD_NOT_ALLOWED);
        let err = method_not_allowed().await.expect_err("405 helper");
        assert_eq!(err.status, StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn extract_config_defaults_clamps_and_persists() {
        let state = state_with_agent("extract", None);
        let defaults = get_extract_config(State(state.clone()), Path("extract".to_string()))
            .await
            .expect("defaults")
            .0;
        assert_eq!(defaults["memory_enabled"], true);
        assert_eq!(defaults["extract_trigger_mode"], "idle");
        assert_eq!(defaults["extract_idle_seconds"], 300.0);
        assert_eq!(defaults["extract_interval_seconds"], 21600.0);
        assert_eq!(defaults["aux_model"], Value::Null);
        assert_eq!(defaults["extract_max_retries"], 2);
        assert_eq!(defaults["supported_call_options"], json!([]));

        let saved = put_extract_config(
            State(state.clone()),
            Path("extract".to_string()),
            Json(json!({
                "extract_trigger_mode": "interval",
                "extract_idle_seconds": 1,
                "extract_interval_seconds": 999_999_999,
                "aux_model": "auto",
                "extract_light_timeout_s": 5,
                "extract_heavy_timeout_s": 0,
                "extract_max_tokens": 1,
                "extract_extra_body": { "reasoning_effort": "low" },
                "memory_recall_inject_enabled": false,
            })),
        )
        .await
        .expect("put")
        .0;
        assert_eq!(saved["extract_trigger_mode"], "interval");
        assert_eq!(saved["extract_idle_seconds"], EXTRACT_MIN_IDLE_SECONDS);
        assert_eq!(saved["extract_interval_seconds"], EXTRACT_MAX_SECONDS);
        assert_eq!(saved["aux_model"], Value::Null);
        assert_eq!(saved["extract_light_timeout_s"], EXTRACT_MIN_AUX_TIMEOUT);
        assert_eq!(saved["extract_heavy_timeout_s"], Value::Null);
        assert_eq!(saved["extract_max_tokens"], 128);
        assert_eq!(saved["extract_extra_body"]["reasoning_effort"], "low");
        assert_eq!(saved["memory_recall_inject_enabled"], false);

        let reloaded = get_extract_config(State(state.clone()), Path("extract".to_string()))
            .await
            .expect("reload")
            .0;
        assert_eq!(reloaded["extract_trigger_mode"], "interval");
        assert_eq!(reloaded["extract_max_tokens"], 128);

        let err = put_extract_config(
            State(state.clone()),
            Path("extract".to_string()),
            Json(json!({ "extract_trigger_mode": "sometimes" })),
        )
        .await
        .expect_err("bad mode");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        let err = put_extract_config(
            State(state.clone()),
            Path("extract".to_string()),
            Json(json!({ "extract_extra_body": 3 })),
        )
        .await
        .expect_err("bad extra body");
        assert_eq!(err.code, "SLASH_BAD_ARGS");
    }

    #[tokio::test]
    async fn user_profile_and_daily_memory_read_real_files() {
        let dir = temp_workspace("memory-files");
        std::fs::create_dir_all(dir.join("daily")).expect("daily dir");
        std::fs::write(dir.join("USER.md"), "称呼：小林\n").expect("USER.md");
        std::fs::write(dir.join("daily").join("2026-11-28.md"), "今天很好\n").expect("daily md");
        let state = state_in(&dir, "files");

        let profile = get_user_profile(State(state.clone()), Path("files".to_string()))
            .await
            .expect("profile")
            .0;
        assert_eq!(profile["content"], "称呼：小林\n");
        assert_eq!(profile["exists"], true);

        let daily = read_daily_memory(
            State(state.clone()),
            Path(("files".to_string(), "2026-11-28.md".to_string())),
        )
        .await
        .expect("daily")
        .0;
        assert_eq!(daily["date"], "2026-11-28");
        assert_eq!(daily["content"], "今天很好\n");

        let err = read_daily_memory(
            State(state.clone()),
            Path(("files".to_string(), "notes.md".to_string())),
        )
        .await
        .expect_err("bad filename");
        assert_eq!(err.code, "NOT_FOUND");

        let removed = delete_daily_memory(
            State(state.clone()),
            Path(("files".to_string(), "2026-11-28.md".to_string())),
        )
        .await
        .expect("delete");
        assert_eq!(removed, StatusCode::NO_CONTENT);
        assert!(!dir.join("daily").join("2026-11-28.md").exists());

        let err = delete_daily_memory(
            State(state.clone()),
            Path(("files".to_string(), "2026-11-28.md".to_string())),
        )
        .await
        .expect_err("already deleted");
        assert_eq!(err.code, "NOT_FOUND");

        let empty = state_with_agent("plain", None);
        let profile = get_user_profile(State(empty), Path("plain".to_string()))
            .await
            .expect("empty profile")
            .0;
        assert_eq!(profile["content"], "");
        assert_eq!(profile["exists"], false);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn skills_copy_toggle_and_exports() {
        let source_dir = temp_workspace("skill-src");
        std::fs::create_dir_all(source_dir.join("skills").join("demo")).expect("skill dir");
        std::fs::write(
            source_dir.join("skills").join("demo").join(SKILL_MANIFEST),
            "---\nname: Demo\ndescription: d\n---\n\n正文\n",
        )
        .expect("manifest");
        std::fs::write(
            source_dir.join("skills").join("demo").join("extra.txt"),
            "x",
        )
        .expect("extra");
        let dest_dir = temp_workspace("skill-dest");
        let state = state_in(&source_dir, "src");
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id: "dst",
                        user_id: Some(1),
                        name: "dst",
                        config_json: Some(
                            &json!({ "workspace_dir": dest_dir.to_string_lossy() }).to_string(),
                        ),
                        ..NewAgent::default()
                    },
                )
            })
            .expect("dest agent");

        let copied = copy_skill(
            State(state.clone()),
            Path("dst".to_string()),
            Json(CopySkillBody {
                source_agent_id: "src".to_string(),
                slug: "demo".to_string(),
                overwrite: false,
            }),
        )
        .await
        .expect("copy")
        .0;
        assert_eq!(copied["slug"], "demo");
        assert_eq!(copied["copied"], true);
        assert!(dest_dir
            .join("skills")
            .join("demo")
            .join(SKILL_MANIFEST)
            .is_file());
        assert!(dest_dir
            .join("skills")
            .join("demo")
            .join("extra.txt")
            .is_file());

        let again = copy_skill(
            State(state.clone()),
            Path("dst".to_string()),
            Json(CopySkillBody {
                source_agent_id: "src".to_string(),
                slug: "demo".to_string(),
                overwrite: false,
            }),
        )
        .await
        .expect_err("already exists");
        assert_eq!(again.code, "SKILL_ALREADY_EXISTS");
        assert_eq!(again.status, StatusCode::CONFLICT);

        let disabled = disable_skill(
            State(state.clone()),
            Path(("dst".to_string(), "demo".to_string())),
        )
        .await
        .expect("disable");
        assert_eq!(disabled, StatusCode::NO_CONTENT);
        let row = agent_row(&state, "dst").expect("row");
        assert_eq!(config_map(&row)["skills_disabled"], json!(["demo"]));

        let enabled = enable_skill(
            State(state.clone()),
            Path(("dst".to_string(), "demo".to_string())),
        )
        .await
        .expect("enable");
        assert_eq!(enabled, StatusCode::NO_CONTENT);
        let row = agent_row(&state, "dst").expect("row");
        assert_eq!(config_map(&row)["skills_disabled"], json!([]));

        let err = enable_skill(
            State(state.clone()),
            Path(("dst".to_string(), "../escape".to_string())),
        )
        .await
        .expect_err("bad slug");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        for err in [
            export_skills(State(state.clone()), Path("dst".to_string()))
                .await
                .expect_err("export all"),
            export_skill(
                State(state.clone()),
                Path(("dst".to_string(), "demo".to_string())),
            )
            .await
            .expect_err("export one"),
            hub_search(State(state.clone()), Path("dst".to_string()))
                .await
                .expect_err("search"),
            hub_rankings(State(state.clone()), Path("dst".to_string()))
                .await
                .expect_err("rankings"),
            hub_install(State(state.clone()), Path("dst".to_string()))
                .await
                .expect_err("install"),
        ] {
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        }

        let err = copy_skill(
            State(state),
            Path("dst".to_string()),
            Json(CopySkillBody {
                source_agent_id: "src".to_string(),
                slug: "missing".to_string(),
                overwrite: true,
            }),
        )
        .await
        .expect_err("source missing");
        assert_eq!(err.code, "NOT_FOUND");

        let _ = std::fs::remove_dir_all(&source_dir);
        let _ = std::fs::remove_dir_all(&dest_dir);
    }

    #[tokio::test]
    async fn uploads_write_real_bytes() {
        let dir = temp_workspace("uploads");
        let state = state_in(&dir, "up");

        let (headers, body) = multipart("note.txt", "hello");
        let attachment =
            upload_attachment(State(state.clone()), Path("up".to_string()), headers, body)
                .await
                .expect("attachment")
                .0;
        assert_eq!(attachment["path"], "inbound/note.txt");
        assert_eq!(attachment["filename"], "note.txt");
        assert_eq!(attachment["media_type"], "text/plain");
        assert_eq!(
            attachment["url"],
            "/api/agents/up/media/preview?source=inbound/note.txt"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("inbound").join("note.txt")).expect("saved"),
            "hello"
        );

        let (headers, body) = multipart("note.txt", "second");
        let again = upload_attachment(State(state.clone()), Path("up".to_string()), headers, body)
            .await
            .expect("attachment 2")
            .0;
        let second_path = again["path"].as_str().expect("path").to_string();
        assert_ne!(second_path, "inbound/note.txt");
        assert!(second_path.ends_with("-note.txt"));

        let (headers, body) = multipart("out.txt", "workspace");
        let uploaded = upload_file(
            State(state.clone()),
            Path("up".to_string()),
            query(&[("path", "/docs/out.txt")]),
            headers,
            body,
        )
        .await
        .expect("upload file")
        .0;
        assert_eq!(uploaded["path"], "/docs/out.txt");
        assert_eq!(uploaded["size"], 9);
        assert_eq!(
            std::fs::read_to_string(dir.join("docs").join("out.txt")).expect("written"),
            "workspace"
        );

        let err = upload_file(
            State(state),
            Path("up".to_string()),
            query(&[("path", "../escape.txt")]),
            multipart("x.txt", "x").0,
            multipart("x.txt", "x").1,
        )
        .await
        .expect_err("escape");
        assert_eq!(err.code, "FORBIDDEN");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn workspace_file_operations_hit_the_real_disk() {
        let dir = temp_workspace("ws-ops");
        std::fs::create_dir_all(dir.join("docs")).expect("docs");
        std::fs::write(dir.join("ROOT.md"), "# root").expect("ROOT.md");
        std::fs::write(dir.join("docs").join("a.md"), "alpha needle\nbeta\n").expect("a.md");
        std::fs::write(dir.join("docs").join("b.txt"), "no match\n").expect("b.txt");
        let state = state_in(&dir, "ws");

        let made = mkdir_dir(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/new-dir")]),
        )
        .await
        .expect("mkdir");
        assert_eq!(made.0, StatusCode::CREATED);
        assert_eq!(made.1["path"], "/new-dir");
        assert!(dir.join("new-dir").is_dir());

        let err = mkdir_dir(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/")]),
        )
        .await
        .expect_err("root");
        assert_eq!(err.code, "FORBIDDEN");

        let moved = move_file(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/ROOT.md")]),
            Json(MoveFileBody {
                destination: "/docs/ROOT.md".into(),
            }),
        )
        .await
        .expect("move")
        .0;
        assert_eq!(moved["path"], "/docs/ROOT.md");
        assert!(dir.join("docs").join("ROOT.md").is_file());
        assert!(!dir.join("ROOT.md").exists());

        let err = move_file(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/docs/a.md")]),
            Json(MoveFileBody {
                destination: "/docs/b.txt".into(),
            }),
        )
        .await
        .expect_err("dest exists");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        let globbed = glob_files(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("pattern", "**/*.md")]),
        )
        .await
        .expect("glob")
        .0;
        let paths: Vec<&str> = globbed
            .as_array()
            .expect("array")
            .iter()
            .filter_map(|row| row["path"].as_str())
            .collect();
        assert_eq!(paths, vec!["docs/ROOT.md", "docs/a.md"]);

        let err = glob_files(State(state.clone()), Path("ws".to_string()), query(&[]))
            .await
            .expect_err("no pattern");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        let grepped = grep_files(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("pattern", "needle"), ("path", "/docs")]),
        )
        .await
        .expect("grep")
        .0;
        let rows = grepped.as_array().expect("array");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["path"], "a.md");
        assert_eq!(rows[0]["line"], 1);
        assert_eq!(rows[0]["text"], "alpha needle");

        let downloaded = download_file(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/docs/a.md")]),
        )
        .await
        .expect("download");
        assert_eq!(downloaded.status(), StatusCode::OK);
        assert_eq!(
            downloaded
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("application/octet-stream")
        );
        let disposition = downloaded
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(disposition.contains("filename=\"a.md\""));

        let err = download_file(State(state.clone()), Path("ws".to_string()), query(&[]))
            .await
            .expect_err("no path");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        let removed = delete_workspace_file(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/docs/b.txt")]),
        )
        .await
        .expect("delete file");
        assert_eq!(removed, StatusCode::NO_CONTENT);
        assert!(!dir.join("docs").join("b.txt").exists());

        let err = delete_workspace_file(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/docs/b.txt")]),
        )
        .await
        .expect_err("gone");
        assert_eq!(err.code, "NOT_FOUND");

        let err = delete_workspace_file(
            State(state.clone()),
            Path("ws".to_string()),
            query(&[("path", "/_builtin_skills/x")]),
        )
        .await
        .expect_err("protected");
        assert_eq!(err.code, "FORBIDDEN");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn workspace_archive_and_doc_are_explicit_gaps() {
        let state = state_with_agent("gap", None);
        for err in [
            export_archive(State(state.clone()), Path("gap".to_string()))
                .await
                .expect_err("archive export"),
            import_archive(State(state.clone()), Path("gap".to_string()))
                .await
                .expect_err("archive import"),
            read_doc(State(state.clone()), Path("gap".to_string()))
                .await
                .expect_err("read doc"),
            write_doc(State(state.clone()), Path("gap".to_string()))
                .await
                .expect_err("write doc"),
        ] {
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        }

        let err = export_archive(State(state), Path("missing".to_string()))
            .await
            .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    /// 全部 65 条缺口路由都必须挂在真实 router 上（否则 405/裸 404），且
    /// `build_router` 不 panic——这是重复 METHOD+path 的守门测试。
    #[tokio::test]
    async fn every_gap_route_is_registered_on_the_real_router() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt;

        let dir = temp_workspace("router");
        let state = state_in(&dir, "smoke");
        let app = crate::build_router(state);

        let heartbeat = json!({
            "enabled": true,
            "every": "30m",
            "target": "main",
            "active_hours_enabled": false,
            "active_hours_start": "08:00",
            "active_hours_end": "22:00",
        })
        .to_string();
        let moving = json!({ "destination": "/moved.bin" }).to_string();
        let copying = json!({ "source_agent_id": "smoke", "slug": "demo" }).to_string();
        let empty_object = "{}".to_string();

        let cases: Vec<(&str, String, Option<String>)> = vec![
            ("GET", "/api/agents/smoke/acp".into(), None),
            (
                "PUT",
                "/api/agents/smoke/acp".into(),
                Some(empty_object.clone()),
            ),
            (
                "PUT",
                "/api/agents/smoke/acp/tool".into(),
                Some(empty_object.clone()),
            ),
            ("GET", "/api/agents/smoke/acp/runner-1".into(), None),
            (
                "PUT",
                "/api/agents/smoke/acp/runner-1".into(),
                Some(empty_object.clone()),
            ),
            ("DELETE", "/api/agents/smoke/acp/runner-1".into(), None),
            (
                "POST",
                "/api/agents/smoke/channels/feishu/bot-creator/poll".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/channels/yuanbao/bot-creator/poll".into(),
                None,
            ),
            ("GET", "/api/agents/smoke/cron/examples".into(), None),
            ("GET", "/api/agents/smoke/cron/cron-missing".into(), None),
            ("GET", "/api/agents/smoke/heartbeat-config".into(), None),
            (
                "PUT",
                "/api/agents/smoke/heartbeat-config".into(),
                Some(heartbeat),
            ),
            (
                "GET",
                "/api/agents/smoke/media/preview?source=x.png".into(),
                None,
            ),
            ("POST", "/api/agents/smoke/memory/atoms".into(), None),
            ("POST", "/api/agents/smoke/memory/atoms/list".into(), None),
            ("GET", "/api/agents/smoke/memory/atoms/atom-1".into(), None),
            (
                "POST",
                "/api/agents/smoke/memory/atoms/atom-1:deprecate".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/atoms/atom-1:replace".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/candidates/list".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/candidates/cand-1".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/candidates/cand-1:promote".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/candidates/cand-1:reject".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/entities/list".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/entities/ent-1".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/episodes/list".into(),
                None,
            ),
            ("GET", "/api/agents/smoke/memory/episodes/ep-1".into(), None),
            ("POST", "/api/agents/smoke/memory/journal/list".into(), None),
            (
                "GET",
                "/api/agents/smoke/memory/journal/recent".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/raw_events/list".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/raw_events/evt-1".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/stats/atom_kinds".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/storage/maintenance".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/manual-review".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/portable/pack".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/memory/portable/adopt".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/terminal/about_me".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/terminal/current_focus".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/terminal/entities".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/terminal/recent_stories".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/terminal/things_you_told_me".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/memory/extract-config".into(),
                None,
            ),
            (
                "PUT",
                "/api/agents/smoke/memory/extract-config".into(),
                Some(empty_object.clone()),
            ),
            ("GET", "/api/agents/smoke/memory/user".into(), None),
            (
                "GET",
                "/api/agents/smoke/memory/daily/2026-11-28.md".into(),
                None,
            ),
            (
                "DELETE",
                "/api/agents/smoke/memory/daily/2026-11-28.md".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/skills/copy".into(),
                Some(copying),
            ),
            ("POST", "/api/agents/smoke/skills/export".into(), None),
            ("POST", "/api/agents/smoke/skills/hub/install".into(), None),
            ("GET", "/api/agents/smoke/skills/hub/rankings".into(), None),
            (
                "GET",
                "/api/agents/smoke/skills/hub/search?q=demo".into(),
                None,
            ),
            ("POST", "/api/agents/smoke/skills/demo/enable".into(), None),
            ("POST", "/api/agents/smoke/skills/demo/disable".into(), None),
            ("GET", "/api/agents/smoke/skills/demo/export".into(), None),
            ("POST", "/api/agents/smoke/upload".into(), None),
            ("GET", "/api/agents/smoke/workspace/archive".into(), None),
            ("POST", "/api/agents/smoke/workspace/archive".into(), None),
            (
                "GET",
                "/api/agents/smoke/workspace/doc?path=/a.docx".into(),
                None,
            ),
            (
                "PUT",
                "/api/agents/smoke/workspace/doc?path=/a.docx".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/workspace/download?path=/a.txt".into(),
                None,
            ),
            (
                "DELETE",
                "/api/agents/smoke/workspace/file?path=/a.txt".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/workspace/glob?pattern=*.md".into(),
                None,
            ),
            (
                "GET",
                "/api/agents/smoke/workspace/grep?pattern=needle".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/workspace/mkdir?path=/dir".into(),
                None,
            ),
            (
                "POST",
                "/api/agents/smoke/workspace/move?path=/a.bin".into(),
                Some(moving),
            ),
            (
                "POST",
                "/api/agents/smoke/workspace/upload?path=/up.bin".into(),
                None,
            ),
        ];
        assert_eq!(cases.len(), 65, "work list subset size");

        for (method, uri, body) in cases {
            let builder = Request::builder()
                .method(method)
                .uri(uri.clone())
                .header("content-type", "application/json");
            let request = match body.clone() {
                Some(text) => builder.body(Body::from(text)),
                None => builder.body(Body::empty()),
            }
            .expect("request");
            let response = app.clone().oneshot(request).await.expect("router call");
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
                .await
                .expect("body");
            let envelope: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let has_error_code = envelope["error"]["code"].is_string();
            assert_ne!(
                status,
                StatusCode::METHOD_NOT_ALLOWED,
                "{method} {uri} is not registered"
            );
            assert!(
                !(status == StatusCode::NOT_FOUND && !has_error_code),
                "{method} {uri} fell through to the router's 404"
            );
            assert!(
                !(status == StatusCode::NOT_IMPLEMENTED && !has_error_code),
                "{method} {uri} returned a bare 501 without a code"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
