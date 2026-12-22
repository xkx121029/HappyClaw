//! Provider / model resolution.
//!
//! The control plane is shared with the Python host: rows in `providers` describe
//! credentials and a model catalogue, `agents.default_model` and
//! `settings.active_model` pin a `provider/model` reference. This module turns
//! those rows into a [`ResolvedProvider`] the LLM client can call, following the
//! same precedence as `ProviderStore.resolve_explicit_default_model`:
//!
//! `HAPPYCLAW_NATIVE_MODEL` → `agents.default_model` → `config.default_model`
//! → `settings.active_model` → the first usable catalogue entry.
//!
//! A pinned reference that is no longer usable falls through to auto-routing
//! instead of failing, which is what the dashboard expects after a model is
//! deleted or disabled.

use std::collections::BTreeMap;

use hc_db::providers::ProviderRow;
use hc_gateway::PipelineError;
use serde_json::{Map, Value};

pub const ERROR_NO_MODEL: &str = "AGENT_NO_MODEL";

/// Wire protocol a provider speaks. `kind` values map exactly like Python's
/// `KIND_TO_PROTOCOL`: only `anthropic` differs from the OpenAI shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    OpenAi,
    Anthropic,
}

pub fn protocol_for_kind(kind: &str) -> Protocol {
    match kind.trim().to_ascii_lowercase().as_str() {
        "anthropic" => Protocol::Anthropic,
        _ => Protocol::OpenAi,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedProvider {
    pub name: String,
    pub protocol: Protocol,
    pub base_url: String,
    pub api_key: String,
    pub headers: BTreeMap<String, String>,
    pub model: String,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
    /// Send `stream_options.include_usage`. Off unless `extra_json` opts in:
    /// strict OpenAI-compatible relays reject the field with 422.
    pub stream_usage: bool,
}

/// Split `provider/model` on the first slash. Model ids may themselves contain
/// slashes, so only the first segment is the provider name.
pub fn split_ref(raw: &str) -> Option<(String, String)> {
    let (provider, model) = raw.trim().split_once('/')?;
    let provider = provider.trim();
    let model = model.trim();
    if provider.is_empty() || model.is_empty() {
        return None;
    }
    Some((provider.to_string(), model.to_string()))
}

fn is_embedding_provider(row: &ProviderRow) -> bool {
    row.extra()
        .get("purpose")
        .and_then(Value::as_str)
        .map(|purpose| purpose.trim().eq_ignore_ascii_case("embedding"))
        .unwrap_or(false)
}

fn is_local_kind(kind: &str) -> bool {
    kind.trim().eq_ignore_ascii_case("ollama")
}

/// Is one `models_json` entry a chat model the runtime can call?
pub fn chat_eligible(provider: &ProviderRow, model: &Value) -> bool {
    if is_embedding_provider(provider) {
        return false;
    }
    let id = model.get("id").and_then(Value::as_str).unwrap_or("").trim();
    if id.is_empty() {
        return false;
    }
    if model.get("enabled").and_then(Value::as_bool) == Some(false) {
        return false;
    }
    if model.get("embedding").and_then(Value::as_bool) == Some(true) {
        return false;
    }
    !model
        .get("task")
        .and_then(Value::as_str)
        .map(|task| task.trim().eq_ignore_ascii_case("embedding"))
        .unwrap_or(false)
}

fn provider_usable(row: &ProviderRow) -> bool {
    if !row.enabled || is_embedding_provider(row) {
        return false;
    }
    let api_key = row.api_key.as_deref().unwrap_or("").trim();
    // Local runtimes (Ollama) usually have no API key at all.
    if api_key.is_empty() && !is_local_kind(&row.kind) {
        return false;
    }
    row.models().iter().any(|model| chat_eligible(row, model))
}

fn default_base_url(protocol: Protocol, kind: &str) -> &'static str {
    match protocol {
        Protocol::Anthropic => "https://api.anthropic.com",
        Protocol::OpenAi if is_local_kind(kind) => "http://127.0.0.1:11434/v1",
        Protocol::OpenAi => "https://api.openai.com/v1",
    }
}

fn trim_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

fn headers_of(row: &ProviderRow) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    if let Some(raw) = row.extra().get("headers").and_then(Value::as_object) {
        for (key, value) in raw {
            let Some(value) = value.as_str() else {
                continue;
            };
            let key = key.trim();
            if key.is_empty() || value.trim().is_empty() {
                continue;
            }
            headers.insert(key.to_string(), value.to_string());
        }
    }
    headers
}

fn number(config: &Map<String, Value>, key: &str) -> Option<f64> {
    config.get(key).and_then(|value| match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    })
}

fn model_number(model: &Value, key: &str) -> Option<f64> {
    model.get(key).and_then(|value| match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    })
}

fn build(
    row: &ProviderRow,
    model_id: &str,
    model: &Value,
    agent_config: &Map<String, Value>,
) -> ResolvedProvider {
    let protocol = protocol_for_kind(&row.kind);
    let base_url = row
        .base_url
        .as_deref()
        .map(trim_base_url)
        .filter(|base| !base.is_empty())
        .unwrap_or_else(|| default_base_url(protocol, &row.kind).to_string());

    let temperature = number(agent_config, "temperature").map(|value| value.clamp(0.0, 2.0));
    let max_tokens = number(agent_config, "max_tokens")
        .or_else(|| model_number(model, "max_output_tokens"))
        .or_else(|| model_number(model, "max_tokens"))
        .filter(|value| *value > 0.0)
        .map(|value| value.min(128_000.0) as u32);

    let stream_usage = row
        .extra()
        .get("stream_usage")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    ResolvedProvider {
        name: row.name.clone(),
        protocol,
        base_url,
        api_key: row.api_key.clone().unwrap_or_default(),
        headers: headers_of(row),
        model: model_id.to_string(),
        temperature,
        max_tokens,
        stream_usage,
    }
}

fn resolve_ref(
    providers: &[ProviderRow],
    reference: &str,
    agent_config: &Map<String, Value>,
) -> Option<ResolvedProvider> {
    let (provider_name, model_id) = split_ref(reference)?;
    let row = providers.iter().find(|row| row.name == provider_name)?;
    if !provider_usable(row) {
        return None;
    }
    let model = row.models().into_iter().find(|model| {
        model.get("id").and_then(Value::as_str).map(str::trim) == Some(model_id.as_str())
            && chat_eligible(row, model)
    })?;
    Some(build(row, &model_id, &model, agent_config))
}

/// Resolve the model for one turn.
pub fn resolve(
    providers: &[ProviderRow],
    agent_default_model: Option<&str>,
    agent_config: &Map<String, Value>,
    active_model: Option<&str>,
    env_model: Option<&str>,
) -> Result<ResolvedProvider, PipelineError> {
    let mut candidates: Vec<&str> = Vec::new();
    for candidate in [
        env_model,
        agent_default_model,
        agent_config.get("default_model").and_then(Value::as_str),
        active_model,
    ]
    .into_iter()
    .flatten()
    {
        let candidate = candidate.trim();
        if candidate.is_empty() || candidate.eq_ignore_ascii_case("auto") {
            continue;
        }
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }

    for candidate in candidates {
        if let Some(resolved) = resolve_ref(providers, candidate, agent_config) {
            return Ok(resolved);
        }
    }

    for row in providers {
        if !provider_usable(row) {
            continue;
        }
        for model in row.models() {
            if !chat_eligible(row, &model) {
                continue;
            }
            let Some(model_id) = model.get("id").and_then(Value::as_str) else {
                continue;
            };
            return Ok(build(row, model_id.trim(), &model, agent_config));
        }
    }

    Err(PipelineError::new(
        ERROR_NO_MODEL,
        "还没有配置可用的模型：请先在「模型」里添加并启用一个模型，\
         或用 HAPPYCLAW_NATIVE_MODEL=provider/model 指定。",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn provider(name: &str, kind: &str, models: Value) -> ProviderRow {
        ProviderRow {
            id: 1,
            name: name.into(),
            kind: kind.into(),
            base_url: Some("https://api.example.test/v1".into()),
            api_key: Some("sk-test".into()),
            extra_json: None,
            models_json: Some(models.to_string()),
            note: None,
            enabled: true,
        }
    }

    #[test]
    fn splits_only_on_the_first_slash() {
        assert_eq!(
            split_ref(" openrouter/anthropic/claude-3.5 "),
            Some(("openrouter".into(), "anthropic/claude-3.5".into()))
        );
        assert_eq!(split_ref("no-slash"), None);
        assert_eq!(split_ref("/model"), None);
        assert_eq!(split_ref("provider/"), None);
    }

    #[test]
    fn filters_embedding_and_disabled_models() {
        let row = provider(
            "p",
            "openai",
            json!([
                {"id": "chat", "enabled": true},
                {"id": "off", "enabled": false},
                {"id": "embed", "embedding": true},
                {"id": "task-embed", "task": "embedding"},
                {"id": ""}
            ]),
        );
        let eligible: Vec<String> = row
            .models()
            .into_iter()
            .filter(|model| chat_eligible(&row, model))
            .map(|model| model["id"].as_str().unwrap_or("").to_string())
            .collect();
        assert_eq!(eligible, vec!["chat".to_string()]);
    }

    #[test]
    fn explicit_refs_follow_precedence_and_fall_back() {
        let providers = vec![
            provider(
                "first",
                "openai",
                json!([{"id": "m1", "max_output_tokens": 2048}]),
            ),
            provider("second", "anthropic", json!([{"id": "m2"}])),
        ];
        let config = Map::new();

        let resolved = resolve(
            &providers,
            Some("second/m2"),
            &config,
            Some("first/m1"),
            None,
        )
        .expect("agent default wins");
        assert_eq!(resolved.name, "second");
        assert_eq!(resolved.protocol, Protocol::Anthropic);

        let resolved = resolve(&providers, Some("gone/x"), &config, Some("first/m1"), None)
            .expect("unusable pin falls through");
        assert_eq!(resolved.name, "first");
        assert_eq!(resolved.model, "m1");
        assert_eq!(resolved.max_tokens, Some(2048));

        let resolved =
            resolve(&providers, None, &config, None, Some("second/m2")).expect("env override wins");
        assert_eq!(resolved.name, "second");
    }

    #[test]
    fn auto_routes_to_the_first_eligible_model() {
        let providers = vec![
            provider("empty", "openai", json!([])),
            provider("usable", "openai", json!([{"id": "m1"}])),
        ];
        let resolved = resolve(&providers, None, &Map::new(), None, None).expect("auto route");
        assert_eq!(resolved.name, "usable");
        assert_eq!(resolved.model, "m1");
        assert_eq!(resolved.base_url, "https://api.example.test/v1");
    }

    #[test]
    fn ollama_needs_no_api_key_and_has_a_local_default_base() {
        let mut row = provider("local", "ollama", json!([{"id": "qwen"}]));
        row.api_key = None;
        row.base_url = None;
        let resolved = resolve(&[row], None, &Map::new(), None, None).expect("local");
        assert_eq!(resolved.api_key, "");
        assert_eq!(resolved.base_url, "http://127.0.0.1:11434/v1");
    }

    #[test]
    fn no_usable_provider_reports_agent_no_model() {
        let mut disabled = provider("p", "openai", json!([{"id": "m"}]));
        disabled.enabled = false;
        let err = resolve(&[disabled], None, &Map::new(), None, None).expect_err("no model");
        assert_eq!(err.code, ERROR_NO_MODEL);
    }
}
