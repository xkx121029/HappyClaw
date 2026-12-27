//! 平台与 agent 配置写面补齐。
//!
//! 形状照抄 Python 宿主（`http://127.0.0.1:8088`，实现见
//! `api/routers/channels.py`、`api/routers/skills/{read,write}.py`、
//! `api/routers/workspace.py`、`api/routers/cloud.py`）。三块内容分得很清楚：
//!
//! * **agent 技能**：真读写磁盘上的 `<workspace>/skills/<slug>/SKILL.md`。列表、详情、
//!   新建（`content` 或 `files` 二选一）、更新（只给 `content` 时原地改写清单、保留
//!   同级文件；给 `files` 时整目录替换）、删除、按 `files` 导入都是真实的文件操作；
//!   `SKILL_ALREADY_EXISTS` 与 Python 一样回 409。
//! * **agent 通道**：本宿主的 SQLite schema 里没有 `channels` 表（`hc-db` 只有
//!   agents / sessions / threads / providers / settings / users / avatars），所以通道
//!   记录真的落在 `agents.config_json["channels"]` 数组里——读写都经过
//!   `hc_db::agents::update` 落库，重启后仍在。`probe` / `{id}/test` 需要实例化
//!   happyclaw-gateway 的渠道工厂（连真实 IM 平台），本宿主没有该运行时，一律
//!   报 `HOST_NOT_IMPLEMENTED`；`test` 对不存在的通道仍按 Python 回 404。
//! * **云同步**（`cloud.py`）：整块依赖腾讯云会话（`tccli` 凭据镜像、STS 刷新、
//!   CVM/TKE 指标），本宿主没有任何云运行时，因此 10 条路径全部回 501
//!   `HOST_NOT_IMPLEMENTED` 并给出具体原因——不 404，也不伪造 `authorized` 之类的
//!   成功载荷。
//!
//! 两条 GET 只在别处注册（本文件不重复注册，否则 axum 的 `merge` 会 panic
//! "Overlapping method route"）：
//!
//! * `GET /api/agents/{agent_id}/channels` → `lib.rs` 指向
//!   `routes::agent_extras::list_channels`（占位空数组）；
//! * `GET /api/agents/{agent_id}/skills` → `lib.rs` 指向
//!   `routes::agent_extras::list_skills`（占位空数组）。
//!
//! 真正读盘的版本在这里：`channels_list` / `skills_list`。把 `lib.rs` 这两条
//! `.route(...)` 的目标换成它们即可切到真实数据，且不会与任何既有路由冲突。

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use hc_db::agents::{AgentPatch, AgentRow};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::routes::agent_extras::agent_row;
use crate::state::AppState;

/// `skills/read.py::_SKILLS_ROOT`：工作区里的自有技能目录。
const SKILLS_DIR: &str = "skills";
/// 技能清单文件名（`skills/*/SKILL.md`）。
const SKILL_MANIFEST: &str = "SKILL.md";
/// `infra/backend/mention_index.py::MENTION_INDEX_LIMIT`。
const MENTION_INDEX_LIMIT: usize = 4000;
/// `infra/backend/mention_index.py::_MAX_LISTED_DIRS`。
const MENTION_MAX_DIRS: usize = 800;
/// `infra/backend/mention_index.py::MENTION_SKIP_DIRS`（与前端
/// `dashboard/src/pages/Chat/utils/fileMention.ts` 的 `SKIP_SEGMENTS` 同一组）。
const MENTION_SKIP_DIRS: &[&str] = &[
    ".happyclaw",
    ".happyclaw-auth",
    "_builtin_skills",
    "node_modules",
    ".git",
    ".venv",
    "__pycache__",
    "inbound",
    "outbound",
];

pub fn router() -> Router<AppState> {
    Router::new()
        // ── agent 通道（channels.py）────────────────────────────────────────
        // GET/POST 都在 `lib.rs` 注册（GET 读真实 config_json，POST 建行）。
        .route("/api/agents/{agent_id}/channels/probe", post(probe_channel))
        .route(
            "/api/agents/{agent_id}/channels/{channel_id}",
            get(get_channel).patch(patch_channel).delete(delete_channel),
        )
        .route(
            "/api/agents/{agent_id}/channels/{channel_id}/test",
            post(test_channel),
        )
        // ── agent 技能（skills/write.py）────────────────────────────────────
        // GET/POST 都在 `lib.rs` 注册；`/skills/import` 是静态段，
        // 优先于 `/{skill_name}` 匹配。
        .route("/api/agents/{agent_id}/skills/import", post(import_skill))
        .route(
            "/api/agents/{agent_id}/skills/{skill_name}",
            get(get_skill).put(update_skill).delete(delete_skill),
        )
        // ── 工作区（workspace.py）──────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/workspace/mention-index",
            get(mention_index),
        )
        .route(
            "/api/agents/{agent_id}/workspace/file",
            put(put_workspace_file),
        )
        // ── 云同步（cloud.py）：全部绑定腾讯云会话/运行时 ────────────────────
        .route("/api/cloud/status", get(cloud_status))
        .route("/api/cloud/regions", get(cloud_regions))
        .route("/api/cloud/metrics", get(cloud_metrics))
        .route(
            "/api/cloud/metrics/cluster-trend",
            post(cloud_cluster_trend),
        )
        .route("/api/cloud/action", post(cloud_action))
        .route("/api/cloud/authorize", post(cloud_authorize))
        .route("/api/cloud/callback", post(cloud_callback))
        .route(
            "/api/cloud/import-from-tccli",
            post(cloud_import_from_tccli),
        )
        .route("/api/cloud/refresh", post(cloud_refresh))
        .route("/api/cloud", delete(cloud_logout))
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

/// Pydantic 的 422：必填字段缺失/为空时 Python 回的就是这个状态码。
fn validation(message: impl Into<String>) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
        message,
    )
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

/// 必填字符串字段：空/空白按 Pydantic 的 `422` 处理，不编造默认值。
fn required_text(raw: &str, field: &str) -> Result<String, ApiError> {
    non_empty(raw).ok_or_else(|| validation(format!("{field} is required")))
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

/// 工作区相对路径 → 绝对路径。绝对路径与 `..` 一律拒绝（`workspace.py` 对越界
/// 路径同样报 `FORBIDDEN`），`/` 与 `"."` 视为工作区根。
fn scoped_path(root: &FsPath, requested: &str) -> Result<PathBuf, ApiError> {
    let trimmed = requested.trim();
    let bytes = trimmed.as_bytes();
    let absolute = trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || (bytes.len() > 1 && bytes[1] == b':');
    if absolute {
        return Err(ApiError::code_zh("FORBIDDEN", "path escapes workspace"));
    }
    let mut out = root.to_path_buf();
    for part in trimmed.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(ApiError::code_zh("FORBIDDEN", "path escapes workspace")),
            other => out.push(other),
        }
    }
    Ok(out)
}

// ── agent 通道（channels.py）───────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ChannelCreateBody {
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub config: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
pub struct ChannelPatchBody {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub config: Option<Map<String, Value>>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// 通道记录住在 `agents.config_json["channels"]`（本宿主没有 `channels` 表）。
/// 只保留对象条目，坏数据不参与渲染。
fn channel_rows(row: &AgentRow) -> Vec<Value> {
    hc_tools::settings::parse_config_json(row.config_json.as_deref())
        .get("channels")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| item.is_object())
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn channel_index(entries: &[Value], channel_id: &str) -> Option<usize> {
    entries
        .iter()
        .position(|entry| entry.get("id").and_then(Value::as_str) == Some(channel_id))
}

/// `channels.py::_row_to_dict` 的字段集（`runtime` 由网关提供，本宿主没有）。
fn channel_summary(entry: &Value, agent_id: &str) -> Value {
    let text = |key: &str| -> Value {
        entry
            .get(key)
            .and_then(Value::as_str)
            .map(|value| json!(value))
            .unwrap_or(Value::Null)
    };
    json!({
        "id": text("id"),
        "agent_id": entry
            .get("agent_id")
            .and_then(Value::as_str)
            .unwrap_or(agent_id),
        "kind": text("kind"),
        "name": text("name"),
        "enabled": entry
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    })
}

/// `channels.py::_row_to_detail`：摘要 + `config` 对象。
fn channel_detail(entry: &Value, agent_id: &str) -> Value {
    let mut payload = channel_summary(entry, agent_id);
    let config = entry
        .get("config")
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    if let Some(object) = payload.as_object_mut() {
        object.insert("config".into(), config);
    }
    payload
}

/// 整份通道数组写回 `agents.config_json`（真实落库，重启后仍在）。
fn save_channels(state: &AppState, row: &AgentRow, entries: Vec<Value>) -> Result<(), ApiError> {
    let mut config = hc_tools::settings::parse_config_json(row.config_json.as_deref());
    config.insert("channels".into(), Value::Array(entries));
    let raw = Value::Object(config).to_string();
    let patch = AgentPatch {
        config_json: Some(raw),
        ..AgentPatch::default()
    };
    state
        .db
        .with(|conn| hc_db::agents::update(conn, &row.agent_id, &patch))?;
    Ok(())
}

/// `GET /api/agents/{agent_id}/channels`（`channels.py::list_channels`）——本文件里
/// 的真实读盘版本，路由注册在 `lib.rs`（见模块头注释）。
pub async fn channels_list(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let rows = channel_rows(&row)
        .iter()
        .map(|entry| channel_summary(entry, &row.agent_id))
        .collect();
    Ok(Json(Value::Array(rows)))
}

/// `POST /api/agents/{agent_id}/channels`（`channels.py::create_channel`）。
/// `channel_id` 与 Python 一样是新 ULID，`enabled` 默认开启。
pub async fn create_channel(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<ChannelCreateBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let kind = required_text(&body.kind, "kind")?;
    let name = required_text(&body.name, "name")?;
    let entry = json!({
        "id": hc_core::ids::new_ulid(),
        "agent_id": row.agent_id,
        "kind": kind,
        "name": name,
        "enabled": true,
        "config": Value::Object(body.config.unwrap_or_default()),
    });
    let mut entries = channel_rows(&row);
    entries.push(entry.clone());
    save_channels(&state, &row, entries)?;
    Ok((
        StatusCode::CREATED,
        Json(channel_summary(&entry, &row.agent_id)),
    ))
}

/// `GET /api/agents/{agent_id}/channels/{channel_id}`（`channels.py::get_channel`）。
pub async fn get_channel(
    State(state): State<AppState>,
    Path((agent_id, channel_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let entries = channel_rows(&row);
    let found = channel_index(&entries, &channel_id)
        .map(|index| channel_detail(&entries[index], &row.agent_id))
        .ok_or_else(|| not_found(format!("channel not found: {channel_id}")))?;
    Ok(Json(found))
}

/// `PATCH /api/agents/{agent_id}/channels/{channel_id}`
/// （`channels.py::patch_channel`）：只改请求里出现的字段。
pub async fn patch_channel(
    State(state): State<AppState>,
    Path((agent_id, channel_id)): Path<(String, String)>,
    Json(body): Json<ChannelPatchBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let mut entries = channel_rows(&row);
    let index = channel_index(&entries, &channel_id)
        .ok_or_else(|| not_found(format!("channel not found: {channel_id}")))?;
    let Some(entry) = entries[index].as_object_mut() else {
        return Err(not_found(format!("channel not found: {channel_id}")));
    };
    if let Some(kind) = body.kind {
        entry.insert("kind".into(), json!(required_text(&kind, "kind")?));
    }
    if let Some(name) = body.name {
        entry.insert("name".into(), json!(required_text(&name, "name")?));
    }
    if let Some(config) = body.config {
        entry.insert("config".into(), Value::Object(config));
    }
    if let Some(enabled) = body.enabled {
        entry.insert("enabled".into(), json!(enabled));
    }
    let updated = entries[index].clone();
    save_channels(&state, &row, entries)?;
    Ok(Json(channel_summary(&updated, &row.agent_id)))
}

/// `DELETE /api/agents/{agent_id}/channels/{channel_id}`
/// （`channels.py::delete_channel`）：回 204，未知通道回 404。
pub async fn delete_channel(
    State(state): State<AppState>,
    Path((agent_id, channel_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let mut entries = channel_rows(&row);
    let index = channel_index(&entries, &channel_id)
        .ok_or_else(|| not_found(format!("channel not found: {channel_id}")))?;
    entries.remove(index);
    save_channels(&state, &row, entries)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/agents/{agent_id}/channels/probe`（`channels.py::probe_channel_config`）。
/// 凭据预检要实例化 happyclaw-gateway 的渠道工厂并真的连一次平台，本宿主没有该
/// 运行时，因此明确回 501。
pub async fn probe_channel(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "通道凭据预检需要实例化 happyclaw-gateway 的渠道工厂（Gateway.probe_config）并按各平台协议真实连通，本宿主没有 IM 网关运行时",
    ))
}

/// `POST /api/agents/{agent_id}/channels/{channel_id}/test`
/// （`channels.py::test_channel`）：通道不存在仍按 Python 回 404，存在时报 501
/// （实例化 → 启动 → 停止需要网关运行时）。
pub async fn test_channel(
    State(state): State<AppState>,
    Path((agent_id, channel_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    if channel_index(&channel_rows(&row), &channel_id).is_none() {
        return Err(not_found(format!("channel not found: {channel_id}")));
    }
    Err(unavailable(
        "通道自检要实例化 happyclaw-gateway 的渠道（实例化 → start → stop）并连接真实 IM 平台，本宿主没有网关运行时",
    ))
}

// ── agent 技能（skills/read.py、skills/write.py）───────────────────────────

#[derive(Debug, Deserialize)]
pub struct SkillFilePart {
    pub path: String,
    pub content_base64: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateSkillBody {
    pub name: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub files: Option<Vec<SkillFilePart>>,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSkillBody {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub files: Option<Vec<SkillFilePart>>,
}

#[derive(Debug, Deserialize)]
pub struct ImportSkillBody {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub bundle_url: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub files: Option<Vec<SkillFilePart>>,
    #[serde(default)]
    pub overwrite: bool,
}

fn skills_root(state: &AppState, row: &AgentRow) -> PathBuf {
    workspace_dir(state, row).join(SKILLS_DIR)
}

/// `skill_packages.py::validate_skill_slug`：拒绝空、`.` 开头、含分隔符或 NUL。
fn skill_slug(raw: &str) -> Result<String, ApiError> {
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

/// RFC 4648 基础解码（标准字母表，`=`/换行忽略），与 Python `base64.b64decode`
/// 在本宿主的用法一致。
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

/// `skill_packages.py::_normalize_relative_path`：拒绝绝对路径、`..` 与 `\`。
fn clean_skill_path(raw: &str) -> Result<String, ApiError> {
    if raw.is_empty() || raw.contains('\\') || raw.contains('\0') {
        return Err(bad_request(format!("invalid skill path: {raw}")));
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
        return Err(bad_request(format!("unsafe skill path: {raw}")));
    }
    Ok(if is_dir_marker {
        format!("{trimmed}/")
    } else {
        trimmed.to_string()
    })
}

/// `skills/write.py::_files_from_skill_body`：`files` 优先，否则 `content` 作为
/// 唯一的 `SKILL.md`；两者都空时报 400。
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
                return Err(bad_request(format!("duplicate skill path: {path}")));
            }
            let decoded = decode_base64(&part.content_base64).ok_or_else(|| {
                bad_request(format!("invalid base64 content for {:?}", part.path))
            })?;
            out.push((path, decoded));
        }
        if !seen.contains(SKILL_MANIFEST) {
            return Err(bad_request("skill does not contain a root SKILL.md"));
        }
        return Ok(out);
    }
    if content.is_empty() {
        return Err(bad_request("content or files is required"));
    }
    Ok(vec![(
        SKILL_MANIFEST.to_string(),
        content.as_bytes().to_vec(),
    )])
}

/// 整目录写入：先清空目标目录，再按 `files` 建目录/写文件（`skills/write.py::
/// _write_skill_files` 的本地磁盘版）。
fn write_skill_dir(dir: &FsPath, files: &[(String, Vec<u8>)]) -> Result<(), ApiError> {
    std::fs::remove_dir_all(dir).ok();
    std::fs::create_dir_all(dir).map_err(io_err)?;
    for (relative, bytes) in files {
        if let Some(folder) = relative.strip_suffix('/') {
            std::fs::create_dir_all(dir.join(folder)).map_err(io_err)?;
            continue;
        }
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io_err)?;
        }
        std::fs::write(&path, bytes).map_err(io_err)?;
    }
    Ok(())
}

/// `infra/utils/frontmatter.py::parse_frontmatter` 的可读子集：只取顶层标量，
/// 嵌套块（`metadata:`）保留在正文语义之外，不臆造结构。
fn parse_frontmatter(text: &str) -> (Map<String, Value>, String) {
    let stripped = text.strip_prefix('\u{feff}').unwrap_or(text);
    let normalized = stripped.replace("\r\n", "\n");
    let mut lines = normalized.lines();
    let Some(first) = lines.next() else {
        return (Map::new(), normalized);
    };
    if first.trim() != "---" {
        return (Map::new(), normalized);
    }
    let mut meta = Map::new();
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
        return (Map::new(), normalized);
    }
    let body = normalized
        .get(consumed..)
        .unwrap_or("")
        .trim_start_matches('\n')
        .to_string();
    (meta, body)
}

/// `config_json.skills_disabled`（`skills/read.py::_disabled_set`）。
fn disabled_skills(row: &AgentRow) -> HashSet<String> {
    hc_tools::settings::parse_config_json(row.config_json.as_deref())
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

/// `skills/context.py::_summary_dict` 的磁盘版本（`kind = "workspace"`）。
/// 软删除的技能（清单里 `removed: true`）不出现在摘要里，与 Python 一致。
fn skill_summary(slug: &str, raw: &str, enabled: bool) -> Option<Value> {
    let (meta, _) = parse_frontmatter(raw);
    let removed = match meta.get("removed") {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => text.trim() == "true",
        _ => false,
    };
    if removed {
        return None;
    }
    let name = meta
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(slug);
    let description = meta
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(json!({
        "slug": slug,
        "name": name,
        "description": description,
        "enabled": enabled,
        "kind": "workspace",
    }))
}

fn list_skill_summaries(state: &AppState, row: &AgentRow) -> Vec<Value> {
    let disabled = disabled_skills(row);
    let dir = skills_root(state, row);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().to_string(),
                entry.path(),
            )
        })
        .collect();
    dirs.sort_by(|left, right| left.0.cmp(&right.0));
    dirs.iter()
        .filter_map(|(slug, path)| {
            let raw = std::fs::read_to_string(path.join(SKILL_MANIFEST)).ok()?;
            skill_summary(slug, &raw, !disabled.contains(slug))
        })
        .collect()
}

/// 读一个技能的清单；不存在（或不是目录）时回 `None`。
fn skill_manifest(state: &AppState, row: &AgentRow, slug: &str) -> Option<String> {
    std::fs::read_to_string(skills_root(state, row).join(slug).join(SKILL_MANIFEST)).ok()
}

/// 新建/导入共用：冲突检查 → 整目录写入 → 摘要。
fn write_new_skill(
    state: &AppState,
    row: &AgentRow,
    slug: &str,
    content: &str,
    files: Option<&[SkillFilePart]>,
    overwrite: bool,
) -> Result<Value, ApiError> {
    if skill_manifest(state, row, slug).is_some() && !overwrite {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "SKILL_ALREADY_EXISTS",
            format!("skill already exists: {slug}"),
        ));
    }
    let payload = files_from_body(content, files)?;
    write_skill_dir(&skills_root(state, row).join(slug), &payload)?;
    let raw = skill_manifest(state, row, slug)
        .ok_or_else(|| io_err(std::io::Error::other("skill manifest missing after write")))?;
    let enabled = !disabled_skills(row).contains(slug);
    skill_summary(slug, &raw, enabled)
        .ok_or_else(|| bad_request(format!("invalid skill manifest for {slug:?}")))
}

/// `GET /api/agents/{agent_id}/skills`（`skills/read.py::list_skills`）——本文件里的
/// 真实读盘版本，路由注册在 `lib.rs`（见模块头注释）。
pub async fn skills_list(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(Value::Array(list_skill_summaries(&state, &row))))
}

/// `POST /api/agents/{agent_id}/skills`（`skills/write.py::create_skill`）。
pub async fn create_skill(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<CreateSkillBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let slug = skill_slug(&body.name)?;
    let summary = write_new_skill(
        &state,
        &row,
        &slug,
        &body.content,
        body.files.as_deref(),
        body.overwrite,
    )?;
    Ok((StatusCode::CREATED, Json(summary)))
}

/// `GET /api/agents/{agent_id}/skills/{name}`（`skills/read.py::get_skill`）：
/// 摘要 + `frontmatter` + `body` + `raw`。
pub async fn get_skill(
    State(state): State<AppState>,
    Path((agent_id, skill_name)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let slug = skill_slug(&skill_name)?;
    let raw = skill_manifest(&state, &row, &slug)
        .ok_or_else(|| not_found(format!("skill {slug:?} not found")))?;
    let (meta, body) = parse_frontmatter(&raw);
    let enabled = !disabled_skills(&row).contains(&slug);
    let mut payload = skill_summary(&slug, &raw, enabled)
        .ok_or_else(|| not_found(format!("skill {slug:?} not found")))?;
    if let Some(object) = payload.as_object_mut() {
        object.insert("frontmatter".into(), Value::Object(meta));
        object.insert("body".into(), json!(body));
        object.insert("raw".into(), json!(raw));
    }
    Ok(Json(payload))
}

/// `PUT /api/agents/{agent_id}/skills/{name}`（`skills/write.py::update_skill`）：
/// 只给 `content` 时原地改写 `SKILL.md`（同级文件保留）；给 `files` 时整目录替换。
pub async fn update_skill(
    State(state): State<AppState>,
    Path((agent_id, skill_name)): Path<(String, String)>,
    Json(body): Json<UpdateSkillBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let slug = skill_slug(&skill_name)?;
    if skill_manifest(&state, &row, &slug).is_none() {
        return Err(not_found(format!("skill {slug:?} not found")));
    }
    let dir = skills_root(&state, &row).join(&slug);
    match body.files.as_deref().filter(|files| !files.is_empty()) {
        Some(files) => {
            let payload = files_from_body(&body.content, Some(files))?;
            write_skill_dir(&dir, &payload)?;
        }
        None => {
            if body.content.is_empty() {
                return Err(bad_request("content or files is required"));
            }
            std::fs::create_dir_all(&dir).map_err(io_err)?;
            std::fs::write(dir.join(SKILL_MANIFEST), body.content.as_bytes()).map_err(io_err)?;
        }
    }
    let raw = skill_manifest(&state, &row, &slug)
        .ok_or_else(|| io_err(std::io::Error::other("skill manifest missing after write")))?;
    let enabled = !disabled_skills(&row).contains(&slug);
    skill_summary(&slug, &raw, enabled)
        .map(Json)
        .ok_or_else(|| not_found(format!("skill {slug:?} not found")))
}

/// `DELETE /api/agents/{agent_id}/skills/{name}`（`skills/write.py::delete_skill`）。
pub async fn delete_skill(
    State(state): State<AppState>,
    Path((agent_id, skill_name)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let slug = skill_slug(&skill_name)?;
    if skill_manifest(&state, &row, &slug).is_none() {
        return Err(not_found(format!("skill {slug:?} not found")));
    }
    std::fs::remove_dir_all(skills_root(&state, &row).join(&slug)).map_err(io_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/agents/{agent_id}/skills/import`（`skills/write.py::import_skill_from_url`）。
/// 带 `files` 的请求是真实的目录写入（与新建同一套校验/冲突语义）；只带
/// `bundle_url` 的请求需要联网下载并解包（Python `resolve_url_import`），本宿主
/// 没有该下载器，明确回 501。
pub async fn import_skill(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<ImportSkillBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let row = agent_row(&state, &agent_id)?;
    if body.files.as_deref().is_some_and(|files| !files.is_empty()) {
        let name = non_empty(&body.name)
            .ok_or_else(|| bad_request("name is required when importing skill files"))?;
        let slug = skill_slug(&name)?;
        let summary = write_new_skill(
            &state,
            &row,
            &slug,
            &body.content,
            body.files.as_deref(),
            body.overwrite,
        )?;
        return Ok((StatusCode::CREATED, Json(summary)));
    }
    if non_empty(&body.bundle_url).is_some() {
        return Err(unavailable(
            "从 bundle_url 导入技能需要联网下载并解包（Python resolve_url_import + SkillHub 客户端），本宿主未实现；可在请求体里直接给 files 写入技能目录",
        ));
    }
    Err(bad_request("files or bundle_url is required"))
}

// ── 工作区（workspace.py）───────────────────────────────────────────────────

/// `infra/backend/mention_index.py::_skipped`。
fn mention_skipped(relative: &str) -> bool {
    relative
        .split('/')
        .any(|part| MENTION_SKIP_DIRS.contains(&part) || part == "..")
}

/// `mention_index.py::list_workspace_mention_paths` 的本地磁盘版：广度优先列目录，
/// 剪掉依赖与系统目录，文件数上限 4000、目录数上限 800，`truncated` 表示被截断。
fn collect_mention_paths(root: &FsPath) -> (Vec<String>, bool) {
    let mut paths: Vec<String> = Vec::new();
    let mut queue: VecDeque<String> = VecDeque::from([String::new()]);
    let mut truncated = false;
    let mut listed = 0usize;
    while let Some(current) = queue.pop_front() {
        if listed >= MENTION_MAX_DIRS {
            truncated = true;
            break;
        }
        listed += 1;
        let dir = if current.is_empty() {
            root.to_path_buf()
        } else {
            root.join(&current)
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<String> = Vec::new();
        let mut dirs: Vec<String> = Vec::new();
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_string();
            let relative = if current.is_empty() {
                name
            } else {
                format!("{current}/{name}")
            };
            if mention_skipped(&relative) {
                continue;
            }
            if file_type.is_dir() {
                dirs.push(relative);
            } else if file_type.is_file() {
                files.push(relative);
            }
        }
        dirs.sort();
        files.sort();
        for relative in files {
            paths.push(relative);
            if paths.len() >= MENTION_INDEX_LIMIT {
                truncated = true;
                break;
            }
        }
        if truncated {
            break;
        }
        for relative in dirs {
            queue.push_back(relative);
        }
    }
    paths.sort();
    (paths, truncated)
}

/// `GET /api/agents/{agent_id}/workspace/mention-index`
/// （`workspace.py::mention_index`）：`{paths, truncated}`，工作区相对路径。
pub async fn mention_index(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let (paths, truncated) = collect_mention_paths(&workspace_dir(&state, &row));
    Ok(Json(json!({ "paths": paths, "truncated": truncated })))
}

#[derive(Debug, Deserialize)]
pub struct WriteFileBody {
    #[serde(default)]
    pub content: String,
}

/// `PUT /api/agents/{agent_id}/workspace/file?path=`（`workspace.py::write_file`）：
/// 覆盖写一个工作区相对路径的文本文件，回 `{path, size}`。绝对路径与 `..` 一律
/// 拒绝（`FORBIDDEN`）。
pub async fn put_workspace_file(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
    Json(body): Json<WriteFileBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let requested = params.get("path").map(String::as_str).unwrap_or("");
    if requested.trim().is_empty() {
        return Err(bad_request("path query parameter is required"));
    }
    let root = workspace_dir(&state, &row);
    let file = scoped_path(&root, requested)?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(io_err)?;
    }
    std::fs::write(&file, body.content.as_bytes())
        .map_err(|err| not_found(format!("cannot write {requested:?}: {err}")))?;
    Ok(Json(json!({
        "path": requested,
        "size": body.content.as_bytes().len(),
    })))
}

// ── 云同步（cloud.py）：全部绑定腾讯云会话/运行时 ──────────────────────────

/// `GET /api/cloud/status`（`cloud.py::status`）。
pub async fn cloud_status(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "云同步状态来自腾讯云凭据存储（CloudCredentialStore + STS 到期时间），本宿主没有青云授权会话",
    ))
}

/// `GET /api/cloud/regions`（`cloud.py::regions`）：要调用腾讯云地域接口。
pub async fn cloud_regions(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "云地域列表需要已授权的腾讯云会话调用地域接口（tccli/云 API），本宿主没有该运行时",
    ))
}

/// `GET /api/cloud/metrics`（`cloud.py::metrics`）：CVM/TKE 监控指标。
pub async fn cloud_metrics(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "云监控指标需要腾讯云监控接口（CVM/TKE Monitor）与已授权会话，本宿主没有该运行时",
    ))
}

/// `POST /api/cloud/metrics/cluster-trend`（`cloud.py::metrics_cluster_trend`）。
pub async fn cloud_cluster_trend(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "集群指标趋势需要腾讯云监控接口（TKE Monitor）与已授权会话，本宿主没有该运行时",
    ))
}

/// `POST /api/cloud/action`（`cloud.py::action`）：对云主机/集群下发操作。
pub async fn cloud_action(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "云资源操作（开关机/扩缩容等）需要已授权的腾讯云会话调用云 API，本宿主没有该运行时",
    ))
}

/// `POST /api/cloud/authorize`（`cloud.py::authorize`）：生成青云授权链接。
pub async fn cloud_authorize(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "发起云授权需要腾讯云青云授权流程（state + auth_url + 票据校验），本宿主没有云授权运行时",
    ))
}

/// `POST /api/cloud/callback`（`cloud.py::callback`）：兑换授权票据。
pub async fn cloud_callback(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "授权回调要兑换青云票据并落库（credential_from_ticket + tccli 镜像），本宿主没有云授权运行时",
    ))
}

/// `POST /api/cloud/import-from-tccli`（`cloud.py::import_from_tccli`）：读本机
/// `~/.tccli` 凭据。
pub async fn cloud_import_from_tccli(
    State(_state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "从 tccli 导入凭据需要读取本机 ~/.tccli 配置并校验，本宿主没有 tccli 运行时",
    ))
}

/// `POST /api/cloud/refresh`（`cloud.py::refresh`）：刷新 STS 票据。
pub async fn cloud_refresh(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "刷新云授权要调用 STS 接口换取新票据（refresh_credential），本宿主没有云授权运行时",
    ))
}

/// `DELETE /api/cloud`（`cloud.py::logout`）：清除本地云凭据。
pub async fn cloud_logout(State(_state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "退出云授权要清除 CloudCredentialStore 与 tccli 镜像的凭据，本宿主没有云授权运行时",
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
                        name: "配置写面测试",
                        config_json,
                        ..NewAgent::default()
                    },
                )
            })
            .expect("insert agent");
        state
    }

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hc-agent-config-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("workspace dir");
        dir
    }

    fn workspace_config(dir: &FsPath) -> String {
        json!({ "workspace_dir": dir.to_string_lossy() }).to_string()
    }

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        )
    }

    /// `axum::extract::Path` 只有 `Deref`（没有 `Clone`），所以测试里按需新建。
    fn agent_path(agent_id: &str) -> Path<String> {
        Path(agent_id.to_string())
    }

    fn item_path(agent_id: &str, item: &str) -> Path<(String, String)> {
        Path((agent_id.to_string(), item.to_string()))
    }

    fn file_part(path: &str, content: &str) -> SkillFilePart {
        SkillFilePart {
            path: path.to_string(),
            content_base64: encode_base64(content.as_bytes()),
        }
    }

    /// 测试侧的 base64 编码（只覆盖 ASCII 用例），与 `decode_base64` 互验。
    fn encode_base64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
            out.push(ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
            out.push(if chunk.len() > 1 {
                ALPHABET[((triple >> 6) & 0x3f) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                ALPHABET[(triple & 0x3f) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    // ── 通道 ────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn channels_round_trip_through_agent_config() {
        let state = state_with_agent("chan", None);

        let empty = channels_list(State(state.clone()), agent_path("chan"))
            .await
            .expect("list")
            .0;
        assert_eq!(empty, json!([]));

        let (status, created) = create_channel(
            State(state.clone()),
            agent_path("chan"),
            Json(ChannelCreateBody {
                kind: "feishu".to_string(),
                name: "工单机器人".to_string(),
                config: Some(
                    json!({"app_id": "cli_x"})
                        .as_object()
                        .cloned()
                        .expect("object"),
                ),
            }),
        )
        .await
        .expect("create");
        assert_eq!(status, StatusCode::CREATED);
        let channel_id = created["id"].as_str().expect("id").to_string();
        assert!(!channel_id.is_empty());
        assert_eq!(created["agent_id"], "chan");
        assert_eq!(created["kind"], "feishu");
        assert_eq!(created["name"], "工单机器人");
        assert_eq!(created["enabled"], true);
        // 列表形状与 Python `_row_to_dict` 一致：不含 config。
        assert!(created.get("config").is_none());

        let listed = channels_list(State(state.clone()), agent_path("chan"))
            .await
            .expect("list")
            .0;
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["id"], channel_id);

        let detail = get_channel(
            State(state.clone()),
            Path(("chan".to_string(), channel_id.clone())),
        )
        .await
        .expect("detail")
        .0;
        assert_eq!(detail["config"]["app_id"], "cli_x");

        let patched = patch_channel(
            State(state.clone()),
            Path(("chan".to_string(), channel_id.clone())),
            Json(ChannelPatchBody {
                kind: None,
                name: Some("改名机器人".to_string()),
                config: None,
                enabled: Some(false),
            }),
        )
        .await
        .expect("patch")
        .0;
        assert_eq!(patched["name"], "改名机器人");
        assert_eq!(patched["enabled"], false);
        assert_eq!(patched["kind"], "feishu");
        // config 未被 PATCH 影响。
        let detail = get_channel(
            State(state.clone()),
            Path(("chan".to_string(), channel_id.clone())),
        )
        .await
        .expect("detail")
        .0;
        assert_eq!(detail["config"]["app_id"], "cli_x");

        // 真的落库了：从 agents 表重新读出来仍在。
        let stored = agent_row(&state, "chan").expect("row");
        assert_eq!(channel_rows(&stored).len(), 1);

        let removed = delete_channel(
            State(state.clone()),
            Path(("chan".to_string(), channel_id.clone())),
        )
        .await
        .expect("delete");
        assert_eq!(removed, StatusCode::NO_CONTENT);
        assert_eq!(
            channel_rows(&agent_row(&state, "chan").expect("row")).len(),
            0
        );

        let err = get_channel(
            State(state.clone()),
            Path(("chan".to_string(), channel_id.clone())),
        )
        .await
        .expect_err("gone");
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        let err = delete_channel(State(state), Path(("chan".to_string(), channel_id)))
            .await
            .expect_err("gone");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn channel_bodies_require_kind_and_name() {
        let state = state_with_agent("chan", None);
        for body in [
            ChannelCreateBody {
                kind: "  ".to_string(),
                name: "x".to_string(),
                config: None,
            },
            ChannelCreateBody {
                kind: "feishu".to_string(),
                name: "".to_string(),
                config: None,
            },
        ] {
            let err = create_channel(State(state.clone()), agent_path("chan"), Json(body))
                .await
                .expect_err("validation");
            assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(err.code, "VALIDATION_ERROR");
        }
    }

    #[tokio::test]
    async fn channel_probe_and_test_are_not_implemented() {
        let state = state_with_agent("chan", None);
        let err = probe_channel(State(state.clone()), agent_path("chan"))
            .await
            .expect_err("probe");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
        assert!(!err.message.is_empty());

        // 未知通道先按真实存储回 404。
        let err = test_channel(
            State(state.clone()),
            Path(("chan".to_string(), "missing".to_string())),
        )
        .await
        .expect_err("test");
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        let (_, created) = create_channel(
            State(state.clone()),
            agent_path("chan"),
            Json(ChannelCreateBody {
                kind: "qq".to_string(),
                name: "qq".to_string(),
                config: None,
            }),
        )
        .await
        .expect("create");
        let channel_id = created["id"].as_str().expect("id").to_string();
        let err = test_channel(State(state), Path(("chan".to_string(), channel_id)))
            .await
            .expect_err("test");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
    }

    // ── 技能 ────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn skills_crud_reads_and_writes_real_directories() {
        let dir = temp_workspace("skills");
        let config = workspace_config(&dir);
        let state = state_with_agent("skill", Some(&config));

        let empty = skills_list(State(state.clone()), agent_path("skill"))
            .await
            .expect("list")
            .0;
        assert_eq!(empty, json!([]));

        let (status, created) = create_skill(
            State(state.clone()),
            agent_path("skill"),
            Json(CreateSkillBody {
                name: "demo".to_string(),
                content: "---\nname: 演示\ndescription: 一个演示技能\n---\n\n正文".to_string(),
                files: None,
                overwrite: false,
            }),
        )
        .await
        .expect("create");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["slug"], "demo");
        assert_eq!(created["name"], "演示");
        assert_eq!(created["description"], "一个演示技能");
        assert_eq!(created["enabled"], true);
        assert_eq!(created["kind"], "workspace");
        assert!(dir.join("skills").join("demo").join("SKILL.md").is_file());

        // 同级文件：只改 content 时必须保留。
        std::fs::write(dir.join("skills").join("demo").join("README.md"), "keep").expect("readme");

        let listed = skills_list(State(state.clone()), agent_path("skill"))
            .await
            .expect("list")
            .0;
        assert_eq!(listed.as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["slug"], "demo");

        let detail = get_skill(
            State(state.clone()),
            Path(("skill".to_string(), "demo".to_string())),
        )
        .await
        .expect("get")
        .0;
        assert_eq!(detail["frontmatter"]["name"], "演示");
        assert_eq!(detail["body"], "正文");
        assert!(detail["raw"].as_str().unwrap().contains("description"));

        let updated = update_skill(
            State(state.clone()),
            Path(("skill".to_string(), "demo".to_string())),
            Json(UpdateSkillBody {
                content: "---\nname: 演示二\n---\n\n新正文".to_string(),
                files: None,
            }),
        )
        .await
        .expect("update")
        .0;
        assert_eq!(updated["name"], "演示二");
        assert!(dir.join("skills").join("demo").join("README.md").is_file());

        // `files` 形态：整目录替换，同级文件被清掉。
        let replaced = update_skill(
            State(state.clone()),
            Path(("skill".to_string(), "demo".to_string())),
            Json(UpdateSkillBody {
                content: String::new(),
                files: Some(vec![
                    file_part("SKILL.md", "---\nname: 演示三\n---\n"),
                    SkillFilePart {
                        path: "references/".to_string(),
                        content_base64: String::new(),
                    },
                ]),
            }),
        )
        .await
        .expect("replace")
        .0;
        assert_eq!(replaced["name"], "演示三");
        assert!(!dir.join("skills").join("demo").join("README.md").exists());
        assert!(dir.join("skills").join("demo").join("references").is_dir());

        // 重复创建 → 409，`overwrite` 后成功。
        let err = create_skill(
            State(state.clone()),
            agent_path("skill"),
            Json(CreateSkillBody {
                name: "demo".to_string(),
                content: "# again".to_string(),
                files: None,
                overwrite: false,
            }),
        )
        .await
        .expect_err("conflict");
        assert_eq!(err.status, StatusCode::CONFLICT);
        assert_eq!(err.code, "SKILL_ALREADY_EXISTS");
        let (status, _) = create_skill(
            State(state.clone()),
            agent_path("skill"),
            Json(CreateSkillBody {
                name: "demo".to_string(),
                content: "# again".to_string(),
                files: None,
                overwrite: true,
            }),
        )
        .await
        .expect("overwrite");
        assert_eq!(status, StatusCode::CREATED);

        // 空 content 且无 files → 400。
        let err = update_skill(
            State(state.clone()),
            Path(("skill".to_string(), "demo".to_string())),
            Json(UpdateSkillBody {
                content: String::new(),
                files: None,
            }),
        )
        .await
        .expect_err("empty");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let removed = delete_skill(
            State(state.clone()),
            Path(("skill".to_string(), "demo".to_string())),
        )
        .await
        .expect("delete");
        assert_eq!(removed, StatusCode::NO_CONTENT);
        assert!(!dir.join("skills").join("demo").exists());
        let err = delete_skill(
            State(state.clone()),
            Path(("skill".to_string(), "demo".to_string())),
        )
        .await
        .expect_err("gone");
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn skill_disabled_list_controls_the_enabled_flag() {
        let dir = temp_workspace("skills-disabled");
        let config = json!({
            "workspace_dir": dir.to_string_lossy(),
            "skills_disabled": ["demo"],
        })
        .to_string();
        std::fs::create_dir_all(dir.join("skills").join("demo")).expect("skill dir");
        std::fs::write(dir.join("skills").join("demo").join("SKILL.md"), "# demo")
            .expect("manifest");
        let state = state_with_agent("skill", Some(&config));

        let listed = skills_list(State(state.clone()), Path("skill".to_string()))
            .await
            .expect("list")
            .0;
        assert_eq!(listed[0]["enabled"], false);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn skill_import_writes_files_and_rejects_url_only() {
        let dir = temp_workspace("skills-import");
        let config = workspace_config(&dir);
        let state = state_with_agent("skill", Some(&config));

        let (status, imported) = import_skill(
            State(state.clone()),
            Path("skill".to_string()),
            Json(ImportSkillBody {
                name: "zipped".to_string(),
                bundle_url: String::new(),
                content: String::new(),
                files: Some(vec![file_part("SKILL.md", "# zipped")]),
                overwrite: false,
            }),
        )
        .await
        .expect("import");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(imported["slug"], "zipped");
        assert_eq!(
            std::fs::read_to_string(dir.join("skills").join("zipped").join("SKILL.md"))
                .expect("manifest"),
            "# zipped"
        );

        let err = import_skill(
            State(state.clone()),
            Path("skill".to_string()),
            Json(ImportSkillBody {
                name: String::new(),
                bundle_url: "https://example.invalid/skill.zip".to_string(),
                content: String::new(),
                files: None,
                overwrite: false,
            }),
        )
        .await
        .expect_err("url");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
        assert!(!err.message.is_empty());

        let err = import_skill(
            State(state.clone()),
            Path("skill".to_string()),
            Json(ImportSkillBody {
                name: String::new(),
                bundle_url: String::new(),
                content: String::new(),
                files: None,
                overwrite: false,
            }),
        )
        .await
        .expect_err("empty");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        // 带 files 但缺 name → 400。
        let err = import_skill(
            State(state),
            Path("skill".to_string()),
            Json(ImportSkillBody {
                name: "  ".to_string(),
                bundle_url: String::new(),
                content: String::new(),
                files: Some(vec![file_part("SKILL.md", "# x")]),
                overwrite: false,
            }),
        )
        .await
        .expect_err("no name");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn unknown_agent_is_a_404_on_every_config_handler() {
        let state = AppState::for_tests();

        let err = channels_list(State(state.clone()), agent_path("missing"))
            .await
            .expect_err("channels list");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = create_channel(
            State(state.clone()),
            agent_path("missing"),
            Json(ChannelCreateBody {
                kind: "feishu".to_string(),
                name: "x".to_string(),
                config: None,
            }),
        )
        .await
        .expect_err("channels create");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = get_channel(State(state.clone()), item_path("missing", "x"))
            .await
            .expect_err("channel get");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = patch_channel(
            State(state.clone()),
            item_path("missing", "x"),
            Json(ChannelPatchBody {
                kind: None,
                name: Some("x".to_string()),
                config: None,
                enabled: None,
            }),
        )
        .await
        .expect_err("channel patch");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = delete_channel(State(state.clone()), item_path("missing", "x"))
            .await
            .expect_err("channel delete");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = probe_channel(State(state.clone()), agent_path("missing"))
            .await
            .expect_err("probe");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = test_channel(State(state.clone()), item_path("missing", "x"))
            .await
            .expect_err("test");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = skills_list(State(state.clone()), agent_path("missing"))
            .await
            .expect_err("skills list");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = create_skill(
            State(state.clone()),
            agent_path("missing"),
            Json(CreateSkillBody {
                name: "demo".to_string(),
                content: "# demo".to_string(),
                files: None,
                overwrite: false,
            }),
        )
        .await
        .expect_err("skill create");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = get_skill(State(state.clone()), item_path("missing", "x"))
            .await
            .expect_err("skill get");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = update_skill(
            State(state.clone()),
            item_path("missing", "x"),
            Json(UpdateSkillBody {
                content: "# demo".to_string(),
                files: None,
            }),
        )
        .await
        .expect_err("skill update");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = delete_skill(State(state.clone()), item_path("missing", "x"))
            .await
            .expect_err("skill delete");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = import_skill(
            State(state.clone()),
            agent_path("missing"),
            Json(ImportSkillBody {
                name: "demo".to_string(),
                bundle_url: String::new(),
                content: String::new(),
                files: Some(vec![file_part("SKILL.md", "# demo")]),
                overwrite: false,
            }),
        )
        .await
        .expect_err("skill import");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = mention_index(State(state.clone()), agent_path("missing"))
            .await
            .expect_err("mention index");
        assert_eq!(err.code, "AGENT_NOT_FOUND");

        let err = put_workspace_file(
            State(state),
            agent_path("missing"),
            query(&[("path", "a.md")]),
            Json(WriteFileBody {
                content: "x".to_string(),
            }),
        )
        .await
        .expect_err("workspace file");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    // ── 工作区 ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn mention_index_lists_real_files_and_skips_heavy_trees() {
        let dir = temp_workspace("mention");
        std::fs::create_dir_all(dir.join("skills").join("demo")).expect("skills dir");
        std::fs::create_dir_all(dir.join("node_modules").join("pkg")).expect("node_modules");
        std::fs::create_dir_all(dir.join(".happyclaw")).expect(".happyclaw");
        std::fs::write(dir.join("SOUL.md"), "soul").expect("SOUL.md");
        std::fs::write(dir.join("skills").join("demo").join("SKILL.md"), "s").expect("SKILL.md");
        std::fs::write(dir.join("node_modules").join("pkg").join("i.js"), "x").expect("dep");
        std::fs::write(dir.join(".happyclaw").join("sessions.db"), "x").expect("system");
        let config = workspace_config(&dir);
        let state = state_with_agent("mention", Some(&config));

        let body = mention_index(State(state), Path("mention".to_string()))
            .await
            .expect("index")
            .0;
        assert_eq!(body["truncated"], false);
        assert_eq!(
            body["paths"],
            json!(["SOUL.md", "skills/demo/SKILL.md"]),
            "依赖与系统目录必须被剪掉，路径是工作区相对的"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn put_workspace_file_writes_under_the_workspace_only() {
        let dir = temp_workspace("write-file");
        let config = workspace_config(&dir);
        let state = state_with_agent("writer", Some(&config));

        let body = put_workspace_file(
            State(state.clone()),
            Path("writer".to_string()),
            query(&[("path", "notes/2026-11-28.md")]),
            Json(WriteFileBody {
                content: "hello".to_string(),
            }),
        )
        .await
        .expect("write")
        .0;
        assert_eq!(body["path"], "notes/2026-11-28.md");
        assert_eq!(body["size"], 5);
        assert_eq!(
            std::fs::read_to_string(dir.join("notes").join("2026-11-28.md")).expect("file"),
            "hello"
        );

        let err = put_workspace_file(
            State(state.clone()),
            Path("writer".to_string()),
            query(&[("path", "../escape.md")]),
            Json(WriteFileBody {
                content: "x".to_string(),
            }),
        )
        .await
        .expect_err("traversal");
        assert_eq!(err.code, "FORBIDDEN");
        assert_eq!(err.status, StatusCode::FORBIDDEN);

        let err = put_workspace_file(
            State(state.clone()),
            Path("writer".to_string()),
            query(&[("path", "/etc/passwd")]),
            Json(WriteFileBody {
                content: "x".to_string(),
            }),
        )
        .await
        .expect_err("absolute");
        assert_eq!(err.code, "FORBIDDEN");

        let err = put_workspace_file(
            State(state),
            Path("writer".to_string()),
            query(&[]),
            Json(WriteFileBody {
                content: "x".to_string(),
            }),
        )
        .await
        .expect_err("no path");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── 云同步 ──────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn cloud_routes_report_host_not_implemented() {
        let state = AppState::for_tests();
        let mut results = Vec::new();
        results.push(cloud_status(State(state.clone())).await.err());
        results.push(cloud_regions(State(state.clone())).await.err());
        results.push(cloud_metrics(State(state.clone())).await.err());
        results.push(cloud_cluster_trend(State(state.clone())).await.err());
        results.push(cloud_action(State(state.clone())).await.err());
        results.push(cloud_authorize(State(state.clone())).await.err());
        results.push(cloud_callback(State(state.clone())).await.err());
        results.push(cloud_import_from_tccli(State(state.clone())).await.err());
        results.push(cloud_refresh(State(state.clone())).await.err());
        results.push(cloud_logout(State(state)).await.err());

        for err in results {
            let err = err.expect("cloud surface must not fake success");
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
            assert!(!err.message.is_empty(), "501 必须说明原因");
        }
    }

    // ── 路由表 ──────────────────────────────────────────────────────────────

    /// 本文件刻意不重复注册 `GET /channels` 与 `GET /skills`（`lib.rs` 已占用）；
    /// 一旦有人把重复的路由加回来，axum 的 `merge` 会 panic，这条用例先炸。
    #[test]
    fn router_merges_into_the_application_router() {
        let app = crate::build_router(AppState::for_tests());
        drop(app);
    }
}
