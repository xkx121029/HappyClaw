//! 管理面其余只读状态：安全策略、媒体生成、浏览器、桌面、ACP、设备链路、
//! 配置开关、版本、更新、技能包。
//!
//! 形状照抄 Python 宿主（`http://127.0.0.1:8088`）同路径的响应：
//! `api/routers/security.py`、`media_generation.py`、`browser/env.py`、
//! `browser/harness.py`、`desktop/status.py`、`acp.py`、`device_link.py`、
//! `update.py`、`skill_packages.py`。
//!
//! 本宿主没有的东西一律回答真实的空/禁用状态，不编造条目：
//!
//! * 媒体生成没有 provider 适配器 → `enabled: false`、`providers: []`、presets 为空；
//! * 没有 happyclaw-browser / Playwright → `env-status` 报“组件缺失”，会话为空；
//! * 没有桌面桥、没有 ACP runner 表、没有技能包库 → 各自的空集合；
//! * 没有升级任务 → `progress` 以 `status: "error"` 说明自更新不可用；
//! * 设备链路读的是真实的 `{home}/device-link/` 配对凭据，未配对即 `idle`。
//!
//! 安全策略读的是本宿主已在用的 `settings.security_policy` 行（见
//! `routes/settings.rs`），默认值来自 `happyclaw_harness.security.models`。

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `policy_store.py::_SETTINGS_KEY`。
const SECURITY_POLICY_KEY: &str = "security_policy";

/// `happyclaw_harness.security.models::DEFAULT_HITL_TOOLS`。
const DEFAULT_HITL_TOOLS: [&str; 5] = ["bash", "execute", "write_file", "edit_file", "delete"];

/// `happyclaw_harness.security.models::DEFAULT_SENSITIVE_PATHS`。
const DEFAULT_SENSITIVE_PATHS: [&str; 8] = [
    "/etc/**",
    "/root/**",
    "/var/run/**",
    "/home/*/.ssh/**",
    "/home/*/.aws/**",
    "/**/.env",
    "/**/id_rsa",
    "/**/id_rsa.pub",
];

/// `infra/agents/security/tool_guard_rules.py::display_path`。
const TOOL_GUARD_RULES_DISPLAY_PATH: &str =
    "~/.happyclaw/security/tool_guard/dangerous_shell_commands.yaml";

/// `infra/control/desktop/session.py::session_limit` 的默认上界。
const DESKTOP_SESSION_LIMIT: i64 = 3;

pub fn router() -> Router<AppState> {
    Router::new()
        // ── 安全策略（admin/security.py）────────────────────────────────────
        .route("/api/admin/security", get(security_policy))
        .route("/api/admin/security/defaults", get(security_defaults))
        .route(
            "/api/admin/security/tool-guard/rules",
            get(tool_guard_rules),
        )
        // ── 媒体生成（admin/media_generation.py）────────────────────────────
        .route("/api/admin/media-generation", get(media_generation))
        .route(
            "/api/admin/media-generation/presets",
            get(media_generation_presets),
        )
        // ── 浏览器（browser/env.py、browser/harness.py）─────────────────────
        .route("/api/browser/env-status", get(browser_env_status))
        .route(
            "/api/browser/harness-sessions",
            get(browser_harness_sessions),
        )
        // ── 桌面 / ACP / 设备链路（desktop/、acp.py、device_link.py）────────
        .route("/api/desktop/status", get(desktop_status))
        .route("/api/acp", get(acp_runners))
        .route("/api/device-link/status", get(device_link_status))
        .route("/api/device-link/today", get(device_link_today))
        .route("/api/device-link/commands", get(device_link_commands))
        // ── 配置开关（channel.ts 的只读项）─────────────────────────────────
        .route("/api/config/show_thinking", get(show_thinking))
        .route("/api/config/show_tool_details", get(show_tool_details))
        .route("/api/config/channels/types", get(channel_types))
        .route("/api/config/channels/status", get(channel_status))
        // ── 版本与更新（update.py）─────────────────────────────────────────
        .route("/api/version", get(version_info))
        .route("/api/update/settings", get(update_settings))
        .route("/api/update/progress", get(update_progress))
        // ── 技能包（skill_packages.py）─────────────────────────────────────
        .route("/api/skill-packages", get(list_skill_packages))
        .route("/api/skill-packages/{package_id}", get(skill_package))
        .route(
            "/api/skill-packages/{package_id}/skills",
            get(skill_package_skills),
        )
}

// ── 安全策略 ────────────────────────────────────────────────────────────────

/// `SecurityPolicy.defaults()` 再按 `policy_store.py::_default_policy` 覆盖的两项。
fn default_policy() -> Value {
    json!({
        "hitl": {
            "enabled": false,
            "tools": "default",
            "allowed_decisions": ["approve", "reject"],
        },
        "filesystem": {
            "enabled": true,
            "rules": [{
                "operations": ["read", "write"],
                "paths": DEFAULT_SENSITIVE_PATHS,
                "mode": "deny",
            }],
        },
        "pii": {
            "enabled": true,
            "strategy": "mask",
            "surfaces": ["input", "output", "tool_results"],
        },
        "skill_scan": { "mode": "warn" },
        "tool_guard": { "enabled": true, "mode": "warn" },
    })
}

/// `SecurityPolicy.from_dict`：只覆盖已知字段，未知键丢弃，缺省字段保留默认值。
fn merge_policy(defaults: Value, stored: Option<Value>) -> Value {
    let mut policy = defaults;
    let Some(patch) = stored else {
        return policy;
    };
    let Some(patch) = patch.as_object() else {
        return policy;
    };
    if let Some(target) = policy.as_object_mut() {
        for (section, stored_value) in patch {
            let Value::Object(stored_fields) = stored_value else {
                continue;
            };
            let Some(Value::Object(default_fields)) = target.get_mut(section) else {
                continue;
            };
            for (field, value) in stored_fields {
                if default_fields.contains_key(field) {
                    default_fields.insert(field.clone(), value.clone());
                }
            }
        }
    }
    policy
}

/// `GET /api/admin/security`。Python 读 `settings.security_policy` 后按默认值补齐，
/// 本宿主用同一张 `settings` 表、同一个键。
pub async fn security_policy(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, SECURITY_POLICY_KEY))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    Ok(Json(merge_policy(default_policy(), stored)))
}

/// `i18n/domains/tools.py::hitl_tool_catalog`。标签来自内嵌的 `tools.*` 目录；
/// Python 还会按已安装的 harness 工具过滤，本宿主没有工具注册表，因此发布整份标签。
fn hitl_tool_catalog() -> Vec<Value> {
    let zh = crate::i18n::tool_labels("zh");
    let en = crate::i18n::tool_labels("en");
    zh.iter()
        .map(|(name, label_zh)| {
            json!({
                "name": name,
                "label_zh": label_zh,
                "label_en": en.get(name).cloned().unwrap_or_else(|| name.clone()),
            })
        })
        .collect()
}

/// `GET /api/admin/security/defaults`。HITL 工具清单是 harness 的固定默认值；
/// 命令守卫规则由 Python 侧的 YAML 规则库提供，本宿主没有该库，规则列表为空。
pub async fn security_defaults() -> Json<Value> {
    Json(json!({
        "hitl_tools": DEFAULT_HITL_TOOLS,
        "hitl_tool_catalog": hitl_tool_catalog(),
        "tool_guard_rules": [],
    }))
}

/// `GET /api/admin/security/tool-guard/rules`。本宿主不跑命令守卫引擎，
/// 因此规则数真实为 0；`path` 保持 Python 的展示路径，便于前端显示规则文件位置。
pub async fn tool_guard_rules() -> Json<Value> {
    Json(json!({
        "rules": [],
        "path": TOOL_GUARD_RULES_DISPLAY_PATH,
        "rule_count": 0,
    }))
}

// ── 媒体生成 ────────────────────────────────────────────────────────────────

/// `GET /api/admin/media-generation`。本宿主没有任何图像/视频 provider 适配器，
/// 所以是真正的未启用状态（字段与 `MediaGenerationSettingsResponse` 一致）。
pub async fn media_generation(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    // `admin_writes::put_media_generation` 把配置写在 `media_generation_config_v2`，
    // 密钥单独存 `media_generation_credentials_v2`；这里只报是否已配置，绝不回显密钥。
    let config = state
        .db
        .with(|conn| hc_db::settings::get(conn, "media_generation_config_v2"))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or_else(|| json!({}));
    let credentials = state
        .db
        .with(|conn| hc_db::settings::get(conn, "media_generation_credentials_v2"))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or_else(|| json!({}));
    let providers: Vec<Value> = config
        .get("providers")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
                    let mut out = row.clone();
                    if let Some(object) = out.as_object_mut() {
                        object.insert(
                            "api_key_set".into(),
                            json!(credentials
                                .get(id)
                                .and_then(Value::as_str)
                                .map(|key| !key.trim().is_empty())
                                .unwrap_or(false)),
                        );
                    }
                    out
                })
                .collect()
        })
        .unwrap_or_default();
    let enabled = config
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let configured = enabled && !providers.is_empty();
    Ok(Json(json!({
        "enabled": enabled,
        "providers": providers,
        "default_image_provider": config.get("default_image_provider").cloned().unwrap_or(Value::Null),
        "default_video_provider": config.get("default_video_provider").cloned().unwrap_or(Value::Null),
        "configured": configured,
    })))
}

/// `GET /api/admin/media-generation/presets`。preset 目录描述的是 Python 侧的
/// 三家 provider 适配器；本宿主一个都没有，因此返回空目录而不是可选项。
pub async fn media_generation_presets() -> Json<Value> {
    Json(json!([]))
}

// ── 浏览器 ──────────────────────────────────────────────────────────────────

/// `GET /api/browser/env-status`（`browser/env.py::_probe_env`）。本宿主没有
/// happyclaw-browser / Playwright，走 Python 的 ImportError 分支：字段齐全、
/// 提示组件缺失。
pub async fn browser_env_status() -> Json<Value> {
    Json(json!({
        "playwright": false,
        "browsers_ok": false,
        "harness_browser": false,
        "playwright_chromium": false,
        "chrome_path": null,
        "chrome_source": null,
        "needs_enable": false,
        "error": "playwright not installed: the Rust host does not ship happyclaw-browser",
        "hint_zh": "当前安装缺少 Playwright 组件，远程浏览器功能不可用。",
    }))
}

/// `GET /api/browser/harness-sessions`。没有 harness 浏览器 profile，会话为空。
pub async fn browser_harness_sessions() -> Json<Value> {
    Json(json!({
        "ok": true,
        "environment": "headless-server",
        "sessions": [],
    }))
}

// ── 桌面 / ACP ──────────────────────────────────────────────────────────────

/// `GET /api/desktop/status`（`desktop/status.py`）。本宿主没有桌面桥（无 VNC、
/// 无原生截图管道），因此 `setup_state` 是 `unsupported`，而不是假装 ready。
pub async fn desktop_status() -> Json<Value> {
    Json(json!({
        "ok": false,
        "desktop_supported": false,
        "setup_state": "unsupported",
        "platform": std::env::consts::OS,
        "display": null,
        "reason": "desktop bridge is not available in the Rust host",
        "install_script": "",
        "start_command": "",
        "geometry": "1920x1080",
        "permissions_needed": [],
        "vnc_localhost_only": null,
        "active_sessions": 0,
        "session_limit": DESKTOP_SESSION_LIMIT,
        "native_capture": false,
    }))
}

/// `GET /api/acp`（`acp.py`）。runner 表属于 Python 侧 harness 目录；本宿主没有
/// ACP 运行时，也没有随包分发的 runner 定义，所以是空表。
pub async fn acp_runners(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    // 与 `admin_writes::put_acp_runner` 同一把钥匙，写入后立即能读回。
    let key = format!("acp_runners:user:{}", state.owner.id);
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, &key))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|value| value.get("runners").cloned())
        .unwrap_or_else(|| json!({}));
    Ok(Json(json!({ "runners": stored })))
}

// ── 设备链路 ────────────────────────────────────────────────────────────────

/// `device_link.py::DeviceLinkManager.settings`：`{home}/device-link/settings.json`。
fn device_link_settings(state: &AppState) -> (String, i64) {
    let path = state
        .config
        .layout
        .root()
        .join("device-link")
        .join("settings.json");
    let raw = std::fs::read_to_string(path).ok();
    let value = raw.and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let host = value
        .as_ref()
        .and_then(|item| item.get("host"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let port = value
        .as_ref()
        .and_then(|item| item.get("port"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    (host, port)
}

/// `GET /api/device-link/status`。配对凭据与端点都是真实文件；本宿主没有链路
/// 客户端，所以最多报到 `unpaired`/`offline`，从不声称 `online`。
pub async fn device_link_status(State(state): State<AppState>) -> Json<Value> {
    let root = state.config.layout.root().join("device-link");
    let credentials_path = root.join("credentials.json");
    let (host, port) = device_link_settings(&state);
    let paired = credentials_path.is_file();
    let status = if paired { "offline" } else { "idle" };
    Json(json!({
        "status": status,
        "host": host,
        "port": port,
        "device_name": null,
        "device_fingerprint": null,
        "client_id": null,
        "connected_at": null,
        "last_heartbeat_at": null,
        "latency_ms": null,
        "current_action": null,
        "next_retry_at": null,
        "reason": null,
        "closed_by": null,
        "reconnect_count": 0,
        "commands_total": 0,
        "commands_failed": 0,
        "paired": paired,
        "credentials_path": credentials_path.to_string_lossy(),
        "recent_commands": [],
    }))
}

/// `today/collector.py::DEFAULT_CONFIG`——通知默认不采集、不落盘。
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

/// `GET /api/device-link/today`。本宿主没有 Today 采集器，快照是真实的空值，
/// 配置给出 Python 的默认值（前端据此渲染开关）。
pub async fn device_link_today(State(state): State<AppState>) -> Json<Value> {
    // `PUT /api/device-link/today`（`extra/platform_rest.rs`）写在同一个文件里，
    // 这里读回覆盖默认值；没有文件就是默认配置 + 空快照。
    let mut config = today_default_config();
    let path = state
        .config
        .layout
        .root()
        .join("device-link")
        .join("today-config.json");
    if let Ok(raw) = std::fs::read_to_string(&path) {
        if let Ok(Value::Object(stored)) = serde_json::from_str::<Value>(&raw) {
            if let Value::Object(target) = config.clone() {
                let mut merged = target;
                for (key, value) in stored {
                    if merged.contains_key(&key) {
                        merged.insert(key, value);
                    }
                }
                config = Value::Object(merged);
            }
        }
    }
    Json(json!({
        "config": config,
        "snapshot": {
            "updatedAt": 0,
            "day": "",
            "items": [],
            "permissions": {},
        },
    }))
}

/// `GET /api/device-link/commands`。命令目录是手机 App 的契约（`manager.catalog()`），
/// 本宿主没有设备链路客户端，因此目录为空。
pub async fn device_link_commands() -> Json<Value> {
    Json(json!({ "commands": [] }))
}

// ── 配置开关 ────────────────────────────────────────────────────────────────

/// 读布尔型设置：`settings` KV 里存的是 `"true"`/`"false"`（Python 的写法）。
fn bool_setting(state: &AppState, key: &str, fallback: bool) -> Result<bool, ApiError> {
    let raw = state.db.with(|conn| hc_db::settings::get(conn, key))?;
    Ok(match raw.as_deref() {
        Some("true") | Some("1") | Some("yes") => true,
        Some("false") | Some("0") | Some("no") => false,
        _ => fallback,
    })
}

/// `GET /api/config/show_thinking`（`channel.ts`）。Python 不再提供该路由，
/// 开关默认关闭；值仍从 `settings` KV 读取，写入方到来时无需改这里。
pub async fn show_thinking(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({
        "show_thinking": bool_setting(&state, "show_thinking", false)?,
    })))
}

/// `GET /api/config/show_tool_details`（`channel.ts`），同上，默认关闭。
pub async fn show_tool_details(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({
        "show_tool_details": bool_setting(&state, "show_tool_details", false)?,
    })))
}

/// `GET /api/config/channels/types`。渠道类型由 Python 的 gateway 注册，本宿主
/// 没有 IM 渠道实现，因此类型列表为空。
pub async fn channel_types() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/config/channels/status`。没有运行中的渠道，状态表为空。
pub async fn channel_status() -> Json<Value> {
    Json(json!({}))
}

// ── 版本与更新 ──────────────────────────────────────────────────────────────

/// `GET /api/version`（`dashboard/src/api/modules/root.ts`）。真实构建版本。
pub async fn version_info() -> Json<Value> {
    Json(json!({ "version": hc_core::version() }))
}

/// `GET /api/update/settings`。`stable_only` 存在 `settings.update.stable_only`
/// 里（`update.py::_STABLE_ONLY_KEY`），其余字段沿用 `/api/update/status`。
pub async fn update_settings(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let stable_only = bool_setting(&state, "update.stable_only", true)?;
    let mut payload = crate::routes::compat::update_status().await.0;
    payload["stable_only"] = json!(stable_only);
    Ok(Json(payload))
}

/// `GET /api/update/progress?task_id=…`。本宿主不提供自更新（`POST /update/upgrade`
/// 未挂载），任何 task_id 都只能得到一个明确的失败状态，而不是挂起的进度条。
pub async fn update_progress(Query(params): Query<HashMap<String, String>>) -> Json<Value> {
    Json(json!({
        "task_id": params.get("task_id").cloned().unwrap_or_default(),
        "status": "error",
        "stage": null,
        "percent": null,
        "new_version": null,
        "success": false,
        "error": "self-update is not available in the Rust host",
        "mirror_errors": null,
    }))
}

// ── 技能包 ──────────────────────────────────────────────────────────────────

/// `GET /api/skill-packages`。本宿主没有技能包库，列表为空（`writable_only`
/// 只影响过滤，不影响空集）。
pub async fn list_skill_packages() -> Json<Value> {
    Json(json!([]))
}

fn package_not_found(package_id: &str) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "SKILL_PACKAGE_NOT_FOUND",
        format!("skill package {package_id} not found"),
    )
}

/// `GET /api/skill-packages/{package_id}`。空库里的任何 id 都是 404。
pub async fn skill_package(Path(package_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(package_not_found(&package_id))
}

/// `GET /api/skill-packages/{package_id}/skills`，同上。
pub async fn skill_package_skills(Path(package_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(package_not_found(&package_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn security_reads_defaults_and_stored_overrides() {
        let state = AppState::for_tests();
        let policy = security_policy(State(state.clone()))
            .await
            .expect("security policy")
            .0;
        assert_eq!(policy["hitl"]["enabled"], false);
        assert_eq!(policy["hitl"]["tools"], "default");
        assert_eq!(
            policy["hitl"]["allowed_decisions"],
            json!(["approve", "reject"])
        );
        assert_eq!(policy["filesystem"]["enabled"], true);
        assert_eq!(policy["filesystem"]["rules"][0]["mode"], "deny");
        assert_eq!(
            policy["filesystem"]["rules"][0]["paths"]
                .as_array()
                .unwrap()
                .len(),
            8
        );
        assert_eq!(
            policy["pii"],
            json!({
                "enabled": true,
                "strategy": "mask",
                "surfaces": ["input", "output", "tool_results"],
            })
        );
        assert_eq!(policy["skill_scan"]["mode"], "warn");
        assert_eq!(
            policy["tool_guard"],
            json!({"enabled": true, "mode": "warn"})
        );

        state
            .db
            .with(|conn| {
                hc_db::settings::put(
                    conn,
                    SECURITY_POLICY_KEY,
                    r#"{"hitl":{"enabled":true},"unknown":{"x":1}}"#,
                )
            })
            .expect("seed security policy");
        let patched = security_policy(State(state))
            .await
            .expect("patched policy")
            .0;
        assert_eq!(patched["hitl"]["enabled"], true);
        // 未给出的字段仍是默认值，未知段落不进入响应。
        assert_eq!(
            patched["hitl"]["allowed_decisions"],
            json!(["approve", "reject"])
        );
        assert!(patched.get("unknown").is_none());
    }

    #[tokio::test]
    async fn security_defaults_and_guard_rules_are_explicit() {
        let defaults = security_defaults().await.0;
        assert_eq!(defaults["hitl_tools"], json!(DEFAULT_HITL_TOOLS));
        let catalog = defaults["hitl_tool_catalog"].as_array().expect("catalog");
        assert!(!catalog.is_empty());
        // 目录按工具名排序，标签取自内嵌的 `tools.*` 双语目录。
        let read_file = catalog
            .iter()
            .find(|item| item["name"] == "read_file")
            .expect("read_file catalog entry");
        assert_eq!(read_file["label_zh"], "读取文件");
        assert_eq!(read_file["label_en"], "Read file");
        assert_eq!(defaults["tool_guard_rules"], json!([]));

        let rules = tool_guard_rules().await.0;
        assert_eq!(rules["rules"], json!([]));
        assert_eq!(rules["rule_count"], 0);
        assert_eq!(rules["path"], TOOL_GUARD_RULES_DISPLAY_PATH);
    }

    #[tokio::test]
    async fn media_generation_reports_the_disabled_state() {
        let settings = media_generation(State(AppState::for_tests()))
            .await
            .expect("media")
            .0;
        assert_eq!(settings["enabled"], false);
        assert_eq!(settings["providers"], json!([]));
        assert_eq!(settings["default_image_provider"], Value::Null);
        assert_eq!(settings["configured"], false);
        assert_eq!(media_generation_presets().await.0, json!([]));
    }

    #[tokio::test]
    async fn browser_surfaces_report_the_missing_runtime() {
        let env = browser_env_status().await.0;
        assert_eq!(env["playwright"], false);
        assert_eq!(env["harness_browser"], false);
        assert_eq!(env["browsers_ok"], false);
        assert!(env["error"].as_str().unwrap().contains("playwright"));
        assert!(env["hint_zh"].as_str().unwrap().contains("Playwright"));

        let sessions = browser_harness_sessions().await.0;
        assert_eq!(sessions["ok"], true);
        assert_eq!(sessions["environment"], "headless-server");
        assert_eq!(sessions["sessions"], json!([]));
    }

    #[tokio::test]
    async fn desktop_and_acp_report_no_bridge() {
        let desktop = desktop_status().await.0;
        assert_eq!(desktop["desktop_supported"], false);
        assert_eq!(desktop["setup_state"], "unsupported");
        assert_eq!(desktop["platform"], std::env::consts::OS);
        assert_eq!(desktop["session_limit"], DESKTOP_SESSION_LIMIT);
        assert_eq!(desktop["permissions_needed"], json!([]));

        assert_eq!(
            acp_runners(State(AppState::for_tests()))
                .await
                .expect("acp")
                .0,
            json!({ "runners": {} })
        );
    }

    #[tokio::test]
    async fn device_link_reads_real_pairing_files() {
        let state = AppState::for_tests();
        let status = device_link_status(State(state.clone())).await.0;
        assert_eq!(status["status"], "idle");
        assert_eq!(status["paired"], false);
        assert_eq!(status["host"], "");
        assert_eq!(status["port"], 0);
        assert_eq!(status["recent_commands"], json!([]));
        assert!(status["credentials_path"]
            .as_str()
            .unwrap()
            .ends_with("credentials.json"));

        let today = device_link_today(State(AppState::for_tests())).await.0;
        assert_eq!(today["config"]["intervalSeconds"], 300);
        assert_eq!(today["config"]["notificationConsent"], false);
        assert_eq!(today["snapshot"]["items"], json!([]));
        assert_eq!(device_link_commands().await.0, json!({ "commands": [] }));
    }

    #[tokio::test]
    async fn config_flags_default_to_off_and_follow_the_settings_kv() {
        let state = AppState::for_tests();
        assert_eq!(
            show_thinking(State(state.clone()))
                .await
                .expect("thinking")
                .0,
            json!({ "show_thinking": false })
        );
        assert_eq!(
            show_tool_details(State(state.clone()))
                .await
                .expect("tool details")
                .0,
            json!({ "show_tool_details": false })
        );
        state
            .db
            .with(|conn| hc_db::settings::put(conn, "show_thinking", "true"))
            .expect("seed show_thinking");
        assert_eq!(
            show_thinking(State(state)).await.expect("thinking").0,
            json!({ "show_thinking": true })
        );

        assert_eq!(channel_types().await.0, json!([]));
        assert_eq!(channel_status().await.0, json!({}));
    }

    #[tokio::test]
    async fn version_and_update_surfaces_describe_this_host() {
        assert_eq!(
            version_info().await.0,
            json!({ "version": hc_core::version() })
        );

        let state = AppState::for_tests();
        let settings = update_settings(State(state.clone()))
            .await
            .expect("update settings")
            .0;
        assert_eq!(settings["stable_only"], true);
        assert_eq!(settings["current_version"], hc_core::version());
        state
            .db
            .with(|conn| hc_db::settings::put(conn, "update.stable_only", "false"))
            .expect("seed stable_only");
        let toggled = update_settings(State(state))
            .await
            .expect("update settings")
            .0;
        assert_eq!(toggled["stable_only"], false);

        let mut query = HashMap::new();
        query.insert("task_id".to_string(), "task-1".to_string());
        let progress = update_progress(Query(query)).await.0;
        assert_eq!(progress["task_id"], "task-1");
        assert_eq!(progress["status"], "error");
        assert_eq!(progress["success"], false);
        assert!(progress["error"].as_str().unwrap().contains("self-update"));
    }

    #[tokio::test]
    async fn skill_packages_are_empty_and_every_id_is_missing() {
        assert_eq!(list_skill_packages().await.0, json!([]));

        let err = skill_package(Path("pkg-1".to_string()))
            .await
            .expect_err("missing package");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert_eq!(err.code, "SKILL_PACKAGE_NOT_FOUND");
        assert!(!err.message.is_empty());

        let skills = skill_package_skills(Path("pkg-1".to_string()))
            .await
            .expect_err("missing package skills");
        assert_eq!(skills.status, StatusCode::NOT_FOUND);
        assert_eq!(skills.code, "SKILL_PACKAGE_NOT_FOUND");
    }
}
