//! Per-agent config persistence for the tool-settings surface.
//!
//! `agents.config_json` holds harness interaction keys; display metadata lives
//! on columns (`infra/agents/settings/profile.py`). The Rust host writes the
//! column-backed profile fields at agent create/patch time, so this module only
//! maintains the harness keys and strips the profile ones before writing — the
//! same split `dumps_config()` performs.

use hc_core::Result;
use hc_db::agents::{self, AgentPatch, AgentRow};
use rusqlite::Connection;
use serde_json::{Map, Value};

/// `profile.py::PROFILE_CONFIG_KEYS` — never persisted inside `config_json`.
const PROFILE_CONFIG_KEYS: &[&str] = &[
    "expert_id",
    "icon_name",
    "icon_url",
    "color",
    "skill_package_ids",
    "published_expert_id",
    "welcome_message",
    "knowledge_base_ids",
    "mcp_servers",
];

/// `manager.py::_agent_config_dict` — parsed `config_json` with the
/// `skill_package_ids` column overlaid when that column is set.
pub fn agent_config(row: &AgentRow) -> Map<String, Value> {
    let mut cfg = parse_config_json(row.config_json.as_deref());
    if let Some(ids) = parse_id_list(row.skill_package_ids.as_deref()) {
        cfg.insert("skill_package_ids".into(), Value::Array(ids));
    }
    cfg
}

pub fn parse_config_json(raw: Option<&str>) -> Map<String, Value> {
    raw.and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn parse_id_list(raw: Option<&str>) -> Option<Vec<Value>> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(text).ok()?;
    let array = parsed.as_array()?;
    Some(
        array
            .iter()
            .map(|item| match item {
                Value::String(text) => Value::String(text.clone()),
                other => other.clone(),
            })
            .collect(),
    )
}

fn dumps_config(cfg: &Map<String, Value>) -> String {
    let mut harness_only = cfg.clone();
    for key in PROFILE_CONFIG_KEYS {
        harness_only.remove(*key);
    }
    serde_json::to_string(&harness_only).unwrap_or_else(|_| "{}".to_string())
}

/// `workspace_config.py::persist_harness_config` without the column lifting:
/// the profile values were already written to their columns by the agent CRUD
/// paths, so re-deriving them here would only rewrite identical data.
pub fn persist_config(conn: &Connection, agent_id: &str, cfg: &Map<String, Value>) -> Result<()> {
    agents::update(
        conn,
        agent_id,
        &AgentPatch {
            config_json: Some(dumps_config(cfg)),
            ..AgentPatch::default()
        },
    )
}

/// `settings_persistence.py::persist_tools_disabled` — normalize, persist, and
/// return the stored denylist.
pub fn persist_tools_disabled(
    conn: &Connection,
    row: &AgentRow,
    disabled: &[String],
) -> Result<Vec<String>> {
    let mut cfg = agent_config(row);
    let cleaned = crate::catalog::normalize_tools_disabled(Some(&Value::Array(
        disabled.iter().cloned().map(Value::String).collect(),
    )));
    cfg.insert(
        "tools_disabled".into(),
        Value::Array(cleaned.iter().cloned().map(Value::String).collect()),
    );
    persist_config(conn, &row.agent_id, &cfg)?;
    Ok(cleaned)
}

/// `settings_persistence.py::persist_plugin_tools_config`.
pub fn persist_plugins(
    conn: &Connection,
    row: &AgentRow,
    plugins: Map<String, Value>,
) -> Result<()> {
    let mut cfg = agent_config(row);
    cfg.insert("plugins".into(), Value::Object(plugins));
    persist_config(conn, &row.agent_id, &cfg)
}

/// `search/source.py::parse_source` — normalize an alias/exact value.
pub fn parse_search_source(value: &str) -> Option<&'static str> {
    let raw = value.trim().to_ascii_lowercase();
    let normalized = match raw.as_str() {
        "happy" | "happy_search" => "happysearch",
        "native" | "native_search" => "searchfree",
        "combined" | "mix" => "both",
        other => other,
    };
    match normalized {
        "happysearch" => Some("happysearch"),
        "searchfree" => Some("searchfree"),
        "both" => Some("both"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::Db;
    use serde_json::json;

    fn row_with_config(config_json: &str) -> (Db, AgentRow) {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            agents::create(
                conn,
                &agents::NewAgent {
                    agent_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHE",
                    user_id: None,
                    name: "A",
                    config_json: Some(config_json),
                    ..agents::NewAgent::default()
                },
            )
        })
        .expect("insert");
        let row = db
            .get_agent("01JD3ZK8Q9V6M2WQ4S7T1B5XHE")
            .expect("get")
            .expect("row");
        (db, row)
    }

    #[test]
    fn persists_denylist_without_profile_keys() {
        let (db, row) = row_with_config(r#"{"temperature":0.2,"color":"red"}"#);
        db.with(|conn| {
            let stored =
                persist_tools_disabled(conn, &row, &[" write_file".into(), "read_file".into()])?;
            assert_eq!(stored, vec!["write_file".to_string()]);
            let updated = agents::get(conn, &row.agent_id)?.expect("row");
            let cfg = parse_config_json(updated.config_json.as_deref());
            assert_eq!(cfg.get("tools_disabled"), Some(&json!(["write_file"])));
            assert_eq!(cfg.get("temperature"), Some(&json!(0.2)));
            assert!(cfg.get("color").is_none());
            Ok(())
        })
        .expect("persist");
    }

    #[test]
    fn column_ids_are_overlaid_onto_the_config() {
        let (_db, mut row) = row_with_config("{}");
        row.skill_package_ids = Some(r#"["pkg-1"]"#.to_string());
        let cfg = agent_config(&row);
        assert_eq!(cfg.get("skill_package_ids"), Some(&json!(["pkg-1"])));
    }

    #[test]
    fn search_source_aliases_match_python() {
        assert_eq!(parse_search_source("Happy"), Some("happysearch"));
        assert_eq!(parse_search_source("native"), Some("searchfree"));
        assert_eq!(parse_search_source("mix"), Some("both"));
        assert_eq!(parse_search_source("both"), Some("both"));
        assert_eq!(parse_search_source("nope"), None);
    }
}
