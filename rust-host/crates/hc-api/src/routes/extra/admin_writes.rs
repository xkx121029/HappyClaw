//! 平台管理写面：admin 安全/备份/TLS/媒体/语音、bridge 连接、update、phone-access、
//! ACP runner、user-groups。
//!
//! 形状照抄 Python 宿主（`http://127.0.0.1:8088`）同路径的响应：
//! `api/routers/{backup,security,observability,media_generation,tls,voice,update,
//! phone_access,acp,user_groups,bridge}.py`。
//!
//! 两类内容分得很清楚：
//!
//! * **真实现**——只改本进程能真正持有的状态：
//!   * 备份：写 `<home>/backups` 的真归档（复用 `routes/ops.rs` 的 create /
//!     import / restore / delete），自动备份开关存 `settings` KV；
//!   * 安全策略、Langfuse、媒体生成、`update.stable_only`、手机访问、ACP runner
//!     都读写在用的 `settings` 表（键名与 Python 一致）；
//!   * 语音 provider 是 `voice_providers` 表的真 CRUD；
//!   * 用户组是 `user_group` 表的真 CRUD。
//! * **运行时绑定**——TLS 签发/预检、Langfuse 与媒体 provider 的连通性测试、
//!   语音 provider 试听、命令守卫规则引擎、自更新检查/重启/升级、bridge 的登录
//!   探测/隧道/端口连接，都需要 Python 运行时或外部网络。它们一律回
//!   `501 HOST_NOT_IMPLEMENTED` 并说明具体原因，绝不假装成功，也不回 404。
//!
//! 已知跨文件缺口（本文件之外，未改动）：`GET /api/admin/backup/auto`、
//! `GET /api/admin/media-generation`、`GET /api/acp`、`GET /api/phone-access`
//! 仍是 `routes/compat.rs` / `routes/extra/admin_misc.rs` 里的静态只读形状，
//! 读不到这里写下的值；写入的键名与 Python 一致，等那些 GET 改为读同一张
//! `settings` 表即可自动对齐。

use std::collections::HashMap;
use std::net::UdpSocket;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use rusqlite::types::Value as SqlValue;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::routes::extra::admin_misc;
use crate::routes::{compat, ops};
use crate::state::AppState;

/// `infra/backup/service.py::AutoBackupSettings` 存在 `settings` 的关键字。
const BACKUP_AUTO_KEY: &str = "backup.auto";
const BACKUP_AUTO_DEFAULT_SCHEDULE: &str = "cron:0 4 * * *";
const BACKUP_AUTO_DEFAULT_RETENTION: i64 = 7;

/// `policy_store.py::_SETTINGS_KEY`。
const SECURITY_POLICY_KEY: &str = "security_policy";

/// `agents/settings/langfuse.py` 的键在 Python 里是四个独立键；本宿主的读侧
/// （`compat::admin_observability_langfuse`）用的是一个 JSON 键，写侧与读侧一致。
const LANGFUSE_KEY: &str = "langfuse";

/// `agents/settings/media_generation.py::_KEY_CONFIG` / `_SECRET_CREDENTIALS_V2`。
const MEDIA_CONFIG_KEY: &str = "media_generation_config_v2";
const MEDIA_CREDENTIALS_KEY: &str = "media_generation_credentials_v2";
const MAX_MEDIA_PROVIDERS: usize = 8;

/// `update.py::_STABLE_ONLY_KEY`。
const UPDATE_STABLE_ONLY_KEY: &str = "update.stable_only";

/// 手机访问的期望值（Python 写 `config.json`，本宿主没有可变的配置文件句柄，
/// 因此存同一张 `settings` 表）。
const PHONE_ACCESS_KEY: &str = "phone_access";
const LAN_BIND_HOST: &str = "0.0.0.0";
const LOOPBACK_BIND_HOST: &str = "127.0.0.1";

/// `agents/settings/acp.py::_SETTINGS_PREFIX` / `_HIDDEN_RUNNERS` / 内置 runner。
const ACP_RUNNERS_PREFIX: &str = "acp_runners:user:";
const ACP_PARSE_MODES: [&str; 3] = ["call_title", "update_detail", "call_detail"];
const ACP_DEFAULT_STDIO_BUFFER: i64 = 50 * 1024 * 1024;
const ACP_BUILTIN_RUNNERS: [&str; 7] = [
    "opencode",
    "codebuddy",
    "claude_code",
    "codex",
    "kimi_code",
    "cursor_cli",
    "pi",
];

/// `voice/manager.py::_KEY_STT` / `_KEY_TTS`。
const ACTIVE_STT_KEY: &str = "active_stt_provider";
const ACTIVE_TTS_KEY: &str = "active_tts_provider";

/// `profile_avatars.owner_kind`（`infra/users/profile_avatar.py`）。
const AVATAR_KIND_GROUP: &str = "group";

pub fn router() -> Router<AppState> {
    Router::new()
        // ── 备份（backup.py，`/api/admin` 是 `/api` 的别名挂载）─────────────
        .route("/api/admin/backup/auto", put(put_backup_auto))
        .route("/api/admin/backup/auto/run", post(run_backup_auto))
        .route("/api/admin/backup/create", post(admin_backup_create))
        .route("/api/admin/backup/import", post(admin_backup_import))
        .route(
            "/api/admin/backup/files/{filename}",
            delete(admin_backup_delete),
        )
        .route(
            "/api/admin/backup/files/{filename}/restore",
            post(admin_backup_restore),
        )
        // ── 安全策略（security.py）─────────────────────────────────────────
        .route("/api/admin/security", put(put_security_policy))
        .route(
            "/api/admin/security/tool-guard/rules/raw",
            put(put_tool_guard_rules_raw),
        )
        .route(
            "/api/admin/security/tool-guard/rules/reset",
            post(reset_tool_guard_rules),
        )
        // ── 可观测性（observability.py）────────────────────────────────────
        .route("/api/admin/observability/langfuse", put(put_langfuse))
        .route(
            "/api/admin/observability/langfuse/test",
            post(test_langfuse),
        )
        // ── 媒体生成（media_generation.py）──────────────────────────────────
        .route("/api/admin/media-generation", put(put_media_generation))
        .route(
            "/api/admin/media-generation/test",
            post(test_media_generation),
        )
        // ── TLS（tls.py）───────────────────────────────────────────────────
        .route("/api/admin/tls/preflight", post(tls_preflight))
        .route("/api/admin/tls/issue", post(tls_issue))
        // ── 语音 provider（voice.py 的 admin_router）────────────────────────
        .route("/api/admin/voice/providers", post(create_voice_provider))
        .route(
            "/api/admin/voice/providers/test-configuration",
            post(test_voice_configuration),
        )
        .route(
            "/api/admin/voice/providers/{provider_id}",
            patch(patch_voice_provider).delete(delete_voice_provider),
        )
        .route(
            "/api/admin/voice/providers/{provider_id}/test",
            post(test_voice_provider),
        )
        // ── 更新（update.py）───────────────────────────────────────────────
        .route("/api/update/settings", patch(patch_update_settings))
        .route("/api/update/check", post(run_update_check))
        .route("/api/update/restart", post(restart_update))
        .route("/api/update/upgrade", post(upgrade_update))
        // ── 手机访问（phone_access.py）─────────────────────────────────────
        .route("/api/phone-access", put(put_phone_access))
        .route("/api/phone-access/token", post(rotate_phone_token))
        // ── ACP runner（acp.py）───────────────────────────────────────────
        .route(
            "/api/acp/{runner_name}",
            put(put_acp_runner).delete(delete_acp_runner),
        )
        // ── 用户组（user_groups.py）───────────────────────────────────────
        .route("/api/user-groups", post(create_user_group))
        .route(
            "/api/user-groups/{group_id}",
            patch(patch_user_group).delete(delete_user_group),
        )
        // ── bridge（bridge.py）：全部绑定 Python 侧的 bridge_manager ────────
        .route("/api/bridge/probe", post(bridge_probe_unsupported))
        .route(
            "/api/bridge/connections",
            post(bridge_connection_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}",
            patch(bridge_connection_unsupported).delete(bridge_connection_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/avatar",
            delete(bridge_avatar_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/connect",
            post(bridge_runtime_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/disconnect",
            post(bridge_runtime_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/probe",
            post(bridge_probe_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/browser/sessions/{session_id}/handoff",
            post(bridge_runtime_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/agents",
            get(bridge_tunnel_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/browser/env-status",
            get(bridge_tunnel_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/knowledge-bases",
            get(bridge_tunnel_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/knowledge-bases/capability",
            get(bridge_tunnel_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/providers/active-model",
            get(bridge_tunnel_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/providers/resolved",
            get(bridge_tunnel_unsupported),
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

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn body_object(body: &Value) -> Result<&Map<String, Value>, ApiError> {
    body.as_object()
        .ok_or_else(|| bad_args("request body must be a JSON object"))
}

fn text_field(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn flag_field(object: &Map<String, Value>, key: &str, fallback: bool) -> bool {
    object.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn json_setting(state: &AppState, key: &str) -> Result<Option<Value>, ApiError> {
    let raw = state.db.with(|conn| hc_db::settings::get(conn, key))?;
    Ok(raw.and_then(|text| serde_json::from_str::<Value>(&text).ok()))
}

fn write_setting(state: &AppState, key: &str, value: &Value) -> Result<(), ApiError> {
    state
        .db
        .with(|conn| hc_db::settings::put(conn, key, &value.to_string()))?;
    Ok(())
}

fn write_text_setting(state: &AppState, key: &str, value: &str) -> Result<(), ApiError> {
    state
        .db
        .with(|conn| hc_db::settings::put(conn, key, value))?;
    Ok(())
}

fn read_text_setting(state: &AppState, key: &str) -> Result<Option<String>, ApiError> {
    Ok(state.db.with(|conn| hc_db::settings::get(conn, key))?)
}

/// Handler 里把别的 handler 返回的 JSON 响应取回来（`ops::create` 的 201 载荷）。
async fn response_json(response: axum::response::Response) -> Result<Value, ApiError> {
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                err.to_string(),
            )
        })?;
    serde_json::from_slice(&bytes).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            err.to_string(),
        )
    })
}

fn with_ok(mut payload: Value) -> Value {
    if let Some(object) = payload.as_object_mut() {
        object.insert("ok".into(), json!(true));
    }
    payload
}

// ── 备份 ────────────────────────────────────────────────────────────────────

/// `AutoBackupSettings`：缺省字段取 Python 的默认值。
fn backup_auto_settings(stored: Option<&Value>) -> Value {
    let object = stored.and_then(Value::as_object);
    let field = |key: &str| object.and_then(|map| map.get(key));
    json!({
        "auto_enabled": field("auto_enabled").and_then(Value::as_bool).unwrap_or(false),
        "schedule": field("schedule")
            .and_then(Value::as_str)
            .unwrap_or(BACKUP_AUTO_DEFAULT_SCHEDULE),
        "retention_count": field("retention_count")
            .and_then(Value::as_i64)
            .unwrap_or(BACKUP_AUTO_DEFAULT_RETENTION),
        "include_config": field("include_config").and_then(Value::as_bool).unwrap_or(true),
        "include_workspaces": field("include_workspaces").and_then(Value::as_bool).unwrap_or(true),
        "include_skill_packages": field("include_skill_packages").and_then(Value::as_bool).unwrap_or(true),
        "include_plugins": field("include_plugins").and_then(Value::as_bool).unwrap_or(true),
        "include_knowledge": field("include_knowledge").and_then(Value::as_bool).unwrap_or(true),
        "include_chats": field("include_chats").and_then(Value::as_bool).unwrap_or(true),
        // 本宿主没有 cron 调度器接管自动备份，`scheduled` 恒为 false（真状态）。
        "scheduled": false,
    })
}

fn backup_auto_body(settings: &Value) -> ops::CreateBody {
    let flag = |key: &str| settings[key].as_bool().unwrap_or(false);
    ops::CreateBody {
        include_config: flag("include_config"),
        include_workspaces: flag("include_workspaces"),
        include_skill_packages: flag("include_skill_packages"),
        include_plugins: flag("include_plugins"),
        include_knowledge: flag("include_knowledge"),
        include_chats: flag("include_chats"),
        include_projects: false,
        include_sessions: false,
    }
}

/// 按 `retention_count` 裁掉最旧的归档（`auto.py::create_and_store_auto_backup`）。
fn prune_backups(state: &AppState, retention: i64) -> Result<(), ApiError> {
    let home = state.config.layout.root();
    let keep = retention.max(1) as usize;
    for info in hc_ops::archive::list(home)?.into_iter().skip(keep) {
        hc_ops::archive::delete(home, &info.name)?;
    }
    Ok(())
}

/// `PUT /api/admin/backup/auto`。Python 写 `config.json` 的 `backup` 段并重排系统
/// cron 任务；本宿主没有可变配置和 cron 触发器，因此把同一份设置写进 `settings`。
pub async fn put_backup_auto(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let schedule = text_field(object, "schedule");
    let schedule = if schedule.is_empty() {
        BACKUP_AUTO_DEFAULT_SCHEDULE.to_string()
    } else {
        schedule
    };
    let retention = object
        .get("retention_count")
        .and_then(Value::as_i64)
        .unwrap_or(BACKUP_AUTO_DEFAULT_RETENTION);
    if !(1..=365).contains(&retention) {
        return Err(bad_args("retention_count must be between 1 and 365"));
    }
    let settings = json!({
        "auto_enabled": flag_field(object, "auto_enabled", false),
        "schedule": schedule,
        "retention_count": retention,
        "include_config": flag_field(object, "include_config", true),
        "include_workspaces": flag_field(object, "include_workspaces", true),
        "include_skill_packages": flag_field(object, "include_skill_packages", true),
        "include_plugins": flag_field(object, "include_plugins", true),
        "include_knowledge": flag_field(object, "include_knowledge", true),
        "include_chats": flag_field(object, "include_chats", true),
        "scheduled": false,
    });
    write_setting(&state, BACKUP_AUTO_KEY, &settings)?;
    Ok(Json(with_ok(settings)))
}

/// `POST /api/admin/backup/auto/run`。用存下的自动备份设置立刻做一份真归档，
/// 并按 `retention_count` 裁剪。
pub async fn run_backup_auto(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let settings = backup_auto_settings(json_setting(&state, BACKUP_AUTO_KEY)?.as_ref());
    let created = ops::create(
        State(state.clone()),
        Some(Json(backup_auto_body(&settings))),
    )
    .await?;
    let item = response_json(created).await?;
    let retention = settings["retention_count"]
        .as_i64()
        .unwrap_or(BACKUP_AUTO_DEFAULT_RETENTION);
    prune_backups(&state, retention)?;
    Ok(Json(json!({ "ok": true, "item": item })))
}

/// `POST /api/admin/backup/create` —— `POST /api/backup/create` 的管理面别名，
/// 同一个归档任务，外面套 Python 的 `{ok, item}` 信封。
pub async fn admin_backup_create(
    State(state): State<AppState>,
    body: Option<Json<ops::CreateBody>>,
) -> Result<Json<Value>, ApiError> {
    let created = ops::create(State(state), body).await?;
    Ok(Json(
        json!({ "ok": true, "item": response_json(created).await? }),
    ))
}

/// `POST /api/admin/backup/import` —— 转发给 `ops::import`（原始 body +
/// `?filename=`，与 `POST /api/backup/import` 同一个落盘逻辑）。
pub async fn admin_backup_import(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
    body: Body,
) -> Result<Json<Value>, ApiError> {
    ops::import(State(state), Query(params), body).await
}

/// `DELETE /api/admin/backup/files/{filename}` —— 转发给 `ops::delete`。
pub async fn admin_backup_delete(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Result<StatusCode, ApiError> {
    ops::delete(State(state), Path(filename)).await
}

/// `POST /api/admin/backup/files/{filename}/restore` —— 转发给 `ops::restore`。
pub async fn admin_backup_restore(
    State(state): State<AppState>,
    Path(filename): Path<String>,
    body: Option<Json<ops::RestoreBody>>,
) -> Result<Json<Value>, ApiError> {
    ops::restore(State(state), Path(filename), body).await
}

// ── 安全策略 ────────────────────────────────────────────────────────────────

/// `PUT /api/admin/security`。Python 把请求里出现的段落逐字段覆盖到当前策略上
/// 再整份保存；这里同样合并到 `security_policy` 键，未知字段丢弃。
pub async fn put_security_policy(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let patch = body_object(&body)?;
    let current = admin_misc::security_policy(State(state.clone())).await?.0;
    let mut merged = current.as_object().cloned().unwrap_or_default();
    for (section, value) in patch {
        let Some(stored_fields) = value.as_object() else {
            return Err(bad_args(format!(
                "security section {section:?} must be a JSON object"
            )));
        };
        let Some(Value::Object(target)) = merged.get_mut(section) else {
            // 未知段落直接丢弃（`SecurityPolicy.from_dict` 的行为）。
            continue;
        };
        for (field, field_value) in stored_fields {
            if target.contains_key(field) {
                target.insert(field.clone(), field_value.clone());
            }
        }
    }
    write_setting(&state, SECURITY_POLICY_KEY, &Value::Object(merged))?;
    admin_misc::security_policy(State(state)).await
}

/// `PUT /api/admin/security/tool-guard/rules/raw`。规则文件由 Python 侧的命令守卫
/// 引擎解析并热加载，本宿主没有该引擎，写入无法生效。
pub async fn put_tool_guard_rules_raw() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "tool guard rules are parsed and hot-reloaded by the Python host's command guard engine; \
         the Rust host has no guard engine to apply them",
    ))
}

/// `POST /api/admin/security/tool-guard/rules/reset` —— 同上，内置规则库不在本宿主内。
pub async fn reset_tool_guard_rules() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "the bundled dangerous-shell rule catalogue ships with the Python host; \
         the Rust host has no tool guard rules to reset",
    ))
}

// ── 可观测性 ────────────────────────────────────────────────────────────────

/// `PUT /api/admin/observability/langfuse`。`secret_key` 省略即保留旧值，
/// 响应里永远只报 `secret_key_set`。
pub async fn put_langfuse(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let mut stored = json_setting(&state, LANGFUSE_KEY)?
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    stored.insert(
        "enabled".into(),
        json!(flag_field(object, "enabled", false)),
    );
    stored.insert("public_key".into(), json!(text_field(object, "public_key")));
    stored.insert("host".into(), json!(text_field(object, "host")));
    if let Some(secret) = object.get("secret_key").and_then(Value::as_str) {
        stored.insert("secret_key".into(), json!(secret));
    }
    write_setting(&state, LANGFUSE_KEY, &Value::Object(stored))?;
    compat::admin_observability_langfuse(State(state)).await
}

/// `POST /api/admin/observability/langfuse/test`。校验要真的往 Langfuse 服务发
/// 请求，本宿主不做外部网络探测。
pub async fn test_langfuse() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "langfuse connection tests call the configured Langfuse server (projects API); \
         the Rust host performs no outbound observability probes",
    ))
}

// ── 媒体生成 ────────────────────────────────────────────────────────────────

fn media_credentials(state: &AppState) -> Result<Map<String, Value>, ApiError> {
    let stored = json_setting(state, MEDIA_CREDENTIALS_KEY)?
        .and_then(|value| value.get("api_keys").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    Ok(stored)
}

fn media_provider_configured(provider: &Value) -> bool {
    provider["enabled"].as_bool().unwrap_or(false)
        && provider["api_key_set"].as_bool().unwrap_or(false)
        && (provider["image_enabled"].as_bool().unwrap_or(false)
            || provider["video_enabled"].as_bool().unwrap_or(false))
}

fn media_route_configured(providers: &[Value], route: &Option<String>, kind: &str) -> bool {
    let Some(route) = route else {
        return false;
    };
    providers.iter().any(|provider| {
        provider["id"].as_str() == Some(route.as_str())
            && media_provider_configured(provider)
            && provider[format!("{kind}_enabled")]
                .as_bool()
                .unwrap_or(false)
    })
}

/// `MediaGenerationSettingsResponse`：provider 设置可见，API key 只报是否已存。
fn media_generation_payload(
    enabled: bool,
    providers: &[Value],
    default_image: &Option<String>,
    default_video: &Option<String>,
) -> Value {
    let configured = enabled
        && (media_route_configured(providers, default_image, "image")
            || media_route_configured(providers, default_video, "video"));
    json!({
        "enabled": enabled,
        "providers": providers,
        "default_image_provider": default_image,
        "default_video_provider": default_video,
        "configured": configured,
    })
}

/// `PUT /api/admin/media-generation`。provider 路由写 `media_generation_config_v2`，
/// API key 单独存 `media_generation_credentials_v2`（省略即保留、`clear_api_key`
/// 即删除），响应从不回显密钥。
pub async fn put_media_generation(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let enabled = flag_field(object, "enabled", false);
    let raw_providers = match object.get("providers") {
        None => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(bad_args("providers must be a JSON array")),
    };
    if raw_providers.len() > MAX_MEDIA_PROVIDERS {
        return Err(bad_args(format!(
            "at most {MAX_MEDIA_PROVIDERS} media providers are allowed"
        )));
    }
    let stored_keys = media_credentials(&state)?;
    let mut providers: Vec<Value> = Vec::new();
    let mut keys: Map<String, Value> = Map::new();
    for raw in &raw_providers {
        let Some(item) = raw.as_object() else {
            return Err(bad_args("each media provider must be a JSON object"));
        };
        let id = text_field(item, "id");
        if id.is_empty() {
            return Err(bad_args("media provider id is required"));
        }
        if providers
            .iter()
            .any(|existing| existing["id"].as_str() == Some(id.as_str()))
        {
            return Err(bad_args("media provider ids must be unique"));
        }
        let clear = flag_field(item, "clear_api_key", false);
        let incoming = text_field(item, "api_key");
        let api_key = if clear {
            None
        } else if !incoming.is_empty() {
            Some(incoming)
        } else {
            stored_keys
                .get(&id)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        if let Some(key) = api_key.as_ref() {
            keys.insert(id.clone(), json!(key));
        }
        let provider = json!({
            "id": id,
            "provider": text_field(item, "provider"),
            "display_name": text_field(item, "display_name"),
            "enabled": flag_field(item, "enabled", true),
            "base_url": text_field(item, "base_url"),
            "image_enabled": flag_field(item, "image_enabled", true),
            "video_enabled": flag_field(item, "video_enabled", true),
            "image_model": text_field(item, "image_model"),
            "video_model": text_field(item, "video_model"),
            "api_key_set": api_key.is_some(),
        });
        providers.push(provider);
    }
    if enabled && providers.is_empty() {
        return Err(bad_args("at least one media provider is required"));
    }
    if enabled
        && !providers
            .iter()
            .any(|provider| provider["enabled"].as_bool().unwrap_or(false))
    {
        return Err(bad_args("at least one media provider must be enabled"));
    }
    let optional = |key: &str| {
        let value = object
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if value.is_empty() {
            None
        } else {
            Some(value)
        }
    };
    let default_image = optional("default_image_provider");
    let default_video = optional("default_video_provider");

    let stored_providers: Vec<Value> = providers
        .iter()
        .map(|provider| {
            let mut slim = provider.as_object().cloned().unwrap_or_default();
            slim.remove("api_key_set");
            Value::Object(slim)
        })
        .collect();
    let payload = json!({
        "version": 2,
        "enabled": enabled,
        "providers": stored_providers,
        "default_image_provider": default_image,
        "default_video_provider": default_video,
    });
    write_setting(&state, MEDIA_CONFIG_KEY, &payload)?;
    write_setting(
        &state,
        MEDIA_CREDENTIALS_KEY,
        &json!({ "api_keys": Value::Object(keys) }),
    )?;

    let mut response_providers = Vec::with_capacity(providers.len());
    for provider in &providers {
        let mut visible = provider.as_object().cloned().unwrap_or_default();
        visible.insert(
            "configured".into(),
            json!(media_provider_configured(provider)),
        );
        response_providers.push(Value::Object(visible));
    }
    Ok(Json(media_generation_payload(
        enabled,
        &response_providers,
        &default_image,
        &default_video,
    )))
}

/// `POST /api/admin/media-generation/test`。要真的调用 provider 的图片/视频接口，
/// 本宿主没有任何 provider 适配器。
pub async fn test_media_generation() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "media provider tests submit real requests to the provider API; \
         the Rust host ships no image/video provider adapter",
    ))
}

// ── TLS ─────────────────────────────────────────────────────────────────────

/// `POST /api/admin/tls/preflight`。预检要解析域名、探测 80 端口并读证书目录，
/// 全部属于 Python 侧 TLS 管理器。
pub async fn tls_preflight() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "TLS preflight resolves the domain and probes HTTP-01 reachability through the \
         Python host's TLS manager; the Rust host binds no ACME listener",
    ))
}

/// `POST /api/admin/tls/issue` —— 同上，签发要写证书并重启双栈监听。
pub async fn tls_issue() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "certificate issuance rewrites the listener's certificate and restarts the dual \
         HTTP/HTTPS listeners; the Rust host is configured by the process, not at runtime",
    ))
}

// ── 语音 provider ───────────────────────────────────────────────────────────

fn voice_extra_object(raw: Option<String>) -> Value {
    raw.and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn voice_row_json(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, i64>(0)?,
        "name": row.get::<_, String>(1)?,
        "kind": row.get::<_, String>(2)?,
        "capability": row.get::<_, String>(3)?,
        "base_url": row.get::<_, Option<String>>(4)?,
        "api_key": row.get::<_, Option<String>>(5)?,
        "extra": voice_extra_object(row.get::<_, Option<String>>(6)?),
        "note": row.get::<_, Option<String>>(7)?,
        "enabled": row.get::<_, Option<i64>>(8)?.unwrap_or(1) != 0,
    }))
}

fn voice_provider_by_id(conn: &rusqlite::Connection, id: i64) -> Result<Option<Value>, ApiError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, kind, capability, base_url, api_key, extra_json, note, enabled
             FROM voice_providers WHERE id = ?1",
        )
        .map_err(db_err)?;
    let mut rows = stmt.query([id]).map_err(db_err)?;
    match rows.next().map_err(db_err)? {
        Some(row) => Ok(Some(voice_row_json(row).map_err(db_err)?)),
        None => Ok(None),
    }
}

fn optional_text(object: &Map<String, Value>, key: &str) -> Option<String> {
    let value = object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// `POST /api/admin/voice/providers`。真写 `voice_providers` 表，重名回 409。
pub async fn create_voice_provider(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let object = body_object(&body)?;
    let name = text_field(object, "name");
    let kind = text_field(object, "kind");
    let capability = text_field(object, "capability");
    if name.is_empty() || kind.is_empty() || capability.is_empty() {
        return Err(bad_args("name, kind and capability are required"));
    }
    let base_url = optional_text(object, "base_url");
    let api_key = optional_text(object, "api_key");
    let extra_json = optional_text(object, "extra_json");
    let note = optional_text(object, "note");
    let taken = state.db.with(|conn| {
        Ok(conn
            .query_row(
                "SELECT 1 FROM voice_providers WHERE name = ?1",
                [&name],
                |_| Ok(()),
            )
            .is_ok())
    })?;
    if taken {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "PROVIDER_NAME_TAKEN",
            format!("voice provider {name:?} already exists"),
        ));
    }
    let id = state.db.with(|conn| {
        let now = hc_core::now_secs();
        conn.execute(
            "INSERT INTO voice_providers(name, kind, capability, base_url, api_key, extra_json,
              note, enabled, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8)",
            rusqlite::params![name, kind, capability, base_url, api_key, extra_json, note, now],
        )
        .map_err(db_err)?;
        Ok(conn.last_insert_rowid())
    })?;
    let row = state
        .db
        .with(|conn| {
            voice_provider_by_id(conn, id)
                .map_err(|err| hc_core::Error::new("DB_ERROR", err.message))
        })?
        .ok_or_else(|| not_found(format!("voice provider {id} not found")))?;
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PATCH /api/admin/voice/providers/{id}`。只有请求里出现的字段会被改，
/// `api_key` 传空串即清空（与 Python 的 `partial_updates` 一致）。
pub async fn patch_voice_provider(
    State(state): State<AppState>,
    Path(provider_id): Path<i64>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let mut assignments: Vec<String> = Vec::new();
    let mut params: Vec<SqlValue> = Vec::new();
    for column in [
        "kind",
        "capability",
        "base_url",
        "api_key",
        "extra_json",
        "note",
    ] {
        if let Some(value) = object.get(column) {
            assignments.push(format!("{column} = ?"));
            params.push(match value {
                Value::Null => SqlValue::Null,
                other => SqlValue::Text(other.as_str().unwrap_or("").to_string()),
            });
        }
    }
    if let Some(enabled) = object.get("enabled").and_then(Value::as_bool) {
        assignments.push("enabled = ?".to_string());
        params.push(SqlValue::Integer(i64::from(enabled)));
    }
    let updated = state.db.with(|conn| {
        let existing = voice_provider_by_id(conn, provider_id)
            .map_err(|err| hc_core::Error::new("DB_ERROR", err.message))?;
        if existing.is_none() {
            return Ok(None);
        }
        if !assignments.is_empty() {
            assignments.push("updated_at = ?".to_string());
            params.push(SqlValue::Integer(hc_core::now_secs()));
            params.push(SqlValue::Integer(provider_id));
            conn.execute(
                &format!(
                    "UPDATE voice_providers SET {} WHERE id = ?",
                    assignments.join(", ")
                ),
                rusqlite::params_from_iter(params.iter()),
            )
            .map_err(db_err)?;
        }
        voice_provider_by_id(conn, provider_id)
            .map_err(|err| hc_core::Error::new("DB_ERROR", err.message))
    })?;
    updated
        .map(Json)
        .ok_or_else(|| not_found(format!("voice provider {provider_id} not found")))
}

/// `DELETE /api/admin/voice/providers/{id}`。当前生效的 STT/TTS provider 不能删。
pub async fn delete_voice_provider(
    State(state): State<AppState>,
    Path(provider_id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let active_stt = read_text_setting(&state, ACTIVE_STT_KEY)?;
    let active_tts = read_text_setting(&state, ACTIVE_TTS_KEY)?;
    let removed = state.db.with(|conn| {
        let Some(row) = voice_provider_by_id(conn, provider_id)
            .map_err(|err| hc_core::Error::new("DB_ERROR", err.message))?
        else {
            return Ok(false);
        };
        let name = row["name"].as_str().unwrap_or("").to_string();
        if active_stt.as_deref() == Some(name.as_str())
            || active_tts.as_deref() == Some(name.as_str())
        {
            return Err(hc_core::Error::new(
                "PROVIDER_REFERENCED",
                format!("voice provider {name:?} is currently active"),
            ));
        }
        conn.execute("DELETE FROM voice_providers WHERE id = ?1", [provider_id])
            .map_err(db_err)?;
        Ok(true)
    })?;
    if !removed {
        return Err(not_found(format!("voice provider {provider_id} not found")));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/admin/voice/providers/{id}/test`。要真的向上游合成/识别一段音频。
pub async fn test_voice_provider() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "provider tests synthesize or transcribe real audio against the upstream speech API; \
         the Rust host ships no voice provider adapter",
    ))
}

/// `POST /api/admin/voice/providers/test-configuration` —— 同上，不需要先落库。
pub async fn test_voice_configuration() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "configuration tests call the upstream speech API before saving; \
         the Rust host ships no voice provider adapter",
    ))
}

// ── 更新 ────────────────────────────────────────────────────────────────────

/// `PATCH /api/update/settings`。只改 `update.stable_only`（Python 同键），
/// 响应沿用 `GET /api/update/settings` 的形状。
pub async fn patch_update_settings(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let Some(stable_only) = object.get("stable_only").and_then(Value::as_bool) else {
        return Err(bad_args("stable_only is required"));
    };
    write_text_setting(
        &state,
        UPDATE_STABLE_ONLY_KEY,
        if stable_only { "true" } else { "false" },
    )?;
    admin_misc::update_settings(State(state)).await
}

/// `POST /api/update/check`。检查要访问发布清单/PyPI 并缓存结果，本宿主不探测外网。
pub async fn run_update_check() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "release checks fetch the published manifest / PyPI index over the network; \
         the Rust host ships no self-update client",
    ))
}

/// `POST /api/update/restart`。重启要重新拉起 systemd/桌面进程。
pub async fn restart_update() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "service restart re-execs the Python process (systemd unit or desktop shell); \
         the Rust host is restarted by its supervisor",
    ))
}

/// `POST /api/update/upgrade`。自更新要下载、校验并安装 wheel。
pub async fn upgrade_update() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "self-update downloads and installs a release artifact; \
         the Rust host has no upgrade path",
    ))
}

// ── 手机访问 ────────────────────────────────────────────────────────────────

/// `phone_access.py::_lan_addresses`：问路由表要本机出口地址（UDP connect 不发包）。
fn lan_addresses() -> Vec<String> {
    let mut addresses = Vec::new();
    if let Ok(probe) = UdpSocket::bind("0.0.0.0:0") {
        if probe.connect("8.8.8.8:80").is_ok() {
            if let Ok(local) = probe.local_addr() {
                let ip = local.ip().to_string();
                if !ip.starts_with("127.") && !ip.starts_with("169.254.") {
                    addresses.push(ip);
                }
            }
        }
    }
    addresses
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, LOOPBACK_BIND_HOST | "localhost" | "::1")
}

fn phone_access_urls(bind_host: &str, port: u16) -> Vec<String> {
    if is_loopback_host(bind_host) {
        return vec![format!("http://127.0.0.1:{port}")];
    }
    let addresses = lan_addresses();
    if addresses.is_empty() {
        return vec![format!("http://{bind_host}:{port}")];
    }
    addresses
        .into_iter()
        .map(|ip| format!("http://{ip}:{port}"))
        .collect()
}

fn phone_access_payload(state: &AppState, bind_host: &str, token: &str) -> Value {
    let running_host = state.config.bind_host.clone();
    let desired_token = token.trim().to_string();
    let running_token = state
        .config
        .access_token
        .clone()
        .unwrap_or_default()
        .trim()
        .to_string();
    let restart_required = running_host != bind_host || running_token != desired_token;
    let managed_by_env = std::env::var("HAPPYCLAW_BIND_HOST").is_ok()
        || std::env::var("HAPPYCLAW_ACCESS_TOKEN").is_ok();
    json!({
        "enabled": !is_loopback_host(bind_host),
        "bind_host": bind_host,
        "running_bind_host": running_host,
        "port": state.config.port,
        "token": desired_token,
        "urls": phone_access_urls(bind_host, state.config.port),
        "restart_required": restart_required,
        "managed_by_env": managed_by_env,
        "config_path": state.config.layout.config().to_string_lossy(),
    })
}

fn stored_phone_access(state: &AppState) -> Result<(String, String), ApiError> {
    let stored = json_setting(state, PHONE_ACCESS_KEY)?;
    let bind_host = stored
        .as_ref()
        .and_then(|value| value.get("bind_host"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| state.config.bind_host.clone());
    let token = stored
        .as_ref()
        .and_then(|value| value.get("token"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            state
                .config
                .access_token
                .clone()
                .unwrap_or_default()
                .trim()
                .to_string()
        });
    Ok((bind_host, token))
}

fn new_access_token() -> String {
    format!(
        "{}{}",
        hc_core::ids::new_ulid().to_lowercase(),
        hc_core::ids::new_ulid().to_lowercase()
    )
}

/// `PUT /api/phone-access`。Python 改 `config.json` 的 `bind_host`/`access_token`；
/// 本宿主的配置文件在启动时读成 `Config`，因此把期望值存 `settings` 并在响应里
/// 报 `restart_required`。
pub async fn put_phone_access(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let (mut bind_host, mut token) = stored_phone_access(&state)?;
    if let Some(enabled) = object.get("enabled").and_then(Value::as_bool) {
        bind_host = if enabled {
            LAN_BIND_HOST.to_string()
        } else {
            LOOPBACK_BIND_HOST.to_string()
        };
    }
    let regenerate = flag_field(object, "regenerate_token", false);
    let enabled = !is_loopback_host(&bind_host);
    if regenerate || (enabled && token.trim().is_empty()) {
        token = new_access_token();
    }
    write_setting(
        &state,
        PHONE_ACCESS_KEY,
        &json!({ "bind_host": bind_host, "token": token }),
    )?;
    Ok(Json(phone_access_payload(&state, &bind_host, &token)))
}

/// `POST /api/phone-access/token`。换一个随机 token 并落到同一个键里。
pub async fn rotate_phone_token(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let (bind_host, _) = stored_phone_access(&state)?;
    let token = new_access_token();
    write_setting(
        &state,
        PHONE_ACCESS_KEY,
        &json!({ "bind_host": bind_host, "token": token }),
    )?;
    Ok(Json(phone_access_payload(&state, &bind_host, &token)))
}

// ── ACP runner ──────────────────────────────────────────────────────────────

fn acp_settings_key(state: &AppState) -> String {
    format!("{ACP_RUNNERS_PREFIX}{}", state.owner.id)
}

fn acp_runners(state: &AppState) -> Result<Map<String, Value>, ApiError> {
    let stored = json_setting(state, &acp_settings_key(state))?;
    let runners = stored
        .as_ref()
        .and_then(|value| value.get("runners"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    Ok(runners)
}

fn save_acp_runners(state: &AppState, runners: &Map<String, Value>) -> Result<(), ApiError> {
    write_setting(
        state,
        &acp_settings_key(state),
        &json!({ "runners": Value::Object(runners.clone()) }),
    )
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
        "enabled": flag_field(object, "enabled", false),
        "command": text_field(object, "command"),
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
        "trusted": flag_field(object, "trusted", false),
        "tool_parse_mode": mode,
        "stdio_buffer_limit_bytes": object
            .get("stdio_buffer_limit_bytes")
            .and_then(Value::as_i64)
            .unwrap_or(ACP_DEFAULT_STDIO_BUFFER),
    }))
}

/// `PUT /api/acp/{runner_name}`。runner 定义按用户存在 `settings` 的
/// `acp_runners:user:{id}` 键里（Python 同键同结构）。
pub async fn put_acp_runner(
    State(state): State<AppState>,
    Path(runner_name): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let name = runner_name.trim().to_string();
    if name.is_empty() {
        return Err(bad_args("runner name cannot be empty"));
    }
    let runner = normalize_acp_runner(body_object(&body)?)?;
    let mut runners = acp_runners(&state)?;
    runners.insert(name, runner.clone());
    save_acp_runners(&state, &runners)?;
    Ok(Json(runner))
}

/// `DELETE /api/acp/{runner_name}`。内置 runner 不能删（403），未定义回 404。
pub async fn delete_acp_runner(
    State(state): State<AppState>,
    Path(runner_name): Path<String>,
) -> Result<StatusCode, ApiError> {
    let name = runner_name.trim().to_string();
    if ACP_BUILTIN_RUNNERS.contains(&name.as_str()) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            format!("built-in runner {name:?} cannot be deleted"),
        ));
    }
    let mut runners = acp_runners(&state)?;
    if runners.remove(&name).is_none() {
        return Err(not_found(format!("ACP runner {name:?} not found")));
    }
    save_acp_runners(&state, &runners)?;
    Ok(StatusCode::NO_CONTENT)
}

// ── 用户组 ──────────────────────────────────────────────────────────────────

/// `user_groups.py::_CUSTOM_GROUP_ID_RE`：3–64 位，字母数字开头结尾，中间可带
/// `_`/`-`。
fn valid_group_id(raw: &str) -> bool {
    let chars: Vec<char> = raw.chars().collect();
    if !(3..=64).contains(&chars.len()) {
        return false;
    }
    let alnum = |ch: char| ch.is_ascii_alphanumeric();
    alnum(chars[0])
        && alnum(chars[chars.len() - 1])
        && chars
            .iter()
            .all(|ch| alnum(*ch) || *ch == '_' || *ch == '-')
}

fn trimmed_or_none(object: &Map<String, Value>, key: &str) -> Option<String> {
    let value = object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

fn group_member_ids(conn: &rusqlite::Connection, group_id: &str) -> Result<Vec<i64>, ApiError> {
    let mut stmt = conn
        .prepare("SELECT user_id FROM user_group_member WHERE user_group_id = ?1 ORDER BY user_id")
        .map_err(db_err)?;
    let rows = stmt
        .query_map([group_id], |row| row.get::<_, i64>(0))
        .map_err(db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// `user_groups.py::_public` 的字段集（`access` 汇总本宿主还没有，省略）。
fn group_payload(state: &AppState, group_id: &str) -> Result<Option<Value>, ApiError> {
    let payload = state.db.with(|conn| {
        let row = conn
            .query_row(
                "SELECT user_group_id, name, description, enabled, avatar_icon, created_at,
                        updated_at FROM user_group WHERE user_group_id = ?1",
                [group_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<i64>>(3)?.unwrap_or(1) != 0,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, i64>(5)?,
                        row.get::<_, i64>(6)?,
                    ))
                },
            )
            .ok();
        let Some((group_id, name, description, enabled, avatar_icon, created_at, updated_at)) = row
        else {
            return Ok(None);
        };
        let member_ids = group_member_ids(conn, &group_id)
            .map_err(|err| hc_core::Error::new("DB_ERROR", err.message))?;
        let avatar_url = hc_db::avatars::url(
            conn,
            AVATAR_KIND_GROUP,
            &group_id,
            &format!("/api/user-groups/{group_id}/avatar"),
        )?;
        Ok(Some(json!({
            "user_group_id": group_id,
            "name": name,
            "description": description,
            "enabled": enabled,
            "avatar_icon": avatar_icon,
            "avatar_url": avatar_url,
            "member_count": member_ids.len(),
            "member_ids": member_ids,
            "created_at": created_at,
            "updated_at": updated_at,
        })))
    })?;
    Ok(payload)
}

/// `POST /api/user-groups`。真写 `user_group` 表；重名 409，自定义 id 冲突 409。
pub async fn create_user_group(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let object = body_object(&body)?;
    let name = text_field(object, "name");
    if name.is_empty() || name.chars().count() > 64 {
        return Err(bad_args("user group name is required (max 64 chars)"));
    }
    let description = trimmed_or_none(object, "description");
    if description
        .as_ref()
        .is_some_and(|text| text.chars().count() > 500)
    {
        return Err(bad_args("description must be at most 500 chars"));
    }
    let avatar_icon = trimmed_or_none(object, "avatar_icon");
    if avatar_icon
        .as_ref()
        .is_some_and(|icon| icon.chars().count() > 32)
    {
        return Err(bad_args("avatar_icon must be at most 32 chars"));
    }
    let group_id = match trimmed_or_none(object, "user_group_id") {
        Some(custom) if valid_group_id(&custom) => custom,
        Some(_) => {
            return Err(bad_args(
                "group id must be 3-64 chars of letters/digits/underscore/hyphen, \
                 starting and ending with a letter or digit",
            ))
        }
        None => hc_core::ids::new_ulid(),
    };
    let enabled = flag_field(object, "enabled", true);
    let (id_taken, name_taken) = state.db.with(|conn| {
        let id_taken = conn
            .query_row(
                "SELECT 1 FROM user_group WHERE user_group_id = ?1",
                [&group_id],
                |_| Ok(()),
            )
            .is_ok();
        let name_taken = conn
            .query_row("SELECT 1 FROM user_group WHERE name = ?1", [&name], |_| {
                Ok(())
            })
            .is_ok();
        Ok((id_taken, name_taken))
    })?;
    if id_taken {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "USER_GROUP_ID_TAKEN",
            "user group id already exists",
        ));
    }
    if name_taken {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "FORBIDDEN",
            "user group name is already in use",
        ));
    }
    state.db.with(|conn| {
        let now = hc_core::now_secs();
        conn.execute(
            "INSERT INTO user_group(user_group_id, name, description, created_at, updated_at,
              enabled, avatar_icon) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
            rusqlite::params![
                group_id,
                name,
                description,
                now,
                i64::from(enabled),
                avatar_icon
            ],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    let payload = group_payload(&state, &group_id)?
        .ok_or_else(|| not_found(format!("user group {group_id} not found")))?;
    Ok((StatusCode::CREATED, Json(payload)))
}

/// `PATCH /api/user-groups/{id}`。只有请求里出现的字段会被改。
pub async fn patch_user_group(
    State(state): State<AppState>,
    Path(group_id): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let object = body_object(&body)?;
    let mut assignments: Vec<String> = Vec::new();
    let mut params: Vec<SqlValue> = Vec::new();
    if let Some(raw) = object.get("name") {
        let name = raw.as_str().unwrap_or("").trim().to_string();
        if name.is_empty() || name.chars().count() > 64 {
            return Err(bad_args("user group name is required (max 64 chars)"));
        }
        assignments.push("name = ?".to_string());
        params.push(SqlValue::Text(name));
    }
    if object.contains_key("description") {
        let description = trimmed_or_none(object, "description");
        if description
            .as_ref()
            .is_some_and(|text| text.chars().count() > 500)
        {
            return Err(bad_args("description must be at most 500 chars"));
        }
        assignments.push("description = ?".to_string());
        params.push(match description {
            Some(text) => SqlValue::Text(text),
            None => SqlValue::Null,
        });
    }
    if let Some(enabled) = object.get("enabled").and_then(Value::as_bool) {
        assignments.push("enabled = ?".to_string());
        params.push(SqlValue::Integer(i64::from(enabled)));
    }
    if object.contains_key("avatar_icon") {
        let icon = trimmed_or_none(object, "avatar_icon");
        if icon.as_ref().is_some_and(|text| text.chars().count() > 32) {
            return Err(bad_args("avatar_icon must be at most 32 chars"));
        }
        assignments.push("avatar_icon = ?".to_string());
        params.push(match icon {
            Some(text) => SqlValue::Text(text),
            None => SqlValue::Null,
        });
    }
    let exists = state
        .db
        .with(|conn| Ok(group_payload_exists(conn, &group_id).is_some()))?;
    if !exists {
        return Err(not_found("user group not found"));
    }
    let renaming = assignments.iter().any(|item| item == "name = ?");
    if renaming {
        let name = params[0].clone();
        let conflict = state.db.with(|conn| {
            Ok(conn
                .query_row(
                    "SELECT 1 FROM user_group WHERE name = ?1 AND user_group_id <> ?2",
                    rusqlite::params![name, group_id],
                    |_| Ok(()),
                )
                .is_ok())
        })?;
        if conflict {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "FORBIDDEN",
                "user group name is already in use",
            ));
        }
    }
    if !assignments.is_empty() {
        assignments.push("updated_at = ?".to_string());
        params.push(SqlValue::Integer(hc_core::now_secs()));
        params.push(SqlValue::Text(group_id.clone()));
        state.db.with(|conn| {
            conn.execute(
                &format!(
                    "UPDATE user_group SET {} WHERE user_group_id = ?",
                    assignments.join(", ")
                ),
                rusqlite::params_from_iter(params.iter()),
            )
            .map_err(db_err)?;
            Ok(())
        })?;
    }
    group_payload(&state, &group_id)?
        .map(Json)
        .ok_or_else(|| not_found("user group not found"))
}

fn group_payload_exists(conn: &rusqlite::Connection, group_id: &str) -> Option<()> {
    conn.query_row(
        "SELECT 1 FROM user_group WHERE user_group_id = ?1",
        [group_id],
        |_| Ok(()),
    )
    .ok()
}

/// `DELETE /api/user-groups/{id}`。成员与资源授权行随外键级联删除，头像一并清掉。
pub async fn delete_user_group(
    State(state): State<AppState>,
    Path(group_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let removed = state.db.with(|conn| {
        let removed = conn
            .execute(
                "DELETE FROM user_group WHERE user_group_id = ?1",
                [&group_id],
            )
            .map_err(db_err)?;
        if removed > 0 {
            hc_db::avatars::delete(conn, AVATAR_KIND_GROUP, &group_id)?;
        }
        Ok(removed > 0)
    })?;
    if !removed {
        return Err(not_found("user group not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

// ── bridge：运行时绑定 ──────────────────────────────────────────────────────

/// `POST /api/bridge/probe`、`POST /api/bridge/connections/{id}/probe`。
/// 探测要真的登录对端 HappyClaw 并拉取专家列表。
pub async fn bridge_probe_unsupported() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "bridge probing logs in against the peer HappyClaw and lists its experts; \
         the Rust host ships no bridge client",
    ))
}

/// `POST/PATCH/DELETE /api/bridge/connections[...]`。连接行的凭据由 Python 侧
/// `bridge_manager` 封装（凭据加密 + 可选拨号），本宿主没有该运行时，
/// 列表也仍由 Python 宿主持有。
pub async fn bridge_connection_unsupported() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "bridge connection rows are owned by the Python host's bridge manager \
         (sealed credentials + link state); the Rust host has no bridge store",
    ))
}

/// `DELETE /api/bridge/connections/{id}/avatar`。头像挂在连接行上，没有连接行可挂。
pub async fn bridge_avatar_unsupported() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "bridge portraits belong to a bridge connection row; \
         the Rust host never creates one",
    ))
}

/// `POST /api/bridge/connections/{id}/connect|disconnect` 与浏览器会话 handoff：
/// 都要在活着的 Bridge WebSocket 上转发。
pub async fn bridge_runtime_unsupported() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "bridge actions are relayed over a live Bridge WebSocket to the peer; \
         the Rust host has no bridge runtime",
    ))
}

/// `GET /api/bridge/connections/{id}/agents|providers|knowledge-bases|browser/...`：
/// 这些都在已建立的 bridge 隧道里读对端。
pub async fn bridge_tunnel_unsupported() -> Result<Json<Value>, ApiError> {
    Err(unavailable(
        "this reads the peer through an established bridge tunnel; \
         the Rust host has no bridge runtime",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每个测试一个独立的临时 home，避免备份归档文件名（秒级时间戳）互相覆盖。
    fn test_state(tag: &str) -> AppState {
        let home = std::env::temp_dir().join(format!(
            "hc-admin-writes-{tag}-{}",
            hc_core::ids::new_ulid()
        ));
        let config = hc_core::Config::default()
            .with_bind(Some("127.0.0.1".to_string()), Some(0))
            .with_home(hc_core::PathLayout::new(home));
        AppState::in_memory(config).expect("in-memory app state")
    }

    fn error_code<T>(result: Result<T, ApiError>) -> (StatusCode, String) {
        let err = result.err().expect("expected an error");
        (err.status, err.code)
    }

    #[tokio::test]
    async fn backup_auto_settings_round_trip_and_run_writes_a_real_archive() {
        let state = test_state("backup-auto");
        let stored = put_backup_auto(
            State(state.clone()),
            Json(json!({
                "auto_enabled": true,
                "schedule": "cron:30 2 * * *",
                "retention_count": 3,
                "include_chats": false,
            })),
        )
        .await
        .expect("put auto settings")
        .0;
        assert_eq!(stored["ok"], true);
        assert_eq!(stored["auto_enabled"], true);
        assert_eq!(stored["schedule"], "cron:30 2 * * *");
        assert_eq!(stored["retention_count"], 3);
        // 未给出的勾选项按 Python 默认值，`scheduled` 是本宿主的真实状态。
        assert_eq!(stored["include_config"], true);
        assert_eq!(stored["include_chats"], false);
        assert_eq!(stored["scheduled"], false);

        let again = backup_auto_settings(json_setting(&state, BACKUP_AUTO_KEY).unwrap().as_ref());
        assert_eq!(again["retention_count"], 3);

        let run = run_backup_auto(State(state.clone()))
            .await
            .expect("run auto backup")
            .0;
        assert_eq!(run["ok"], true);
        let name = run["item"]["name"].as_str().expect("archive name");
        assert!(name.ends_with(".tar.gz"));
        assert!(run["item"]["size"].as_i64().unwrap_or(0) > 0);

        // retention=3 时不会删掉刚写好的这一份。
        let files = hc_ops::archive::list(state.config.layout.root()).expect("list");
        assert!(files.iter().any(|info| info.name == name));

        let bad_retention =
            error_code(put_backup_auto(State(state), Json(json!({ "retention_count": 0 }))).await);
        assert_eq!(bad_retention.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn admin_backup_aliases_delegate_to_ops() {
        let state = test_state("backup-alias");
        let created = admin_backup_create(State(state.clone()), None)
            .await
            .expect("create backup")
            .0;
        assert_eq!(created["ok"], true);
        let name = created["item"]["name"]
            .as_str()
            .expect("archive name")
            .to_string();

        let home = state.config.layout.root();
        let path = hc_ops::archive::resolve_path(home, &name).expect("resolve");
        let bytes = std::fs::read(&path).expect("read archive");
        let imported = admin_backup_import(
            State(state.clone()),
            Query(HashMap::from([("filename".to_string(), name.clone())])),
            Body::from(bytes),
        )
        .await
        .expect("import archive")
        .0;
        assert_eq!(imported["name"], name);
        assert_eq!(imported["ok"], true);

        let garbage = admin_backup_import(
            State(state.clone()),
            Query(HashMap::from([(
                "filename".to_string(),
                "broken.tar.gz".to_string(),
            )])),
            Body::from(b"not a tarball".to_vec()),
        )
        .await
        .expect("import garbage")
        .0;
        assert_eq!(garbage["ok"], false);
        assert!(!garbage["errors"].as_array().unwrap().is_empty());

        // restore 需要真归档：刚创建的那一份可以恢复。
        let restored = admin_backup_restore(
            State(state.clone()),
            Path(name.clone()),
            Some(Json(ops::RestoreBody {
                restore_config: false,
            })),
        )
        .await
        .expect("restore")
        .0;
        assert_eq!(restored["name"], name);

        assert_eq!(
            admin_backup_delete(State(state.clone()), Path(name.clone()))
                .await
                .expect("delete"),
            StatusCode::NO_CONTENT
        );
        let missing = error_code(admin_backup_delete(State(state), Path(name)).await);
        assert_eq!(missing.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn security_policy_put_merges_known_fields_only() {
        let state = test_state("security");
        let patched = put_security_policy(
            State(state.clone()),
            Json(json!({
                "hitl": { "enabled": true, "unknown_field": 1 },
                "skill_scan": { "mode": "block" },
                "nonsense": { "x": 1 },
            })),
        )
        .await
        .expect("put policy")
        .0;
        assert_eq!(patched["hitl"]["enabled"], true);
        // 未给出的字段保持默认值，未知字段/段落被丢弃。
        assert_eq!(
            patched["hitl"]["allowed_decisions"],
            json!(["approve", "reject"])
        );
        assert_eq!(patched["skill_scan"]["mode"], "block");
        assert_eq!(patched["pii"]["strategy"], "mask");
        assert!(patched.get("nonsense").is_none());
        assert!(patched["hitl"].get("unknown_field").is_none());

        let read_back = admin_misc::security_policy(State(state.clone()))
            .await
            .expect("get policy")
            .0;
        assert_eq!(read_back["skill_scan"]["mode"], "block");

        let rejected =
            error_code(put_security_policy(State(state), Json(json!({ "hitl": true }))).await);
        assert_eq!(rejected.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn tool_guard_rule_writes_are_explicit_501() {
        for (status, code) in [
            error_code(put_tool_guard_rules_raw().await),
            error_code(reset_tool_guard_rules().await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[tokio::test]
    async fn langfuse_put_round_trips_without_echoing_the_secret() {
        let state = test_state("langfuse");
        let saved = put_langfuse(
            State(state.clone()),
            Json(json!({
                "enabled": true,
                "public_key": "pk-lf-1",
                "host": "https://cloud.langfuse.com",
                "secret_key": "sk-lf-1",
            })),
        )
        .await
        .expect("put langfuse")
        .0;
        assert_eq!(saved["enabled"], true);
        assert_eq!(saved["public_key"], "pk-lf-1");
        assert_eq!(saved["host"], "https://cloud.langfuse.com");
        assert_eq!(saved["secret_key_set"], true);
        assert_eq!(saved["configured"], true);
        assert!(saved.get("secret_key").is_none());

        // 省略 secret_key 保留旧值。
        let kept = put_langfuse(
            State(state.clone()),
            Json(json!({ "enabled": true, "public_key": "pk-lf-2", "host": "" })),
        )
        .await
        .expect("put langfuse again")
        .0;
        assert_eq!(kept["public_key"], "pk-lf-2");
        assert_eq!(kept["secret_key_set"], true);
        assert_eq!(kept["configured"], true);

        let (status, code) = error_code(test_langfuse().await);
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(code, "HOST_NOT_IMPLEMENTED");
    }

    #[tokio::test]
    async fn media_generation_put_keeps_api_keys_write_only() {
        let state = test_state("media");
        let saved = put_media_generation(
            State(state.clone()),
            Json(json!({
                "enabled": true,
                "providers": [{
                    "id": "ark",
                    "provider": "volcengine",
                    "display_name": "Volcengine",
                    "base_url": "https://ark.example/api/v3",
                    "image_model": "img-1",
                    "video_model": "vid-1",
                    "api_key": "key-1",
                }],
                "default_image_provider": "ark",
            })),
        )
        .await
        .expect("put media")
        .0;
        assert_eq!(saved["enabled"], true);
        assert_eq!(saved["providers"][0]["api_key_set"], true);
        assert_eq!(saved["providers"][0]["configured"], true);
        assert!(saved["providers"][0].get("api_key").is_none());
        assert_eq!(saved["default_image_provider"], "ark");
        assert_eq!(saved["configured"], true);
        // 视频路由未指定：整体仍然因为图像路由可用而 configured。
        assert_eq!(saved["default_video_provider"], Value::Null);

        // 第二次提交不带 api_key → 保留已存的 key。
        let kept = put_media_generation(
            State(state.clone()),
            Json(json!({
                "enabled": true,
                "providers": [{
                    "id": "ark",
                    "provider": "volcengine",
                    "display_name": "Volcengine",
                    "base_url": "https://ark.example/api/v3",
                    "image_model": "img-2",
                }],
                "default_image_provider": "ark",
            })),
        )
        .await
        .expect("put media again")
        .0;
        assert_eq!(kept["providers"][0]["api_key_set"], true);
        assert_eq!(kept["providers"][0]["image_model"], "img-2");

        // clear_api_key 删掉存下的密钥，configured 随之变 false。
        let cleared = put_media_generation(
            State(state.clone()),
            Json(json!({
                "enabled": true,
                "providers": [{
                    "id": "ark",
                    "provider": "volcengine",
                    "clear_api_key": true,
                }],
                "default_image_provider": "ark",
            })),
        )
        .await
        .expect("clear key")
        .0;
        assert_eq!(cleared["providers"][0]["api_key_set"], false);
        assert_eq!(cleared["configured"], false);
        let stored = json_setting(&state, MEDIA_CONFIG_KEY).unwrap().unwrap();
        assert_eq!(stored["version"], 2);
        assert!(stored["providers"][0].get("api_key_set").is_none());

        let too_many: Vec<Value> = (0..9)
            .map(|index| json!({ "id": format!("p{index}") }))
            .collect();
        let rejected = error_code(
            put_media_generation(State(state.clone()), Json(json!({ "providers": too_many })))
                .await,
        );
        assert_eq!(rejected.0, StatusCode::BAD_REQUEST);
        let empty_enabled = error_code(
            put_media_generation(
                State(state),
                Json(json!({ "enabled": true, "providers": [] })),
            )
            .await,
        );
        assert_eq!(empty_enabled.0, StatusCode::BAD_REQUEST);

        let (status, code) = error_code(test_media_generation().await);
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(code, "HOST_NOT_IMPLEMENTED");
    }

    #[tokio::test]
    async fn tls_operations_report_the_missing_listener() {
        for (status, code) in [
            error_code(tls_preflight().await),
            error_code(tls_issue().await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[tokio::test]
    async fn voice_provider_crud_uses_the_real_table() {
        let state = test_state("voice");
        let (status, Json(created)) = create_voice_provider(
            State(state.clone()),
            Json(json!({
                "name": "edge-tts",
                "kind": "edge",
                "capability": "tts",
                "base_url": "https://edge.example",
                "api_key": "secret",
                "extra_json": "{\"voice\":\"zh-CN-Xiaoxiao\"}",
                "note": "test",
            })),
        )
        .await
        .expect("create provider");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["name"], "edge-tts");
        assert_eq!(created["enabled"], true);
        assert_eq!(created["extra"]["voice"], "zh-CN-Xiaoxiao");
        let provider_id = created["id"].as_i64().expect("id");

        let duplicate = error_code(
            create_voice_provider(
                State(state.clone()),
                Json(json!({ "name": "edge-tts", "kind": "edge", "capability": "tts" })),
            )
            .await,
        );
        assert_eq!(duplicate.0, StatusCode::CONFLICT);
        assert_eq!(duplicate.1, "PROVIDER_NAME_TAKEN");

        let patched = patch_voice_provider(
            State(state.clone()),
            Path(provider_id),
            Json(json!({ "note": "updated", "enabled": false })),
        )
        .await
        .expect("patch provider")
        .0;
        assert_eq!(patched["note"], "updated");
        assert_eq!(patched["enabled"], false);
        assert_eq!(patched["kind"], "edge");

        let missing = error_code(
            patch_voice_provider(
                State(state.clone()),
                Path(9999),
                Json(json!({ "note": "x" })),
            )
            .await,
        );
        assert_eq!(missing.0, StatusCode::NOT_FOUND);

        assert_eq!(
            delete_voice_provider(State(state.clone()), Path(provider_id))
                .await
                .expect("delete"),
            StatusCode::NO_CONTENT
        );
        let gone = error_code(delete_voice_provider(State(state.clone()), Path(provider_id)).await);
        assert_eq!(gone.0, StatusCode::NOT_FOUND);

        for (status, code) in [
            error_code(test_voice_provider().await),
            error_code(test_voice_configuration().await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[tokio::test]
    async fn active_voice_provider_cannot_be_deleted() {
        let state = test_state("voice-active");
        let (_, Json(created)) = create_voice_provider(
            State(state.clone()),
            Json(json!({ "name": "tencent", "kind": "tencent", "capability": "stt" })),
        )
        .await
        .expect("create provider");
        write_text_setting(&state, ACTIVE_STT_KEY, "tencent").expect("seed active");
        let refused = error_code(
            delete_voice_provider(State(state), Path(created["id"].as_i64().unwrap())).await,
        );
        assert_eq!(refused.0, StatusCode::BAD_REQUEST);
        assert_eq!(refused.1, "PROVIDER_REFERENCED");
    }

    #[tokio::test]
    async fn update_settings_patch_flips_stable_only() {
        let state = test_state("update");
        let patched =
            patch_update_settings(State(state.clone()), Json(json!({ "stable_only": false })))
                .await
                .expect("patch update settings")
                .0;
        assert_eq!(patched["stable_only"], false);
        assert_eq!(patched["current_version"], hc_core::version());
        assert_eq!(
            read_text_setting(&state, UPDATE_STABLE_ONLY_KEY)
                .unwrap()
                .as_deref(),
            Some("false")
        );

        let missing =
            error_code(patch_update_settings(State(state.clone()), Json(json!({}))).await);
        assert_eq!(missing.0, StatusCode::BAD_REQUEST);

        for (status, code) in [
            error_code(run_update_check().await),
            error_code(restart_update().await),
            error_code(upgrade_update().await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[tokio::test]
    async fn phone_access_stores_the_desired_values() {
        let state = test_state("phone");
        let off = put_phone_access(State(state.clone()), Json(json!({ "enabled": false })))
            .await
            .expect("disable phone access")
            .0;
        assert_eq!(off["enabled"], false);
        assert_eq!(off["bind_host"], LOOPBACK_BIND_HOST);
        assert_eq!(
            off["urls"],
            json!([format!("http://127.0.0.1:{}", state.config.port)])
        );
        assert_eq!(off["restart_required"], false);

        let on = put_phone_access(
            State(state.clone()),
            Json(json!({ "enabled": true, "regenerate_token": true })),
        )
        .await
        .expect("enable phone access")
        .0;
        assert_eq!(on["enabled"], true);
        assert_eq!(on["bind_host"], LAN_BIND_HOST);
        assert_eq!(on["restart_required"], true);
        let token = on["token"].as_str().expect("token").to_string();
        assert!(token.len() >= 32);
        assert_eq!(
            read_text_setting(&state, PHONE_ACCESS_KEY)
                .unwrap()
                .is_some(),
            true
        );

        let rotated = rotate_phone_token(State(state.clone()))
            .await
            .expect("rotate token")
            .0;
        let rotated_token = rotated["token"].as_str().expect("token");
        assert_ne!(rotated_token, token);
        assert_eq!(rotated["enabled"], true);

        // 再次 PUT 不带 token 字段 → 保留最近一次轮换的 token。
        let kept = put_phone_access(State(state.clone()), Json(json!({})))
            .await
            .expect("keep token")
            .0;
        assert_eq!(kept["token"], rotated_token);

        let stored = json_setting(&state, PHONE_ACCESS_KEY).unwrap().unwrap();
        assert_eq!(stored["bind_host"], LAN_BIND_HOST);
        assert_eq!(stored["token"], rotated_token);
    }

    #[tokio::test]
    async fn acp_runners_land_in_the_python_settings_key() {
        let state = test_state("acp");
        let saved = put_acp_runner(
            State(state.clone()),
            Path("my-runner".to_string()),
            Json(json!({ "enabled": true, "command": "my-acp", "args": ["serve"] })),
        )
        .await
        .expect("put runner")
        .0;
        assert_eq!(saved["command"], "my-acp");
        assert_eq!(saved["args"], json!(["serve"]));
        assert_eq!(saved["tool_parse_mode"], "update_detail");
        assert_eq!(saved["stdio_buffer_limit_bytes"], ACP_DEFAULT_STDIO_BUFFER);

        let key = format!("{ACP_RUNNERS_PREFIX}{}", state.owner.id);
        let stored = json_setting(&state, &key).unwrap().unwrap();
        assert_eq!(stored["runners"]["my-runner"]["command"], "my-acp");

        // 更新同名 runner 只覆盖那一条。
        let updated = put_acp_runner(
            State(state.clone()),
            Path("my-runner".to_string()),
            Json(json!({ "command": "my-acp-2", "tool_parse_mode": "call_detail" })),
        )
        .await
        .expect("put runner again")
        .0;
        assert_eq!(updated["command"], "my-acp-2");
        assert_eq!(updated["tool_parse_mode"], "call_detail");

        let bad_mode = error_code(
            put_acp_runner(
                State(state.clone()),
                Path("broken".to_string()),
                Json(json!({ "tool_parse_mode": "nope" })),
            )
            .await,
        );
        assert_eq!(bad_mode.0, StatusCode::BAD_REQUEST);

        let builtin =
            error_code(delete_acp_runner(State(state.clone()), Path("codex".to_string())).await);
        assert_eq!(builtin.0, StatusCode::FORBIDDEN);
        let unknown =
            error_code(delete_acp_runner(State(state.clone()), Path("missing".to_string())).await);
        assert_eq!(unknown.0, StatusCode::NOT_FOUND);
        assert_eq!(
            delete_acp_runner(State(state), Path("my-runner".to_string()))
                .await
                .expect("delete runner"),
            StatusCode::NO_CONTENT
        );
    }

    #[tokio::test]
    async fn user_groups_are_real_rows() {
        let state = test_state("groups");
        let (status, Json(created)) = create_user_group(
            State(state.clone()),
            Json(json!({
                "name": "设计组",
                "user_group_id": "design-team",
                "description": "  ",
            })),
        )
        .await
        .expect("create group");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(created["user_group_id"], "design-team");
        assert_eq!(created["name"], "设计组");
        assert_eq!(created["description"], Value::Null);
        assert_eq!(created["enabled"], true);
        assert_eq!(created["member_count"], 0);
        assert_eq!(created["member_ids"], json!([]));
        assert_eq!(created["avatar_url"], Value::Null);

        let duplicate_id = error_code(
            create_user_group(
                State(state.clone()),
                Json(json!({ "name": "另一个", "user_group_id": "design-team" })),
            )
            .await,
        );
        assert_eq!(duplicate_id.0, StatusCode::CONFLICT);
        assert_eq!(duplicate_id.1, "USER_GROUP_ID_TAKEN");

        let duplicate_name = error_code(
            create_user_group(State(state.clone()), Json(json!({ "name": "设计组" }))).await,
        );
        assert_eq!(duplicate_name.0, StatusCode::CONFLICT);

        let bad_id = error_code(
            create_user_group(
                State(state.clone()),
                Json(json!({ "name": "坏 id", "user_group_id": "-bad-" })),
            )
            .await,
        );
        assert_eq!(bad_id.0, StatusCode::BAD_REQUEST);

        let patched = patch_user_group(
            State(state.clone()),
            Path("design-team".to_string()),
            Json(json!({ "name": "体验组", "description": "负责界面", "enabled": false })),
        )
        .await
        .expect("patch group")
        .0;
        assert_eq!(patched["name"], "体验组");
        assert_eq!(patched["description"], "负责界面");
        assert_eq!(patched["enabled"], false);

        let still_there = group_payload(&state, "design-team").unwrap().unwrap();
        assert_eq!(still_there["name"], "体验组");

        let missing = error_code(
            patch_user_group(
                State(state.clone()),
                Path("nope".to_string()),
                Json(json!({ "name": "x" })),
            )
            .await,
        );
        assert_eq!(missing.0, StatusCode::NOT_FOUND);

        assert_eq!(
            delete_user_group(State(state.clone()), Path("design-team".to_string()))
                .await
                .expect("delete group"),
            StatusCode::NO_CONTENT
        );
        assert!(group_payload(&state, "design-team").unwrap().is_none());
        let gone =
            error_code(delete_user_group(State(state), Path("design-team".to_string())).await);
        assert_eq!(gone.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn bridge_writes_report_the_missing_bridge_runtime() {
        for (status, code) in [
            error_code(bridge_probe_unsupported().await),
            error_code(bridge_connection_unsupported().await),
            error_code(bridge_avatar_unsupported().await),
            error_code(bridge_runtime_unsupported().await),
            error_code(bridge_tunnel_unsupported().await),
        ] {
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(code, "HOST_NOT_IMPLEMENTED");
        }
    }

    #[test]
    fn router_merges_without_conflicting_paths() {
        // 构建合并后的应用：与 lib.rs 的其它路由表有同名路径时会 panic。
        let app = crate::build_router(AppState::for_tests());
        drop(app);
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
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        let payload = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    /// 该面的方法+路径在合并后的应用上真的有挂载（不只是 handler 可调用）。
    #[tokio::test]
    async fn routes_are_mounted_on_the_merged_app() {
        let app = crate::build_router(test_state("mounted"));

        let (status, body) = call(
            &app,
            "PUT",
            "/api/admin/security",
            Some(json!({ "hitl": { "enabled": true } })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert_eq!(body["hitl"]["enabled"], true);

        let (status, body) = call(&app, "POST", "/api/bridge/probe", None).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(body["error"]["code"], "HOST_NOT_IMPLEMENTED");

        let (status, _) = call(&app, "DELETE", "/api/admin/backup/files/nope.tar.gz", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, body) = call(
            &app,
            "PATCH",
            "/api/update/settings",
            Some(json!({ "stable_only": true })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert_eq!(body["stable_only"], true);

        let (status, body) = call(&app, "POST", "/api/phone-access/token", None).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert!(!body["token"].as_str().expect("token").is_empty());

        let (status, body) = call(
            &app,
            "POST",
            "/api/user-groups",
            Some(json!({ "name": "端到端组" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "body={body}");
        let group_id = body["user_group_id"]
            .as_str()
            .expect("user_group_id")
            .to_string();
        let (status, _) = call(
            &app,
            "DELETE",
            &format!("/api/user-groups/{group_id}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        let (status, _) = call(
            &app,
            "PUT",
            "/api/acp/e2e-runner",
            Some(json!({ "command": "acp" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = call(&app, "DELETE", "/api/acp/e2e-runner", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        let (status, body) = call(
            &app,
            "POST",
            "/api/admin/voice/providers",
            Some(json!({ "name": "e2e", "kind": "edge", "capability": "tts" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "body={body}");
        let provider_id = body["id"].as_i64().expect("provider id");
        let (status, _) = call(
            &app,
            "DELETE",
            &format!("/api/admin/voice/providers/{provider_id}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        // 运行时绑定的写面一律显式 501（不是 404，也不是假成功）。
        for (method, uri) in [
            ("POST", "/api/admin/tls/preflight"),
            ("POST", "/api/admin/tls/issue"),
            ("POST", "/api/admin/media-generation/test"),
            ("POST", "/api/admin/observability/langfuse/test"),
            ("PUT", "/api/admin/security/tool-guard/rules/raw"),
            ("POST", "/api/admin/security/tool-guard/rules/reset"),
            ("POST", "/api/admin/voice/providers/test-configuration"),
            ("POST", "/api/update/check"),
            ("POST", "/api/update/restart"),
            ("POST", "/api/update/upgrade"),
            ("POST", "/api/bridge/connections"),
            ("PATCH", "/api/bridge/connections/bridge-1"),
            ("DELETE", "/api/bridge/connections/bridge-1"),
            ("DELETE", "/api/bridge/connections/bridge-1/avatar"),
            ("POST", "/api/bridge/connections/bridge-1/connect"),
            ("POST", "/api/bridge/connections/bridge-1/disconnect"),
            ("POST", "/api/bridge/connections/bridge-1/probe"),
            (
                "POST",
                "/api/bridge/connections/bridge-1/browser/sessions/s-1/handoff",
            ),
            ("GET", "/api/bridge/connections/bridge-1/agents"),
            ("GET", "/api/bridge/connections/bridge-1/browser/env-status"),
            ("GET", "/api/bridge/connections/bridge-1/knowledge-bases"),
            (
                "GET",
                "/api/bridge/connections/bridge-1/knowledge-bases/capability",
            ),
            (
                "GET",
                "/api/bridge/connections/bridge-1/providers/active-model",
            ),
            ("GET", "/api/bridge/connections/bridge-1/providers/resolved"),
        ] {
            let (status, body) = call(&app, method, uri, None).await;
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{method} {uri}");
            assert_eq!(body["error"]["code"], "HOST_NOT_IMPLEMENTED", "{uri}");
        }
    }
}
