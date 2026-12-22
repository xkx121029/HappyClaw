//! `agents` routes (`api/routers/agents.py`).
//!
//! Covered in M1: list / create / get / patch / delete / avatar / status and the
//! `read` marker. `start`, `stop` and `reload` need the Python harness, so they
//! report `HOST_NOT_IMPLEMENTED` until `hc-sidecar` lands (M2); `stop` still
//! persists `last_state = 'stopped'` because that column is host-owned.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hc_db::agents::{AgentPatch, NewAgent};
use hc_db::{agents, users};
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `agents.py::AgentRuntimeFields` — promoted out of `config` into columns.
const RUNTIME_FIELDS: &[&str] = &[
    "max_iters",
    "max_input_length",
    "temperature",
    "top_p",
    "max_tokens",
];

#[derive(Debug, Default, Deserialize)]
pub struct CreateBody {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub persona_mbti: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub config: Option<Map<String, Value>>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub template_name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon_name: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub welcome_message: Option<String>,
    #[serde(default)]
    pub skill_package_ids: Option<Vec<String>>,
    #[serde(default)]
    pub knowledge_base_ids: Option<Vec<String>>,
    #[serde(default)]
    pub mcp_servers: Option<Vec<String>>,
    #[serde(flatten)]
    pub runtime: HashMap<String, Value>,
}

#[derive(Debug, Default, Deserialize)]
pub struct PatchBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub persona_mbti: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub config: Option<Map<String, Value>>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub template_name: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon_name: Option<String>,
    #[serde(default)]
    pub welcome_message: Option<String>,
    #[serde(default)]
    pub skill_package_ids: Option<Vec<String>>,
    #[serde(default)]
    pub knowledge_base_ids: Option<Vec<String>>,
    #[serde(default)]
    pub mcp_servers: Option<Vec<String>>,
    #[serde(flatten)]
    pub runtime: HashMap<String, Value>,
}

fn locale(headers: &HeaderMap) -> &'static str {
    hc_auth::owner::resolve_locale_from_header(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

/// Owner-scoped agent count used by `GET /api/health.agents_running`.
pub fn owned_agent_count(conn: &Connection, user_id: i64) -> hc_core::Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM agents WHERE user_id = ?1 OR user_id IS NULL",
        [user_id],
        |row| row.get(0),
    )
    .map_err(|err| hc_core::Error::db(err.to_string()))
}

fn serialize(
    conn: &Connection,
    state: &AppState,
    rows: &[agents::AgentRow],
) -> hc_core::Result<Vec<Value>> {
    let own_username = users::get(conn, state.owner.id)?.map(|row| row.username);
    let unread = hc_db::sessions::unread_totals_by_agent(conn, state.owner.id)?;
    Ok(rows
        .iter()
        .map(|row| {
            let mut payload = agents::to_json(row, Some(state.owner.id), own_username.as_deref());
            let count = unread.get(&row.agent_id).copied().unwrap_or(0);
            if let Some(object) = payload.as_object_mut() {
                object.insert("unread_count".into(), json!(count));
            }
            payload
        })
        .collect())
}

pub async fn list_agents(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let scope = params.get("scope").map(String::as_str).unwrap_or("mine");
    let owner_id = state.owner.id;
    let payloads = state.db.with(|conn| {
        let rows = match scope {
            "all" => agents::list(conn)?,
            _ => agents::list_owned(conn, Some(owner_id))?,
        };
        serialize(conn, &state, &rows)
    })?;
    Ok(Json(payloads))
}

pub async fn get_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let payload = state.db.with(|conn| {
        let row = agents::get(conn, &agent_id)?;
        match row {
            Some(row) => {
                let username = users::get(conn, owner_id)?.map(|row| row.username);
                Ok(Some(agents::to_json(
                    &row,
                    Some(owner_id),
                    username.as_deref(),
                )))
            }
            None => Ok(None),
        }
    })?;
    payload.map(Json).ok_or_else(|| not_found(locale(&headers)))
}

pub async fn create_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateBody>,
) -> Result<Response, ApiError> {
    let lang = locale(&headers);
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::code(
            lang,
            "AGENT_ID_INVALID",
            "agent name is required",
        ));
    }
    let agent_id = hc_core::ids::new_ulid();
    let owner_id = state.owner.id;
    let config_json = merge_config(body.config.as_ref(), &body.runtime);
    state
        .db
        .with(|conn| {
            if agents::name_taken(conn, Some(owner_id), &name, None)? {
                return Err(hc_core::Error::new(
                    "AGENT_NAME_TAKEN",
                    format!("agent name already exists: {name}"),
                ));
            }
            agents::create(
                conn,
                &NewAgent {
                    agent_id: &agent_id,
                    user_id: Some(owner_id),
                    name: &name,
                    description: body.description.as_deref(),
                    default_model: body.default_model.as_deref(),
                    system_prompt: body.system_prompt.as_deref(),
                    icon: body.icon.as_deref(),
                    config_json: Some(&config_json),
                    kind: Some("expert"),
                },
            )?;
            write_profile_columns(
                conn,
                &agent_id,
                body.color.as_deref(),
                body.icon_name.as_deref(),
                body.icon_url.as_deref(),
                body.welcome_message.as_deref(),
                body.skill_package_ids.as_deref(),
                body.knowledge_base_ids.as_deref(),
                body.mcp_servers.as_deref(),
                body.persona_mbti.as_deref(),
                body.template_name.as_deref(),
            )?;
            Ok(())
        })
        .map_err(map_err(lang))?;
    let payload = load_one(&state, &agent_id)?.ok_or_else(|| not_found(lang))?;
    Ok((StatusCode::CREATED, Json(payload)).into_response())
}

pub async fn patch_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PatchBody>,
) -> Result<Json<Value>, ApiError> {
    let lang = locale(&headers);
    let owner_id = state.owner.id;
    state
        .db
        .with(|conn| {
            let existing = agents::get(conn, &agent_id)?;
            let Some(existing) = existing else {
                return Ok(false);
            };
            if let Some(name) = &body.name {
                if agents::name_taken(conn, Some(owner_id), name, Some(&agent_id))? {
                    return Err(hc_core::Error::new(
                        "AGENT_NAME_TAKEN",
                        format!("agent name already exists: {name}"),
                    ));
                }
            }
            let config_json = match (&body.config, body.runtime.is_empty()) {
                (Some(config), true) => Some(serde_json::to_string(config).unwrap_or_default()),
                (config, false) => Some(merge_config(config.as_ref(), &body.runtime)),
                (None, true) => None,
            };
            agents::update(
                conn,
                &agent_id,
                &AgentPatch {
                    name: body.name.clone(),
                    description: body.description.clone().map(Some),
                    default_model: body.default_model.clone().map(Some),
                    system_prompt: body.system_prompt.clone().map(Some),
                    icon: body.icon.clone().map(Some),
                    enabled: body.enabled,
                    config_json,
                    ..AgentPatch::default()
                },
            )?;
            write_profile_columns(
                conn,
                &agent_id,
                body.color.as_deref(),
                body.icon_name.as_deref(),
                None,
                body.welcome_message.as_deref(),
                body.skill_package_ids.as_deref(),
                body.knowledge_base_ids.as_deref(),
                body.mcp_servers.as_deref(),
                body.persona_mbti.as_deref(),
                body.template_name.as_deref(),
            )?;
            let _ = existing;
            Ok(true)
        })
        .map_err(map_err(lang))?
        .then_some(())
        .ok_or_else(|| not_found(lang))?;
    let payload = load_one(&state, &agent_id)?.ok_or_else(|| not_found(lang))?;
    Ok(Json(payload))
}

pub async fn delete_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let lang = locale(&headers);
    let removed = state.db.with(|conn| {
        conn.execute(
            "DELETE FROM profile_avatars WHERE owner_kind = 'agent' AND owner_id = ?1",
            [&agent_id],
        )
        .map_err(|err| hc_core::Error::db(err.to_string()))?;
        agents::delete(conn, &agent_id)
    })?;
    if removed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found(lang))
    }
}

pub async fn mark_read() -> StatusCode {
    StatusCode::NO_CONTENT
}

pub async fn agent_status(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let lang = locale(&headers);
    let row = state.db.with(|conn| agents::get(conn, &agent_id))?;
    let Some(row) = row else {
        return Err(not_found(lang));
    };
    let cron_jobs = state
        .db
        .with(|conn| crate::routes::cron::status_jobs(conn, &agent_id))?;
    Ok(Json(json!({
        "agent_id": row.agent_id,
        "state": row.last_state.unwrap_or_else(|| "unknown".to_string()),
        "last_error": row.last_error,
        "enabled": row.enabled,
        // IM adapters run in the Python gateway; the host reports none.
        "channels": [],
        "cron_jobs": cron_jobs,
    })))
}

pub async fn stop_agent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let lang = locale(&headers);
    let present = state.db.with(|conn| {
        let present = agents::get(conn, &agent_id)?.is_some();
        if present {
            agents::set_state(conn, &agent_id, "stopped")?;
        }
        Ok(present)
    })?;
    if present {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(not_found(lang))
    }
}

/// `start` / `reload` require the Python harness runtime.
pub async fn needs_harness() -> impl IntoResponse {
    ApiError {
        status: StatusCode::NOT_IMPLEMENTED,
        code: "HOST_NOT_IMPLEMENTED".to_string(),
        message: "agent runtime start/reload needs the Python harness (hc-sidecar, M2)".to_string(),
        locale: "zh",
    }
}

pub async fn get_agent_avatar(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Response, ApiError> {
    let stored = state
        .db
        .with(|conn| hc_db::avatars::get(conn, "agent", &agent_id))?;
    let stored = stored.ok_or_else(|| ApiError::code_zh("NOT_FOUND", "avatar not uploaded"))?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, stored.media_type),
            (header::CACHE_CONTROL, "private, max-age=60".to_string()),
        ],
        stored.content,
    )
        .into_response())
}

pub async fn upload_agent_avatar(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let lang = locale(&headers);
    if state
        .db
        .with(|conn| agents::get(conn, &agent_id))?
        .is_none()
    {
        return Err(not_found(lang));
    }
    let payload = crate::routes::auth::multipart_file(&headers, &body)?;
    let media_type = hc_db::avatars::sniff_media_type(payload)
        .ok_or_else(|| ApiError::code(lang, "AVATAR_INVALID", "unsupported image type"))?;
    state.db.with(|conn| {
        hc_db::avatars::put(conn, "agent", &agent_id, payload, media_type)?;
        let url = format!("/api/agents/{agent_id}/avatar");
        set_agent_icon_url(conn, &agent_id, Some(&url))
    })?;
    Ok(Json(
        json!({ "icon_url": format!("/api/agents/{agent_id}/avatar") }),
    ))
}

pub async fn delete_agent_avatar(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> StatusCode {
    let _ = state.db.with(|conn| {
        hc_db::avatars::delete(conn, "agent", &agent_id)?;
        set_agent_icon_url(conn, &agent_id, None)
    });
    StatusCode::NO_CONTENT
}

fn set_agent_icon_url(
    conn: &Connection,
    agent_id: &str,
    value: Option<&str>,
) -> hc_core::Result<()> {
    conn.execute(
        "UPDATE agents SET icon_url = ?1, updated_at = ?2 WHERE agent_id = ?3",
        rusqlite::params![value, hc_core::now_secs(), agent_id],
    )
    .map_err(|err| hc_core::Error::db(err.to_string()))?;
    Ok(())
}

fn load_one(state: &AppState, agent_id: &str) -> Result<Option<Value>, ApiError> {
    let owner_id = state.owner.id;
    Ok(state.db.with(|conn| {
        let Some(row) = agents::get(conn, agent_id)? else {
            return Ok(None);
        };
        let username = users::get(conn, owner_id)?.map(|row| row.username);
        Ok(Some(agents::to_json(
            &row,
            Some(owner_id),
            username.as_deref(),
        )))
    })?)
}

#[allow(clippy::too_many_arguments)]
fn write_profile_columns(
    conn: &Connection,
    agent_id: &str,
    color: Option<&str>,
    icon_name: Option<&str>,
    icon_url: Option<&str>,
    welcome_message: Option<&str>,
    skill_package_ids: Option<&[String]>,
    knowledge_base_ids: Option<&[String]>,
    mcp_servers: Option<&[String]>,
    persona_mbti: Option<&str>,
    template_name: Option<&str>,
) -> hc_core::Result<()> {
    let mut sets: Vec<&str> = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    macro_rules! text {
        ($value:expr, $column:literal) => {
            if let Some(value) = $value {
                sets.push(concat!($column, " = ?"));
                values.push(Box::new(value.to_string()));
            }
        };
    }
    macro_rules! list {
        ($value:expr, $column:literal) => {
            if let Some(items) = $value {
                sets.push(concat!($column, " = ?"));
                values.push(Box::new(serde_json::to_string(items).unwrap_or_default()));
            }
        };
    }
    text!(color, "color");
    text!(icon_name, "icon_name");
    text!(icon_url, "icon_url");
    text!(welcome_message, "welcome_message");
    list!(skill_package_ids, "skill_package_ids");
    list!(knowledge_base_ids, "knowledge_base_ids");
    list!(mcp_servers, "mcp_servers");
    text!(persona_mbti, "persona_mbti");
    text!(template_name, "template_name");
    if sets.is_empty() {
        return Ok(());
    }
    sets.push("updated_at = ?");
    values.push(Box::new(hc_core::now_secs()));
    values.push(Box::new(agent_id.to_string()));
    let sql = format!("UPDATE agents SET {} WHERE agent_id = ?", sets.join(", "));
    let params: Vec<&dyn rusqlite::ToSql> = values.iter().map(|value| value.as_ref()).collect();
    conn.execute(&sql, params.as_slice())
        .map_err(|err| hc_core::Error::db(err.to_string()))?;
    Ok(())
}

/// Merge the five runtime fields into `config` (they are persisted there, then
/// promoted again on read) — `runtime_limits.py::merge_agent_runtime_values`.
fn merge_config(base: Option<&Map<String, Value>>, runtime: &HashMap<String, Value>) -> String {
    let mut config = base.cloned().unwrap_or_default();
    for key in RUNTIME_FIELDS {
        if let Some(value) = runtime.get(*key) {
            if !value.is_null() {
                config.insert((*key).to_string(), value.clone());
            }
        }
    }
    serde_json::to_string(&Value::Object(config)).unwrap_or_else(|_| "{}".to_string())
}

fn not_found(locale: &'static str) -> ApiError {
    ApiError::code(locale, "AGENT_NOT_FOUND", "agent not found")
}

fn map_err(locale: &'static str) -> impl Fn(hc_core::Error) -> ApiError {
    move |err| match err.code() {
        "AGENT_NAME_TAKEN" => ApiError::code(locale, "AGENT_NAME_TAKEN", err.to_string()),
        code => ApiError::code(locale, code, err.to_string()),
    }
}
