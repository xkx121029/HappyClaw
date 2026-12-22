//! `providers` read surface (`api/routers/providers.py`).
//!
//! The Rust host does not own provider writes, but it resolves the same rows
//! (`hc_db::providers`) the native pipeline calls. Exposing them keeps the
//! Models page and the chat model picker showing exactly what the runtime can
//! use — no invented catalogue, no echoed secrets.

use axum::extract::State;
use axum::Json;
use hc_db::providers::{self, ProviderRow};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `settings.active_model`, stored as `provider/model`.
pub const ACTIVE_MODEL_KEY: &str = "active_model";

/// `providers.py::mask_api_key`: never echo a secret, keep the last four chars.
fn mask_api_key(key: Option<&str>) -> Option<String> {
    let key = key.map(str::trim).filter(|value| !value.is_empty())?;
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 4 {
        return Some("****".to_string());
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    Some(format!("****{tail}"))
}

fn text(extra: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    extra
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// `providers.py::_row_to_dict`.
fn provider_json(row: &ProviderRow) -> Value {
    let extra = row.extra();
    let models = row.models();
    json!({
        "id": row.id,
        "name": row.name,
        "kind": row.kind,
        "base_url": row.base_url,
        "api_key": mask_api_key(row.api_key.as_deref()),
        "api_key_set": row.api_key.as_deref().map(|key| !key.trim().is_empty()).unwrap_or(false),
        "models": models,
        "note": row.note,
        "enabled": row.enabled,
        "model": text(&extra, "model"),
        "stream_usage": extra.get("stream_usage").and_then(Value::as_bool).unwrap_or(false),
        "purpose": text(&extra, "purpose").unwrap_or_else(|| "chat".to_string()),
    })
}

fn number(model: &Value, key: &str) -> Option<i64> {
    model.get(key).and_then(|value| match value {
        Value::Number(number) => number.as_i64(),
        Value::String(raw) => raw.trim().parse::<i64>().ok(),
        _ => None,
    })
}

/// One `providers/resolved` entry (`infra/agents/providers/resolved.py`).
fn resolved_json(row: &ProviderRow, model: &Value) -> Value {
    let model_id = model
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let window = number(model, "context_window").or_else(|| number(model, "max_input_tokens"));
    let max_input = number(model, "max_input_tokens").or(window);
    let max_output = number(model, "max_output_tokens").or_else(|| number(model, "max_tokens"));
    let name = model
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| model_id.clone());
    let input = model
        .get("input")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| vec![Value::String("text".to_string())]);
    json!({
        "provider_id": row.id,
        "provider_name": row.name,
        "provider_kind": row.kind,
        "model": model_id,
        "name": name,
        "input": input,
        "reasoning": false,
        "reasoning_config": null,
        "context_window": window,
        "max_tokens": max_output,
        "max_output_tokens": max_output,
        "max_input_tokens": max_input,
    })
}

fn is_embedding_provider(row: &ProviderRow) -> bool {
    row.extra()
        .get("purpose")
        .and_then(Value::as_str)
        .map(|purpose| purpose.trim().eq_ignore_ascii_case("embedding"))
        .unwrap_or(false)
}

/// Name conventions upstream catalogs ship without an explicit ``embedding``
/// flag (`model_flags.py::_EMBEDDING_NAME_HINTS`).
const EMBEDDING_NAME_HINTS: &[&str] = &["embed", "bge-", "e5-", "gte-"];

fn is_rerank(model: &Value) -> bool {
    if let Some(task) = model.get("task").and_then(Value::as_str) {
        if task.trim().eq_ignore_ascii_case("rerank") {
            return true;
        }
    }
    model
        .get("id")
        .and_then(Value::as_str)
        .map(|id| id.to_ascii_lowercase().contains("rerank"))
        .unwrap_or(false)
}

/// `model_flags.py::is_embedding_model`: explicit flags win, then the naming
/// conventions, with rerankers checked first (the `bge-` family spans both).
fn is_embedding_model(model: &Value) -> bool {
    if model.get("embedding").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    if let Some(task) = model.get("task").and_then(Value::as_str) {
        if task.trim().eq_ignore_ascii_case("embedding") {
            return true;
        }
    }
    if is_rerank(model) {
        return false;
    }
    model
        .get("id")
        .and_then(Value::as_str)
        .map(|id| {
            let lower = id.to_ascii_lowercase();
            EMBEDDING_NAME_HINTS.iter().any(|hint| lower.contains(hint))
        })
        .unwrap_or(false)
}

fn chat_models(row: &ProviderRow) -> Vec<Value> {
    if !row.enabled || is_embedding_provider(row) {
        return Vec::new();
    }
    let has_key = row
        .api_key
        .as_deref()
        .map(|key| !key.trim().is_empty())
        .unwrap_or(false);
    if !has_key {
        return Vec::new();
    }
    row.models()
        .into_iter()
        .filter(|model| {
            hc_native::provider::chat_eligible(row, model)
                && !is_rerank(model)
                && !is_embedding_model(model)
        })
        .collect()
}

pub async fn list_providers(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(providers::list)?;
    Ok(Json(json!(rows
        .iter()
        .map(provider_json)
        .collect::<Vec<_>>())))
}

pub async fn resolved_models(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(providers::list)?;
    let mut out = Vec::new();
    for row in &rows {
        for model in chat_models(row) {
            out.push(resolved_json(row, &model));
        }
    }
    Ok(Json(json!(out)))
}

fn split_active(raw: &str) -> (String, String) {
    match raw.split_once('/') {
        Some((provider, model)) => (provider.trim().to_string(), model.trim().to_string()),
        None => (String::new(), String::new()),
    }
}

pub async fn get_active_model(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let raw = state
        .db
        .with(|conn| hc_db::settings::get(conn, ACTIVE_MODEL_KEY))?
        .unwrap_or_default();
    let (provider_name, model) = split_active(&raw);
    Ok(Json(json!({
        "provider_name": provider_name,
        "model": model,
    })))
}

#[derive(Debug, Deserialize)]
pub struct ActiveModelBody {
    pub provider_name: String,
    pub model: String,
}

pub async fn put_active_model(
    State(state): State<AppState>,
    Json(body): Json<ActiveModelBody>,
) -> Result<Json<Value>, ApiError> {
    let provider_name = body.provider_name.trim().to_string();
    let model = body.model.trim().to_string();
    if provider_name.is_empty() || model.is_empty() {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "provider_name and model are required",
        ));
    }
    let raw = format!("{provider_name}/{model}");
    state
        .db
        .with(|conn| hc_db::settings::put(conn, ACTIVE_MODEL_KEY, &raw))?;
    Ok(Json(json!({
        "provider_name": provider_name,
        "model": model,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, models: Value, extra: Option<&str>, key: Option<&str>) -> ProviderRow {
        ProviderRow {
            id: 1,
            name: name.to_string(),
            kind: "openai".to_string(),
            base_url: Some("https://api.example.test/v1".to_string()),
            api_key: key.map(str::to_string),
            extra_json: extra.map(str::to_string),
            models_json: Some(models.to_string()),
            note: None,
            enabled: true,
        }
    }

    #[test]
    fn masks_keys_without_echoing_them() {
        assert_eq!(mask_api_key(None), None);
        assert_eq!(mask_api_key(Some("   ")), None);
        assert_eq!(mask_api_key(Some("ab")), Some("****".to_string()));
        assert_eq!(
            mask_api_key(Some("sk-12345e80")),
            Some("****5e80".to_string())
        );
    }

    #[test]
    fn provider_json_matches_the_python_row() {
        let entry = row(
            "relay",
            json!([{"id": "spark-x2.6", "enabled": true}]),
            Some(r#"{"purpose":"chat","stream_usage":true,"model":"spark-x2.6"}"#),
            Some("sk-test-1234"),
        );
        let payload = provider_json(&entry);
        assert_eq!(payload["name"], "relay");
        assert_eq!(payload["api_key"], "****1234");
        assert_eq!(payload["api_key_set"], true);
        assert_eq!(payload["purpose"], "chat");
        assert_eq!(payload["stream_usage"], true);
        assert_eq!(payload["model"], "spark-x2.6");
        assert_eq!(payload["models"][0]["id"], "spark-x2.6");
        assert_eq!(payload["note"], Value::Null);
    }

    #[test]
    fn resolved_models_skip_embedding_and_disabled_entries() {
        let chat = row(
            "relay",
            json!([
                {"id": "spark-x2.6", "enabled": true, "input": ["text", "image"],
                 "context_window": 128000},
                {"id": "text-embedding-3-small"},
                {"id": "bge-reranker-v2"},
                {"id": "off", "enabled": false}
            ]),
            None,
            Some("sk-test-1234"),
        );
        let embedding_only = row(
            "onnx",
            json!([{"id": "bge-m3"}]),
            Some(r#"{"purpose":"embedding"}"#),
            Some("onnx"),
        );
        let no_key = row("empty", json!([{"id": "chat"}]), None, None);

        let mut resolved = Vec::new();
        for entry in [&chat, &embedding_only, &no_key] {
            for model in chat_models(entry) {
                resolved.push(resolved_json(entry, &model));
            }
        }
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0]["model"], "spark-x2.6");
        assert_eq!(resolved[0]["context_window"], 128000);
        assert_eq!(resolved[0]["max_input_tokens"], 128000);
        assert_eq!(resolved[0]["max_tokens"], Value::Null);
        assert_eq!(resolved[0]["input"], json!(["text", "image"]));
        assert_eq!(resolved[0]["reasoning"], false);
    }

    #[test]
    fn active_model_ref_splits_once() {
        assert_eq!(
            split_active("relay/spark/x2"),
            ("relay".to_string(), "spark/x2".to_string())
        );
        assert_eq!(split_active(""), (String::new(), String::new()));
        assert_eq!(split_active("nope"), (String::new(), String::new()));
    }

    #[tokio::test]
    async fn active_model_round_trips_through_the_settings_kv() {
        let state = AppState::for_tests();
        let initial = get_active_model(State(state.clone())).await.expect("get").0;
        assert_eq!(initial["provider_name"], "");
        assert_eq!(initial["model"], "");

        let body = ActiveModelBody {
            provider_name: "relay".to_string(),
            model: "spark-x2.6".to_string(),
        };
        let saved = put_active_model(State(state.clone()), Json(body))
            .await
            .expect("put")
            .0;
        assert_eq!(saved["provider_name"], "relay");

        let read_back = get_active_model(State(state)).await.expect("get").0;
        assert_eq!(read_back["model"], "spark-x2.6");
    }
}
