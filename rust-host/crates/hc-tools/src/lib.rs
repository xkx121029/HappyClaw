//! Tool surface for the HappyClaw Rust host (M5).
//!
//! Scope, and why it stops there:
//!
//! * [`catalog`] / [`settings`] — the built-in catalog, denylist normalization
//!   and per-agent `config_json` writes behind `/api/agents/{id}/tool-settings`.
//! * [`envfile`] — `<home>/env`, the dotenv file behind `/api/envs`.
//! * [`probe`] — the three environment gates the settings projection reads.
//!
//! Browser / desktop / terminal *execution* stays in the Python sidecar
//! (`happyclaw_harness`, `happyclaw_browser`); the host owns only the catalog,
//! the persisted switches, and the environment file. Plugin discovery is not
//! ported either: the plugin registry lives in the Python process, so the
//! projection reports built-ins only while `config.plugins` keeps being
//! persisted verbatim.

pub mod catalog;
pub mod envfile;
pub mod probe;
pub mod settings;

pub use catalog::{
    builtin_available, is_critical, is_team_kind, merge_plugin_tool_settings,
    normalize_tools_disabled, tools_disabled_set, Availability, BUILTIN_TOOL_CATALOG,
    CRITICAL_TOOLS, HOST_TOOLS_ALLOWED,
};
pub use envfile::{
    apply_env_file_replace, env_file_path, format_env_file, is_valid_key, load_env_file,
    parse_env_text, save_env_file, search_env_changed, shell_owned_env_key,
};
pub use probe::{adb_binary, availability, device_link_paired, effective_search_source};
pub use settings::{
    agent_config, parse_config_json, parse_search_source, persist_config, persist_plugins,
    persist_tools_disabled,
};
