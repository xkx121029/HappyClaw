//! `api/routers/settings.py` — process-level settings.
//!
//! M1 covers the reads the dashboard needs on first paint: timezone, upload
//! limits and the HITL switches. `search-source`, captcha, webauthn and the
//! download-link endpoints depend on M5/M6 surfaces and are not mounted yet
//! (see README §未实现).

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::state::AppState;

pub async fn timezone(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "timezone": state.config.default_timezone }))
}

pub async fn upload(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "max_upload_mb": state.config.max_upload_mb,
        "max_upload_bytes": state.config.max_upload_bytes(),
    }))
}

/// `security_policy` defaults from `infra/agents/security/policy_store.py`:
/// `hitl.enabled = false`, `tool_guard = {enabled: true, mode: "warn"}`.
pub async fn hitl(State(state): State<AppState>) -> Json<Value> {
    let raw = state
        .db
        .with(|conn| hc_db::settings::get(conn, "security_policy"))
        .ok()
        .flatten();
    let policy: Value = raw
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);

    let hitl_enabled = policy
        .pointer("/hitl/enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let guard_enabled = policy
        .pointer("/tool_guard/enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let guard_mode = policy
        .pointer("/tool_guard/mode")
        .and_then(Value::as_str)
        .unwrap_or("warn");
    let guard_require = guard_enabled && guard_mode == "require_approval";
    Json(json!({
        "enabled": hitl_enabled,
        "tool_guard_require_approval": guard_require,
        "show_approval_ui": hitl_enabled || guard_require,
    }))
}
