//! HITL (human-in-the-loop) endpoints — `chat/routes.py` hitl section.
//!
//! The ledger lives in [`crate::hitl::PendingStore`]: the chat socket registers
//! a record when the pipeline pauses, and these handlers project and answer it.
//!
//! * `GET .../chat/hitl/pending` → `{"ok": true, "items": [...]}`, same camelCase
//!   keys as Python so the Home inbox renders unchanged.
//! * `POST .../chat/hitl/resume` → `text/event-stream`. The card is resolved and
//!   the answer is written back to the harness (`id = approval_id`); the visible
//!   continuation still streams on the thread's chat socket, so this response
//!   ends with a single `done` event. A missing card keeps Python's
//!   `hitl.expired` error chunk.
//!
//! Timeout handling is poll-driven here: every call sweeps records past the
//! TTL, and one that carries a `default_option` is auto-answered so the paused
//! turn does not sit until the harness timeout.

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hc_db::threads;
use hc_gateway::ERROR_APPROVAL_UNAVAILABLE;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{ApiError, DetailError, RouteError};
use crate::hitl::{decision_status_and_choice, Status};
use crate::i18n;
use crate::state::AppState;

fn locale(headers: &HeaderMap) -> &'static str {
    hc_auth::owner::resolve_locale_from_header(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

fn sse(body: String) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

fn chunk_event(payload: Value) -> String {
    format!("event: chunk\ndata: {payload}\n\n")
}

fn expired_stream(lang: &'static str) -> Response {
    let message = i18n::lookup("hitl.expired", lang).unwrap_or_else(|| "该审批已失效".to_string());
    sse(chunk_event(json!({ "type": "error", "message": message })))
}

/// Forward the harness default for pauses that aged out, then drop closed rows.
async fn sweep(state: &AppState) {
    let expired = state.hitl.sweep(hc_core::now_secs());
    let mut answered: Vec<(String, String, String)> = Vec::new();
    for entry in expired {
        let record = entry.record;
        let Some(default) = record.default_option.clone() else {
            continue;
        };
        let _ = state
            .pipeline
            .reply_approval(&record.agent_id, &record.pending_id, &default)
            .await;
        answered.push((record.pending_id, record.agent_id, default));
    }
    if !answered.is_empty() {
        let _ = state.db.with(|conn| {
            for (pending_id, agent_id, choice) in &answered {
                hc_db::settings::audit(
                    conn,
                    Some("local-owner"),
                    "hitl.timeout_default",
                    Some(pending_id),
                    Some(&json!({ "agent_id": agent_id, "choice": choice }).to_string()),
                )?;
            }
            Ok(())
        });
    }
    state.hitl.prune_closed();
}

pub async fn list_pending(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Json<Value> {
    sweep(&state).await;
    let records = state.hitl.list_pending_for_agent(&agent_id);
    let items: Vec<Value> = state
        .db
        .with(|conn| {
            let mut items = Vec::with_capacity(records.len());
            for record in &records {
                let title = threads::get(conn, &record.thread_id)?
                    .and_then(|row| row.title)
                    .filter(|title| !title.trim().is_empty());
                items.push(record.to_item(title.as_deref()));
            }
            Ok(items)
        })
        .unwrap_or_default();
    Json(json!({ "ok": true, "items": items }))
}

#[derive(Debug, Default, Deserialize)]
pub struct ResumeBody {
    #[serde(default)]
    pub thread_id: String,
    #[serde(default)]
    pub decisions: Vec<Value>,
    #[serde(default)]
    pub pending_id: Option<String>,
}

pub async fn resume(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    body: Option<Json<ResumeBody>>,
) -> Result<Response, RouteError> {
    let lang = locale(&headers);
    sweep(&state).await;
    let Some(Json(body)) = body else {
        return Ok(expired_stream(lang));
    };
    if body.thread_id.trim().is_empty() {
        return Err(DetailError::unprocessable("thread_id: Field required").into());
    }
    if body.decisions.is_empty() {
        return Err(
            DetailError::unprocessable("decisions: List should have at least 1 item").into(),
        );
    }
    let thread_id = body.thread_id.trim();
    let row = state.db.with(|conn| threads::get(conn, thread_id))?;
    match row {
        Some(row) if row.agent_id == agent_id => {}
        _ => return Err(ApiError::code(lang, "NOT_FOUND", "thread not found").into()),
    }

    let Some(record) =
        state
            .hitl
            .resolve_for_thread(&agent_id, thread_id, body.pending_id.as_deref())
    else {
        return Ok(expired_stream(lang));
    };

    let (status, choice) = decision_status_and_choice(&body.decisions[0]);
    if let Err(err) = state
        .pipeline
        .reply_approval(&record.agent_id, &record.pending_id, &choice)
        .await
    {
        // The answer never reached the harness; the card is dead, not answered.
        state
            .hitl
            .resolve(&record.pending_id, Status::Expired, None);
        let message = if err.code == ERROR_APPROVAL_UNAVAILABLE {
            i18n::lookup("hitl.unavailable", lang)
                .unwrap_or_else(|| "当前管线无法恢复审批，请改用对话页重试".to_string())
        } else {
            err.message.clone()
        };
        return Ok(sse(chunk_event(json!({
            "type": "error",
            "message": message,
            "error_code": err.code,
        }))));
    }

    state
        .hitl
        .resolve(&record.pending_id, status.clone(), Some(&choice));
    state.db.with(|conn| {
        hc_db::settings::audit(
            conn,
            Some("local-owner"),
            "hitl.resolve",
            Some(&record.pending_id),
            Some(&json!({ "status": status.as_str(), "choice": choice }).to_string()),
        )
    })?;
    Ok(sse(chunk_event(json!({ "type": "done" }))))
}

pub fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route(
            "/api/agents/{agent_id}/chat/hitl/pending",
            get(list_pending),
        )
        .route("/api/agents/{agent_id}/chat/hitl/resume", post(resume))
}
