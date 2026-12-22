//! `api/routers/envs.py` — the global `<home>/env` file.
//!
//! GET lists the parsed file, PUT replaces it wholesale (a key absent from the
//! body is deleted), DELETE removes one key. Captcha secrets are echoed as
//! `********` and restored on write, exactly like the Python router.
//!
//! The process environment is updated after each write so `execute` shells and
//! freshly spawned sidecars see the values; shell-owned keys are never applied.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hc_tools::envfile;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

const CAPTCHA_SECRET_KEYS: &[&str] = &[
    "HAPPYCLAW_CAPTCHA_SECRET",
    "HAPPYCLAW_CAPTCHA_CAM_SECRET_KEY",
];
const SECRET_SENTINEL: &str = "********";

fn items(values: &BTreeMap<String, String>) -> Vec<Value> {
    values
        .iter()
        .map(|(key, value)| {
            let shown = if CAPTCHA_SECRET_KEYS.contains(&key.as_str()) {
                SECRET_SENTINEL
            } else {
                value.as_str()
            };
            json!({ "key": key, "value": shown })
        })
        .collect()
}

fn restore_secret_sentinel(
    cleaned: &mut BTreeMap<String, String>,
    previous: &BTreeMap<String, String>,
) {
    for key in CAPTCHA_SECRET_KEYS {
        if cleaned.get(*key).map(String::as_str) != Some(SECRET_SENTINEL) {
            continue;
        }
        match previous.get(*key) {
            Some(value) => {
                cleaned.insert((*key).to_string(), value.clone());
            }
            None => {
                cleaned.remove(*key);
            }
        }
    }
}

fn bad_args(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("SLASH_BAD_ARGS", message)
}

fn env_path(state: &AppState) -> std::path::PathBuf {
    envfile::env_file_path(state.config.layout.root())
}

pub async fn list_envs(State(state): State<AppState>) -> Json<Vec<Value>> {
    Json(items(&envfile::load_env_file(&env_path(&state))))
}

pub async fn batch_save_envs(
    State(state): State<AppState>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let mut cleaned: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in &body {
        let key = key.trim();
        if key.is_empty() {
            return Err(bad_args("env key cannot be empty"));
        }
        if !envfile::is_valid_key(key) {
            return Err(bad_args(format!("invalid env key: {key:?}")));
        }
        if envfile::shell_owned_env_key(key) {
            return Err(bad_args(format!(
                "env key is shell-owned and read-only: {key:?}"
            )));
        }
        let text = match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        cleaned.insert(key.to_string(), text);
    }
    let path = env_path(&state);
    let previous = envfile::load_env_file(&path);
    restore_secret_sentinel(&mut cleaned, &previous);
    envfile::save_env_file(&path, &cleaned)
        .map_err(|err| ApiError::code_zh("IO_ERROR", err.to_string()))?;
    envfile::apply_env_file_replace(&path, &previous);
    Ok(Json(items(&envfile::load_env_file(&path))))
}

pub async fn delete_env(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let key = key.trim().to_string();
    if !envfile::is_valid_key(&key) {
        return Err(bad_args(format!("invalid env key: {key:?}")));
    }
    if envfile::shell_owned_env_key(&key) {
        return Err(bad_args(format!(
            "env key is shell-owned and read-only: {key:?}"
        )));
    }
    let path = env_path(&state);
    let previous = envfile::load_env_file(&path);
    let mut values = previous.clone();
    values.remove(&key);
    envfile::save_env_file(&path, &values)
        .map_err(|err| ApiError::code_zh("IO_ERROR", err.to_string()))?;
    envfile::apply_env_file_replace(&path, &previous);
    Ok(Json(items(&envfile::load_env_file(&path))))
}

/// 204 with no body, used by the knowledge DELETE too.
pub fn no_content() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

pub fn routes() -> axum::Router<AppState> {
    use axum::routing::{delete, get};
    axum::Router::new()
        .route("/api/envs", get(list_envs).put(batch_save_envs))
        .route("/api/envs/{key}", delete(delete_env))
}
