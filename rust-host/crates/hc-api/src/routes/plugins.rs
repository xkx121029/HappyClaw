//! Plugins surface (`api/routers/plugins.py`).
//!
//! The plugin host (loading `plugin.yaml`, serving `ui/dist`, marketplace
//! installs) is owned by the Python runtime. This host mounts no plugins, so the
//! list is genuinely empty rather than a stub that hides installed ones.

use axum::extract::{Path, State};
use axum::Json;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

pub async fn list_plugins() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/plugins/agents/{agent_id}` (`plugins.py::list_agent_plugins`).
pub async fn agent_plugins(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    crate::routes::agent_extras::agent_row(&state, &agent_id)?;
    Ok(Json(json!({ "plugins": [] })))
}

/// `GET /api/plugins/agents/{agent_id}/tools` (`plugins.py::list_agent_tools`).
pub async fn agent_tools(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    crate::routes::agent_extras::agent_row(&state, &agent_id)?;
    Ok(Json(json!({ "tools": [] })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_plugins_are_mounted_here() {
        assert_eq!(list_plugins().await.0, json!([]));
    }

    #[tokio::test]
    async fn agent_plugin_lists_are_empty_and_unknown_agents_404() {
        let state = AppState::for_tests();
        let err = agent_plugins(State(state.clone()), Path("missing".to_string()))
            .await
            .expect_err("must 404");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
        let err = agent_tools(State(state), Path("missing".to_string()))
            .await
            .expect_err("must 404");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }
}
