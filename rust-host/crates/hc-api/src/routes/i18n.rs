//! `GET /api/i18n/tools` and `GET /api/i18n/skills` (`api/routers/i18n.py`).
//!
//! Labels come from the embedded `data/i18n/*.json` mirrors, so the Rust host
//! serves the same strings as Python without shipping a translator.

use axum::http::{header, HeaderMap};
use axum::Json;
use serde_json::{json, Value};

use crate::i18n;

fn locale(headers: &HeaderMap) -> &'static str {
    hc_auth::owner::resolve_locale_from_header(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok()),
    )
}

pub async fn tool_labels(headers: HeaderMap) -> Json<Value> {
    let lang = locale(&headers);
    Json(json!({
        "locale": lang,
        "labels": i18n::tool_labels(lang),
    }))
}

pub async fn skill_labels(headers: HeaderMap) -> Json<Value> {
    let lang = locale(&headers);
    Json(json!({
        "locale": lang,
        "labels": i18n::skill_labels(lang),
    }))
}
