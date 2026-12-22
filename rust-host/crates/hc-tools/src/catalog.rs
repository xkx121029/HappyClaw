//! `infra/agents/settings/tool_catalog.py` — the built-in tool catalog and the
//! per-agent denylist rules.
//!
//! The tuple below is a byte-for-byte mirror of `BUILTIN_TOOL_CATALOG` (55
//! entries, order included) because the dashboard renders it as-is. The gating
//! rules in [`builtin_available`] follow the Python function of the same name;
//! every branch that needs a Python runtime (plugin registry, harness probe) is
//! called out in the comment above it.

use serde_json::{Map, Value};

/// Tools that must stay mounted; silently dropped from any denylist.
pub const CRITICAL_TOOLS: &[&str] = &["ls", "read_file", "glob", "grep", "write_todos", "task"];

/// Team hosts only dispatch and keep light memory/time — members do the work
/// (`infra/agents/teams/service.py::HOST_TOOLS_ALLOWED`).
pub const HOST_TOOLS_ALLOWED: &[&str] = &[
    "agent_list",
    "ask_agent",
    "memory_search",
    "memory_get",
    "current_time",
];

const WEB_SEARCH_TOOLS: &[&str] = &[
    "tavily_search",
    "brave_search",
    "deepseek_search",
    "google_search",
    "kimi_search",
    "yuanbao_search",
    "searchfree_search",
    "happysearch_search",
];

const MEDIA_TOOLS: &[&str] = &["generate_image", "generate_video"];

const MEMORY_TOOLS: &[&str] = &["memory_search", "memory_get", "memory_save"];

const DEVICE_LINK_TOOLS: &[&str] = &[
    "phone_screenshot",
    "phone_ui_tree",
    "phone_list_apps",
    "phone_tap",
    "phone_swipe",
    "phone_type_text",
];

const ADB_TOOLS: &[&str] = &[
    "adb_devices",
    "adb_shell",
    "adb_install",
    "adb_uninstall",
    "adb_screenshot",
    "adb_tap",
    "adb_swipe",
    "adb_input_text",
    "adb_keyevent",
];

/// Runtime tool names exposed in the tool-settings dialog (MCP excluded).
pub const BUILTIN_TOOL_CATALOG: &[(&str, &str)] = &[
    ("ls", "filesystem"),
    ("read_file", "filesystem"),
    ("write_file", "filesystem"),
    ("edit_file", "filesystem"),
    ("glob", "filesystem"),
    ("grep", "filesystem"),
    ("execute", "filesystem"),
    ("write_todos", "orchestration"),
    ("task", "orchestration"),
    ("current_time", "misc"),
    ("web_fetch", "web"),
    ("browser_use", "web"),
    ("desktop_screenshot", "web"),
    ("send_file_to_user", "misc"),
    ("read_env_file", "misc"),
    ("write_env_file", "misc"),
    ("ask_user_question", "interaction"),
    ("tavily_search", "web"),
    ("brave_search", "web"),
    ("deepseek_search", "web"),
    ("google_search", "web"),
    ("kimi_search", "web"),
    ("yuanbao_search", "web"),
    ("searchfree_search", "web"),
    ("happysearch_search", "web"),
    ("generate_image", "media"),
    ("generate_video", "media"),
    ("memory_search", "memory"),
    ("memory_get", "memory"),
    ("memory_save", "memory"),
    ("acp_runner", "misc"),
    ("cronjob_list", "cron"),
    ("cronjob_get", "cron"),
    ("cronjob_create", "cron"),
    ("cronjob_update", "cron"),
    ("cronjob_delete", "cron"),
    ("cronjob_run_now", "cron"),
    ("search_knowledge", "knowledge"),
    ("phone_screenshot", "mobile"),
    ("phone_ui_tree", "mobile"),
    ("phone_list_apps", "mobile"),
    ("phone_tap", "mobile"),
    ("phone_swipe", "mobile"),
    ("phone_type_text", "mobile"),
    ("adb_devices", "mobile"),
    ("adb_shell", "mobile"),
    ("adb_install", "mobile"),
    ("adb_uninstall", "mobile"),
    ("adb_screenshot", "mobile"),
    ("adb_tap", "mobile"),
    ("adb_swipe", "mobile"),
    ("adb_input_text", "mobile"),
    ("adb_keyevent", "mobile"),
    ("agent_list", "teams"),
    ("ask_agent", "teams"),
];

pub fn is_critical(name: &str) -> bool {
    CRITICAL_TOOLS.contains(&name)
}

/// `service.py::is_team_agent` — only the exact `kind` marks a dispatch host.
pub fn is_team_kind(kind: &str) -> bool {
    kind == "team"
}

/// `tool_catalog.py::normalize_tools_disabled` — trim, dedupe, drop critical,
/// sort. A missing or non-list value becomes an empty denylist.
pub fn normalize_tools_disabled(raw: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = raw else {
        return Vec::new();
    };
    let mut names: Vec<String> = items
        .iter()
        .map(|item| match item {
            Value::String(text) => text.trim().to_string(),
            other => other.to_string().trim().to_string(),
        })
        .filter(|name| !name.is_empty() && !is_critical(name))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// `tool_catalog.py::tools_disabled_set`.
pub fn tools_disabled_set(cfg: &Map<String, Value>) -> Vec<String> {
    normalize_tools_disabled(cfg.get("tools_disabled"))
}

/// Gate inputs that the Python host reads from process state rather than from
/// the agent config. Collecting them into one struct keeps the route handler
/// free of environment probes.
#[derive(Debug, Clone)]
pub struct Availability {
    /// `get_device_link_manager().is_paired()`.
    pub device_link_enabled: bool,
    /// `adb_runner.adb_available()`.
    pub adb_enabled: bool,
    /// `search/source.py::load_source(...).effective`.
    pub search_source: String,
}

impl Default for Availability {
    fn default() -> Self {
        Availability {
            device_link_enabled: false,
            adb_enabled: false,
            search_source: "happysearch".to_string(),
        }
    }
}

/// `tool_catalog.py::builtin_tool_available`.
pub fn builtin_available(
    name: &str,
    cfg: &Map<String, Value>,
    availability: &Availability,
) -> bool {
    if DEVICE_LINK_TOOLS.contains(&name) {
        return availability.device_link_enabled;
    }
    if ADB_TOOLS.contains(&name) {
        return availability.adb_enabled;
    }
    if MEMORY_TOOLS.contains(&name) {
        if let Some(Value::Bool(enabled)) = cfg
            .get("memory")
            .and_then(|value| value.get("memory_enabled"))
        {
            return *enabled;
        }
        return true;
    }
    if MEDIA_TOOLS.contains(&name) {
        match cfg.get("media_generation") {
            Some(Value::Bool(false)) => return false,
            Some(Value::Object(media)) if media.get("enabled") == Some(&Value::Bool(false)) => {
                return false;
            }
            _ => return true,
        }
    }
    let web_search_on = cfg.get("web_search_tools") != Some(&Value::Bool(false));
    if name == "happysearch_search" {
        let effective = if availability.search_source.is_empty() {
            "happysearch"
        } else {
            availability.search_source.as_str()
        };
        return matches!(effective, "happysearch" | "both") && web_search_on;
    }
    if name == "searchfree_search" {
        let effective = if availability.search_source.is_empty() {
            "happysearch"
        } else {
            availability.search_source.as_str()
        };
        return effective == "searchfree" && web_search_on;
    }
    if WEB_SEARCH_TOOLS.contains(&name) {
        return web_search_on;
    }
    if name == "acp_runner" {
        return cfg
            .get("acp")
            .and_then(|value| value.get("tool_enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }
    true
}

/// `plugin_tool_defaults.py::merge_plugins_tool_settings` — merge `enabled` /
/// `config` per tool without dropping the keys already stored.
pub fn merge_plugin_tool_settings(
    existing: Option<&Value>,
    incoming: &Map<String, Value>,
) -> Map<String, Value> {
    let mut out: Map<String, Value> = match existing {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    for (plugin_id, entry) in incoming {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let Some(incoming_tools) = entry.get("tools").and_then(Value::as_object) else {
            continue;
        };
        let mut plugin_out = out
            .get(plugin_id)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut tools_out = plugin_out
            .get("tools")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (tool_name, tool_body) in incoming_tools {
            let Some(tool_body) = tool_body.as_object() else {
                continue;
            };
            let mut merged = tools_out
                .get(tool_name)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if let Some(enabled) = tool_body.get("enabled") {
                merged.insert(
                    "enabled".into(),
                    Value::Bool(enabled.as_bool().unwrap_or(false)),
                );
            }
            match tool_body.get("config") {
                Some(Value::Object(config)) => {
                    merged.insert("config".into(), Value::Object(config.clone()));
                }
                _ if !merged.contains_key("config") => {
                    merged.insert("config".into(), Value::Object(Map::new()));
                }
                _ => {}
            }
            tools_out.insert(tool_name.clone(), Value::Object(merged));
        }
        plugin_out.insert("tools".into(), Value::Object(tools_out));
        out.insert(plugin_id.clone(), Value::Object(plugin_out));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn catalog_matches_the_python_table() {
        assert_eq!(BUILTIN_TOOL_CATALOG.len(), 55);
        assert_eq!(BUILTIN_TOOL_CATALOG[0], ("ls", "filesystem"));
        assert_eq!(BUILTIN_TOOL_CATALOG[54], ("ask_agent", "teams"));
        // Categories mirror the Python comments: host tools, then mobile, then teams.
        let categories: Vec<&str> = BUILTIN_TOOL_CATALOG.iter().map(|(_, cat)| *cat).collect();
        assert_eq!(categories.iter().filter(|cat| **cat == "cron").count(), 6);
        assert_eq!(
            categories.iter().filter(|cat| **cat == "mobile").count(),
            15
        );
    }

    #[test]
    fn denylist_is_trimmed_sorted_and_critical_free() {
        let raw = json!([" write_file", "read_file", "", "execute", "write_file"]);
        assert_eq!(
            normalize_tools_disabled(Some(&raw)),
            vec!["execute".to_string(), "write_file".to_string()]
        );
        assert!(normalize_tools_disabled(None).is_empty());
        assert!(normalize_tools_disabled(Some(&json!("nope"))).is_empty());
    }

    #[test]
    fn availability_follows_the_gating_rules() {
        let availability = Availability::default();
        let cfg = Map::new();
        assert!(!builtin_available("phone_tap", &cfg, &availability));
        assert!(!builtin_available("adb_shell", &cfg, &availability));
        assert!(builtin_available("read_file", &cfg, &availability));
        assert!(builtin_available("happysearch_search", &cfg, &availability));
        assert!(!builtin_available("searchfree_search", &cfg, &availability));

        let searchfree = Availability {
            search_source: "searchfree".into(),
            ..Availability::default()
        };
        assert!(builtin_available("searchfree_search", &cfg, &searchfree));
        assert!(!builtin_available("happysearch_search", &cfg, &searchfree));

        let mut off = Map::new();
        off.insert("web_search_tools".into(), json!(false));
        assert!(!builtin_available("tavily_search", &off, &availability));

        let mut memory_off = Map::new();
        memory_off.insert("memory".into(), json!({"memory_enabled": false}));
        assert!(!builtin_available(
            "memory_search",
            &memory_off,
            &availability
        ));

        let mut media_off = Map::new();
        media_off.insert("media_generation".into(), json!({"enabled": false}));
        assert!(!builtin_available(
            "generate_image",
            &media_off,
            &availability
        ));

        let mut acp = Map::new();
        acp.insert("acp".into(), json!({"tool_enabled": true}));
        assert!(builtin_available("acp_runner", &acp, &availability));
        assert!(!builtin_available("acp_runner", &Map::new(), &availability));
    }

    #[test]
    fn plugin_merge_keeps_existing_tools_and_fills_config() {
        let existing = json!({
            "demo": {"enabled": true, "tools": {"a": {"enabled": true, "config": {"x": 1}}}}
        });
        let incoming =
            json!({"demo": {"tools": {"a": {"enabled": false}, "b": {"enabled": true}}}});
        let merged = merge_plugin_tool_settings(Some(&existing), incoming.as_object().unwrap());
        let demo = merged.get("demo").unwrap();
        assert_eq!(demo.pointer("/tools/a/enabled"), Some(&json!(false)));
        assert_eq!(demo.pointer("/tools/a/config/x"), Some(&json!(1)));
        assert_eq!(demo.pointer("/tools/b/enabled"), Some(&json!(true)));
        assert_eq!(demo.pointer("/tools/b/config"), Some(&json!({})));
        assert_eq!(demo.get("enabled"), Some(&json!(true)));
    }
}
