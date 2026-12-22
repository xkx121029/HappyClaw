//! `preferences` routes (`api/routers/preferences.py`).
//!
//! `locale` lives in `users.locale`, exactly like the Python host. The table has
//! no `preferences_json` column in this schema, so the remaining fields
//! (bookmarks, preferred model, reasoning defaults, timezone, sidebar layout)
//! persist in the `settings` KV under `prefs.<user_id>` — real storage, just a
//! different column than upstream.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// Fields the dashboard may read or replace (`PreferencesResponse`).
const FIELDS: &[&str] = &[
    "locale",
    "remote_browser_bookmarks",
    "preferred_model",
    "model_reasoning",
    "timezone",
    "sidebar_nav",
];

fn prefs_key(user_id: i64) -> String {
    format!("prefs.{user_id}")
}

/// `infra/utils/locale.py::normalize_locale`: only `zh` and `en` are served.
fn normalize_locale(raw: Option<&str>) -> String {
    match raw.map(str::trim) {
        Some(value) if value.to_ascii_lowercase().starts_with("en") => "en".to_string(),
        _ => "zh".to_string(),
    }
}

fn defaults(locale: String) -> Map<String, Value> {
    json!({
        "locale": locale,
        "remote_browser_bookmarks": [],
        "preferred_model": null,
        "model_reasoning": {},
        "timezone": null,
        "sidebar_nav": null,
    })
    .as_object()
    .cloned()
    .expect("object literal")
}

/// Merge the stored overrides over the defaults, keeping only known fields.
fn merge(stored: Option<Value>, defaults: Map<String, Value>) -> Value {
    let mut payload = defaults;
    if let Some(Value::Object(stored)) = stored {
        for field in FIELDS {
            if let Some(value) = stored.get(*field) {
                payload.insert((*field).to_string(), value.clone());
            }
        }
    }
    Value::Object(payload)
}

pub async fn get_preferences(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let user_id = state.owner.id;
    let locale = state
        .db
        .with(|conn| Ok(hc_db::users::get(conn, user_id)?.map(|row| row.locale)))?
        .unwrap_or_else(|| state.owner.locale.clone());
    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, &prefs_key(user_id)))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    Ok(Json(merge(
        stored,
        defaults(normalize_locale(Some(&locale))),
    )))
}

pub async fn patch_preferences(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let Some(patch) = body.as_object() else {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "request body must be a JSON object",
        ));
    };
    let touched: Vec<&String> = patch
        .keys()
        .filter(|key| FIELDS.contains(&key.as_str()))
        .collect();
    if touched.is_empty() {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "at least one preference field is required",
        ));
    }

    let user_id = state.owner.id;
    if let Some(Value::String(locale)) = patch.get("locale") {
        let normalized = normalize_locale(Some(locale));
        state
            .db
            .with(|conn| hc_db::users::set_locale(conn, user_id, Some(&normalized)))?;
    }

    let extras: Map<String, Value> = patch
        .iter()
        .filter(|(key, _)| key.as_str() != "locale" && FIELDS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if !extras.is_empty() {
        let key = prefs_key(user_id);
        let existing = state
            .db
            .with(|conn| hc_db::settings::get(conn, &key))?
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .unwrap_or_else(|| json!({}));
        let mut stored = existing.as_object().cloned().unwrap_or_default();
        for (field, value) in extras {
            stored.insert(field, value);
        }
        state
            .db
            .with(|conn| hc_db::settings::put(conn, &key, &Value::Object(stored).to_string()))?;
    }

    get_preferences(State(state)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_normalizes_like_python() {
        assert_eq!(normalize_locale(Some("en-US")), "en");
        assert_eq!(normalize_locale(Some("EN")), "en");
        assert_eq!(normalize_locale(Some("zh-CN")), "zh");
        assert_eq!(normalize_locale(None), "zh");
        assert_eq!(normalize_locale(Some("  ")), "zh");
    }

    #[test]
    fn merge_keeps_only_known_fields() {
        let stored = json!({"preferred_model": "relay/spark", "bogus": 1});
        let payload = merge(Some(stored), defaults("zh".to_string()));
        assert_eq!(payload["preferred_model"], "relay/spark");
        assert!(payload.get("bogus").is_none());
        assert_eq!(payload["remote_browser_bookmarks"], json!([]));
        assert_eq!(payload["model_reasoning"], json!({}));
    }

    #[tokio::test]
    async fn locale_and_extras_round_trip() {
        let state = AppState::for_tests();
        let initial = get_preferences(State(state.clone())).await.expect("get").0;
        assert_eq!(initial["locale"], "zh");
        assert_eq!(initial["preferred_model"], Value::Null);

        let patched = patch_preferences(
            State(state.clone()),
            Json(json!({"locale": "en", "preferred_model": "relay/spark-x2.6"})),
        )
        .await
        .expect("patch")
        .0;
        assert_eq!(patched["locale"], "en");
        assert_eq!(patched["preferred_model"], "relay/spark-x2.6");

        let read_back = get_preferences(State(state)).await.expect("get").0;
        assert_eq!(read_back["locale"], "en");
        assert_eq!(read_back["preferred_model"], "relay/spark-x2.6");
        // Untouched fields stay at their defaults.
        assert_eq!(read_back["remote_browser_bookmarks"], json!([]));
    }

    #[tokio::test]
    async fn empty_patch_is_rejected() {
        let state = AppState::for_tests();
        let err = patch_preferences(State(state), Json(json!({"unknown": 1})))
            .await
            .expect_err("must reject");
        assert_eq!(err.code, "SLASH_BAD_ARGS");
    }
}
