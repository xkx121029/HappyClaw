//! `GET /api/runtime/activity` — the desktop shell's quit guard
//! (`api/routers/runtime.py`).
//!
//! Counters come from the in-process [`crate::hub::TurnHub`] (active turns and
//! dashboard subscribers) and the control plane (running agents). PTY sessions
//! arrive with `hc-tools` (M5) and cron jobs with `hc-cron` (M4), so both are 0.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::state::AppState;

pub async fn activity(State(state): State<AppState>) -> Json<Value> {
    let active_turns = state.hub.active_turns();
    let terminals = 0i64;
    let running_jobs = 0i64;
    Json(json!({
        "busy": active_turns + terminals + running_jobs > 0,
        "counts": {
            "agent_turn": active_turns,
            "terminal": terminals,
            "cron_job": running_jobs,
        },
        "active_turns": active_turns,
        "dashboard_connections": state.hub.dashboard_connections(),
        "threads_with_subscribers": state.hub.threads_with_subscribers(),
        "terminal_sessions": terminals,
        "running_agents": state.db.count_agents().unwrap_or(0),
        "running_jobs": running_jobs,
        "updated_at": hc_core::now_secs(),
    }))
}
