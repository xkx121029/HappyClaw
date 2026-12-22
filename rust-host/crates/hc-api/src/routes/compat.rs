//! Read-only dashboard compatibility endpoints.
//!
//! The React dashboard fetches a few surfaces on first paint that this host has
//! not implemented yet (connector pairing, the Bao dispatch ledger, bridge
//! peers, self-update). Returning the empty/default state keeps the SPA usable
//! instead of showing 404-driven error banners; the data is owned by the Python
//! host and is *not* faked — an empty store is an empty store.
//!
//! Each handler documents which Python router it mirrors.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `GET /api/connector/pair/pending` (`api/routers/connector.py`).
pub async fn connector_pending() -> Json<Value> {
    Json(json!({ "ok": true, "requests": [] }))
}

/// `GET /api/bao/tasks` (`api/routers/bao/routes_tasks.py`).
pub async fn bao_tasks() -> Json<Value> {
    Json(json!({
        "updated_at": hc_core::now_secs(),
        "tasks": [],
        "retention": { "max_per_user": 200, "max_age_days": 30 },
    }))
}

/// `GET /api/bridge/connections` (`api/routers/bridge.py`).
pub async fn bridge_connections() -> Json<Value> {
    Json(json!([]))
}

fn update_payload() -> Value {
    json!({
        "current_version": hc_core::version(),
        "latest_version": null,
        "latest_any": null,
        "latest_stable": null,
        "description": null,
        "has_update": false,
        "is_editable": false,
        "service_mode": null,
        "desktop": false,
        "error": null,
        "error_code": null,
        "source": null,
        "last_check_time": hc_core::time::format_utc(hc_core::now_secs()),
        "release_notes": null,
        "stable_only": true,
        "latest_is_prerelease": false,
    })
}

/// `GET /api/update/status` (`api/routers/update.py`). Self-update is not wired
/// in this host (`README §未实现`), so the answer is "no update available".
pub async fn update_status() -> Json<Value> {
    Json(update_payload())
}

/// `GET /api/update/check` — release-manifest check is a Python-host feature.
pub async fn update_check() -> Json<Value> {
    Json(json!({
        "ok": true,
        "configured": false,
        "current_version": hc_core::version(),
        "channel": "stable",
        "latest_version": null,
        "has_update": false,
        "supported": false,
        "minimum_supported_version": null,
        "release_notes": null,
        "published_at": null,
        "product": "happyclaw",
        "artifacts": [],
    }))
}

// ── settings-shaped reads ────────────────────────────────────────────────────

/// `GET /api/cron/settings` (`api/routers/cron.py`) — the scheduler timezone.
pub async fn cron_settings(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "timezone": state.config.default_timezone }))
}

/// `GET /api/voice/active` (`api/routers/voice.py`). Both engines default to the
/// browser; only `active_stt_provider` is read from the settings KV.
pub async fn voice_active(State(state): State<AppState>) -> Json<Value> {
    let stt = state
        .db
        .with(|conn| hc_db::settings::get(conn, "active_stt_provider"))
        .ok()
        .flatten()
        .unwrap_or_else(|| "browser".to_string());
    Json(json!({
        "stt": stt,
        "tts": "browser",
        "stt_realtime": false,
    }))
}

/// `GET /api/channels/plugin-kinds` (`api/routers/channels.py`).
pub async fn channel_plugin_kinds() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/connector-instances` (`api/routers/connectors/instances.py`).
pub async fn connector_instances() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/slash/commands` (`api/routers/slash.py`). The command catalogue is
/// built by the Python runtime; this host parses slash commands itself and
/// exposes the same envelope with no entries.
pub async fn slash_commands() -> Json<Value> {
    Json(json!({ "origin": "ui", "commands": [] }))
}

// ── filesystem / phone access ───────────────────────────────────────────────

/// Existing drive roots, `C:/` style. Non-Windows hosts only have `/`.
fn drive_roots() -> Vec<String> {
    #[cfg(windows)]
    {
        let mut roots = Vec::new();
        for letter in b'C'..=b'Z' {
            let root = format!("{}:/", letter as char);
            if std::path::Path::new(&root).exists() {
                roots.push(root);
            }
        }
        if roots.is_empty() {
            roots.push("C:/".to_string());
        }
        roots
    }
    #[cfg(not(windows))]
    {
        vec!["/".to_string()]
    }
}

fn filesystem_payload(home: &std::path::Path) -> Value {
    let roots = drive_roots();
    let root = roots.first().cloned().unwrap_or_else(|| "C:/".to_string());
    json!({
        "default_root_dir": root,
        "tree_root": root,
        "browse_roots": roots,
        "default_workspace_dir": home.join("agents").to_string_lossy(),
        "jail_enforced": false,
        "in_container": false,
    })
}

/// `GET /api/filesystem/defaults` (`api/routers/filesystem.py`).
pub async fn filesystem_defaults(State(state): State<AppState>) -> Json<Value> {
    Json(filesystem_payload(state.config.layout.root()))
}

/// `GET /api/phone-access` (`api/routers/phone_access.py`). 监听地址由启动配置决定，
/// 期望值存在 `settings` 键 `phone_access`（`extra::admin_writes::put_phone_access`）。
pub async fn phone_access(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let expected = state
        .db
        .with(|conn| hc_db::settings::get(conn, "phone_access"))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    let host = expected
        .get("bind_host")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| state.config.bind_host.clone());
    let port = expected
        .get("port")
        .and_then(Value::as_i64)
        .unwrap_or(state.config.port as i64);
    let running_host = state.config.bind_host.clone();
    let running_port = state.config.port;
    let urls = vec![format!("http://{running_host}:{running_port}")];
    Ok(Json(json!({
        "enabled": state.config.bind_host != "127.0.0.1",
        "bind_host": host,
        "running_bind_host": running_host,
        "port": port,
        "token": "",
        "urls": urls,
        "restart_required": host != state.config.bind_host || port != state.config.port as i64,
        "managed_by_env": std::env::var("HAPPYCLAW_BIND_HOST").is_ok(),
        "config_path": state.config.layout.config().to_string_lossy(),
    })))
}

// ── admin read-only status ──────────────────────────────────────────────────

/// `GET /api/browser/record-replay/status` (`api/routers/browser/record_replay.py`).
pub async fn browser_record_replay_status() -> Json<Value> {
    Json(json!({
        "ok": false,
        "error": "Record daemon is not available in the Rust host",
        "active": null,
        "latestRecordingId": null,
    }))
}

/// `GET /api/admin/tls/status` (`api/routers/tls.py`). TLS termination is not
/// wired in this host, so the certificate view is the "nothing issued" state.
pub async fn admin_tls_status() -> Json<Value> {
    Json(json!({
        "tls": {
            "enabled": false,
            "mode": "",
            "domains": [],
            "issued_at": "",
            "expires_at": "",
            "acme_staging": false,
            "http_port": 80,
            "https_port": null,
            "dual_listeners": false,
            "cert_present": false,
        },
        "task": { "state": "idle", "domain": "", "error": "", "steps": [], "staging": false },
        "eligible": false,
        "issue_mode": null,
        "renewal": false,
    }))
}

/// `GET /api/admin/backup/list` (`api/routers/backup.py`): same archives as
/// `GET /api/backup/list`, wrapped in the `{dir, items}` envelope the admin page
/// polls.
pub async fn admin_backup_list(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let home = state.config.layout.root();
    let items: Vec<Value> = hc_ops::archive::list(home)?
        .into_iter()
        .map(|info| {
            json!({
                "name": info.name,
                "size": info.size,
                "modified_at": info.modified_at,
                "created_at": info.created_at,
                "includes_config": info.includes_config,
                "includes_workspaces": info.includes_workspaces,
                "includes_skill_packages": info.includes_skill_packages,
                "includes_plugins": info.includes_plugins,
                "includes_knowledge": info.includes_knowledge,
                "includes_chats": info.includes_chats,
            })
        })
        .collect();
    Ok(Json(json!({
        "dir": hc_ops::archive::backups_dir(home).to_string_lossy(),
        "items": items,
    })))
}

/// `GET /api/admin/backup/auto`. 读 `settings` 键 `backup.auto`（与
/// `extra::admin_writes::put_backup_auto` 同一把钥匙），没有记录时给禁用默认值。
pub async fn admin_backup_auto(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let mut payload = json!({
        "auto_enabled": false,
        "schedule": "cron:0 4 * * *",
        "retention_count": 7,
        "include_config": true,
        "include_workspaces": true,
        "include_skill_packages": true,
        "include_plugins": true,
        "include_knowledge": true,
        "include_chats": false,
        "scheduled": false,
    });
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, "backup.auto"))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    if let (Some(Value::Object(stored)), Value::Object(target)) = (stored, payload.clone()) {
        let mut merged = target;
        for (key, value) in stored {
            if merged.contains_key(&key) {
                merged.insert(key, value);
            }
        }
        payload = Value::Object(merged);
    }
    Ok(Json(payload))
}

/// `GET /api/admin/backup/status` — no in-flight backup in this process.
pub async fn admin_backup_status() -> Json<Value> {
    Json(json!({ "busy": false, "operation": null }))
}

/// `GET /api/admin/observability/langfuse` (`api/routers/observability.py`).
pub async fn admin_observability_langfuse(
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, "langfuse"))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    let enabled = stored
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let public_key = stored
        .get("public_key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let host = stored
        .get("host")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let secret_key_set = stored
        .get("secret_key")
        .and_then(Value::as_str)
        .map(|key| !key.trim().is_empty())
        .unwrap_or(false);
    let configured = enabled && !public_key.is_empty() && secret_key_set;
    Ok(Json(json!({
        "enabled": enabled,
        "public_key": public_key,
        "host": host,
        "secret_key_set": secret_key_set,
        "configured": configured,
    })))
}

// ── Bao mascot settings ─────────────────────────────────────────────────────

fn bao_settings_key(user_id: i64) -> String {
    format!("bao.settings.{user_id}")
}

fn bao_defaults() -> Map<String, Value> {
    json!({
        "proactive_muted": false,
        "name": "宝",
        "identity_set": false,
        "onboarding_done": false,
        "shape": "egg",
        "color": "cyan",
        "body_color": null,
        "eye_color": null,
        "follow_theme": false,
    })
    .as_object()
    .cloned()
    .expect("object literal")
}

fn bao_merge(stored: Option<Value>) -> Value {
    let mut payload = bao_defaults();
    if let Some(Value::Object(stored)) = stored {
        for (key, value) in stored {
            if payload.contains_key(&key) {
                payload.insert(key, value);
            }
        }
    }
    Value::Object(payload)
}

/// `GET /api/bao/settings` (`api/routers/bao/routes_chat.py`).
pub async fn bao_settings(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, &bao_settings_key(state.owner.id)))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    Ok(Json(bao_merge(stored)))
}

/// `PATCH /api/bao/settings` — merges the given fields and persists them.
pub async fn patch_bao_settings(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let Some(patch) = body.as_object() else {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "request body must be a JSON object",
        ));
    };
    let key = bao_settings_key(state.owner.id);
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, &key))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or_else(|| json!({}));
    let mut merged = stored.as_object().cloned().unwrap_or_default();
    for (field, value) in patch {
        merged.insert(field.clone(), value.clone());
    }
    state
        .db
        .with(|conn| hc_db::settings::put(conn, &key, &Value::Object(merged).to_string()))?;
    bao_settings(State(state)).await
}

// ── DSH compatibility layer ─────────────────────────────────────────────────

/// Slots the dashboard exposes to DSH-style plugins (`dsh_compat.py::HOST_SLOTS`).
const DSH_HOST_SLOTS: &[&str] = &[
    "home.sidebar",
    "chat.messages.top",
    "conversation.view",
    "conversation.input.left",
    "conversation.input.overlay",
    "settings.section",
    "settings.plugins.tab",
    "plugins.detail.section",
    "main",
    "main.conversation",
];

/// `GET /api/dsh-compat/status` (`api/routers/dsh_compat.py`). The Node plugin
/// host only runs inside the Python runtime, so the layer reports disabled with
/// no plugins instead of claiming a runtime it does not have.
pub async fn dsh_compat_status() -> Json<Value> {
    Json(json!({
        "enabled": false,
        "allow": [],
        "node": null,
        "host_slots": DSH_HOST_SLOTS,
        "plugins": [],
    }))
}

/// `GET /api/dsh-compat/slots` — the host slots plus the static slot map.
pub async fn dsh_compat_slots() -> Json<Value> {
    Json(json!({
        "host_slots": DSH_HOST_SLOTS,
        "map": {
            "sidebar.footer.action": "home.sidebar",
            "sidebar.panellist": "home.sidebar",
            "shell.overlay": "chat.messages.top",
            "conversation.header.leading": "chat.messages.top",
            "conversation.input.left": "conversation.input.left",
            "settings.section": "settings.section",
            "main": "main",
        },
    }))
}

// ── token usage / storage / experts ─────────────────────────────────────────

/// `GET /api/admin/usage/summary` and `/api/usage/summary`
/// (`api/routers/usage.py`). This host records no per-turn usage rows yet, so the
/// totals are genuinely zero; the window bounds are real.
pub async fn usage_summary(
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Json<Value> {
    let now = hc_core::now_secs();
    let window = params
        .get("window")
        .cloned()
        .unwrap_or_else(|| "last_30d".to_string());
    let granularity = params
        .get("granularity")
        .cloned()
        .unwrap_or_else(|| "by_day".to_string());
    Json(json!({
        "window": window,
        "granularity": granularity,
        "range_start": now - 30 * 24 * 3600,
        "range_end": now,
        "input_tokens": 0,
        "uncached_input_tokens": 0,
        "cache_read_tokens": 0,
        "cache_write_tokens": 0,
        "output_tokens": 0,
        "reasoning_tokens": 0,
        "total_tokens": 0,
        "model_calls": 0,
        "turns": 0,
        "avg_per_turn": 0,
        "cache_hit_percent": 0,
        "buckets": [],
    }))
}

/// `GET /api/storage-backends` (`api/routers/storage_backends.py`).
pub async fn storage_backends() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/experts/published` (`api/routers/experts.py`) — this host has no
/// expert marketplace rows.
pub async fn published_experts() -> Json<Value> {
    Json(json!([]))
}

// ── connector queues ────────────────────────────────────────────────────────

/// `GET /api/connector/replies` (`api/routers/connector.py`).
pub async fn connector_replies() -> Json<Value> {
    Json(json!({ "ok": true, "replies": [] }))
}

/// `GET /api/connector/devices` (`api/routers/connector.py`).
pub async fn connector_devices() -> Json<Value> {
    Json(json!({ "ok": true, "devices": [] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn empty_stores_report_their_python_shape() {
        assert_eq!(
            connector_pending().await.0,
            json!({ "ok": true, "requests": [] })
        );
        assert_eq!(bridge_connections().await.0, json!([]));
        let tasks = bao_tasks().await.0;
        assert_eq!(tasks["tasks"], json!([]));
        assert_eq!(tasks["retention"]["max_per_user"], 200);
        assert!(tasks["updated_at"].as_i64().unwrap_or(0) > 0);
    }

    #[tokio::test]
    async fn update_status_reports_no_update() {
        let status = update_status().await.0;
        assert_eq!(status["current_version"], hc_core::version());
        assert_eq!(status["has_update"], false);
        assert!(status["error"].is_null());
        let check = update_check().await.0;
        assert_eq!(check["configured"], false);
        assert_eq!(check["has_update"], false);
        assert_eq!(check["artifacts"], json!([]));
    }

    #[tokio::test]
    async fn static_status_payloads_match_python() {
        assert_eq!(channel_plugin_kinds().await.0, json!([]));
        assert_eq!(connector_instances().await.0, json!([]));
        assert_eq!(
            slash_commands().await.0,
            json!({ "origin": "ui", "commands": [] })
        );

        let replay = browser_record_replay_status().await.0;
        assert_eq!(replay["ok"], false);
        assert_eq!(replay["active"], Value::Null);

        let tls = admin_tls_status().await.0;
        assert_eq!(tls["tls"]["cert_present"], false);
        assert_eq!(tls["task"]["state"], "idle");

        let auto = admin_backup_auto(State(AppState::for_tests()))
            .await
            .expect("auto")
            .0;
        assert_eq!(auto["auto_enabled"], false);
        assert_eq!(auto["schedule"], "cron:0 4 * * *");
        assert_eq!(admin_backup_status().await.0["busy"], false);

        let dsh = dsh_compat_status().await.0;
        assert_eq!(dsh["enabled"], false);
        assert_eq!(dsh["plugins"], json!([]));
        assert_eq!(dsh["node"], Value::Null);
        assert_eq!(dsh["host_slots"].as_array().unwrap().len(), 10);
        let slots = dsh_compat_slots().await.0;
        assert_eq!(slots["host_slots"], dsh["host_slots"]);
        assert_eq!(slots["map"]["main"], "main");

        assert_eq!(storage_backends().await.0, json!([]));
        assert_eq!(published_experts().await.0, json!([]));
        assert_eq!(
            connector_replies().await.0,
            json!({ "ok": true, "replies": [] })
        );
        assert_eq!(
            connector_devices().await.0,
            json!({ "ok": true, "devices": [] })
        );
    }

    #[tokio::test]
    async fn usage_summary_reports_a_zero_window() {
        let payload = usage_summary(axum::extract::Query(std::collections::HashMap::new()))
            .await
            .0;
        assert_eq!(payload["window"], "last_30d");
        assert_eq!(payload["granularity"], "by_day");
        assert_eq!(payload["total_tokens"], 0);
        assert_eq!(payload["buckets"], json!([]));
        assert!(payload["range_end"].as_i64().unwrap() > payload["range_start"].as_i64().unwrap());
    }

    #[tokio::test]
    async fn state_backed_reads_use_the_running_config() {
        let state = AppState::for_tests();
        let tz = cron_settings(State(state.clone())).await.0;
        assert_eq!(tz["timezone"], state.config.default_timezone);

        let voice = voice_active(State(state.clone())).await.0;
        // Seeded by migration 001, same default the Python host reports.
        assert_eq!(voice["stt"], "browser");
        assert_eq!(voice["tts"], "browser");
        assert_eq!(voice["stt_realtime"], false);

        let fs = filesystem_defaults(State(state.clone())).await.0;
        assert_eq!(fs["jail_enforced"], false);
        assert_eq!(fs["in_container"], false);
        assert!(!fs["browse_roots"].as_array().unwrap().is_empty());
        assert!(fs["default_workspace_dir"]
            .as_str()
            .unwrap()
            .ends_with("agents"));

        let phone = phone_access(State(state.clone())).await.expect("phone").0;
        assert_eq!(phone["port"], state.config.port);
        assert_eq!(phone["urls"].as_array().unwrap().len(), 1);
        assert_eq!(phone["managed_by_env"], false);

        let langfuse = admin_observability_langfuse(State(state.clone()))
            .await
            .expect("langfuse")
            .0;
        assert_eq!(langfuse["enabled"], false);
        assert_eq!(langfuse["configured"], false);
        assert_eq!(langfuse["secret_key_set"], false);

        let backups = admin_backup_list(State(state)).await.expect("list").0;
        assert!(backups["dir"].as_str().unwrap().ends_with("backups"));
        assert!(backups["items"].is_array());
    }

    #[tokio::test]
    async fn bao_settings_start_at_their_defaults_and_round_trip() {
        let state = AppState::for_tests();
        let initial = bao_settings(State(state.clone())).await.expect("get").0;
        assert_eq!(initial["name"], "宝");
        assert_eq!(initial["shape"], "egg");
        assert_eq!(initial["color"], "cyan");
        assert_eq!(initial["onboarding_done"], false);
        assert_eq!(initial["body_color"], Value::Null);

        let patched = patch_bao_settings(
            State(state.clone()),
            Json(json!({"proactive_muted": true, "onboarding_done": true, "unknown": 1})),
        )
        .await
        .expect("patch")
        .0;
        assert_eq!(patched["proactive_muted"], true);
        assert_eq!(patched["onboarding_done"], true);
        // Unknown keys are not part of the settings object.
        assert!(patched.get("unknown").is_none());

        let read_back = bao_settings(State(state)).await.expect("get").0;
        assert_eq!(read_back["proactive_muted"], true);
        assert_eq!(read_back["shape"], "egg");
    }
}
