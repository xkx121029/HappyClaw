//! Integration tests for the M1 control plane: identity, agents CRUD, settings,
//! i18n and the optional access-token gate. Everything runs in-process against
//! an in-memory SQLite database with the full migrated schema.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use hc_api::{build_router, AppState};
use hc_core::Config;
use serde_json::{json, Value};
use tower::ServiceExt;

struct TestApp {
    app: Router,
}

impl TestApp {
    fn new() -> Self {
        TestApp {
            app: build_router(AppState::for_tests()),
        }
    }

    fn with_config(config: Config) -> Self {
        TestApp {
            app: build_router(AppState::in_memory(config).expect("state")),
        }
    }

    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.call_with(method, uri, body, &[]).await
    }

    async fn call_with(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = match body {
            Some(value) => builder
                .header("content-type", "application/json")
                .body(Body::from(value.to_string()))
                .expect("request"),
            None => builder.body(Body::empty()).expect("request"),
        };
        let response = self
            .app
            .clone()
            .oneshot(request)
            .await
            .expect("router call");
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        let json = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, json)
    }
}

#[tokio::test]
async fn auth_me_returns_the_local_owner() {
    let app = TestApp::new();
    let (status, body) = app.call("GET", "/api/auth/me", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["username"], "local-owner");
    assert_eq!(body["role"], "local");
    assert_eq!(body["is_local_owner"], true);
    assert_eq!(body["locale"], "zh");
    assert!(body["id"].as_i64().expect("id") > 0);

    // `/auth/me` reports the *stored* locale (Python's `_user_json`), so the
    // Accept-Language header must not change it.
    let (_, body) = app
        .call_with(
            "GET",
            "/api/auth/me",
            None,
            &[("accept-language", "en-US,en;q=0.9")],
        )
        .await;
    assert_eq!(body["locale"], "zh");

    let (status, body) = app.call("GET", "/api/auth/captcha", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["provider"], "none");

    let (status, body) = app.call("POST", "/api/auth/login", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["access_token"], "local-owner");
    assert_eq!(body["token_type"], "Bearer");
    assert_eq!(body["user"]["is_local_owner"], true);

    let (status, _) = app.call("POST", "/api/auth/logout", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn profile_updates_persist() {
    let app = TestApp::new();
    let (status, body) = app
        .call(
            "PATCH",
            "/api/auth/me",
            Some(json!({"display_name": "本地主人", "locale": "en"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["display_name"], "本地主人");
    assert_eq!(body["locale"], "en");

    let (_, body) = app.call("GET", "/api/auth/me", None).await;
    assert_eq!(body["display_name"], "本地主人");

    // A preset icon must match `[a-z0-9-]`.
    let (status, body) = app
        .call(
            "PATCH",
            "/api/auth/me",
            Some(json!({"avatar_icon": "bad icon"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "AVATAR_INVALID");
}

#[tokio::test]
async fn avatar_upload_and_fetch_roundtrip() {
    let app = TestApp::new();
    let png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
    let response = app
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/me/avatar")
                .header("content-type", "image/png")
                .body(Body::from(png))
                .unwrap(),
        )
        .await
        .expect("upload");
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let json: Value = serde_json::from_slice(&body).expect("json");
    assert!(json["avatar_url"]
        .as_str()
        .expect("url")
        .contains("/avatar?v="));

    let (_, me) = app.call("GET", "/api/auth/me", None).await;
    let id = me["id"].as_i64().expect("id");
    let response = app
        .app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/users/{id}/avatar"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("fetch");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("image/png")
    );

    let (status, _) = app.call("DELETE", "/api/auth/me/avatar", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = app
        .call("GET", &format!("/api/users/{id}/avatar"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn agents_crud_roundtrip() {
    let app = TestApp::new();
    let (status, list) = app.call("GET", "/api/agents", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!([]));

    let (status, created) = app
        .call(
            "POST",
            "/api/agents",
            Some(json!({
                "name": "研究助手",
                "default_model": "gpt-4o",
                "system_prompt": "你是研究员",
                "color": "blue",
                "temperature": 0.2,
                "max_iters": 8,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let agent_id = created["agent_id"].as_str().expect("agent_id").to_string();
    assert_eq!(agent_id.len(), 26);
    assert_eq!(created["name"], "研究助手");
    assert_eq!(created["state"], "created");
    assert_eq!(created["color"], "blue");
    assert_eq!(created["temperature"], 0.2);
    assert_eq!(created["max_iters"], 8);
    assert_eq!(created["is_owner"], true);
    assert_eq!(created["unread_count"], Value::Null);

    let (status, list) = app.call("GET", "/api/agents", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().expect("array").len(), 1);
    assert_eq!(list[0]["unread_count"], 0);

    // Health counts the agent.
    let (_, health) = app.call("GET", "/api/health", None).await;
    assert_eq!(health["agents_running"], 1);

    let (status, one) = app
        .call("GET", &format!("/api/agents/{agent_id}"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(one["agent_id"], agent_id);

    let (status, patched) = app
        .call(
            "PATCH",
            &format!("/api/agents/{agent_id}"),
            Some(json!({"name": "改名", "enabled": false})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patched["name"], "改名");

    let (status, _) = app
        .call("DELETE", &format!("/api/agents/{agent_id}"), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = app
        .call("GET", &format!("/api/agents/{agent_id}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "body={body}");
    assert_eq!(body["error"]["code"], "AGENT_NOT_FOUND");

    let (status, _) = app
        .call("DELETE", &format!("/api/agents/{agent_id}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn duplicate_agent_name_is_a_conflict() {
    let app = TestApp::new();
    let body = json!({"name": "同名", "default_model": "gpt-4o"});
    let (status, _) = app.call("POST", "/api/agents", Some(body.clone())).await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, error) = app.call("POST", "/api/agents", Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT, "body={error}");
    assert_eq!(error["error"]["code"], "AGENT_NAME_TAKEN");
}

#[tokio::test]
async fn agent_runtime_start_needs_the_harness() {
    let app = TestApp::new();
    let (_, created) = app
        .call("POST", "/api/agents", Some(json!({"name": "A"})))
        .await;
    let agent_id = created["agent_id"].as_str().expect("agent_id");

    let (status, body) = app
        .call("POST", &format!("/api/agents/{agent_id}/start"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(body["error"]["code"], "HOST_NOT_IMPLEMENTED");

    let (status, _) = app
        .call("POST", &format!("/api/agents/{agent_id}/stop"), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, status_body) = app
        .call("GET", &format!("/api/agents/{agent_id}/status"), None)
        .await;
    assert_eq!(status_body["state"], "stopped");
}

#[tokio::test]
async fn settings_and_i18n_surface() {
    let app = TestApp::new();
    let (status, body) = app.call("GET", "/api/settings/timezone", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["timezone"], "Asia/Shanghai");

    let (_, body) = app.call("GET", "/api/settings/upload", None).await;
    assert_eq!(body["max_upload_mb"], 100);
    assert_eq!(body["max_upload_bytes"], 100 * 1024 * 1024);

    let (_, body) = app.call("GET", "/api/settings/hitl", None).await;
    assert_eq!(body["enabled"], false);
    assert_eq!(body["tool_guard_require_approval"], false);
    assert_eq!(body["show_approval_ui"], false);

    let (status, body) = app.call("GET", "/api/i18n/tools", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["locale"], "zh");
    assert_eq!(body["labels"]["read_file"], "读取文件");
    assert_eq!(body["labels"].as_object().expect("labels").len(), 65);

    let (_, body) = app
        .call_with(
            "GET",
            "/api/i18n/skills",
            None,
            &[("accept-language", "en")],
        )
        .await;
    assert_eq!(body["locale"], "en");
    assert_eq!(body["labels"].as_object().expect("labels").len(), 14);

    let (status, body) = app.call("GET", "/api/runtime/activity", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["busy"], false);
    assert_eq!(body["counts"]["agent_turn"], 0);
}

#[tokio::test]
async fn unknown_route_is_a_plain_404() {
    let app = TestApp::new();
    let (status, _) = app.call("GET", "/api/does-not-exist", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn access_token_gate_protects_everything_but_health() {
    let config = Config {
        access_token: Some("s3cret".to_string()),
        ..Config::default()
    };
    let app = TestApp::with_config(config);

    let (status, _) = app.call("GET", "/api/health", None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = app.call("GET", "/api/agents", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["ok"], false);
    assert_eq!(body["code"], "ACCESS_TOKEN_REQUIRED");

    let (status, body) = app
        .call_with(
            "GET",
            "/api/agents",
            None,
            &[("x-happyclaw-token", "wrong")],
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "ACCESS_TOKEN_INVALID");

    let (status, _) = app
        .call_with(
            "GET",
            "/api/agents",
            None,
            &[("authorization", "Bearer s3cret")],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn backup_list_matches_python_envelope() {
    let app = TestApp::new();
    let (status, body) = app.call("GET", "/api/backup/list", None).await;
    assert_eq!(status, StatusCode::OK);
    // Python returns {"dir": "<home>/backups", "items": [...]}, not a bare array.
    assert!(body["dir"]
        .as_str()
        .expect("dir is a string")
        .ends_with("backups"));
    assert!(body["items"].is_array(), "items must be an array");
}
