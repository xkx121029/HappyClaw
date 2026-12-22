//! Thread management and history (`api/routers/chat/history.py`).
//!
//! Shapes follow the Python router: a thread list of 20+ keys and a history
//! envelope with `history_status` / `turn_active` / `has_more`. Fields that need
//! the harness (HITL store, artifacts, pending plans) are reported as empty
//! rather than invented — see the README "未实现" table.
//!
//! `turn_active` is truthful: it comes from the in-process [`crate::hub::TurnHub`],
//! so a client that reloads re-subscribes instead of guessing.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::Json;
use hc_db::threads::{self, NewThread};
use hc_db::{agents, sessions};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::i18n;
use crate::state::AppState;

const DEFAULT_LIST_LIMIT: u32 = 50;
const HISTORY_DEFAULT_LIMIT: u32 = 30;
const HISTORY_MAX_LIMIT: u32 = 200;

fn locale(headers: &HeaderMap) -> &'static str {
    hc_auth::owner::resolve_locale_from_header(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

fn agent_or_404(state: &AppState, agent_id: &str) -> Result<(), ApiError> {
    let present = state.db.with(|conn| agents::get(conn, agent_id))?.is_some();
    if present {
        Ok(())
    } else {
        Err(ApiError::code_zh("AGENT_NOT_FOUND", "agent not found"))
    }
}

/// Query-string booleans the way FastAPI reads them (`true/1/yes/on`).
fn query_bool(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn thread_or_404(
    state: &AppState,
    agent_id: &str,
    thread_id: &str,
) -> Result<threads::ThreadRow, ApiError> {
    let row = state.db.with(|conn| threads::get(conn, thread_id))?;
    match row {
        Some(row) if row.agent_id == agent_id => Ok(row),
        _ => Err(ApiError::code_zh("NOT_FOUND", "thread not found")),
    }
}

pub async fn list_threads(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let lang = locale(&headers);
    agent_or_404(&state, &agent_id)?;
    let limit = params
        .get("limit")
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or(DEFAULT_LIST_LIMIT);
    let owner_id = state.owner.id;
    let bound = state
        .db
        .with(|conn| sessions::get(conn, &sessions::dashboard_key(&agent_id, owner_id)))?
        .map(|session| session.thread_id);
    let untitled =
        i18n::lookup("threads.new_chat_title", lang).unwrap_or_else(|| "新对话".to_string());

    let payloads = state.db.with(|conn| {
        let rows = threads::list_visible(conn, &agent_id, owner_id, limit)?;
        let unread = sessions::unread_totals_by_agent(conn, owner_id)?;
        let agent_unread = unread.get(&agent_id).copied().unwrap_or(0);
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let has_messages: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM thread_messages WHERE thread_id = ?1)",
                    [&row.thread_id],
                    |r| r.get::<_, i64>(0),
                )
                .map(|value| value != 0)
                .unwrap_or(false);
            let is_active = bound.as_deref() == Some(row.thread_id.as_str());
            out.push(json!({
                "thread_id": row.thread_id,
                "title": row.title.as_deref().map(str::trim).filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| untitled.clone()),
                "channel_type": row.channel_type,
                "session_key": row.session_key,
                "last_active": row.last_active,
                "created_at": row.created_at,
                "is_active": is_active,
                "has_messages": has_messages,
                "pinned": row.pinned,
                // The unread counter is per session, not per thread; report it on
                // the bound thread only so the sidebar total stays correct.
                "unread_count": if is_active { agent_unread } else { 0 },
                "contributed": false,
                "owned": true,
                "model_ref": Value::Null,
                "reasoning_mode": Value::Null,
                "reasoning_effort": Value::Null,
                "conversation_mode": row.conversation_mode.unwrap_or_else(|| "craft".into()),
                "pending_plan_path": Value::Null,
                "hitl_policy": Value::Null,
                "project_id": row.project_id,
                "project_name": Value::Null,
                "workspace_kind": row.workspace_kind,
                "workspace_dir": row.workspace_dir,
                "quick_chat": row.workspace_kind.as_deref() == Some("quick"),
                "created_by_name": Value::Null,
                "turn_active": state.hub.is_active(&row.thread_id),
                "awaiting_user": false,
            }));
        }
        Ok(out)
    })?;
    Ok(Json(payloads))
}

/// `POST /agents/{agent_id}/threads?rebind=&project_id=`
///
/// The Python route reads both knobs from the query string and never parses a
/// body, so an empty or non-JSON body must still succeed.
pub async fn create_thread(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    Query(params): Query<HashMap<String, String>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let lang = locale(&headers);
    agent_or_404(&state, &agent_id)?;
    let rebind = params
        .get("rebind")
        .map(|raw| query_bool(raw))
        .unwrap_or(true);
    let owner_id = state.owner.id;
    let project_id = params
        .get("project_id")
        .map(String::as_str)
        .filter(|value| !value.is_empty());
    if let Some(project_id) = project_id {
        let owner = state
            .db
            .with(|conn| threads::project_owner(conn, project_id))?;
        if owner != Some(owner_id) {
            return Err(ApiError::code(
                lang,
                "NOT_FOUND",
                format!("project {project_id:?} not found"),
            ));
        }
    }
    let session_key = sessions::dashboard_key(&agent_id, owner_id);
    let thread_id = hc_core::ids::new_ulid();
    state.db.with(|conn| {
        threads::create(
            conn,
            &NewThread {
                thread_id: &thread_id,
                agent_id: &agent_id,
                user_id: owner_id,
                channel_type: sessions::CHANNEL_DASHBOARD,
                session_key: &session_key,
                title: None,
            },
        )?;
        if rebind {
            sessions::bind(
                conn,
                &session_key,
                &agent_id,
                owner_id,
                sessions::CHANNEL_DASHBOARD,
                sessions::CHAT_TYPE_DM,
                &thread_id,
            )?;
            sessions::clear_unread(conn, &session_key)?;
        }
        if let Some(project_id) = project_id {
            threads::set_workspace(conn, &thread_id, Some(project_id), "project", None)?;
        }
        Ok(())
    })?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "thread_id": thread_id, "session_key": session_key })),
    ))
}

#[derive(Debug, Default, Deserialize)]
pub struct PatchThreadBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

pub async fn patch_thread(
    State(state): State<AppState>,
    Path((agent_id, thread_id)): Path<(String, String)>,
    Json(body): Json<PatchThreadBody>,
) -> Result<Json<Value>, ApiError> {
    let row = thread_or_404(&state, &agent_id, &thread_id)?;
    state.db.with(|conn| {
        if let Some(title) = &body.title {
            threads::set_title(conn, &thread_id, Some(title.trim()))?;
        }
        if let Some(pinned) = body.pinned {
            threads::set_pinned(conn, &thread_id, pinned)?;
        }
        Ok(())
    })?;
    let updated = state
        .db
        .with(|conn| threads::get(conn, &thread_id))?
        .unwrap_or(row);
    Ok(Json(json!({
        "thread_id": updated.thread_id,
        "title": updated.title,
        "pinned": updated.pinned,
    })))
}

pub async fn delete_thread(
    State(state): State<AppState>,
    Path((agent_id, thread_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    thread_or_404(&state, &agent_id, &thread_id)?;
    state.db.with(|conn| threads::delete(conn, &thread_id))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn mark_read(
    State(state): State<AppState>,
    Path((agent_id, _thread_id)): Path<(String, String)>,
) -> StatusCode {
    let owner_id = state.owner.id;
    let _ = state
        .db
        .with(|conn| sessions::clear_unread(conn, &sessions::dashboard_key(&agent_id, owner_id)));
    StatusCode::NO_CONTENT
}

pub async fn cancel_thread(
    State(state): State<AppState>,
    Path((agent_id, thread_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    thread_or_404(&state, &agent_id, &thread_id)?;
    let cancelled = state.hub.cancel(&thread_id);
    Ok(Json(json!({ "ok": true, "cancelled": cancelled })))
}

pub async fn thread_history(
    State(state): State<AppState>,
    Path((agent_id, thread_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = thread_or_404(&state, &agent_id, &thread_id)?;
    let limit = params
        .get("limit")
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or(HISTORY_DEFAULT_LIMIT)
        .min(HISTORY_MAX_LIMIT);
    let offset = params
        .get("offset")
        .and_then(|raw| raw.parse::<u32>().ok())
        .unwrap_or(0);

    let (messages, has_more, status) = state.db.with(|conn| {
        // Offset pagination over `seq DESC` like the projection repo: fetch
        // `offset + limit + 1` rows, drop the first `offset`, and use the extra
        // row to answer `has_more`.
        let fetch = offset.saturating_add(limit).saturating_add(1).min(1000);
        let rows = threads::list_messages(conn, &thread_id, fetch, None)?;
        let mut rows = rows.into_iter().skip(offset as usize).collect::<Vec<_>>();
        let has_more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        // Newest-first from the repo, oldest-first on the wire.
        rows.reverse();
        let status = threads::projection_status(conn, &thread_id)?;
        let payload = rows
            .into_iter()
            .map(|row| row.to_json())
            .collect::<Vec<_>>();
        Ok((payload, has_more, status))
    })?;

    Ok(Json(json!({
        "thread_id": row.thread_id,
        "messages": messages,
        "has_more": has_more,
        "limit": limit,
        "offset": offset,
        "next_cursor": Value::Null,
        "history_loading": status != "ready",
        "history_status": status,
        "history_retry_after_ms": if status != "ready" { 1500 } else { 0 },
        "turn_active": state.hub.is_active(&thread_id),
        "hitl_pending": Value::Null,
        "conversation_mode": row.conversation_mode.unwrap_or_else(|| "craft".into()),
        "pending_plan_path": Value::Null,
        "hitl_policy": Value::Null,
    })))
}
