//! Axum application for the HappyClaw Rust host.
//!
//! Route paths, JSON shapes and error codes are copied from the FastAPI routers
//! so the existing React dashboard talks to this host unchanged. What is mounted
//! here is exactly the M1 control plane; anything else is listed in the README
//! "未实现" table with the milestone that will add it.

pub mod access_token;
pub mod error;
pub mod hitl;
pub mod hub;
pub mod i18n;
pub mod routes;
pub mod state;

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::Router;
use tower_http::services::{ServeDir, ServeFile};
use tracing::info;

pub use error::ApiError;
pub use state::AppState;

/// Mirrors `API_PROTOCOL` in `api/routers/health.py`; the phone client refuses to
/// connect below its own `MIN_API_PROTOCOL`.
pub const API_PROTOCOL: u32 = 2;
/// Error code returned by endpoints whose implementation needs a later milestone.
pub const ERROR_HOST_NOT_IMPLEMENTED: &str = "HOST_NOT_IMPLEMENTED";

pub fn build_router(state: AppState) -> Router {
    let gate = access_token::GateState::new(state.config.access_token.clone());

    let router = Router::new()
        // ── health ──────────────────────────────────────────────────────────
        .route("/api/health", get(routes::health::health))
        // ── setup ───────────────────────────────────────────────────────────
        .route("/api/setup/status", get(routes::setup::status))
        .route(
            "/api/setup/validate-token",
            get(routes::setup::validate_token),
        )
        .route("/api/setup/begin", post(routes::setup::begin))
        .route(
            "/api/setup/verify-password",
            post(routes::setup::verify_password),
        )
        .route(
            "/api/setup/initial-admin",
            post(routes::setup::initial_admin),
        )
        .route("/api/setup/finish", post(routes::setup::finish))
        .route("/api/setup/database", post(routes::setup::apply_database))
        // ── auth (single user, no credentials) ──────────────────────────────
        .route("/api/auth/captcha", get(routes::auth::captcha))
        .route("/api/auth/login", post(routes::auth::login))
        .route("/api/auth/logout", post(routes::auth::logout))
        .route(
            "/api/auth/me",
            get(routes::auth::me).patch(routes::auth::update_me),
        )
        .route(
            "/api/auth/me/avatar",
            post(routes::auth::upload_my_avatar).delete(routes::auth::delete_my_avatar),
        )
        .route(
            "/api/users/{user_id}/avatar",
            get(routes::auth::user_avatar),
        )
        // ── i18n ────────────────────────────────────────────────────────────
        .route("/api/i18n/tools", get(routes::i18n::tool_labels))
        .route("/api/i18n/skills", get(routes::i18n::skill_labels))
        // ── settings ────────────────────────────────────────────────────────
        .route("/api/settings/timezone", get(routes::settings::timezone))
        .route("/api/settings/upload", get(routes::settings::upload))
        .route("/api/settings/hitl", get(routes::settings::hitl))
        // ── runtime ─────────────────────────────────────────────────────────
        .route("/api/runtime/activity", get(routes::runtime::activity))
        // ── agents ──────────────────────────────────────────────────────────
        .route(
            "/api/agents",
            get(routes::agents::list_agents).post(routes::agents::create_agent),
        )
        .route(
            "/api/agents/{agent_id}",
            get(routes::agents::get_agent)
                .patch(routes::agents::patch_agent)
                .delete(routes::agents::delete_agent),
        )
        .route(
            "/api/agents/{agent_id}/read",
            post(routes::agents::mark_read),
        )
        .route(
            "/api/agents/{agent_id}/status",
            get(routes::agents::agent_status),
        )
        .route(
            "/api/agents/{agent_id}/stop",
            post(routes::agents::stop_agent),
        )
        .route(
            "/api/agents/{agent_id}/start",
            post(routes::agents::needs_harness),
        )
        .route(
            "/api/agents/{agent_id}/reload",
            post(routes::agents::needs_harness),
        )
        .route(
            "/api/agents/{agent_id}/avatar",
            get(routes::agents::get_agent_avatar)
                .post(routes::agents::upload_agent_avatar)
                .delete(routes::agents::delete_agent_avatar),
        )
        .route(
            "/api/agents/{agent_id}/restart",
            patch(routes::agents::needs_harness),
        )
        // ── chat WebSocket ──────────────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/chat/ws",
            get(routes::chat_ws::chat_ws),
        )
        // ── dashboard notifications ─────────────────────────────────────────
        .route(
            "/api/notifications/ws",
            get(routes::notifications::notifications_ws),
        )
        // ── dashboard compatibility (read-only empty state) ─────────────────
        .route(
            "/api/connector/pair/pending",
            get(routes::compat::connector_pending),
        )
        .route("/api/bao/tasks", get(routes::compat::bao_tasks))
        .route(
            "/api/bridge/connections",
            get(routes::compat::bridge_connections),
        )
        .route("/api/update/status", get(routes::compat::update_status))
        .route("/api/update/check", get(routes::compat::update_check))
        .route("/api/cron/settings", get(routes::compat::cron_settings))
        .route("/api/voice/active", get(routes::compat::voice_active))
        .route(
            "/api/channels/plugin-kinds",
            get(routes::compat::channel_plugin_kinds),
        )
        .route(
            "/api/connector-instances",
            get(routes::compat::connector_instances),
        )
        .route("/api/slash/commands", get(routes::compat::slash_commands))
        .route(
            "/api/admin/usage/summary",
            get(routes::compat::usage_summary),
        )
        .route("/api/usage/summary", get(routes::compat::usage_summary))
        .route(
            "/api/storage-backends",
            get(routes::compat::storage_backends),
        )
        .route(
            "/api/experts/published",
            get(routes::compat::published_experts),
        )
        .route(
            "/api/connector/replies",
            get(routes::compat::connector_replies),
        )
        .route(
            "/api/connector/devices",
            get(routes::compat::connector_devices),
        )
        .route(
            "/api/filesystem/defaults",
            get(routes::compat::filesystem_defaults),
        )
        .route("/api/phone-access", get(routes::compat::phone_access))
        .route(
            "/api/browser/record-replay/status",
            get(routes::compat::browser_record_replay_status),
        )
        .route(
            "/api/admin/tls/status",
            get(routes::compat::admin_tls_status),
        )
        .route(
            "/api/admin/backup/list",
            get(routes::compat::admin_backup_list),
        )
        .route(
            "/api/admin/backup/auto",
            get(routes::compat::admin_backup_auto),
        )
        .route(
            "/api/admin/backup/status",
            get(routes::compat::admin_backup_status),
        )
        .route(
            "/api/admin/observability/langfuse",
            get(routes::compat::admin_observability_langfuse),
        )
        .route(
            "/api/bao/settings",
            get(routes::compat::bao_settings).patch(routes::compat::patch_bao_settings),
        )
        .route(
            "/api/dsh-compat/status",
            get(routes::compat::dsh_compat_status),
        )
        .route(
            "/api/dsh-compat/slots",
            get(routes::compat::dsh_compat_slots),
        )
        // ── plugins / preferences / providers ───────────────────────────────
        .route("/api/plugins", get(routes::plugins::list_plugins))
        .route(
            "/api/plugins/agents/{agent_id}",
            get(routes::plugins::agent_plugins),
        )
        .route(
            "/api/plugins/agents/{agent_id}/tools",
            get(routes::plugins::agent_tools),
        )
        .route(
            "/api/preferences",
            get(routes::preferences::get_preferences).patch(routes::preferences::patch_preferences),
        )
        .route("/api/providers", get(routes::providers::list_providers))
        .route(
            "/api/providers/resolved",
            get(routes::providers::resolved_models),
        )
        .route(
            "/api/providers/active-model",
            get(routes::providers::get_active_model).put(routes::providers::put_active_model),
        )
        // ── per-agent dashboard panels ──────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/skills",
            get(routes::extra::agent_config_writes::skills_list)
                .post(routes::extra::agent_config_writes::create_skill),
        )
        .route(
            "/api/agents/{agent_id}/subagents",
            get(routes::agent_extras::list_subagents),
        )
        .route(
            "/api/agents/{agent_id}/channels",
            get(routes::extra::agent_config_writes::channels_list)
                .post(routes::extra::agent_config_writes::create_channel),
        )
        .route(
            "/api/agents/{agent_id}/chat/welcome",
            get(routes::agent_extras::chat_welcome),
        )
        .route(
            "/api/agents/{agent_id}/session",
            axum::routing::patch(routes::agent_extras::rebind_session),
        )
        .route(
            "/api/agents/{agent_id}/history-migration/status",
            get(routes::agent_extras::history_migration_status),
        )
        // ── threads & history (hc-chat) ─────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/threads",
            get(routes::threads::list_threads).post(routes::threads::create_thread),
        )
        .route(
            "/api/agents/{agent_id}/threads/{thread_id}",
            axum::routing::patch(routes::threads::patch_thread)
                .delete(routes::threads::delete_thread),
        )
        .route(
            "/api/agents/{agent_id}/threads/{thread_id}/read",
            post(routes::threads::mark_read),
        )
        .route(
            "/api/agents/{agent_id}/threads/{thread_id}/cancel",
            post(routes::threads::cancel_thread),
        )
        .route(
            "/api/agents/{agent_id}/threads/{thread_id}/history",
            get(routes::threads::thread_history),
        )
        // ── HITL ────────────────────────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/chat/hitl/pending",
            get(routes::hitl::list_pending),
        )
        .route(
            "/api/agents/{agent_id}/chat/hitl/resume",
            post(routes::hitl::resume),
        )
        // ── cron (hc-cron) ──────────────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/cron",
            get(routes::cron::list_jobs).post(routes::cron::create_job),
        )
        .route(
            "/api/agents/{agent_id}/cron/{cron_id}",
            patch(routes::cron::patch_job).delete(routes::cron::delete_job),
        )
        .route(
            "/api/agents/{agent_id}/cron/{cron_id}/run",
            post(routes::cron::run_now),
        )
        .route(
            "/api/agents/{agent_id}/cron/{cron_id}/runs",
            get(routes::cron::list_runs),
        )
        // ── tool settings (hc-tools) ────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/tool-settings",
            get(routes::tools::get_tool_settings).put(routes::tools::put_tool_settings),
        )
        .route(
            "/api/agents/{agent_id}/tool-settings/{tool_name}",
            patch(routes::tools::patch_tool_setting),
        )
        // ── terminal context ────────────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/terminal/context",
            get(routes::terminal::terminal_context),
        )
        // ── global env file (hc-tools) ──────────────────────────────────────
        .route(
            "/api/envs",
            get(routes::envs::list_envs).put(routes::envs::batch_save_envs),
        )
        .route(
            "/api/envs/{key}",
            axum::routing::delete(routes::envs::delete_env),
        )
        // ── knowledge bases (hc-knowledge) ──────────────────────────────────
        .route(
            "/api/knowledge-bases",
            get(routes::knowledge::list_bases).post(routes::knowledge::create_base),
        )
        .route(
            "/api/knowledge-bases/capability",
            get(routes::knowledge::capability),
        )
        .route(
            "/api/knowledge-bases/default-open",
            get(routes::knowledge::default_open_bases),
        )
        .route(
            "/api/knowledge-bases/{kb_id}",
            get(routes::knowledge::get_base)
                .patch(routes::knowledge::update_base)
                .delete(routes::knowledge::delete_base),
        )
        // ── backup archives (hc-ops) ────────────────────────────────────────
        .route("/api/backup/list", get(routes::ops::list))
        .route("/api/backup/status", get(routes::ops::status))
        .route("/api/backup/create", post(routes::ops::create))
        .route("/api/backup/verify", get(routes::ops::verify))
        .route("/api/backup/import", post(routes::ops::import))
        .route(
            "/api/backup/files/{filename}",
            get(routes::ops::download).delete(routes::ops::delete),
        )
        .route(
            "/api/backup/files/{filename}/restore",
            post(routes::ops::restore),
        )
        // ── startup self-check (hc-ops) ─────────────────────────────────────
        .route("/api/health/selfcheck", get(routes::ops::selfcheck));

    let mut app = router
        .merge(routes::extra::router())
        .with_state(state.clone());

    // Dashboard hosting: serve `<home>/dashboard` with an SPA fallback. The
    // packaged React build is copied there by the installer (M7); when the
    // directory is absent the host serves API only, exactly like a Python
    // install with `enable_dashboard = false`.
    if state.config.enable_dashboard {
        let root = state.config.layout.root().join("dashboard");
        let index = root.join("index.html");
        if index.is_file() {
            app = app.fallback_service(ServeDir::new(&root).fallback(ServeFile::new(index)));
        }
    }

    app.layer(middleware::from_fn_with_state(gate, access_token::gate))
        .layer(middleware::from_fn(log_requests))
        .layer(middleware::from_fn(api_not_found_envelope))
}

/// Give unmatched `/api/*` routes the same JSON error envelope Python returns.
///
/// Axum's default 404 (and the SPA `ServeDir` fallback) answer with an empty
/// body. Python instead answers `{"error":{"code":"NOT_FOUND",...}}` for every
/// unmatched API path (including the retired single-user prefixes). Clients
/// that read `error.code` break on the empty body, so fill it in here — but
/// only for genuinely empty 404s, leaving handlers that already produced a
/// body (e.g. `detail` errors or a localized envelope) untouched.
async fn api_not_found_envelope(request: Request, next: Next) -> Response {
    let is_api = request.uri().path().starts_with("/api/");
    let response = next.run(request).await;
    if !is_api || response.status() != StatusCode::NOT_FOUND {
        return response;
    }
    let (parts, body) = response.into_parts();
    match to_bytes(body, 4096).await {
        Ok(bytes) if bytes.is_empty() => {
            ApiError::code("zh", "NOT_FOUND", "未找到。").into_response()
        }
        Ok(bytes) => Response::from_parts(parts, Body::from(bytes)),
        Err(_) => Response::from_parts(parts, Body::empty()),
    }
}

async fn log_requests(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let started = std::time::Instant::now();
    let response = next.run(request).await;
    info!(
        %method,
        path = %path,
        status = response.status().as_u16(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "http"
    );
    response
}
