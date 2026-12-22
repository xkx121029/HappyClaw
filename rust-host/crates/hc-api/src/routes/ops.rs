//! Backup archives and the startup self-check (M6).
//!
//! Implemented: `GET /backup/list`, `GET /backup/status`, `POST /backup/create`,
//! `GET /backup/verify`, `GET /backup/files/{filename}` (download),
//! `POST /backup/files/{filename}/restore`, `DELETE /backup/files/{filename}`,
//! `POST /backup/import`, plus `GET /api/health/selfcheck`.
//!
//! Not implemented here: automatic-backup *scheduling*. `GET/PUT
//! /backup/auto` and `POST /backup/auto/run` live in `compat.rs` /
//! `extra/admin_writes.rs` (real `settings.backup.auto` reads/writes plus a real
//! archive); the host has no cron trigger for them, so `scheduled` stays `false`.

use std::collections::HashMap;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hc_ops::archive::{self, AgentSnapshot, CreateOptions};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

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

/// Match Python's `GET /backup/list`: `{"dir": <backups dir>, "items": [...]}`,
/// not a bare array. The dashboard reads both fields.
pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let files = archive::list(home(&state))?;
    let dir = archive::backups_dir(home(&state));
    Ok(Json(json!({
        "dir": dir.to_string_lossy(),
        "items": files.into_iter().map(|info| to_json(&info)).collect::<Vec<_>>(),
    })))
}

fn to_json(info: &archive::BackupFile) -> Value {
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
}

pub async fn status() -> Json<Value> {
    // The Rust host runs one archive job at a time behind a synchronous handler,
    // so there is never an operation to report.
    Json(json!({ "busy": false, "operation": Value::Null }))
}

#[derive(Debug, Default, Deserialize)]
pub struct CreateBody {
    #[serde(default = "default_true")]
    pub include_config: bool,
    #[serde(default = "default_true")]
    pub include_workspaces: bool,
    #[serde(default = "default_true")]
    pub include_skill_packages: bool,
    #[serde(default)]
    pub include_plugins: bool,
    #[serde(default)]
    pub include_knowledge: bool,
    #[serde(default = "default_true")]
    pub include_chats: bool,
    #[serde(default)]
    pub include_projects: bool,
    #[serde(default)]
    pub include_sessions: bool,
}

fn default_true() -> bool {
    true
}

pub async fn create(
    State(state): State<AppState>,
    body: Option<Json<CreateBody>>,
) -> Result<Response, ApiError> {
    let body = body.map(|Json(body)| body).unwrap_or_default();
    let agents = agent_snapshots(&state)?;
    let schema_version = state.db.schema_version() as i64;
    let options = CreateOptions {
        include_config: body.include_config,
        include_workspaces: body.include_workspaces,
        include_skill_packages: body.include_skill_packages,
        include_plugins: body.include_plugins,
        include_knowledge: body.include_knowledge,
        include_chats: body.include_chats,
        include_projects: body.include_projects,
        include_sessions: body.include_sessions,
    };
    let info = archive::create(home(&state), schema_version, &agents, &options)?;
    Ok((StatusCode::CREATED, Json(to_json(&info))).into_response())
}

pub async fn verify(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let filename = params.get("filename").map(String::as_str).unwrap_or("");
    if filename.trim().is_empty() {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "filename query parameter is required",
        ));
    }
    Ok(Json(archive::verify(home(&state), filename)?))
}

pub async fn download(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Result<Response, ApiError> {
    let path = archive::resolve_path(home(&state), &filename)?;
    if !path.is_file() {
        return Err(ApiError::code_zh("NOT_FOUND", "backup archive not found"));
    }
    let bytes =
        std::fs::read(&path).map_err(|err| ApiError::code_zh("IO_ERROR", err.to_string()))?;
    let safe = archive::normalize_filename(&filename)?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/gzip".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{safe}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}

pub async fn delete(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Result<StatusCode, ApiError> {
    archive::delete(home(&state), &filename)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Default, Deserialize)]
pub struct RestoreBody {
    #[serde(default = "default_true")]
    pub restore_config: bool,
}

pub async fn restore(
    State(state): State<AppState>,
    Path(filename): Path<String>,
    body: Option<Json<RestoreBody>>,
) -> Result<Json<Value>, ApiError> {
    let body = body.map(|Json(body)| body).unwrap_or_default();
    let safe = archive::normalize_filename(&filename)?;
    let outcome = archive::restore(home(&state), &state.db, &safe, body.restore_config)?;
    let mut payload = serde_json::to_value(&outcome).unwrap_or_else(|_| json!({}));
    if let Some(object) = payload.as_object_mut() {
        object.insert("name".into(), json!(safe));
    }
    Ok(Json(payload))
}

/// `POST /backup/import` — upload an archive into `<home>/backups`.
pub async fn import(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
    body: Body,
) -> Result<Json<Value>, ApiError> {
    let filename = params
        .get("filename")
        .map(String::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let safe = archive::normalize_filename(&filename)?;
    let bytes = axum::body::to_bytes(body, 1024 * 1024 * 1024)
        .await
        .map_err(|err| ApiError::code_zh("SLASH_BAD_ARGS", err.to_string()))?;
    let dir = archive::backups_dir(home(&state));
    std::fs::create_dir_all(&dir).map_err(|err| ApiError::code_zh("IO_ERROR", err.to_string()))?;
    std::fs::write(dir.join(&safe), &bytes)
        .map_err(|err| ApiError::code_zh("IO_ERROR", err.to_string()))?;
    let report = archive::verify(home(&state), &safe)?;
    Ok(Json(json!({
        "name": safe,
        "bytes": bytes.len(),
        "ok": report["ok"],
        "errors": report["errors"],
    })))
}

pub async fn selfcheck(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let paths = hc_ops::SelfCheckPaths {
        home: home(&state).to_path_buf(),
        backups: archive::backups_dir(home(&state)),
        db_file: Some(state.db.path().to_path_buf()),
    };
    Ok(Json(hc_ops::run_selfcheck(&paths, &state.db)?))
}

pub fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/backup/list", get(list))
        .route("/api/backup/status", get(status))
        .route("/api/backup/create", post(create))
        .route("/api/backup/verify", get(verify))
        .route("/api/backup/import", post(import))
        .route("/api/backup/files/{filename}", get(download).delete(delete))
        .route("/api/backup/files/{filename}/restore", post(restore))
        .route("/api/health/selfcheck", get(selfcheck))
}
