//! 平台配置写面：providers、storage backends、宿主文件系统浏览、admin 审计日志、
//! 技能包单文件读取。
//!
//! JSON 形状照抄 Python 宿主（`http://127.0.0.1:8088`）同方法同路径的响应
//! （`api/routers/{providers,storage_backends,filesystem,admin,skill_packages}.py`）。
//! 能落在真实存储上的一律真实现：
//!
//! * provider 行写 `providers` 表；`api_key` 只回 `****abcd` 掩码，绝不回原值；
//! * storage backend 行写 `storage_backends` 表；`secret_key` 永不出现在响应里，
//!   `access_key` 只回掩码；
//! * `/api/filesystem/*` 是真 `std::fs` 浏览 / 写探测 / 建目录 / 改名；
//! * `/api/admin/audit-log` 读 `audit_log` 表；
//! * `/api/skill-packages/{id}/skills/{slug}/file` 读
//!   `{HAPPYCLAW_HOME}/skill-packages/<id>/skills/<slug>/` 里的真文件。
//!
//! 运行时绑定的能力一律回 `501 HOST_NOT_IMPLEMENTED` 并写清原因：provider 连通性
//! 探测与模型发现、Codex 设备码登录、Docker / bubblewrap 安装、storage 后端挂载
//! 浏览与探测都需要 Python 运行时、外部网络或容器。既不回 404，也不伪造成功。
//!
//! 已知缺口（本文件之外，未改动）：`GET /api/providers/presets` 的目录是
//! happyclaw-harness 打包的 `provider_template.json`（Python 侧资源，本仓库没有
//! 副本），因此这里明确回 501，而不是编一份假的模板列表。

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path as FsPath, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use hc_db::providers::ProviderRow;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `filesystem.py` 的 `_MAX_LIST_ENTRIES`。
const MAX_LIST_ENTRIES: usize = 1000;
/// `host_dirs.py::_DENIED_PREFIXES_POSIX`。
const DENIED_POSIX_PREFIXES: [&str; 5] = ["/proc", "/sys", "/dev", "/etc", "/root"];
/// `admin.py::AUDIT_LOG_MAX_LIMIT`。
const AUDIT_LOG_MAX_LIMIT: i64 = 500;
const AUDIT_LOG_DEFAULT_LIMIT: i64 = 100;

pub fn router() -> Router<AppState> {
    Router::new()
        // ── providers（providers.py 的 admin_router）─────────────────────────
        .route("/api/admin/providers", post(create_provider))
        .route(
            "/api/admin/providers/fetch-models",
            post(fetch_provider_models),
        )
        .route("/api/admin/providers/test-draft", post(test_provider_draft))
        .route(
            "/api/admin/providers/codex-oauth/start",
            post(codex_oauth_start),
        )
        .route(
            "/api/admin/providers/codex-oauth/pending/{session_id}",
            get(codex_oauth_pending),
        )
        .route(
            "/api/admin/providers/{provider_id}",
            patch(patch_provider).delete(delete_provider),
        )
        .route(
            "/api/admin/providers/{provider_id}/test",
            post(test_provider),
        )
        .route("/api/providers/presets", get(provider_presets))
        // ── storage backends（storage_backends.py 的 admin_router）───────────
        .route(
            "/api/admin/storage-backends",
            get(list_storage_backends).post(create_storage_backend),
        )
        .route(
            "/api/admin/storage-backends/probe",
            post(probe_storage_backend),
        )
        .route(
            "/api/admin/storage-backends/{backend_id}",
            patch(patch_storage_backend).delete(delete_storage_backend),
        )
        .route(
            "/api/admin/storage-backends/{backend_id}/tree",
            get(storage_backend_tree),
        )
        .route(
            "/api/admin/storage-backends/{backend_id}/browse",
            delete(close_storage_browse),
        )
        .route(
            "/api/admin/storage-backends/{backend_id}/test",
            post(test_storage_backend),
        )
        // ── filesystem（filesystem.py）───────────────────────────────────────
        .route("/api/filesystem/roots", get(filesystem_roots))
        .route("/api/filesystem/dirs", get(filesystem_dirs))
        .route("/api/filesystem/docker-status", get(docker_status))
        .route("/api/filesystem/probe", post(filesystem_probe))
        .route("/api/filesystem/mkdir", post(filesystem_mkdir))
        .route("/api/filesystem/rename", post(filesystem_rename))
        .route("/api/filesystem/ensure-bwrap", post(ensure_bwrap))
        .route("/api/filesystem/ensure-docker", post(ensure_docker))
        // ── admin 审计（admin.py）───────────────────────────────────────────
        .route("/api/admin/audit-log", get(audit_log))
        // ── 技能包单文件读取（skill_packages.py）────────────────────────────
        .route(
            "/api/skill-packages/{package_id}/skills/{slug}/file",
            get(package_skill_file),
        )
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

/// `infra/errors.py::_DEFAULT_STATUS` 里 409/404 的错误码（`status_for` 尚未收录，
/// 这里显式给出状态，消息仍从 i18n bundle 取）。
fn conflict(code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message)
}

fn missing(code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, code, message)
}

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn body_object(body: &Value) -> Result<&Map<String, Value>, ApiError> {
    body.as_object()
        .ok_or_else(|| bad_args("request body must be a JSON object"))
}

fn required_text(object: &Map<String, Value>, key: &str) -> Result<String, ApiError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| bad_args(format!("{key} is required")))
}

fn optional_text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_string)
}

/// `providers.py::_blank_to_none`：空白串等于 "清空这一列"。
fn blank_to_none(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn text_value(value: Option<String>) -> SqlValue {
    value.map_or(SqlValue::Null, SqlValue::Text)
}

/// 动态 `UPDATE ... SET` 构造器：列名是常量，值全部走占位符。
struct SqlUpdate {
    sets: Vec<String>,
    params: Vec<SqlValue>,
}

impl SqlUpdate {
    fn new() -> Self {
        SqlUpdate {
            sets: Vec::new(),
            params: Vec::new(),
        }
    }

    fn set(&mut self, column: &str, value: SqlValue) {
        self.params.push(value);
        self.sets.push(format!("{column} = ?{}", self.params.len()));
    }

    fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    fn apply(mut self, conn: &Connection, table: &str, id: i64) -> hc_core::Result<()> {
        if self.sets.is_empty() {
            return Ok(());
        }
        self.set("updated_at", SqlValue::Integer(hc_core::now_secs()));
        let id_index = self.params.len() + 1;
        let sql = format!(
            "UPDATE {table} SET {} WHERE id = ?{id_index}",
            self.sets.join(", ")
        );
        let mut params = self.params;
        params.push(SqlValue::Integer(id));
        conn.execute(&sql, rusqlite::params_from_iter(params.iter()))
            .map_err(db_err)?;
        Ok(())
    }
}

// ── providers ───────────────────────────────────────────────────────────────

const PROVIDER_COLUMNS: &str =
    "id, name, kind, base_url, api_key, extra_json, models_json, note, enabled";

fn provider_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderRow> {
    Ok(ProviderRow {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        base_url: row.get(3)?,
        api_key: row.get(4)?,
        extra_json: row.get(5)?,
        models_json: row.get(6)?,
        note: row.get(7)?,
        enabled: row.get::<_, Option<i64>>(8)?.unwrap_or(1) != 0,
    })
}

/// `provider_repo.get(id)`——`hc_db::providers` 只提供 `get_by_name`，这里补一条。
fn provider_by_id(conn: &Connection, provider_id: i64) -> hc_core::Result<Option<ProviderRow>> {
    conn.query_row(
        &format!("SELECT {PROVIDER_COLUMNS} FROM providers WHERE id = ?1"),
        [provider_id],
        provider_from,
    )
    .optional()
    .map_err(db_err)
}

fn load_provider(state: &AppState, provider_id: i64) -> Result<ProviderRow, ApiError> {
    state
        .db
        .with(|conn| provider_by_id(conn, provider_id))?
        .ok_or_else(|| not_found("provider not found"))
}

/// `providers.py::mask_api_key`：只回末四位，永不回原值。
fn mask_api_key(key: Option<&str>) -> Option<String> {
    let key = key.map(str::trim).filter(|value| !value.is_empty())?;
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 4 {
        return Some("****".to_string());
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    Some(format!("****{tail}"))
}

fn extra_object(raw: Option<&str>) -> Map<String, Value> {
    raw.and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn extra_text(extra: &Map<String, Value>, key: &str) -> Option<String> {
    extra
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn extra_blob(extra: &Map<String, Value>) -> Option<String> {
    if extra.is_empty() {
        None
    } else {
        Some(Value::Object(extra.clone()).to_string())
    }
}

/// `store.py::merge_stream_usage_extra`。`None` 表示不改这枚 blob。
fn merge_stream_usage_extra(
    extra_json: Option<String>,
    stream_usage: Option<bool>,
) -> Option<String> {
    let flag = stream_usage?;
    let mut extra = extra_object(extra_json.as_deref());
    extra.insert("stream_usage".to_string(), Value::Bool(flag));
    extra_blob(&extra)
}

/// `store.py::merge_provider_purpose_extra`；未知取值被忽略（Python 同样如此）。
fn merge_provider_purpose_extra(
    extra_json: Option<String>,
    purpose: Option<&str>,
) -> Option<String> {
    let purpose = purpose?.trim().to_ascii_lowercase();
    if purpose != "chat" && purpose != "embedding" {
        return extra_json;
    }
    let mut extra = extra_object(extra_json.as_deref());
    extra.insert("purpose".to_string(), Value::String(purpose));
    extra_blob(&extra)
}

/// `store.py::merge_default_model_extra`。空白值删掉 `default_model`。
fn merge_default_model_extra(extra_json: Option<String>, model: Option<&str>) -> Option<String> {
    let mut extra = extra_object(extra_json.as_deref());
    let cleaned = model.unwrap_or("").trim();
    if cleaned.is_empty() {
        extra.remove("default_model");
    } else {
        extra.insert(
            "default_model".to_string(),
            Value::String(cleaned.to_string()),
        );
    }
    extra_blob(&extra)
}

/// `store.py::stamp_embedding_models`。
fn stamp_embedding_models(models: Vec<Value>) -> Vec<Value> {
    models
        .into_iter()
        .map(|model| {
            let mut entry = match model {
                Value::Object(map) => map,
                other => {
                    let mut map = Map::new();
                    map.insert("value".to_string(), other);
                    map
                }
            };
            entry.insert("embedding".to_string(), Value::Bool(true));
            entry.insert("task".to_string(), Value::String("embedding".to_string()));
            Value::Object(entry)
        })
        .collect()
}

/// `providers.py::_row_to_dict` 的可读子集，与 `routes/providers.rs` 的 GET 完全一致
/// （同一行在 `GET /api/providers` 与 `POST /api/admin/providers` 里必须同形）。
fn provider_json(row: &ProviderRow) -> Value {
    let extra = row.extra();
    json!({
        "id": row.id,
        "name": row.name,
        "kind": row.kind,
        "base_url": row.base_url,
        "api_key": mask_api_key(row.api_key.as_deref()),
        "api_key_set": row.api_key.as_deref().map(|key| !key.trim().is_empty()).unwrap_or(false),
        "models": row.models(),
        "note": row.note,
        "enabled": row.enabled,
        "model": extra_text(&extra, "default_model"),
        "stream_usage": extra.get("stream_usage").and_then(Value::as_bool).unwrap_or(false),
        "purpose": extra_text(&extra, "purpose").unwrap_or_else(|| "chat".to_string()),
    })
}

/// `model_flags.py::is_local_runtime_provider`：本地运行时 provider 不可删除。
fn is_local_runtime_provider(name: &str, api_key: Option<&str>) -> bool {
    let key = api_key.unwrap_or("").trim().to_ascii_lowercase();
    let lower = name.trim().to_ascii_lowercase();
    if key == "onnx" || lower == "onnx" || lower == "onnx (local)" {
        return true;
    }
    key == "ollama" || lower == "ollama" || lower == "ollama (local)"
}

/// 引用该 provider 的专家（`default_model` 前缀或 `config.providers` 名单）。
fn agents_using_provider(state: &AppState, name: &str) -> Result<Vec<Value>, ApiError> {
    let agents = state.db.with(hc_db::agents::list)?;
    let prefix = format!("{name}/");
    let mut refs = Vec::new();
    for agent in agents {
        let listed = agent
            .config_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|cfg| cfg.get("providers").and_then(Value::as_array).cloned())
            .map(|names| names.iter().any(|item| item.as_str() == Some(name)))
            .unwrap_or(false);
        let pinned = agent
            .default_model
            .as_deref()
            .map(|model| model == name || model.starts_with(&prefix))
            .unwrap_or(false);
        if listed || pinned {
            refs.push(json!({ "agent_id": agent.agent_id, "name": agent.name }));
        }
    }
    Ok(refs)
}

/// 只清掉指向本次被删掉的模型的 pin（`store.py::clear_stale_pins_for_provider`）。
fn clear_stale_model_pins(state: &AppState, row: &ProviderRow) -> Result<(), ApiError> {
    let valid: HashSet<String> = row
        .models()
        .iter()
        .filter(|model| hc_native::provider::chat_eligible(row, model))
        .filter_map(|model| {
            model
                .get("id")
                .and_then(Value::as_str)
                .map(|id| format!("{}/{}", row.name, id.trim()))
        })
        .collect();
    let prefix = format!("{}/", row.name);
    let agents = state.db.with(hc_db::agents::list)?;
    for agent in agents {
        let Some(pinned) = agent.default_model.as_deref() else {
            continue;
        };
        if !pinned.starts_with(&prefix) || valid.contains(pinned) {
            continue;
        }
        state.db.with(|conn| {
            conn.execute(
                "UPDATE agents SET default_model = NULL, updated_at = ?1 WHERE agent_id = ?2",
                rusqlite::params![hc_core::now_secs(), agent.agent_id],
            )
            .map_err(db_err)?;
            Ok(())
        })?;
    }
    let active = state
        .db
        .with(|conn| hc_db::settings::get(conn, "active_model"))?;
    if let Some(raw) = active {
        if let Some((name, model)) = raw.split_once('/') {
            if name.trim() == row.name
                && !valid.contains(&format!("{}/{}", name.trim(), model.trim()))
            {
                state
                    .db
                    .with(|conn| hc_db::settings::remove(conn, "active_model"))?;
            }
        }
    }
    Ok(())
}

/// `POST /api/admin/providers`——`providers.py::admin_create_provider`，201 + 行。
pub async fn create_provider(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let object = body_object(&body)?;
    let name = required_text(object, "name")?;
    let kind = required_text(object, "kind")?;
    let purpose = optional_text(object, "purpose").map(|value| value.trim().to_ascii_lowercase());
    if let Some(value) = purpose.as_deref() {
        if value != "chat" && value != "embedding" {
            return Err(bad_args("purpose must be chat or embedding"));
        }
    }
    let models = match object.get("models").and_then(Value::as_array) {
        Some(list) if purpose.as_deref() == Some("embedding") => {
            Some(stamp_embedding_models(list.clone()))
        }
        Some(list) => Some(list.clone()),
        None => None,
    };
    let models_json = models
        .as_ref()
        .map(|list| Value::Array(list.clone()).to_string());
    let mut extra_json = merge_stream_usage_extra(
        optional_text(object, "extra_json"),
        object.get("stream_usage").and_then(Value::as_bool),
    );
    extra_json = merge_provider_purpose_extra(extra_json, purpose.as_deref());
    let base_url = optional_text(object, "base_url");
    let api_key = optional_text(object, "api_key");
    let note = optional_text(object, "note");

    let taken = state
        .db
        .with(|conn| Ok(hc_db::providers::get_by_name(conn, &name)?.is_some()))?;
    if taken {
        return Err(conflict(
            "PROVIDER_NAME_TAKEN",
            format!("provider {name:?} already exists"),
        ));
    }
    let timestamp = hc_core::now_secs();
    let provider_id = state.db.with(|conn| {
        conn.execute(
            "INSERT INTO providers(name, kind, base_url, api_key, extra_json, models_json,
                                    note, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8)",
            rusqlite::params![
                &name,
                &kind,
                &base_url,
                &api_key,
                &extra_json,
                &models_json,
                &note,
                timestamp
            ],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    })?;
    let row = load_provider(&state, provider_id)?;
    Ok((StatusCode::CREATED, Json(provider_json(&row))))
}

/// `PATCH /api/admin/providers/{provider_id}`。
pub async fn patch_provider(
    State(state): State<AppState>,
    Path(provider_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let current = load_provider(&state, provider_id)?;
    let current_extra = current.extra_json.clone();
    let mut update = SqlUpdate::new();

    if let Some(kind) = optional_text(object, "kind") {
        update.set("kind", SqlValue::Text(kind));
    }
    if object.contains_key("base_url") {
        let base_url = blank_to_none(optional_text(object, "base_url").as_deref());
        update.set("base_url", text_value(base_url));
    }
    if object.contains_key("api_key") {
        // 前端会把 GET 回来的掩码原样回传；把它当成新密钥会覆盖真实密钥。
        match blank_to_none(optional_text(object, "api_key").as_deref()) {
            None => update.set("api_key", SqlValue::Null),
            Some(raw) if raw.starts_with("****") => {}
            Some(raw) => update.set("api_key", SqlValue::Text(raw)),
        }
    }

    let purpose = object.get("purpose").and_then(Value::as_str);
    if let Some(value) = purpose {
        let normalized = value.trim().to_ascii_lowercase();
        if normalized != "chat" && normalized != "embedding" {
            return Err(bad_args("purpose must be chat or embedding"));
        }
    }
    let mut extra = if object.contains_key("extra_json") {
        optional_text(object, "extra_json")
    } else {
        current_extra.clone()
    };
    let mut extra_touched = object.contains_key("extra_json");
    if object.contains_key("stream_usage") {
        extra =
            merge_stream_usage_extra(extra, object.get("stream_usage").and_then(Value::as_bool));
        extra_touched = true;
    }
    if object.contains_key("purpose") {
        extra = merge_provider_purpose_extra(extra, purpose);
        extra_touched = true;
    }
    if object.contains_key("model") {
        extra = merge_default_model_extra(extra, object.get("model").and_then(Value::as_str));
        extra_touched = true;
    }
    if extra_touched {
        update.set("extra_json", text_value(extra));
    }

    let mut models_changed = false;
    if object.contains_key("models") {
        match object.get("models") {
            Some(Value::Array(list)) => {
                let purpose = match purpose {
                    Some(value) => Some(value.trim().to_ascii_lowercase()),
                    None => extra_text(&extra_object(current_extra.as_deref()), "purpose"),
                };
                let models = if purpose.as_deref() == Some("embedding") {
                    stamp_embedding_models(list.clone())
                } else {
                    list.clone()
                };
                update.set(
                    "models_json",
                    SqlValue::Text(Value::Array(models).to_string()),
                );
                models_changed = true;
            }
            _ => update.set("models_json", SqlValue::Null),
        }
    }
    if object.contains_key("note") {
        let note = blank_to_none(optional_text(object, "note").as_deref());
        update.set("note", text_value(note));
    }
    if let Some(enabled) = object.get("enabled").and_then(Value::as_bool) {
        update.set("enabled", SqlValue::Integer(i64::from(enabled)));
    }

    if !update.is_empty() {
        state
            .db
            .with(|conn| update.apply(conn, "providers", provider_id))?;
    }
    let row = load_provider(&state, provider_id)?;
    if models_changed {
        clear_stale_model_pins(&state, &row)?;
    }
    Ok(Json(provider_json(&row)))
}

/// `DELETE /api/admin/providers/{provider_id}`——204，本地运行时 provider 与被引用
/// 的 provider 一律 409。
pub async fn delete_provider(
    State(state): State<AppState>,
    Path(provider_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = load_provider(&state, provider_id)?;
    if is_local_runtime_provider(&row.name, row.api_key.as_deref()) {
        return Err(conflict(
            "PROVIDER_LOCAL_PROTECTED",
            "local runtime providers cannot be deleted",
        ));
    }
    let refs = agents_using_provider(&state, &row.name)?;
    if !refs.is_empty() {
        return Err(conflict(
            "PROVIDER_REFERENCED",
            format!(
                "provider {:?} is referenced by {} agent(s)",
                row.name,
                refs.len()
            ),
        ));
    }
    state.db.with(|conn| {
        conn.execute("DELETE FROM providers WHERE id = ?1", [provider_id])
            .map_err(db_err)?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/admin/providers/{provider_id}/test`——真实 HTTP 探测需要在 Python
/// 运行时里执行（provider 协议适配、鉴权头、代理与 locale 全部在那边）。
pub async fn test_provider(
    State(state): State<AppState>,
    Path(provider_id): Path<i64>,
    _body: Option<Json<Value>>,
) -> Result<Json<Value>, ApiError> {
    let row = load_provider(&state, provider_id)?;
    Err(unavailable(format!(
        "provider {:?} (id {}) 的连通性探测需要 Python 运行时的 provider 协议适配与出网调用，本宿主未实现",
        row.name, row.id
    )))
}

/// `POST /api/admin/providers/fetch-models`——先按 Python 的顺序做本地校验，
/// 真正的 `GET /models` 发现需要出网，回 501。
pub async fn fetch_provider_models(Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let kind = required_text(object, "kind")?;
    if kind != "openai" {
        return Ok(Json(json!({
            "ok": false,
            "error": "fetch models is only supported for openai-compatible providers",
        })));
    }
    let api_key = optional_text(object, "api_key").unwrap_or_default();
    if api_key.trim().is_empty() {
        return Ok(Json(json!({ "ok": false, "error": "api_key is required" })));
    }
    Err(unavailable(
        "拉取远端模型列表需要向 provider 出网请求 `GET /models`，本宿主未实现模型发现",
    ))
}

/// `POST /api/admin/providers/test-draft`——同样的两段式：校验在本地，探测 501。
pub async fn test_provider_draft(Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let _name = required_text(object, "name")?;
    let _kind = required_text(object, "kind")?;
    let model_id = required_text(object, "model_id")?;
    let api_key = optional_text(object, "api_key").unwrap_or_default();
    if api_key.trim().is_empty() {
        return Ok(Json(json!({ "ok": false, "error": "api_key is required" })));
    }
    if model_id.trim().is_empty() {
        return Ok(Json(
            json!({ "ok": false, "error": "model_id is required" }),
        ));
    }
    Err(unavailable(
        "provider 草稿的连通性探测需要 Python 运行时的出网调用，本宿主未实现",
    ))
}

/// `POST /api/admin/providers/codex-oauth/start`——Codex 设备码登录绑定 OpenAI 的
/// device flow 与本地 token 库。
pub async fn codex_oauth_start() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "Codex 设备码登录需要 OpenAI device flow、后台轮询与本地 token 存储，本宿主未实现",
    ))
}

/// `GET /api/admin/providers/codex-oauth/pending/{session_id}`——Python 把会话状态
/// 写在 `settings` 键 `codex_oauth.pending.<state_id>`，这里读同一个键：两侧共享
/// 一个数据库时状态是同一份。
pub async fn codex_oauth_pending(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let key = format!("codex_oauth.pending.{session_id}");
    let raw = state.db.with(|conn| hc_db::settings::get(conn, &key))?;
    let Some(raw) = raw else {
        return Ok(Json(json!({ "status": "pending" })));
    };
    let payload = serde_json::from_str::<Value>(&raw)
        .map_err(|_| ApiError::code_zh("INTERNAL_ERROR", "corrupt oauth pending"))?;
    let owner = Value::from(state.owner.id);
    let flow_user = payload.get("user_id").cloned().unwrap_or(Value::Null);
    if !flow_user.is_null() && flow_user != owner {
        return Err(ApiError::code_zh("FORBIDDEN", "not your oauth session"));
    }
    Ok(Json(payload))
}

/// `GET /api/providers/presets`。目录来自 happyclaw-harness 打包的
/// `provider_template.json`，本仓库没有这份数据，编一份会误导表单。
pub async fn provider_presets() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "provider 预设目录是 happyclaw-harness 打包的 provider_template.json（Python 侧资源），\
         本宿主没有这份数据；请从 Python 宿主取，或直接填写 name/kind/base_url/models",
    ))
}

// ── storage backends ────────────────────────────────────────────────────────

const BACKEND_COLUMNS: &str = "id, name, kind, endpoint, access_key, secret_key, bucket, region, \
                               config_json, note, enabled, created_at, updated_at";

#[derive(Debug, Clone)]
struct BackendRow {
    id: i64,
    name: String,
    kind: String,
    endpoint: Option<String>,
    access_key: Option<String>,
    secret_key: Option<String>,
    bucket: Option<String>,
    region: Option<String>,
    config_json: Option<String>,
    note: Option<String>,
    enabled: bool,
    created_at: i64,
    updated_at: i64,
}

fn backend_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<BackendRow> {
    Ok(BackendRow {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        endpoint: row.get(3)?,
        access_key: row.get(4)?,
        secret_key: row.get(5)?,
        bucket: row.get(6)?,
        region: row.get(7)?,
        config_json: row.get(8)?,
        note: row.get(9)?,
        enabled: row.get::<_, Option<i64>>(10)?.unwrap_or(1) != 0,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn list_backend_rows(conn: &Connection) -> hc_core::Result<Vec<BackendRow>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {BACKEND_COLUMNS} FROM storage_backends ORDER BY name"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], backend_from)
        .map_err(db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

fn backend_by_id(conn: &Connection, backend_id: i64) -> hc_core::Result<Option<BackendRow>> {
    conn.query_row(
        &format!("SELECT {BACKEND_COLUMNS} FROM storage_backends WHERE id = ?1"),
        [backend_id],
        backend_from,
    )
    .optional()
    .map_err(db_err)
}

fn backend_by_name(conn: &Connection, name: &str) -> hc_core::Result<Option<BackendRow>> {
    conn.query_row(
        &format!("SELECT {BACKEND_COLUMNS} FROM storage_backends WHERE name = ?1"),
        [name],
        backend_from,
    )
    .optional()
    .map_err(db_err)
}

fn load_backend(state: &AppState, backend_id: i64) -> Result<BackendRow, ApiError> {
    state
        .db
        .with(|conn| backend_by_id(conn, backend_id))?
        .ok_or_else(|| not_found("storage backend not found"))
}

fn backend_config(row: &BackendRow) -> Map<String, Value> {
    extra_object(row.config_json.as_deref())
}

/// `storage_backends.py::_row_to_dict` 里的 `access_key` 掩码。
fn mask_access_key(raw: Option<&str>) -> Option<String> {
    let key = raw.unwrap_or("").trim();
    if key.is_empty() {
        return None;
    }
    let chars: Vec<char> = key.chars().collect();
    if chars.len() > 4 {
        let head: String = chars[..4].iter().collect();
        Some(format!("{head}********"))
    } else {
        Some("*".repeat(chars.len()))
    }
}

fn present(value: &Option<String>) -> bool {
    value
        .as_deref()
        .map(|text| !text.trim().is_empty())
        .unwrap_or(false)
}

/// `adapter.py::storage_spec_previewable` + `row_to_backend_spec` 的必需字段判断。
/// `false` 表示这行的配置还拼不出可浏览的后端（凭据缺失、或 sandbox 不可预览）。
fn backend_previewable(row: &BackendRow) -> bool {
    let cfg = backend_config(row);
    let explicit = cfg.get("previewable").and_then(Value::as_bool);
    let cfg_text = |key: &str| {
        cfg.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let bucket = row
        .bucket
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    match row.kind.trim().to_ascii_lowercase().as_str() {
        "cos" => {
            present(&row.access_key)
                && present(&row.secret_key)
                && bucket.is_some()
                && present(&row.region)
        }
        "oss" | "obs" => {
            present(&row.access_key)
                && present(&row.secret_key)
                && bucket.is_some()
                && present(&row.endpoint)
        }
        "tos" => {
            present(&row.access_key)
                && present(&row.secret_key)
                && bucket.is_some()
                && present(&row.region)
                && present(&row.endpoint)
        }
        "s3" | "custom" => present(&row.access_key) && present(&row.secret_key) && bucket.is_some(),
        "filesystem" => cfg_text("root_dir")
            .or_else(|| cfg_text("path"))
            .or_else(|| {
                row.bucket
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_string)
            })
            .is_some(),
        "shell" | "postgres" => true,
        "docker" => {
            let image = cfg_text("image").or_else(|| {
                row.bucket
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_string)
            });
            if image.is_none() {
                return false;
            }
            explicit.unwrap_or_else(|| {
                cfg_text("sandbox_scope")
                    .map(|scope| scope.eq_ignore_ascii_case("fixed"))
                    .unwrap_or(false)
            })
        }
        // OpenSandbox 是 agent 生命周期沙箱，默认不可浏览。
        "opensandbox" => explicit.unwrap_or(false),
        _ => false,
    }
}

/// `storage_backends.py::_row_to_dict`；用户组可见性在本宿主恒为 `all`
/// （没有 `resource_group_grants` 表，单机所有者即全部可见）。
fn backend_json(row: &BackendRow) -> Value {
    json!({
        "id": row.id,
        "name": row.name,
        "kind": row.kind,
        "endpoint": row.endpoint,
        "access_key": mask_access_key(row.access_key.as_deref()),
        "bucket": row.bucket,
        "region": row.region,
        "config_json": row.config_json,
        "note": row.note,
        "enabled": row.enabled,
        "previewable": backend_previewable(row),
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "visibility": "all",
        "group_ids": [],
    })
}

/// 按用户组共享需要 `resource_group_grants` 授权表（本宿主没有这条写入路径）。
fn reject_group_visibility(value: Option<&str>) -> Result<(), ApiError> {
    match value.map(str::trim) {
        Some("groups") => Err(unavailable(
            "按用户组共享存储后端需要 Python 侧的用户组授权表（resource_group_grants），\
             本宿主未实现；请改用 all",
        )),
        Some("all") | Some("") | None => Ok(()),
        Some(_) => Err(bad_args("unknown visibility")),
    }
}

/// `GET /api/admin/storage-backends`。
pub async fn list_storage_backends(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(list_backend_rows)?;
    Ok(Json(json!(rows
        .iter()
        .map(backend_json)
        .collect::<Vec<_>>())))
}

/// `POST /api/admin/storage-backends`——201；重名 409。
pub async fn create_storage_backend(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let object = body_object(&body)?;
    let name = required_text(object, "name")?;
    let kind = required_text(object, "kind")?;
    reject_group_visibility(object.get("visibility").and_then(Value::as_str))?;
    let taken = state
        .db
        .with(|conn| Ok(backend_by_name(conn, &name)?.is_some()))?;
    if taken {
        return Err(conflict(
            "STORAGE_BACKEND_NAME_TAKEN",
            format!("name {name:?} already exists"),
        ));
    }
    let endpoint = optional_text(object, "endpoint");
    let access_key = optional_text(object, "access_key");
    let secret_key = optional_text(object, "secret_key");
    let bucket = optional_text(object, "bucket");
    let region = optional_text(object, "region");
    let config_json = optional_text(object, "config_json");
    let note = optional_text(object, "note");
    let timestamp = hc_core::now_secs();
    let backend_id = state.db.with(|conn| {
        conn.execute(
            "INSERT INTO storage_backends(name, kind, endpoint, access_key, secret_key, bucket,
                                          region, config_json, note, enabled, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?10)",
            rusqlite::params![
                &name,
                &kind,
                &endpoint,
                &access_key,
                &secret_key,
                &bucket,
                &region,
                &config_json,
                &note,
                timestamp
            ],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    })?;
    let row = load_backend(&state, backend_id)?;
    Ok((StatusCode::CREATED, Json(backend_json(&row))))
}

/// `PATCH /api/admin/storage-backends/{backend_id}`。
pub async fn patch_storage_backend(
    State(state): State<AppState>,
    Path(backend_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let current = load_backend(&state, backend_id)?;
    reject_group_visibility(object.get("visibility").and_then(Value::as_str))?;

    let mut update = SqlUpdate::new();
    if let Some(raw_name) = optional_text(object, "name") {
        let candidate = raw_name.trim().to_string();
        if !candidate.is_empty() && candidate != current.name {
            let taken = state.db.with(|conn| backend_by_name(conn, &candidate))?;
            if taken.map(|row| row.id != backend_id).unwrap_or(false) {
                return Err(conflict(
                    "STORAGE_BACKEND_NAME_TAKEN",
                    format!("name {candidate:?} already exists"),
                ));
            }
            update.set("name", SqlValue::Text(candidate));
        }
    }
    for column in [
        "kind",
        "endpoint",
        "access_key",
        "secret_key",
        "bucket",
        "region",
        "config_json",
        "note",
    ] {
        if object.contains_key(column) {
            update.set(column, text_value(optional_text(object, column)));
        }
    }
    if let Some(enabled) = object.get("enabled").and_then(Value::as_bool) {
        update.set("enabled", SqlValue::Integer(i64::from(enabled)));
    }
    if !update.is_empty() {
        state
            .db
            .with(|conn| update.apply(conn, "storage_backends", backend_id))?;
    }
    let row = load_backend(&state, backend_id)?;
    Ok(Json(backend_json(&row)))
}

/// `resolver.py::collect_named_storage_backend_refs`。
fn collect_named_refs(spec: &Value, out: &mut HashSet<String>) {
    match spec {
        Value::String(text) => {
            if let Some(name) = text.strip_prefix("named:") {
                out.insert(name.to_string());
            }
        }
        Value::Object(map) => match map.get("type").and_then(Value::as_str) {
            Some("named") => {
                if let Some(name) = map.get("name").and_then(Value::as_str) {
                    if !name.trim().is_empty() {
                        out.insert(name.trim().to_string());
                    }
                }
            }
            Some("composite") => {
                if let Some(default) = map.get("default") {
                    collect_named_refs(default, out);
                }
                if let Some(routes) = map.get("routes").and_then(Value::as_object) {
                    for sub in routes.values() {
                        collect_named_refs(sub, out);
                    }
                }
            }
            _ => {}
        },
        _ => {}
    }
}

fn agents_using_backend(state: &AppState, name: &str) -> Result<Vec<Value>, ApiError> {
    let agents = state.db.with(hc_db::agents::list)?;
    let mut refs = Vec::new();
    for agent in agents {
        let mut named = HashSet::new();
        if let Some(raw) = agent.config_json.as_deref() {
            if let Ok(cfg) = serde_json::from_str::<Value>(raw) {
                if let Some(backend) = cfg.get("backend") {
                    collect_named_refs(backend, &mut named);
                }
            }
        }
        if named.contains(name) {
            refs.push(json!({ "agent_id": agent.agent_id, "name": agent.name }));
        }
    }
    Ok(refs)
}

/// `DELETE /api/admin/storage-backends/{backend_id}`——204；被专家引用时 409。
pub async fn delete_storage_backend(
    State(state): State<AppState>,
    Path(backend_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let row = load_backend(&state, backend_id)?;
    let refs = agents_using_backend(&state, &row.name)?;
    if !refs.is_empty() {
        return Err(conflict(
            "STORAGE_BACKEND_REFERENCED",
            format!(
                "storage backend {:?} is referenced by {} agent(s)",
                row.name,
                refs.len()
            ),
        ));
    }
    state.db.with(|conn| {
        conn.execute("DELETE FROM storage_backends WHERE id = ?1", [backend_id])
            .map_err(db_err)?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/admin/storage-backends/{backend_id}/tree`——需要真实挂载（COS/S3/
/// Docker/OpenSandbox 客户端），本宿主没有这些后端实现。
pub async fn storage_backend_tree(
    State(state): State<AppState>,
    Path(backend_id): Path<i64>,
    Query(_query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = load_backend(&state, backend_id)?;
    Err(unavailable(format!(
        "列出 storage backend {:?}（kind={}）的目录需要在 Python 运行时里挂载后端，本宿主未实现",
        row.name, row.kind
    )))
}

/// `DELETE /api/admin/storage-backends/{backend_id}/browse`——Python 释放的是挂载
/// 缓存（Docker 容器 + 临时目录）。本宿主从不创建挂载缓存，因此除行不存在外，
/// 这个清理是真正的空操作，直接回 204。
pub async fn close_storage_browse(
    State(state): State<AppState>,
    Path(backend_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let _row = load_backend(&state, backend_id)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/admin/storage-backends/probe`——挂载连通性探测，501。
pub async fn probe_storage_backend(Json(body): Json<Value>) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let kind = required_text(object, "kind")?;
    Err(unavailable(format!(
        "storage backend 连通性探测（kind={kind}）需要各云厂商 SDK、Docker 或 OpenSandbox 客户端，本宿主未实现"
    )))
}

/// `POST /api/admin/storage-backends/{backend_id}/test`——同上，用于已保存的行。
pub async fn test_storage_backend(
    State(state): State<AppState>,
    Path(backend_id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let row = load_backend(&state, backend_id)?;
    Err(unavailable(format!(
        "storage backend {:?}（kind={}）的连通性探测需要云厂商 SDK 或容器运行时，本宿主未实现",
        row.name, row.kind
    )))
}

// ── 宿主文件系统 ────────────────────────────────────────────────────────────

fn posix_text(path: &FsPath) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Windows 的 `canonicalize` 会带 `\\?\` 前缀，去掉后与 Python 的 `realpath` 同形。
fn strip_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

fn expand_home(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with(r"~\") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default();
        let rest = trimmed
            .trim_start_matches('~')
            .trim_start_matches(['/', '\\']);
        return if rest.is_empty() {
            home
        } else {
            format!("{}{}{}", home, std::path::MAIN_SEPARATOR, rest)
        };
    }
    trimmed.to_string()
}

/// `host_dirs.py::normalize_host_path`：存在的路径走 `realpath`，不存在的按词法
/// 归一（`.` / `..` 单独处理，避免拿 `..` 绕过拒绝前缀）。
fn normalize_host_path(raw: &str) -> Option<PathBuf> {
    if raw.contains('\0') {
        return None;
    }
    let expanded = expand_home(raw);
    let candidate = if expanded.is_empty() {
        if cfg!(windows) {
            PathBuf::from(r"\")
        } else {
            PathBuf::from("/")
        }
    } else {
        PathBuf::from(&expanded)
    };
    if let Ok(canonical) = std::fs::canonicalize(&candidate) {
        return Some(strip_verbatim(canonical));
    }
    let mut out = PathBuf::new();
    for component in candidate.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}

/// `host_dirs.py::host_path_text`：API/UI 里一律 POSIX 分隔符。
fn host_path_text(path: &FsPath) -> String {
    normalize_host_path(&path.to_string_lossy())
        .map(|resolved| posix_text(&resolved))
        .unwrap_or_else(|| posix_text(path))
}

fn compare_text(path: &FsPath) -> String {
    let text = path
        .to_string_lossy()
        .replace('/', &std::path::MAIN_SEPARATOR.to_string());
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

/// `host_dirs.py::_path_within_base`。
fn is_within_base(target: &FsPath, base: &FsPath) -> bool {
    let target = compare_text(target);
    let base = compare_text(base);
    if target == base {
        return true;
    }
    let separator = std::path::MAIN_SEPARATOR;
    if base.ends_with(separator) {
        target.starts_with(&base)
    } else {
        target.starts_with(&format!("{base}{separator}"))
    }
}

fn user_home() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .and_then(|raw| normalize_host_path(&raw))
}

/// `host_dirs.py::_is_denied_host_path`：POSIX 的系统目录不可浏览；进程 home 与
/// 本安装的根目录例外（root 的 home 就是 `/root`）。
fn is_denied_host_path(state: &AppState, resolved: &FsPath) -> bool {
    if !cfg!(unix) {
        return false;
    }
    if is_within_base(resolved, state.config.layout.root()) {
        return false;
    }
    if let Some(home) = user_home() {
        if is_within_base(resolved, &home) {
            return false;
        }
    }
    let mut text = posix_text(resolved);
    // macOS 把 /etc 解析成 /private/etc；换回逻辑路径再比对拒绝前缀。
    if text == "/private" || text.starts_with("/private/") {
        text = text["/private".len()..].to_string();
        if text.is_empty() {
            text = "/".to_string();
        }
    }
    DENIED_POSIX_PREFIXES
        .iter()
        .any(|denied| text == *denied || text.starts_with(&format!("{denied}/")))
}

/// `host_dirs.py::assert_safe_host_path`（`restrict_to_root` 恒为 None：本宿主没有
/// 用户策略表）。
fn safe_host_path(state: &AppState, raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("invalid path".to_string());
    }
    let resolved = normalize_host_path(raw).ok_or_else(|| "invalid path".to_string())?;
    if !resolved.is_absolute() {
        return Err("path must be absolute".to_string());
    }
    if is_denied_host_path(state, &resolved) {
        return Err("path not allowed".to_string());
    }
    Ok(resolved)
}

fn workspace_error(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("WORKSPACE_OP_UNSUPPORTED", message)
}

/// `filesystem.py::filesystem_roots`。
pub async fn filesystem_roots(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "roots": browse_roots(&state) }))
}

fn browse_roots(state: &AppState) -> Vec<String> {
    if cfg!(windows) {
        let mut roots = Vec::new();
        for letter in b'A'..=b'Z' {
            let probe = format!("{}:\\", letter as char);
            if FsPath::new(&probe).is_dir() {
                roots.push(format!("{}:/", letter as char));
            }
        }
        if !roots.is_empty() {
            return roots;
        }
    } else {
        return vec!["/".to_string()];
    }
    vec![host_path_text(state.config.layout.root())]
}

/// `filesystem.py::list_host_dirs`。
pub async fn filesystem_dirs(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let raw = query
        .get("path")
        .cloned()
        .unwrap_or_else(|| "/".to_string());
    let root = safe_host_path(&state, &raw).map_err(workspace_error)?;
    if !root.is_dir() {
        return Err(workspace_error(format!("not a directory: {raw}")));
    }
    let mut children: Vec<PathBuf> = match std::fs::read_dir(&root) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .collect(),
        Err(err) => {
            return Err(workspace_error(format!("permission denied: {raw} ({err})")));
        }
    };
    children.sort_by_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    let mut entries = Vec::new();
    for child in children {
        if entries.len() >= MAX_LIST_ENTRIES {
            break;
        }
        let Ok(resolved) = std::fs::canonicalize(&child) else {
            continue;
        };
        let resolved = strip_verbatim(resolved);
        if !resolved.is_dir() || is_denied_host_path(&state, &resolved) {
            continue;
        }
        entries.push(json!({
            "path": host_path_text(&resolved),
            "name": child
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default(),
        }));
    }
    Ok(Json(json!({
        "path": host_path_text(&root),
        "entries": entries,
    })))
}

fn probe_code(message: &str) -> &'static str {
    if message.contains("path outside home") {
        "outside_home"
    } else if message.contains("path outside allowed workspace root") {
        "outside_root"
    } else if message.contains("path not allowed") {
        "not_allowed"
    } else {
        "not_directory"
    }
}

/// `POST /api/filesystem/probe`——真实写一个探针文件再删掉。
pub async fn filesystem_probe(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body.as_object();
    let raw = object
        .and_then(|map| map.get("path"))
        .and_then(Value::as_str)
        .unwrap_or("/")
        .to_string();
    let root = match safe_host_path(&state, &raw) {
        Ok(path) => path,
        Err(message) => {
            return Ok(Json(json!({
                "ok": false,
                "code": probe_code(&message),
                "detail": message,
            })));
        }
    };
    if !root.is_dir() {
        return Ok(Json(json!({ "ok": false, "code": "not_directory" })));
    }
    if !cfg!(windows) && posix_text(&root) == "/" {
        return Ok(Json(json!({ "ok": true, "path": "/" })));
    }
    let probe_file = root.join(format!(
        ".happyclaw-root-probe-{}",
        hc_core::ids::new_ulid()
    ));
    match std::fs::write(&probe_file, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe_file);
            Ok(Json(json!({ "ok": true, "path": host_path_text(&root) })))
        }
        Err(err) => {
            let code = if err.kind() == std::io::ErrorKind::PermissionDenied {
                "permission_denied"
            } else {
                "write_failed"
            };
            Ok(Json(json!({
                "ok": false,
                "code": code,
                "detail": err.to_string(),
            })))
        }
    }
}

/// `host_dirs.py::_validate_dir_basename`。
fn validate_dir_basename(name: &str) -> Result<String, String> {
    let cleaned = name.trim();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err("invalid name".to_string());
    }
    if cleaned.contains('/') || cleaned.contains('\\') || cleaned.contains('\0') {
        return Err("invalid name".to_string());
    }
    Ok(cleaned.to_string())
}

fn unique_child_name(parent: &FsPath, base_name: &str) -> String {
    let mut candidate = base_name.to_string();
    let mut index = 2;
    while parent.join(&candidate).exists() {
        candidate = format!("{base_name} ({index})");
        index += 1;
    }
    candidate
}

/// `POST /api/filesystem/mkdir`。
pub async fn filesystem_mkdir(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let raw = required_text(object, "path")?;
    let base_name = optional_text(object, "base_name").unwrap_or_else(|| "New Folder".to_string());
    let parent = safe_host_path(&state, &raw).map_err(workspace_error)?;
    if !parent.is_dir() {
        return Err(workspace_error(format!("not a directory: {raw}")));
    }
    let base = validate_dir_basename(&base_name).map_err(workspace_error)?;
    let name = unique_child_name(&parent, &base);
    let target = parent.join(&name);
    safe_host_path(&state, &target.to_string_lossy()).map_err(workspace_error)?;
    std::fs::create_dir(&target).map_err(|err| workspace_error(format!("mkdir failed: {err}")))?;
    Ok(Json(json!({
        "path": host_path_text(&target),
        "name": name,
    })))
}

/// `POST /api/filesystem/rename`。
pub async fn filesystem_rename(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let raw = required_text(object, "path")?;
    let new_name = required_text(object, "new_name")?;
    let source = safe_host_path(&state, &raw).map_err(workspace_error)?;
    if !source.is_dir() {
        return Err(workspace_error(format!("not a directory: {raw}")));
    }
    let name = validate_dir_basename(&new_name).map_err(workspace_error)?;
    let target = match source.parent() {
        Some(parent) => parent.join(&name),
        None => return Err(workspace_error("invalid path")),
    };
    safe_host_path(&state, &target.to_string_lossy()).map_err(workspace_error)?;
    if target.exists() {
        return Err(workspace_error("already exists"));
    }
    std::fs::rename(&source, &target)
        .map_err(|err| workspace_error(format!("rename failed: {err}")))?;
    Ok(Json(json!({
        "path": host_path_text(&target),
        "name": name,
    })))
}

/// `POST /api/filesystem/ensure-bwrap`——安装系统包需要 Linux + root/sudo。
pub async fn ensure_bwrap() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "bubblewrap 安装需要在 Linux 上调用包管理器（apt/dnf/pacman…），本宿主不做系统级安装",
    ))
}

/// `POST /api/filesystem/ensure-docker`——同上，安装 Docker 属于系统级变更。
pub async fn ensure_docker() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "Docker 安装需要在宿主机上调用包管理器或 Docker Desktop 安装器，本宿主不做系统级安装；\
         可用 GET /api/filesystem/docker-status 查看本机现状",
    ))
}

fn platform_key() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        _ => "linux",
    }
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_string())
            .split(';')
            .map(|ext| ext.trim().to_string())
            .filter(|ext| !ext.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    for dir in std::env::split_paths(&path) {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        for ext in &extensions {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// `docker_env.py::_daemon_ok`：`docker info` 8 秒内返回 0 才算 daemon 可用。
fn docker_daemon_ok(cli: &FsPath) -> bool {
    let mut child = match Command::new(cli)
        .arg("info")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                let _ = child.kill();
                return false;
            }
        }
    }
}

fn docker_docs_url(platform: &str) -> &'static str {
    match platform {
        "darwin" => "https://docs.docker.com/desktop/setup/install/mac-install/",
        "win32" => "https://docs.docker.com/desktop/setup/install/windows-install/",
        _ => "https://docs.docker.com/engine/install/",
    }
}

/// `docker_env.py::install_script` 的同一批提示（按平台 + 状态）。
fn docker_install_script(platform: &str, status: &str) -> String {
    if matches!(status, "ready" | "installed") {
        return "# Docker is already usable.\ndocker info\n".to_string();
    }
    if status == "daemon_down" {
        return match platform {
            "darwin" => "# docker CLI is present but the daemon is down.\n\
                         # Start Docker Desktop or OrbStack, then verify:\n\
                         open -a Docker 2>/dev/null || open -a OrbStack 2>/dev/null || true\n\
                         docker info\n"
                .to_string(),
            "win32" => "# docker CLI is present but the daemon is down.\n\
                        # Start Docker Desktop from the Start menu, wait until it is idle, then:\n\
                        docker info\n"
                .to_string(),
            _ => "# docker CLI is present but the daemon is down.\n\
                  sudo systemctl start docker\n\
                  sudo systemctl enable docker\n\
                  docker info\n"
                .to_string(),
        };
    }
    match platform {
        "darwin" => "# macOS — install Docker Desktop\n\
                     brew install --cask docker\n\
                     open -a Docker\n\
                     docker info\n"
            .to_string(),
        "win32" => "# Windows — install Docker Desktop\n\
                    # 1. Download: https://docs.docker.com/desktop/setup/install/windows-install/\n\
                    # 2. Run the installer, enable WSL2 if prompted, reboot if asked.\n\
                    # 3. Start Docker Desktop, then in PowerShell:\n\
                    docker info\n"
            .to_string(),
        _ => "# Install Docker Engine (Linux)\n\
              curl -fsSL https://get.docker.com | sudo sh\n\
              sudo usermod -aG docker \"$USER\"\n\
              docker info\n"
            .to_string(),
    }
}

fn docker_agent_prompt(platform: &str, status: &str) -> String {
    let host = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    if matches!(status, "ready" | "installed") {
        return format!(
            "本机 Docker 已可用（系统：{host}）。请运行 `docker info` 确认，无需再安装。"
        );
    }
    if status == "daemon_down" {
        return match platform {
            "darwin" => format!(
                "本机已有 docker 命令，但 daemon 未响应（系统：{host}）。\
                 请启动 Docker Desktop 或 OrbStack，直到 `docker info` 成功。"
            ),
            "win32" => format!(
                "本机已有 docker 命令，但 daemon 未响应（系统：{host}）。\
                 请启动 Docker Desktop，等待就绪后运行 `docker info`。"
            ),
            _ => format!(
                "本机已有 docker 命令，但 daemon 未响应（系统：{host}）。\
                 请执行 `sudo systemctl start docker`，确认用户在 `docker` 组后运行 `docker info`。"
            ),
        };
    }
    match platform {
        "darwin" => format!(
            "请帮我在 macOS 上安装 Docker Desktop（`brew install --cask docker`），\
             并引导我打开 Docker.app，直到 `docker info` 成功。当前系统：{host}。"
        ),
        "win32" => format!(
            "请指导我在 Windows 上安装 Docker Desktop（含 WSL2 如需要），\
             并确认安装后 `docker info` 可用。当前系统：{host}。"
        ),
        _ => format!(
            "请在本机帮我安装并启用 Docker Engine，使 `docker info` 可用。\
             优先用官方脚本 `curl -fsSL https://get.docker.com | sudo sh`，\
             并把当前用户加入 `docker` 组；完成后验证 `docker info`。当前系统：{host}。"
        ),
    }
}

/// `docker_env.py::docker_status(attempt_install=False)`。`can_auto_install` 恒为
/// `false`：本宿主不执行系统级安装（`POST /filesystem/ensure-docker` 回 501）。
fn docker_payload(platform: &str, cli: bool, daemon: bool) -> Value {
    let (status, reason, detail) = if cli && daemon {
        ("ready", "already_present", String::new())
    } else if cli {
        (
            "daemon_down",
            "daemon_unreachable",
            "docker CLI found but daemon not responding (start Docker Desktop / dockerd)"
                .to_string(),
        )
    } else {
        (
            "missing",
            "not_installed",
            "docker CLI not found on PATH".to_string(),
        )
    };
    json!({
        "platform": platform,
        "cli": cli,
        "daemon": daemon,
        "docs_url": docker_docs_url(platform),
        "install_script": docker_install_script(platform, status),
        "agent_prompt": docker_agent_prompt(platform, status),
        "can_auto_install": false,
        "status": status,
        "reason": reason,
        "detail": detail,
    })
}

fn detect_docker() -> Value {
    let platform = platform_key();
    let cli = find_executable("docker");
    let daemon = cli.as_deref().map(docker_daemon_ok).unwrap_or(false);
    docker_payload(platform, cli.is_some(), daemon)
}

/// `GET /api/filesystem/docker-status`——只探测，不安装。
pub async fn docker_status() -> Json<Value> {
    Json(detect_docker())
}

// ── admin 审计日志 ──────────────────────────────────────────────────────────

/// `admin.py::audit_log`：`ts DESC`，`limit` 1..=500。
pub async fn audit_log(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let limit = match query.get("limit") {
        Some(raw) => raw
            .trim()
            .parse::<i64>()
            .map_err(|_| bad_args("limit must be an integer"))?,
        None => AUDIT_LOG_DEFAULT_LIMIT,
    };
    if !(1..=AUDIT_LOG_MAX_LIMIT).contains(&limit) {
        return Err(bad_args(format!(
            "limit must be between 1 and {AUDIT_LOG_MAX_LIMIT}"
        )));
    }
    let since = match query.get("since") {
        Some(raw) => Some(
            raw.trim()
                .parse::<i64>()
                .map_err(|_| bad_args("since must be an integer"))?,
        ),
        None => None,
    };
    let actor = query
        .get("actor")
        .cloned()
        .filter(|value| !value.is_empty());
    let action = query
        .get("action")
        .cloned()
        .filter(|value| !value.is_empty());

    let rows = state.db.with(|conn| {
        let mut conditions: Vec<String> = Vec::new();
        let mut params: Vec<SqlValue> = Vec::new();
        if let Some(since) = since {
            params.push(SqlValue::Integer(since));
            conditions.push(format!("ts >= ?{}", params.len()));
        }
        if let Some(actor) = &actor {
            params.push(SqlValue::Text(actor.clone()));
            conditions.push(format!("actor = ?{}", params.len()));
        }
        if let Some(action) = &action {
            params.push(SqlValue::Text(action.clone()));
            conditions.push(format!("action = ?{}", params.len()));
        }
        let mut sql = "SELECT id, ts, actor, action, target, payload FROM audit_log".to_string();
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        params.push(SqlValue::Integer(limit));
        sql.push_str(&format!(" ORDER BY ts DESC LIMIT ?{}", params.len()));
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params.iter()), |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "ts": row.get::<_, i64>(1)?,
                    "actor": row.get::<_, Option<String>>(2)?,
                    "action": row.get::<_, String>(3)?,
                    "target": row.get::<_, Option<String>>(4)?,
                    "payload": row.get::<_, Option<String>>(5)?,
                }))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows)
    })?;
    Ok(Json(Value::Array(rows)))
}

// ── 技能包单文件读取 ────────────────────────────────────────────────────────

fn packages_root(state: &AppState) -> PathBuf {
    state.config.layout.root().join("skill-packages")
}

fn package_skills_dir(state: &AppState, package_id: &str) -> PathBuf {
    packages_root(state).join(package_id).join("skills")
}

fn package_not_found(package_id: &str) -> ApiError {
    missing(
        "SKILL_PACKAGE_NOT_FOUND",
        format!("skill package {package_id} not found"),
    )
}

struct PackageVisibility {
    created_by: String,
    shared: bool,
}

fn load_package_visibility(
    state: &AppState,
    package_id: &str,
) -> Result<PackageVisibility, ApiError> {
    let row = state
        .db
        .with(|conn| {
            conn.query_row(
                "SELECT created_by, shared FROM skill_packages WHERE skill_package_id = ?1",
                [package_id],
                |row| {
                    Ok(PackageVisibility {
                        created_by: row.get(0)?,
                        shared: row.get::<_, Option<i64>>(1)?.unwrap_or(0) != 0,
                    })
                },
            )
            .optional()
            .map_err(db_err)
        })?
        .ok_or_else(|| package_not_found(package_id))?;
    if row.created_by == state.owner.id.to_string() || row.shared {
        return Ok(row);
    }
    Err(package_not_found(package_id))
}

/// `skill_packages.py::validate_skill_slug`。
fn clean_slug(raw: &str) -> Result<String, ApiError> {
    let slug = raw.trim();
    if slug.is_empty()
        || slug.starts_with('.')
        || slug.contains('/')
        || slug.contains('\\')
        || slug.contains('\0')
    {
        return Err(bad_args("invalid skill name"));
    }
    Ok(slug.to_string())
}

/// `skill_package_store.py::resolve_skill_entry` 的安全子集：拒绝越界与绝对路径。
fn resolve_skill_entry(
    skill_dir: &FsPath,
    slug: &str,
    relative_path: &str,
) -> Result<PathBuf, ApiError> {
    let mut text = relative_path.trim().replace('\\', "/");
    while text.starts_with('/') {
        text.remove(0);
    }
    let prefix = format!("skills/{slug}/");
    if text.starts_with(&prefix) {
        text = text[prefix.len()..].to_string();
    } else if text == format!("skills/{slug}") {
        text.clear();
    }
    if text.is_empty() || text == "." || text == "./" {
        return Ok(skill_dir.to_path_buf());
    }
    let unsafe_path = text.starts_with('/')
        || text.split('/').any(|part| part == ".." || part == ".")
        || text
            .split('/')
            .next()
            .map(|part| part.ends_with(':'))
            .unwrap_or(false);
    if unsafe_path {
        return Err(bad_args(format!("unsafe path: {relative_path:?}")));
    }
    let joined = skill_dir.join(text);
    let resolved = std::fs::canonicalize(&joined)
        .map_err(|err| not_found(format!("cannot read {relative_path:?} ({err})")))?;
    let base = std::fs::canonicalize(skill_dir)
        .map_err(|err| not_found(format!("cannot read {relative_path:?} ({err})")))?;
    if !is_within_base(&resolved, &base) {
        return Err(bad_args(format!("unsafe path: {relative_path:?}")));
    }
    Ok(strip_verbatim(resolved))
}

/// `GET /api/skill-packages/{package_id}/skills/{slug}/file?path=`。
pub async fn package_skill_file(
    State(state): State<AppState>,
    Path((package_id, slug)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let raw_path = query
        .get("path")
        .cloned()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| bad_args("path is required"))?;
    let _package = load_package_visibility(&state, &package_id)?;
    let slug = clean_slug(&slug)?;
    let skill_dir = package_skills_dir(&state, &package_id).join(&slug);
    if !skill_dir.is_dir() {
        return Err(not_found(format!("skill {slug:?} not found")));
    }
    let target = resolve_skill_entry(&skill_dir, &slug, &raw_path)?;
    if !target.is_file() {
        return Err(not_found(format!("cannot read {raw_path:?}")));
    }
    let bytes = std::fs::read(&target)
        .map_err(|err| not_found(format!("cannot read {raw_path:?} ({err})")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| bad_args(format!("file is not UTF-8 text: {raw_path:?}")))?;
    // Python 的 `read_text` 走通用换行：`\r\n` / `\r` 都折成 `\n`。
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    Ok(Json(json!({ "path": raw_path, "content": text })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        AppState::for_tests()
    }

    async fn create_test_provider(state: &AppState, name: &str) -> i64 {
        let body = json!({
            "name": name,
            "kind": "openai",
            "base_url": "https://api.example.test/v1",
            "api_key": "sk-secret-1234",
            "extra_json": r#"{"headers":{"X-Tenant":"a"}}"#,
            "models": [{"id": "m1", "enabled": true}],
            "purpose": "chat",
            "stream_usage": true,
            "note": "n",
        });
        let (status, Json(created)) = create_provider(State(state.clone()), Json(body))
            .await
            .expect("create provider");
        assert_eq!(status, StatusCode::CREATED);
        created["id"].as_i64().expect("provider id")
    }

    // ── providers ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn provider_create_masks_the_key_and_keeps_json_columns() {
        let state = state();
        let id = create_test_provider(&state, "relay").await;
        let row = load_provider(&state, id).expect("row");
        assert_eq!(row.api_key.as_deref(), Some("sk-secret-1234"));
        let payload = provider_json(&row);
        assert_eq!(payload["api_key"], "****1234");
        assert_eq!(payload["api_key_set"], true);
        assert_eq!(payload["purpose"], "chat");
        assert_eq!(payload["stream_usage"], true);
        assert_eq!(payload["models"][0]["id"], "m1");
        assert_eq!(payload["note"], "n");
        assert_eq!(payload["enabled"], true);
        assert_eq!(payload["model"], Value::Null);
    }

    #[tokio::test]
    async fn provider_create_rejects_duplicate_names_and_missing_fields() {
        let state = state();
        create_test_provider(&state, "relay").await;
        let duplicate = create_provider(
            State(state.clone()),
            Json(json!({ "name": "relay", "kind": "openai" })),
        )
        .await
        .expect_err("duplicate");
        assert_eq!(duplicate.status, StatusCode::CONFLICT);
        assert_eq!(duplicate.code, "PROVIDER_NAME_TAKEN");

        let missing = create_provider(State(state.clone()), Json(json!({ "kind": "openai" })))
            .await
            .expect_err("missing name");
        assert_eq!(missing.status, StatusCode::BAD_REQUEST);
        assert_eq!(missing.code, "SLASH_BAD_ARGS");

        let bad_purpose = create_provider(
            State(state.clone()),
            Json(json!({ "name": "x", "kind": "openai", "purpose": "speech" })),
        )
        .await
        .expect_err("bad purpose");
        assert_eq!(bad_purpose.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn provider_create_stamps_embedding_models() {
        let state = state();
        let (_, Json(created)) = create_provider(
            State(state.clone()),
            Json(json!({
                "name": "onnx-embed",
                "kind": "openai",
                "purpose": "embedding",
                "models": [{"id": "bge-m3"}],
            })),
        )
        .await
        .expect("create");
        assert_eq!(created["models"][0]["embedding"], true);
        assert_eq!(created["models"][0]["task"], "embedding");
        assert_eq!(created["purpose"], "embedding");
        // ONNX 是本地运行时 provider（精确名字或 `onnx` 占位 api_key），删除必须被拒绝。
        let (_, Json(local)) = create_provider(
            State(state.clone()),
            Json(json!({ "name": "onnx", "kind": "openai", "purpose": "embedding" })),
        )
        .await
        .expect("create local");
        let err = delete_provider(State(state.clone()), Path(local["id"].as_i64().unwrap()))
            .await
            .expect_err("protected");
        assert_eq!(err.code, "PROVIDER_LOCAL_PROTECTED");
        assert_eq!(err.status, StatusCode::CONFLICT);
        // 普通 provider 可以删掉（"onnx-embed" 只是名字里带了 onnx）。
        let status = delete_provider(State(state.clone()), Path(created["id"].as_i64().unwrap()))
            .await
            .expect("delete plain");
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn provider_patch_ignores_masked_key_and_clears_models() {
        let state = state();
        let id = create_test_provider(&state, "relay").await;
        let Json(patched) = patch_provider(
            State(state.clone()),
            Path(id),
            Json(json!({
                "api_key": "****1234",
                "note": "hello",
                "model": "m1",
                "enabled": false,
            })),
        )
        .await
        .expect("patch");
        assert_eq!(patched["note"], "hello");
        // 掩码回传不得覆盖真实密钥。
        assert_eq!(patched["api_key"], "****1234");
        assert_eq!(patched["model"], "m1");
        assert_eq!(patched["enabled"], false);
        let row = load_provider(&state, id).expect("row");
        assert_eq!(row.api_key.as_deref(), Some("sk-secret-1234"));
        assert_eq!(row.extra()["headers"]["X-Tenant"], "a");

        // 清空 models 必须同时清掉指向旧模型的 active_model。
        state
            .db
            .with(|conn| hc_db::settings::put(conn, "active_model", "relay/m1"))
            .expect("seed active model");
        let Json(cleared) = patch_provider(
            State(state.clone()),
            Path(id),
            Json(json!({ "models": [] })),
        )
        .await
        .expect("clear models");
        assert_eq!(cleared["models"], json!([]));
        let active = state
            .db
            .with(|conn| hc_db::settings::get(conn, "active_model"))
            .expect("read");
        assert!(active.is_none());

        let missing = patch_provider(State(state.clone()), Path(9_999), Json(json!({})))
            .await
            .expect_err("missing");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn provider_delete_refuses_referenced_rows() {
        let state = state();
        let id = create_test_provider(&state, "relay").await;
        state
            .db
            .with(|conn| {
                hc_db::agents::insert(
                    conn,
                    "01JD3ZK8Q9V6M2WQ4S7T1B5XHC",
                    "A",
                    None,
                    Some("relay/m1"),
                )
            })
            .expect("agent");
        let err = delete_provider(State(state.clone()), Path(id))
            .await
            .expect_err("referenced");
        assert_eq!(err.code, "PROVIDER_REFERENCED");
        assert_eq!(err.status, StatusCode::CONFLICT);

        state
            .db
            .with(|conn| {
                conn.execute("UPDATE agents SET default_model = NULL", [])
                    .map_err(db_err)?;
                Ok(())
            })
            .expect("unpin");
        let status = delete_provider(State(state.clone()), Path(id))
            .await
            .expect("delete");
        assert_eq!(status, StatusCode::NO_CONTENT);
        let missing = delete_provider(State(state.clone()), Path(id))
            .await
            .expect_err("gone");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn provider_runtime_routes_answer_501_and_local_validation_answers_200() {
        let state = state();
        let id = create_test_provider(&state, "relay").await;
        let test_err = test_provider(State(state.clone()), Path(id), None)
            .await
            .expect_err("probe");
        assert_eq!(test_err.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(test_err.code, "HOST_NOT_IMPLEMENTED");
        let missing = test_provider(State(state.clone()), Path(9_999), None)
            .await
            .expect_err("missing");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);

        let non_openai = fetch_provider_models(Json(json!({ "kind": "anthropic" })))
            .await
            .expect("local check")
            .0;
        assert_eq!(non_openai["ok"], false);
        assert_eq!(
            non_openai["error"],
            "fetch models is only supported for openai-compatible providers"
        );
        let no_key = fetch_provider_models(Json(json!({ "kind": "openai" })))
            .await
            .expect("local check")
            .0;
        assert_eq!(no_key["error"], "api_key is required");
        let fetch_err = fetch_provider_models(Json(json!({ "kind": "openai", "api_key": "sk-x" })))
            .await
            .expect_err("network");
        assert_eq!(fetch_err.status, StatusCode::NOT_IMPLEMENTED);

        let draft_key = test_provider_draft(Json(json!({
            "name": "draft", "kind": "openai", "model_id": "m1"
        })))
        .await
        .expect("local check")
        .0;
        assert_eq!(draft_key["error"], "api_key is required");
        let draft_model = test_provider_draft(Json(json!({
            "name": "draft", "kind": "openai", "model_id": " ", "api_key": "sk-x"
        })))
        .await
        .expect("local check")
        .0;
        assert_eq!(draft_model["error"], "model_id is required");
        let draft_err = test_provider_draft(Json(json!({
            "name": "draft", "kind": "openai", "model_id": "m1", "api_key": "sk-x"
        })))
        .await
        .expect_err("network");
        assert_eq!(draft_err.status, StatusCode::NOT_IMPLEMENTED);

        let preset_err = provider_presets().await.expect_err("presets");
        assert_eq!(preset_err.status, StatusCode::NOT_IMPLEMENTED);
        assert!(preset_err.message.contains("provider_template.json"));
    }

    #[tokio::test]
    async fn codex_oauth_pending_reads_the_shared_settings_key() {
        let state = state();
        let pending = codex_oauth_pending(State(state.clone()), Path("abc".into()))
            .await
            .expect("pending")
            .0;
        assert_eq!(pending, json!({ "status": "pending" }));

        let key = "codex_oauth.pending.abc";
        state
            .db
            .with(|conn| {
                hc_db::settings::put(
                    conn,
                    key,
                    &json!({ "status": "ok", "provider_name": "openai-codex", "user_id": state.owner.id })
                        .to_string(),
                )
            })
            .expect("seed");
        let done = codex_oauth_pending(State(state.clone()), Path("abc".into()))
            .await
            .expect("done")
            .0;
        assert_eq!(done["status"], "ok");

        state
            .db
            .with(|conn| hc_db::settings::put(conn, key, "{not json"))
            .expect("seed corrupt");
        let corrupt = codex_oauth_pending(State(state.clone()), Path("abc".into()))
            .await
            .expect_err("corrupt");
        assert_eq!(corrupt.status, StatusCode::INTERNAL_SERVER_ERROR);

        state
            .db
            .with(|conn| {
                hc_db::settings::put(
                    conn,
                    key,
                    &json!({ "status": "ok", "user_id": 424242 }).to_string(),
                )
            })
            .expect("seed other user");
        let foreign = codex_oauth_pending(State(state.clone()), Path("abc".into()))
            .await
            .expect_err("foreign");
        assert_eq!(foreign.status, StatusCode::FORBIDDEN);

        let start = codex_oauth_start().await.expect_err("start");
        assert_eq!(start.status, StatusCode::NOT_IMPLEMENTED);
    }

    // ── storage backends ────────────────────────────────────────────────────

    async fn create_test_backend(state: &AppState, name: &str) -> i64 {
        let (status, Json(created)) = create_storage_backend(
            State(state.clone()),
            Json(json!({
                "name": name,
                "kind": "s3",
                "endpoint": "https://minio.example.test",
                "access_key": "AKIA1234",
                "secret_key": "secret-value",
                "bucket": "bucket",
                "region": "us-east-1",
                "config_json": r#"{"prefix":"team"}"#,
                "note": "n",
            })),
        )
        .await
        .expect("create backend");
        assert_eq!(status, StatusCode::CREATED);
        created["id"].as_i64().expect("backend id")
    }

    #[tokio::test]
    async fn storage_backends_are_real_rows_with_masked_secrets() {
        let state = state();
        assert_eq!(
            list_storage_backends(State(state.clone())).await.unwrap().0,
            json!([])
        );
        let id = create_test_backend(&state, "minio").await;
        let list = list_storage_backends(State(state.clone())).await.unwrap().0;
        assert_eq!(list[0]["id"], id);
        assert_eq!(list[0]["access_key"], "AKIA********");
        assert!(list[0].get("secret_key").is_none());
        assert_eq!(list[0]["previewable"], true);
        assert_eq!(list[0]["visibility"], "all");
        assert_eq!(list[0]["group_ids"], json!([]));
        assert_eq!(list[0]["config_json"], r#"{"prefix":"team"}"#);
        assert!(list[0]["created_at"].as_i64().unwrap_or(0) > 0);

        let duplicate = create_storage_backend(
            State(state.clone()),
            Json(json!({ "name": "minio", "kind": "s3" })),
        )
        .await
        .expect_err("duplicate");
        assert_eq!(duplicate.code, "STORAGE_BACKEND_NAME_TAKEN");
        assert_eq!(duplicate.status, StatusCode::CONFLICT);

        let groups = create_storage_backend(
            State(state.clone()),
            Json(json!({ "name": "g", "kind": "s3", "visibility": "groups" })),
        )
        .await
        .expect_err("groups");
        assert_eq!(groups.status, StatusCode::NOT_IMPLEMENTED);
    }

    #[tokio::test]
    async fn storage_backend_patch_and_delete_are_row_backed() {
        let state = state();
        let id = create_test_backend(&state, "minio").await;
        let _second = create_test_backend(&state, "other").await;
        let Json(patched) = patch_storage_backend(
            State(state.clone()),
            Path(id),
            Json(json!({ "name": "renamed", "enabled": false, "note": null })),
        )
        .await
        .expect("patch");
        assert_eq!(patched["name"], "renamed");
        assert_eq!(patched["enabled"], false);
        assert_eq!(patched["note"], Value::Null);

        let collision = patch_storage_backend(
            State(state.clone()),
            Path(id),
            Json(json!({ "name": "other" })),
        )
        .await
        .expect_err("collision");
        assert_eq!(collision.code, "STORAGE_BACKEND_NAME_TAKEN");

        // 被专家 config.backend 引用时不可删除。
        let agent_id = "01JD3ZK8Q9V6M2WQ4S7T1B5XHE";
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &hc_db::agents::NewAgent {
                        agent_id,
                        name: "A",
                        config_json: Some(r#"{"backend":{"type":"named","name":"renamed"}}"#),
                        ..hc_db::agents::NewAgent::default()
                    },
                )
            })
            .expect("agent");
        let referenced = delete_storage_backend(State(state.clone()), Path(id))
            .await
            .expect_err("referenced");
        assert_eq!(referenced.code, "STORAGE_BACKEND_REFERENCED");
        assert_eq!(referenced.status, StatusCode::CONFLICT);

        state
            .db
            .with(|conn| {
                conn.execute(
                    "UPDATE agents SET config_json = NULL WHERE agent_id = ?1",
                    [agent_id],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("unreference");
        let status = delete_storage_backend(State(state.clone()), Path(id))
            .await
            .expect("delete");
        assert_eq!(status, StatusCode::NO_CONTENT);
        let missing = delete_storage_backend(State(state.clone()), Path(id))
            .await
            .expect_err("gone");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn storage_browse_and_probe_routes_report_their_real_state() {
        let state = state();
        let id = create_test_backend(&state, "minio").await;
        let tree = storage_backend_tree(
            State(state.clone()),
            Path(id),
            Query(HashMap::from([("path".to_string(), "/".to_string())])),
        )
        .await
        .expect_err("tree");
        assert_eq!(tree.status, StatusCode::NOT_IMPLEMENTED);
        let tree_missing =
            storage_backend_tree(State(state.clone()), Path(9_999), Query(HashMap::new()))
                .await
                .expect_err("missing");
        assert_eq!(tree_missing.status, StatusCode::NOT_FOUND);

        // 没有挂载缓存可释放：行存在即 204，行不存在才是 404。
        let closed = close_storage_browse(State(state.clone()), Path(id))
            .await
            .expect("close");
        assert_eq!(closed, StatusCode::NO_CONTENT);
        assert_eq!(
            close_storage_browse(State(state.clone()), Path(9_999))
                .await
                .expect_err("missing")
                .status,
            StatusCode::NOT_FOUND
        );

        let probe = probe_storage_backend(Json(json!({ "kind": "s3" })))
            .await
            .expect_err("probe");
        assert_eq!(probe.status, StatusCode::NOT_IMPLEMENTED);
        let probe_missing = probe_storage_backend(Json(json!({})))
            .await
            .expect_err("kind");
        assert_eq!(probe_missing.status, StatusCode::BAD_REQUEST);

        let tested = test_storage_backend(State(state.clone()), Path(id))
            .await
            .expect_err("test");
        assert_eq!(tested.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(
            test_storage_backend(State(state.clone()), Path(9_999))
                .await
                .expect_err("missing")
                .status,
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn backend_previewable_follows_the_python_rules() {
        let mut row = BackendRow {
            id: 1,
            name: "minio".to_string(),
            kind: "s3".to_string(),
            endpoint: None,
            access_key: Some("ak".to_string()),
            secret_key: Some("sk".to_string()),
            bucket: Some("bucket".to_string()),
            region: None,
            config_json: None,
            note: None,
            enabled: true,
            created_at: 0,
            updated_at: 0,
        };
        assert!(backend_previewable(&row));
        row.bucket = None;
        assert!(!backend_previewable(&row));
        row.bucket = Some("bucket".to_string());
        row.kind = "opensandbox".to_string();
        assert!(!backend_previewable(&row));
        row.config_json = Some(r#"{"previewable":true}"#.to_string());
        assert!(backend_previewable(&row));
        row.kind = "docker".to_string();
        row.config_json = Some(r#"{"image":"python:3.12","sandbox_scope":"fixed"}"#.to_string());
        assert!(backend_previewable(&row));
        row.config_json = None;
        assert!(!backend_previewable(&row));
    }

    // ── filesystem ──────────────────────────────────────────────────────────

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hc-platform-{tag}-{}", hc_core::ids::new_ulid()));
        std::fs::create_dir_all(&dir).expect("mkdir temp");
        dir
    }

    #[tokio::test]
    async fn filesystem_roots_never_returns_an_empty_list() {
        let state = state();
        let payload = filesystem_roots(State(state.clone())).await.0;
        let roots = payload["roots"].as_array().expect("roots");
        assert!(!roots.is_empty());
        for root in roots {
            assert!(root.as_str().unwrap_or_default().contains(':') || root == "/");
        }
    }

    #[tokio::test]
    async fn filesystem_dirs_lists_only_directories() {
        let state = state();
        let dir = temp_dir("dirs");
        std::fs::create_dir(dir.join("alpha")).expect("alpha");
        std::fs::create_dir(dir.join("Beta")).expect("beta");
        std::fs::write(dir.join("file.txt"), b"x").expect("file");

        let payload = filesystem_dirs(
            State(state.clone()),
            Query(HashMap::from([(
                "path".to_string(),
                dir.to_string_lossy().to_string(),
            )])),
        )
        .await
        .expect("list")
        .0;
        let entries = payload["entries"].as_array().expect("entries");
        let names: Vec<&str> = entries
            .iter()
            .map(|entry| entry["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(names, vec!["alpha", "Beta"]);
        assert_eq!(
            entries[0]["path"].as_str().unwrap_or_default(),
            format!("{}/alpha", payload["path"].as_str().unwrap_or_default())
        );

        let missing = filesystem_dirs(
            State(state.clone()),
            Query(HashMap::from([(
                "path".to_string(),
                dir.join("nope").to_string_lossy().to_string(),
            )])),
        )
        .await
        .expect_err("missing dir");
        assert_eq!(missing.status, StatusCode::BAD_REQUEST);
        assert_eq!(missing.code, "WORKSPACE_OP_UNSUPPORTED");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn filesystem_probe_writes_and_removes_a_marker() {
        let state = state();
        let dir = temp_dir("probe");
        let payload = filesystem_probe(
            State(state.clone()),
            Json(json!({ "path": dir.to_string_lossy() })),
        )
        .await
        .expect("probe")
        .0;
        assert_eq!(payload["ok"], true);
        assert_eq!(
            payload["path"].as_str().unwrap_or_default(),
            host_path_text(&dir)
        );
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .expect("read")
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".happyclaw-root-probe-")
            })
            .collect();
        assert!(leftovers.is_empty());

        let missing = filesystem_probe(
            State(state.clone()),
            Json(json!({ "path": dir.join("nope").to_string_lossy() })),
        )
        .await
        .expect("probe")
        .0;
        assert_eq!(missing["ok"], false);
        assert_eq!(missing["code"], "not_directory");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn filesystem_mkdir_and_rename_use_real_directories() {
        let state = state();
        let dir = temp_dir("mkdir");
        let first = filesystem_mkdir(
            State(state.clone()),
            Json(json!({ "path": dir.to_string_lossy(), "base_name": "New Folder" })),
        )
        .await
        .expect("mkdir")
        .0;
        assert_eq!(first["name"], "New Folder");
        assert!(dir.join("New Folder").is_dir());

        let second = filesystem_mkdir(
            State(state.clone()),
            Json(json!({ "path": dir.to_string_lossy(), "base_name": "New Folder" })),
        )
        .await
        .expect("mkdir again")
        .0;
        assert_eq!(second["name"], "New Folder (2)");

        let bad = filesystem_mkdir(
            State(state.clone()),
            Json(json!({ "path": dir.to_string_lossy(), "base_name": "a/b" })),
        )
        .await
        .expect_err("bad name");
        assert_eq!(bad.status, StatusCode::BAD_REQUEST);

        let renamed = filesystem_rename(
            State(state.clone()),
            Json(json!({
                "path": dir.join("New Folder").to_string_lossy(),
                "new_name": "renamed",
            })),
        )
        .await
        .expect("rename")
        .0;
        assert_eq!(renamed["name"], "renamed");
        assert!(dir.join("renamed").is_dir());
        assert!(!dir.join("New Folder").exists());

        let exists = filesystem_rename(
            State(state.clone()),
            Json(json!({
                "path": dir.join("renamed").to_string_lossy(),
                "new_name": "New Folder (2)",
            })),
        )
        .await
        .expect_err("exists");
        assert_eq!(exists.status, StatusCode::BAD_REQUEST);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn docker_status_reports_the_probe_the_host_can_perform() {
        let payload = docker_payload("win32", true, false);
        assert_eq!(payload["platform"], "win32");
        assert_eq!(payload["cli"], true);
        assert_eq!(payload["daemon"], false);
        assert_eq!(payload["status"], "daemon_down");
        assert_eq!(payload["reason"], "daemon_unreachable");
        assert_eq!(payload["can_auto_install"], false);
        assert!(payload["install_script"]
            .as_str()
            .unwrap_or_default()
            .contains("docker info"));
        assert!(payload["agent_prompt"]
            .as_str()
            .unwrap_or_default()
            .contains("daemon"));

        let ready = docker_payload("linux", true, true);
        assert_eq!(ready["status"], "ready");
        assert_eq!(ready["detail"], "");
        let missing = docker_payload("linux", false, false);
        assert_eq!(missing["status"], "missing");
        assert_eq!(missing["reason"], "not_installed");

        let detected = docker_status().await.0;
        assert!(!detected["platform"].as_str().unwrap_or_default().is_empty());
        assert!(detected["docs_url"]
            .as_str()
            .unwrap_or_default()
            .starts_with("http"));
    }

    #[tokio::test]
    async fn provisioning_routes_are_not_implemented() {
        assert_eq!(
            ensure_bwrap().await.expect_err("bwrap").status,
            StatusCode::NOT_IMPLEMENTED
        );
        assert_eq!(
            ensure_docker().await.expect_err("docker").status,
            StatusCode::NOT_IMPLEMENTED
        );
    }

    // ── audit log ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn audit_log_reads_rows_with_filters_and_limits() {
        let state = state();
        state
            .db
            .with(|conn| {
                for (ts, actor, action, target, payload) in [
                    (
                        100_i64,
                        Some("local-owner"),
                        "search.source.update",
                        Some("both"),
                        Some("origin=settings"),
                    ),
                    (200, Some("_system"), "agent.create", Some("main"), None),
                    (300, Some("_system"), "agent.delete", None, None),
                ] {
                    conn.execute(
                        "INSERT INTO audit_log(ts, actor, action, target, payload)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        rusqlite::params![ts, actor, action, target, payload],
                    )
                    .map_err(db_err)?;
                }
                Ok(())
            })
            .expect("seed audit");

        let all = audit_log(State(state.clone()), Query(HashMap::new()))
            .await
            .expect("all")
            .0;
        let rows = all.as_array().expect("rows");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["ts"], 300);
        assert_eq!(rows[2]["payload"], "origin=settings");
        assert_eq!(rows[0]["target"], Value::Null);

        let filtered = audit_log(
            State(state.clone()),
            Query(HashMap::from([
                ("actor".to_string(), "_system".to_string()),
                ("limit".to_string(), "1".to_string()),
            ])),
        )
        .await
        .expect("filtered")
        .0;
        let rows = filtered.as_array().expect("rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["action"], "agent.delete");

        let ranged = audit_log(
            State(state.clone()),
            Query(HashMap::from([("since".to_string(), "150".to_string())])),
        )
        .await
        .expect("since")
        .0;
        assert_eq!(ranged.as_array().expect("rows").len(), 2);

        for bad in ["0", "501", "abc"] {
            let err = audit_log(
                State(state.clone()),
                Query(HashMap::from([("limit".to_string(), bad.to_string())])),
            )
            .await
            .expect_err("bad limit");
            assert_eq!(err.status, StatusCode::BAD_REQUEST);
        }
    }

    // ── 技能包单文件读取 ────────────────────────────────────────────────────

    fn seed_package(state: &AppState, slug: &str, files: &[(&str, &[u8])]) -> String {
        let package_id = hc_core::ids::new_ulid();
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO skill_packages(skill_package_id, name, description, created_by,
                                                skill_count, created_at, updated_at)
                     VALUES (?1, ?2, '', ?3, 1, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                    rusqlite::params![
                        &package_id,
                        format!("pkg-{package_id}"),
                        state.owner.id.to_string()
                    ],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert package");
        let dir = package_skills_dir(state, &package_id).join(slug);
        for (relative, bytes) in files {
            let path = dir.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("mkdir");
            }
            std::fs::write(&path, bytes).expect("write skill file");
        }
        package_id
    }

    #[tokio::test]
    async fn package_skill_file_reads_real_files_and_rejects_traversal() {
        let state = state();
        let package_id = seed_package(
            &state,
            "demo",
            &[
                ("SKILL.md", b"---\nname: demo\r\n---\nbody\n"),
                ("notes/inner.txt", b"inner\n"),
                ("blob.bin", &[0xff, 0xfe, 0x00]),
            ],
        );

        let body = package_skill_file(
            State(state.clone()),
            Path((package_id.clone(), "demo".to_string())),
            Query(HashMap::from([(
                "path".to_string(),
                "SKILL.md".to_string(),
            )])),
        )
        .await
        .expect("read")
        .0;
        assert_eq!(body["path"], "SKILL.md");
        assert_eq!(body["content"], "---\nname: demo\n---\nbody\n");

        let nested = package_skill_file(
            State(state.clone()),
            Path((package_id.clone(), "demo".to_string())),
            Query(HashMap::from([(
                "path".to_string(),
                "skills/demo/notes/inner.txt".to_string(),
            )])),
        )
        .await
        .expect("nested")
        .0;
        assert_eq!(nested["content"], "inner\n");

        let traversal = package_skill_file(
            State(state.clone()),
            Path((package_id.clone(), "demo".to_string())),
            Query(HashMap::from([(
                "path".to_string(),
                "../secret".to_string(),
            )])),
        )
        .await
        .expect_err("traversal");
        assert_eq!(traversal.status, StatusCode::BAD_REQUEST);

        let binary = package_skill_file(
            State(state.clone()),
            Path((package_id.clone(), "demo".to_string())),
            Query(HashMap::from([(
                "path".to_string(),
                "blob.bin".to_string(),
            )])),
        )
        .await
        .expect_err("binary");
        assert_eq!(binary.status, StatusCode::BAD_REQUEST);

        let missing_file = package_skill_file(
            State(state.clone()),
            Path((package_id.clone(), "demo".to_string())),
            Query(HashMap::from([(
                "path".to_string(),
                "nope.txt".to_string(),
            )])),
        )
        .await
        .expect_err("missing file");
        assert_eq!(missing_file.status, StatusCode::NOT_FOUND);

        let no_path = package_skill_file(
            State(state.clone()),
            Path((package_id.clone(), "demo".to_string())),
            Query(HashMap::new()),
        )
        .await
        .expect_err("no path");
        assert_eq!(no_path.status, StatusCode::BAD_REQUEST);

        let missing_skill = package_skill_file(
            State(state.clone()),
            Path((package_id.clone(), "ghost".to_string())),
            Query(HashMap::from([(
                "path".to_string(),
                "SKILL.md".to_string(),
            )])),
        )
        .await
        .expect_err("missing skill");
        assert_eq!(missing_skill.status, StatusCode::NOT_FOUND);

        let missing_package = package_skill_file(
            State(state.clone()),
            Path(("nope".to_string(), "demo".to_string())),
            Query(HashMap::from([(
                "path".to_string(),
                "SKILL.md".to_string(),
            )])),
        )
        .await
        .expect_err("missing package");
        assert_eq!(missing_package.code, "SKILL_PACKAGE_NOT_FOUND");
        assert_eq!(missing_package.status, StatusCode::NOT_FOUND);
    }
}
