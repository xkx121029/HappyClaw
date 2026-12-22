//! `api/routers/agent_tools.py` — per-agent tool settings.
//!
//! GET projects the catalog; PUT replaces the built-in denylist and merges
//! plugin switches; PATCH flips one tool. The handler bodies mirror the Python
//! ones, including the bare `{"detail": …}` 400s the dashboard reads.
//!
//! Not ported: `_list_plugin_tool_items`. Plugin discovery lives in the Python
//! process (`plugin_manager`), so this host reports built-ins only while still
//! persisting whatever `config.plugins` the dashboard sends.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::Json;
use hc_db::agents::{self, AgentRow};
use hc_tools::{catalog, probe, settings as tool_settings};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::{ApiError, DetailError};
use crate::state::AppState;

/// Two error shapes coexist on this surface: the HappyClaw envelope for domain
/// failures and FastAPI's bare `detail` for the "cannot disable" guard rails.
#[derive(Debug)]
pub enum ToolError {
    Api(ApiError),
    Detail(DetailError),
}

impl From<ApiError> for ToolError {
    fn from(err: ApiError) -> Self {
        ToolError::Api(err)
    }
}

impl From<hc_core::Error> for ToolError {
    fn from(err: hc_core::Error) -> Self {
        ToolError::Api(err.into())
    }
}

impl From<DetailError> for ToolError {
    fn from(err: DetailError) -> Self {
        ToolError::Detail(err)
    }
}

impl IntoResponse for ToolError {
    fn into_response(self) -> Response {
        match self {
            ToolError::Api(err) => err.into_response(),
            ToolError::Detail(err) => err.into_response(),
        }
    }
}

fn locale(headers: &HeaderMap) -> &'static str {
    hc_auth::owner::resolve_locale_from_header(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

fn agent_not_found(locale: &'static str, agent_id: &str) -> ApiError {
    ApiError::code(
        locale,
        "AGENT_NOT_FOUND",
        format!("agent {agent_id:?} not found"),
    )
}

fn stored_settings(state: &AppState) -> hc_core::Result<BTreeMap<String, String>> {
    state.db.with(|conn| {
        let mut map = BTreeMap::new();
        if let Some(value) = hc_db::settings::get(conn, "search.source")? {
            map.insert("search.source".to_string(), value);
        }
        Ok(map)
    })
}

/// `get_tool_settings` body, built from the catalog plus the agent config.
fn project(state: &AppState, agent_id: &str, locale: &'static str) -> Result<Value, ToolError> {
    let settings = stored_settings(state)?;
    let labels = crate::i18n::tool_labels(locale);
    let availability = probe::availability(state.config.layout.root(), &settings);
    let payload = state.db.with(|conn| {
        let Some(row) = agents::get(conn, agent_id)? else {
            return Ok(None);
        };
        Ok(Some(project_row(&row, &availability, &labels)))
    })?;
    payload.ok_or_else(|| agent_not_found(locale, agent_id).into())
}

fn project_row(
    row: &AgentRow,
    availability: &catalog::Availability,
    labels: &BTreeMap<String, String>,
) -> Value {
    let cfg = tool_settings::agent_config(row);
    let disabled = catalog::tools_disabled_set(&cfg);
    let team_host = catalog::is_team_kind(&row.kind);
    let catalog_entries: Vec<(&str, &str)> = if team_host {
        catalog::BUILTIN_TOOL_CATALOG
            .iter()
            .copied()
            .filter(|(name, _)| catalog::HOST_TOOLS_ALLOWED.contains(name))
            .collect()
    } else {
        catalog::BUILTIN_TOOL_CATALOG.to_vec()
    };
    let tools: Vec<Value> = catalog_entries
        .iter()
        .map(|(name, category)| {
            let allowed = !team_host || catalog::HOST_TOOLS_ALLOWED.contains(name);
            let disableable = !team_host && !catalog::is_critical(name);
            let enabled = allowed
                && (if disableable {
                    !disabled.iter().any(|item| item == name)
                } else {
                    true
                });
            let available = allowed && catalog::builtin_available(name, &cfg, availability);
            json!({
                "name": name,
                "source": "builtin",
                "category": category,
                "label": labels.get(*name).map(String::as_str).unwrap_or(name),
                "description": Value::Null,
                "enabled": enabled,
                "disableable": disableable,
                "available": available,
                "plugin_id": Value::Null,
                "plugin_name": Value::Null,
                "plugin_icon": Value::Null,
            })
        })
        .collect();
    json!({ "tools": tools })
}

fn load_row(state: &AppState, agent_id: &str) -> hc_core::Result<Option<AgentRow>> {
    state.db.with(|conn| agents::get(conn, agent_id))
}

fn current_row(state: &AppState, agent_id: &str) -> hc_core::Result<AgentRow> {
    state
        .db
        .with(|conn| agents::get(conn, agent_id))?
        .ok_or_else(|| hc_core::Error::new("AGENT_NOT_FOUND", agent_id.to_string()))
}

#[derive(Debug, Default, Deserialize)]
pub struct PutBody {
    #[serde(default)]
    pub disabled_builtin: Vec<String>,
    #[serde(default)]
    pub plugins: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
pub struct PatchBody {
    pub enabled: bool,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub plugin_id: Option<String>,
}

fn default_source() -> String {
    "builtin".to_string()
}

pub async fn get_tool_settings(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ToolError> {
    let lang = locale(&headers);
    Ok(Json(project(&state, &agent_id, lang)?))
}

pub async fn put_tool_settings(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PutBody>,
) -> Result<Json<Value>, ToolError> {
    let lang = locale(&headers);
    let row = load_row(&state, &agent_id)?.ok_or_else(|| agent_not_found(lang, &agent_id))?;
    if catalog::is_team_kind(&row.kind) {
        return Err(
            DetailError::bad_request("team host tools are fixed to member dispatch").into(),
        );
    }
    state.db.transaction(|conn| {
        let current = agents::get(conn, &agent_id)?
            .ok_or_else(|| hc_core::Error::new("AGENT_NOT_FOUND", agent_id.clone()))?;
        tool_settings::persist_tools_disabled(conn, &current, &body.disabled_builtin)?;
        if let Some(incoming) = &body.plugins {
            let cfg = tool_settings::agent_config(&current);
            let merged = catalog::merge_plugin_tool_settings(cfg.get("plugins"), incoming);
            tool_settings::persist_plugins(conn, &current, merged)?;
        }
        Ok(())
    })?;
    Ok(Json(project(&state, &agent_id, lang)?))
}

pub async fn patch_tool_setting(
    State(state): State<AppState>,
    Path((agent_id, tool_name)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<PatchBody>,
) -> Result<Json<Value>, ToolError> {
    let lang = locale(&headers);
    let name = tool_name.trim().to_string();
    if name.is_empty() {
        return Err(DetailError::bad_request("tool name is required").into());
    }
    let row = load_row(&state, &agent_id)?.ok_or_else(|| agent_not_found(lang, &agent_id))?;
    if catalog::is_team_kind(&row.kind) {
        return Err(
            DetailError::bad_request("team host tools are fixed to member dispatch").into(),
        );
    }
    if body.source == "plugin" {
        let plugin_id = body.plugin_id.as_deref().unwrap_or("").trim().to_string();
        if plugin_id.is_empty() {
            return Err(DetailError::bad_request("plugin_id is required for plugin tools").into());
        }
        let mut incoming = Map::new();
        incoming.insert(
            plugin_id,
            json!({ "tools": { name.clone(): { "enabled": body.enabled } } }),
        );
        let current = current_row(&state, &agent_id)?;
        state.db.with(|conn| {
            let cfg = tool_settings::agent_config(&current);
            let merged = catalog::merge_plugin_tool_settings(cfg.get("plugins"), &incoming);
            tool_settings::persist_plugins(conn, &current, merged)
        })?;
        return Ok(Json(project(&state, &agent_id, lang)?));
    }
    if catalog::is_critical(&name) {
        return Err(DetailError::bad_request(format!("tool {name:?} cannot be disabled")).into());
    }
    let current = current_row(&state, &agent_id)?;
    state.db.with(|conn| {
        let cfg = tool_settings::agent_config(&current);
        let mut disabled = catalog::tools_disabled_set(&cfg);
        if body.enabled {
            disabled.retain(|item| item != &name);
        } else if !disabled.iter().any(|item| item == &name) {
            disabled.push(name.clone());
        }
        tool_settings::persist_tools_disabled(conn, &current, &disabled)
    })?;
    Ok(Json(project(&state, &agent_id, lang)?))
}

/// Router fragment, mounted by [`crate::build_router`].
pub fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, patch};
    axum::Router::new()
        .route(
            "/api/agents/{agent_id}/tool-settings",
            get(get_tool_settings).put(put_tool_settings),
        )
        .route(
            "/api/agents/{agent_id}/tool-settings/{tool_name}",
            patch(patch_tool_setting),
        )
}
