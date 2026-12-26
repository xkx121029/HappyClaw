//! ACP runner preset catalog shared by the ACP routes.
//!
//! Mirrors the Python host (`infra/agents/settings/acp.py`): harness defaults
//! plus HappyClaw-side presets, with `qwen_code` hidden. Presets are merged
//! into every GET response; stored user overrides win.

use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

pub const ACP_RUNNERS_PREFIX: &str = "acp_runners:user:";
pub const ACP_PARSE_MODES: [&str; 3] = ["call_title", "update_detail", "call_detail"];
pub const ACP_DEFAULT_STDIO_BUFFER: i64 = 50 * 1024 * 1024;

/// (name, command, args, tool_parse_mode).
const ACP_PRESETS: [(&str, &str, &[&str], &str); 17] = [
    ("opencode", "opencode", &["acp"], "update_detail"),
    ("codebuddy", "codebuddy", &["--acp"], "update_detail"),
    ("claude_code", "npx", &["-y", "@zed-industries/claude-agent-acp"], "update_detail"),
    ("codex", "npx", &["-y", "@zed-industries/codex-acp"], "call_detail"),
    ("kimi_code", "kimi", &["acp"], "update_detail"),
    ("cursor_cli", "agent", &["acp"], "update_detail"),
    ("pi", "npx", &["-y", "pi-acp"], "update_detail"),
    ("gemini_cli", "gemini", &["--acp"], "update_detail"),
    ("copilot_cli", "copilot", &["--acp", "--stdio"], "update_detail"),
    ("qoder_cli", "qoder", &["--acp"], "update_detail"),
    ("kiro_cli", "kiro-cli", &["acp"], "update_detail"),
    ("junie_cli", "junie", &["--acp", "true"], "update_detail"),
    ("auggie", "auggie", &["--acp"], "update_detail"),
    ("goose", "goose", &["acp"], "update_detail"),
    ("openhands", "openhands", &["acp"], "update_detail"),
    ("mistral_vibe", "vibe-acp", &[], "update_detail"),
    ("dsh", "dsh", &["--profile", "acp"], "update_detail"),
];

/// Whether `name` is a built-in preset (cannot be deleted).
pub fn is_builtin_runner(name: &str) -> bool {
    ACP_PRESETS.iter().any(|(preset, ..)| *preset == name)
}

fn preset_value(command: &str, args: &[&str], mode: &str) -> Value {
    json!({
        "enabled": false,
        "command": command,
        "args": args,
        "env": {},
        "trusted": true,
        "tool_parse_mode": mode,
        "stdio_buffer_limit_bytes": ACP_DEFAULT_STDIO_BUFFER,
    })
}

/// Fresh copy of every built-in preset, all disabled.
pub fn preset_runners() -> Map<String, Value> {
    let mut out = Map::new();
    for (name, command, args, mode) in ACP_PRESETS {
        out.insert(name.to_string(), preset_value(command, args, mode));
    }
    out
}

/// Presets merged with stored definitions; stored entries win.
pub fn merged_runners(stored: Map<String, Value>) -> Map<String, Value> {
    let mut out = preset_runners();
    for (name, value) in stored {
        out.insert(name, value);
    }
    out
}

fn settings_key(state: &AppState) -> String {
    format!("{ACP_RUNNERS_PREFIX}{}", state.owner.id)
}

/// Read stored overrides and merge them over the preset catalog.
pub fn load_runners(state: &AppState) -> Result<Map<String, Value>, ApiError> {
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, &settings_key(state)))?;
    let mut overrides = Map::new();
    if let Some(raw) = stored {
        if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
            if let Some(object) = parsed.as_object() {
                overrides = object
                    .get("runners")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_else(|| object.clone());
            }
        }
    }
    Ok(merged_runners(overrides))
}

/// Persist user overrides under the Python-compatible settings key.
pub fn save_runners(state: &AppState, runners: &Map<String, Value>) -> Result<(), ApiError> {
    let payload = json!({ "runners": Value::Object(runners.clone()) }).to_string();
    state
        .db
        .with(|conn| hc_db::settings::put(conn, &settings_key(state), &payload))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_catalog_has_new_agents_and_keeps_hidden_qwen_out() {
        let presets = preset_runners();
        assert_eq!(presets.len(), 17);
        assert!(!presets.contains_key("qwen_code"));
        assert_eq!(presets["gemini_cli"]["args"], json!(["--acp"]));
        assert_eq!(presets["copilot_cli"]["args"], json!(["--acp", "--stdio"]));
        assert_eq!(presets["mistral_vibe"]["command"], "vibe-acp");
        assert_eq!(presets["dsh"]["args"], json!(["--profile", "acp"]));
        assert_eq!(presets["opencode"]["enabled"], false);
        assert_eq!(presets["opencode"]["trusted"], true);
        assert!(is_builtin_runner("goose"));
        assert!(!is_builtin_runner("my-runner"));
    }

    #[test]
    fn stored_overrides_win_over_presets() {
        let mut stored = Map::new();
        stored.insert("goose".to_string(), json!({ "enabled": true }));
        let merged = merged_runners(stored);
        assert_eq!(merged["goose"]["enabled"], true);
        assert!(merged.contains_key("dsh"));
    }
}
