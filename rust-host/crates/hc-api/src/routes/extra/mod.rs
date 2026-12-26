//! Dashboard surfaces outside the M1–M8 milestone routes.
//!
//! Each file owns one domain and exposes a `router()`. `lib.rs` merges the
//! combined router, so a domain never has to edit the main route table — that
//! keeps parallel work on different files conflict-free.
//!
//! House rules for every handler here:
//! * JSON shapes are copied from the Python host (`http://127.0.0.1:8088`)
//!   response for the same path; never invent fields.
//! * Real data is read from `hc_db` when it exists; otherwise the handler
//!   answers the documented empty/default state instead of faking rows.
//! * Every handler gets at least one `#[cfg(test)]` assertion.

pub mod acp_presets;
pub mod admin_misc;
pub mod admin_writes;
pub mod agent_config_writes;
pub mod agent_ops;
pub mod agents_rest;
pub mod agents_writes;
pub mod auth_users;
pub mod cognition_evolution;
pub mod content_meta;
pub mod content_rest;
pub mod knowledge_models;
pub mod knowledge_writes;
pub mod market_writes;
pub mod memory_meta;
pub mod parity;
pub mod platform_rest;
pub mod platform_writes;
pub mod plugins_connectors;

use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(auth_users::router())
        .merge(agent_ops::router())
        .merge(memory_meta::router())
        .merge(content_meta::router())
        .merge(cognition_evolution::router())
        .merge(knowledge_models::router())
        .merge(plugins_connectors::router())
        .merge(parity::router())
        .merge(agents_writes::router())
        .merge(knowledge_writes::router())
        .merge(market_writes::router())
        .merge(admin_writes::router())
        .merge(platform_writes::router())
        .merge(agent_config_writes::router())
        .merge(admin_misc::router())
        .merge(agents_rest::router())
        .merge(platform_rest::router())
        .merge(content_rest::router())
}
