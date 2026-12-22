//! Setup endpoints for the single-user local runtime.
//!
//! There is no first-run wizard: a clean home binds the SQLite control plane at
//! boot and the local owner is created automatically. The historical write paths
//! stay mounted so an older dashboard build gets the same Chinese refusal
//! (`SINGLE_USER_UNSUPPORTED`, HTTP 400) instead of a 404.

use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::error::ApiError;
use crate::state::AppState;

/// `setup.py::status` — seven keys, all fixed for single-user mode.
pub async fn status(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Json<serde_json::Value> {
    Json(json!({
        "setup_required": false,
        "local_account": true,
        "wizard_password_required": false,
        "wizard_password_exists": false,
        "database_driver": "sqlite",
        "database_bound": state.db.schema_version() > 0,
        "single_user": true,
    }))
}

/// The wizard tokens no longer exist; always invalid.
pub async fn validate_token() -> Json<serde_json::Value> {
    Json(json!({ "valid": false }))
}

/// `POST /setup/begin` — wizard-only write path.
pub async fn begin() -> impl IntoResponse {
    refusal("单人模式无需初始化账号", "zh")
}

pub async fn verify_password() -> impl IntoResponse {
    refusal("单人模式无需向导密码", "zh")
}

pub async fn initial_admin() -> impl IntoResponse {
    refusal("单人模式已自动创建本机使用者，无需再创建管理员", "zh")
}

pub async fn finish() -> impl IntoResponse {
    refusal("单人模式无需完成初始化向导", "zh")
}

pub async fn apply_database() -> impl IntoResponse {
    refusal("单人模式固定使用本地 SQLite，无需选择数据库后端", "zh")
}

fn refusal(message: &str, locale: &'static str) -> ApiError {
    ApiError {
        status: axum::http::StatusCode::BAD_REQUEST,
        code: "SINGLE_USER_UNSUPPORTED".to_string(),
        message: message.to_string(),
        locale,
    }
}
