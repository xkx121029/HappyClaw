//! Optional shared-secret gate (`api/middleware/access_token.py`).
//!
//! HappyClaw normally trusts loopback. When `HAPPYCLAW_ACCESS_TOKEN` (or
//! `access_token` in `config.json`) is set, every `/api/*` request except the
//! liveness probe must present it as:
//!
//! * `X-HappyClaw-Token: <secret>`
//! * `Authorization: Bearer <secret>`
//! * `?happyclaw_token=<secret>` (browsers cannot set headers on WebSockets)
//!
//! Rejections use Python's dedicated envelope — not the `HappyClawError` one:
//! `{"ok": false, "code": "ACCESS_TOKEN_REQUIRED"|"ACCESS_TOKEN_INVALID", "message": "…"}`.

use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

/// Paths reachable without a credential.
const PUBLIC_PATHS: &[&str] = &["/api/health", "/api/docs", "/api/openapi.json"];
const TOKEN_HEADER: &str = "x-happyclaw-token";
const TOKEN_QUERY_KEY: &str = "happyclaw_token";

#[derive(Clone)]
pub struct GateState {
    pub token: Option<String>,
}

impl GateState {
    pub fn new(token: Option<String>) -> Self {
        GateState {
            token: token.filter(|value| !value.trim().is_empty()),
        }
    }

    pub fn enabled(&self) -> bool {
        self.token.is_some()
    }
}

pub async fn gate(State(state): State<GateState>, request: Request, next: Next) -> Response {
    let Some(expected) = state.token.as_deref() else {
        return next.run(request).await;
    };
    let path = request.uri().path();
    if !path.starts_with("/api/")
        || PUBLIC_PATHS.contains(&path)
        || request.method() == axum::http::Method::OPTIONS
    {
        return next.run(request).await;
    }

    let provided = presented_token(&request);
    if provided
        .as_deref()
        .is_some_and(|value| hc_auth::secret_eq(value, expected))
    {
        return next.run(request).await;
    }

    let code = if provided.is_some() {
        "ACCESS_TOKEN_INVALID"
    } else {
        "ACCESS_TOKEN_REQUIRED"
    };
    let message = match code {
        "ACCESS_TOKEN_INVALID" => "访问令牌不正确",
        _ => "需要访问令牌",
    };
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer realm=\"happyclaw\"")],
        Json(json!({ "ok": false, "code": code, "message": message })),
    )
        .into_response()
}

fn presented_token(request: &Request) -> Option<String> {
    let headers = request.headers();
    if let Some(value) = headers.get(TOKEN_HEADER).and_then(|v| v.to_str().ok()) {
        let value = value.trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
    {
        let value = value.trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    let query = request.uri().query()?;
    for pair in query.split('&') {
        let (key, value) = match pair.split_once('=') {
            Some(parts) => parts,
            None => continue,
        };
        if key == TOKEN_QUERY_KEY {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request as HttpRequest;

    fn request(uri: &str) -> Request {
        HttpRequest::builder()
            .uri(uri)
            .body(axum::body::Body::empty())
            .unwrap()
    }

    #[test]
    fn reads_the_three_supported_transports() {
        let mut req = request("/api/agents");
        assert_eq!(presented_token(&req), None);
        req.headers_mut()
            .insert(TOKEN_HEADER, "abc".parse().unwrap());
        assert_eq!(presented_token(&req).as_deref(), Some("abc"));

        let mut req = request("/api/agents");
        req.headers_mut()
            .insert(header::AUTHORIZATION, "Bearer xyz".parse().unwrap());
        assert_eq!(presented_token(&req).as_deref(), Some("xyz"));

        let req = request("/api/agents?happyclaw_token=q1");
        assert_eq!(presented_token(&req).as_deref(), Some("q1"));
    }

    #[test]
    fn blank_tokens_disable_the_gate() {
        assert!(!GateState::new(None).enabled());
        assert!(!GateState::new(Some("   ".to_string())).enabled());
        assert!(GateState::new(Some("s".to_string())).enabled());
    }
}
