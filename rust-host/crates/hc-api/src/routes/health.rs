//! `GET /api/health` — liveness probe, no auth (see `api/routers/health.py`).

use axum::extract::State;
use axum::Json;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::routes::dashboard_build_info;
use crate::state::AppState;
use crate::API_PROTOCOL;

/// Field set mirrors `health()` in the Python router: 8 keys, in the same order.
#[derive(Debug, Serialize)]
pub struct HealthBody {
    pub ok: bool,
    pub api_protocol: u32,
    pub started_at: i64,
    pub db: bool,
    pub users_loaded: i64,
    pub agents_running: i64,
    pub channels: Vec<Value>,
    pub build: Map<String, Value>,
}

pub async fn health(State(state): State<AppState>) -> Json<HealthBody> {
    let users_loaded = state.db.count_users().unwrap_or(0);
    // Python reports `len(agent_registry.list_rows())`, i.e. the owner's agents.
    let agents_running = state
        .db
        .with(|conn| crate::routes::agents::owned_agent_count(conn, state.owner.id))
        .unwrap_or(0);
    Json(HealthBody {
        ok: true,
        api_protocol: API_PROTOCOL,
        started_at: state.started_at,
        db: state.db.schema_version() > 0,
        users_loaded,
        agents_running,
        // Channel health lands with `hc-channels` (M4).
        channels: Vec::new(),
        build: dashboard_build_info(),
    })
}
