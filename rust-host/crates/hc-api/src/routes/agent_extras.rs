//! Per-agent dashboard panels the chat page requests on first paint.
//!
//! Shapes come from `api/routers/skills/read.py`, `api/routers/subagents.py`,
//! `api/routers/channels.py`, `api/routers/chat/routes.py` and
//! `api/routers/chat/history.py`. Skills, subagents and channels are Python-host
//! catalogs; this host has none, so each answers an empty list instead of
//! inventing entries. `welcome` reads the agent's own `welcome_message` column.

use std::path::PathBuf;

use axum::extract::{Path, State};
use axum::Json;
use hc_db::agents::AgentRow;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct RebindBody {
    pub thread_id: String,
}

fn not_found() -> ApiError {
    ApiError::code_zh("AGENT_NOT_FOUND", "agent not found")
}

pub(crate) fn agent_row(state: &AppState, agent_id: &str) -> Result<AgentRow, ApiError> {
    state
        .db
        .with(|conn| hc_db::agents::get(conn, agent_id))?
        .ok_or_else(not_found)
}

pub async fn list_skills(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Ok(Json(json!([])))
}

pub async fn list_subagents(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Ok(Json(json!([])))
}

pub async fn list_channels(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Ok(Json(json!([])))
}

/// Workspace directory for an agent: `config_json.workspace_dir` first, then
/// `<home>/agents/<id>` (same rule as `agents_rest`/`agents_writes`).
fn workspace_dir(state: &AppState, row: &AgentRow) -> PathBuf {
    let configured = hc_tools::agent_config(row)
        .get("workspace_dir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(PathBuf::from);
    configured.unwrap_or_else(|| {
        state
            .config
            .layout
            .root()
            .join("agents")
            .join(&row.agent_id)
    })
}

/// The local subset of Python's `.happyclaw/manifest.json` that the dashboard's
/// empty-chat screen consumes: welcome copy, quick cards and cron examples.
/// These are seeded from the expert catalog at agent creation; reading them
/// from the same home keeps both hosts in sync (no hard-coded duplicate data).
#[derive(Debug, Default)]
pub(crate) struct ManifestCopy {
    pub(crate) welcome_message: Option<Value>,
    pub(crate) quick_prompts: Option<Value>,
    pub(crate) task_examples: Option<Value>,
}

pub(crate) fn read_manifest_copy(state: &AppState, row: &AgentRow) -> ManifestCopy {
    let path = workspace_dir(state, row)
        .join(".happyclaw")
        .join("manifest.json");
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(_) => return ManifestCopy::default(),
    };
    let manifest: Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(_) => return ManifestCopy::default(),
    };
    let pick = |key: &str| -> Option<Value> {
        match manifest.get(key) {
            Some(value) if !value.is_null() => Some(value.clone()),
            _ => None,
        }
    };
    ManifestCopy {
        welcome_message: pick("welcome_message"),
        quick_prompts: pick("quick_prompts"),
        task_examples: pick("task_examples"),
    }
}

/// `chat/routes.py::get_chat_welcome`. Resolution order matches Python:
/// instance-owned DB copy → manifest copy → explicit nulls.
fn welcome_payload(state: &AppState, row: &AgentRow) -> Value {
    let manifest = read_manifest_copy(state, row);
    let message = row
        .welcome_message
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let welcome = match message {
        // DB copy is instance-owned and wins, exactly like Python (line 88).
        Some(text) => json!({ "zh": text, "en": text }),
        None => manifest.welcome_message.unwrap_or(Value::Null),
    };
    let quick_prompts = manifest.quick_prompts.unwrap_or_else(|| json!([]));
    json!({
        "welcome_message": welcome,
        "quick_prompts": quick_prompts,
        "task_examples": manifest.task_examples.unwrap_or(Value::Null),
    })
}

pub async fn chat_welcome(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(welcome_payload(&state, &row)))
}

/// Shared accessor for the cron/examples handler mounted in `agents_rest`.
/// Kept here so welcome and cron read the exact same manifest source.
pub(crate) fn manifest_task_examples(state: &AppState, row: &AgentRow) -> Value {
    read_manifest_copy(state, row)
        .task_examples
        .unwrap_or(Value::Null)
}

/// `chat/history.py::history_migration_status` with nothing left to migrate.
pub async fn history_migration_status(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Ok(Json(json!({
        "remaining": 0,
        "pending": 0,
        "queued": 0,
        "running": 0,
        "failed": 0,
        "processing": false,
        "agent_busy": false,
        "can_start": false,
    })))
}

/// `chat/history.py::rebind_session` — point the dashboard session key at an
/// existing thread. `sessions.thread_id` is the only place this host keeps the
/// "active conversation", so binding is the whole write.
pub async fn rebind_session(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<RebindBody>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let user_id = state.owner.id;
    let bound = state.db.with(|conn| {
        let Some(thread) = hc_db::threads::get(conn, &body.thread_id)? else {
            return Ok(None);
        };
        if thread.agent_id != agent_id || thread.user_id != user_id {
            return Ok(None);
        }
        let session_key = hc_db::sessions::dashboard_key(&agent_id, user_id);
        hc_db::sessions::bind(
            conn,
            &session_key,
            &agent_id,
            user_id,
            hc_db::sessions::CHANNEL_DASHBOARD,
            hc_db::sessions::CHAT_TYPE_DM,
            &thread.thread_id,
        )?;
        Ok(Some((session_key, thread.thread_id)))
    })?;
    let Some((session_key, thread_id)) = bound else {
        return Err(ApiError::code_zh("NOT_FOUND", "thread not found"));
    };
    Ok(Json(json!({
        "session_key": session_key,
        "thread_id": thread_id,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(welcome: Option<&str>) -> AgentRow {
        AgentRow {
            id: 1,
            agent_id: "main".to_string(),
            user_id: Some(1),
            name: "HappyClaw".to_string(),
            description: None,
            persona_mbti: None,
            default_model: None,
            system_prompt: None,
            enabled: true,
            config_json: None,
            last_state: None,
            last_error: None,
            icon: None,
            template_name: None,
            icon_name: None,
            icon_url: None,
            color: None,
            skill_package_ids: None,
            knowledge_base_ids: None,
            mcp_servers: None,
            published_expert_id: None,
            welcome_message: welcome.map(str::to_string),
            is_shared: false,
            kind: "agent".to_string(),
            capabilities_json: None,
            visibility: None,
            origin: None,
            bao_scope: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn welcome_without_a_message_is_explicitly_null() {
        let state = AppState::for_tests();
        let payload = welcome_payload(&state, &row(None));
        assert_eq!(payload["welcome_message"], Value::Null);
        assert_eq!(payload["quick_prompts"], json!([]));
        assert_eq!(payload["task_examples"], Value::Null);

        // Whitespace is treated like "not set", matching Python's strip check.
        let blank = welcome_payload(&state, &row(Some("   ")));
        assert_eq!(blank["welcome_message"], Value::Null);
    }

    #[test]
    fn welcome_reuses_the_agent_copy_for_both_locales() {
        let state = AppState::for_tests();
        let payload = welcome_payload(&state, &row(Some("把要做的事发我。")));
        assert_eq!(payload["welcome_message"]["zh"], "把要做的事发我。");
        assert_eq!(payload["welcome_message"]["en"], "把要做的事发我。");
    }

    #[test]
    fn manifest_supplies_welcome_quick_prompts_and_examples() {
        let state = AppState::for_tests();
        let mut agent = row(None);
        let dir = state
            .config
            .layout
            .root()
            .join("agents")
            .join(&agent.agent_id)
            .join(".happyclaw");
        std::fs::create_dir_all(&dir).expect("mkdir manifest dir");
        std::fs::write(
            dir.join("manifest.json"),
            json!({
                "welcome_message": {"zh": "清单欢迎", "en": "manifest welcome"},
                "quick_prompts": [{"title": {"zh": "卡片", "en": "card"}}],
                "task_examples": {"zh": ["例子"], "en": ["example"]}
            })
            .to_string(),
        )
        .expect("write manifest");
        agent.config_json =
            Some(json!({ "workspace_dir": dir.parent().unwrap().to_string_lossy() }).to_string());

        let payload = welcome_payload(&state, &agent);
        assert_eq!(payload["welcome_message"]["zh"], "清单欢迎");
        assert_eq!(payload["quick_prompts"][0]["title"]["en"], "card");
        assert_eq!(payload["task_examples"]["zh"][0], "例子");

        let examples = read_manifest_copy(&state, &agent).task_examples.unwrap();
        assert_eq!(examples["en"][0], "example");

        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[tokio::test]
    async fn unknown_agent_reports_not_found() {
        let state = AppState::for_tests();
        let err = list_skills(State(state.clone()), Path("missing".to_string()))
            .await
            .expect_err("must 404");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
        assert_eq!(err.status, axum::http::StatusCode::NOT_FOUND);

        let welcome = chat_welcome(State(state), Path("missing".to_string())).await;
        assert!(welcome.is_err());
    }

    #[tokio::test]
    async fn rebind_requires_a_thread_owned_by_this_agent() {
        let state = AppState::for_tests();
        let err = rebind_session(
            State(state),
            Path("missing".to_string()),
            Json(RebindBody {
                thread_id: "thr_x".to_string(),
            }),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }
}
