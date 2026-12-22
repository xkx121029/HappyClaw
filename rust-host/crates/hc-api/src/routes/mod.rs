//! HTTP route modules, one per Python router.

pub mod agent_extras;
pub mod agents;
pub mod auth;
pub mod chat_ws;
pub mod compat;
pub mod cron;
pub mod envs;
pub mod extra;
pub mod health;
pub mod hitl;
pub mod i18n;
pub mod knowledge;
pub mod notifications;
pub mod ops;
pub mod plugins;
pub mod preferences;
pub mod providers;
pub mod runtime;
pub mod settings;
pub mod setup;
pub mod terminal;
pub mod threads;
pub mod tools;

use serde_json::{Map, Value};

/// `infra/utils/build_info.py::dashboard_build_info`.
///
/// The Python implementation reads the packaged dashboard's build stamp (commit,
/// build time, `index.html` sha256). Static hosting arrives with M3, so the host
/// reports an empty object exactly like a Python install without a dashboard.
pub fn dashboard_build_info() -> Map<String, Value> {
    Map::new()
}
