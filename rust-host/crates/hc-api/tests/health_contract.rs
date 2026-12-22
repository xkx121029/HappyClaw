//! Integration tests for the liveness/setup contract, driven in-process with
//! `tower::ServiceExt::oneshot` (no port is bound).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use hc_api::{build_router, AppState};
use serde_json::Value;
use tower::ServiceExt;

async fn get_json(uri: &str) -> (StatusCode, Value) {
    let app = build_router(AppState::for_tests());
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .expect("router call");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("read body");
    let json: Value = serde_json::from_slice(&bytes).expect("body is json");
    (status, json)
}

#[tokio::test]
async fn health_reports_the_python_contract_fields() {
    let (status, body) = get_json("/api/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], Value::Bool(true));
    assert_eq!(body["api_protocol"], Value::from(2));
    assert!(body["started_at"].as_i64().expect("started_at int") > 0);
    assert_eq!(body["db"], Value::Bool(true));
    // The local owner is created during bootstrap, exactly like
    // `OwnerIdentityService` on a Python install.
    assert_eq!(body["users_loaded"], Value::from(1));
    assert_eq!(body["agents_running"], Value::from(0));
    assert_eq!(body["channels"], Value::Array(vec![]));
    assert_eq!(body["build"], Value::Object(Default::default()));

    let mut keys: Vec<&str> = body
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "agents_running",
            "api_protocol",
            "build",
            "channels",
            "db",
            "ok",
            "started_at",
            "users_loaded"
        ]
    );
}

#[tokio::test]
async fn setup_status_has_the_seven_single_user_keys() {
    let (status, body) = get_json("/api/setup/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["setup_required"], Value::Bool(false));
    assert_eq!(body["local_account"], Value::Bool(true));
    assert_eq!(body["wizard_password_required"], Value::Bool(false));
    assert_eq!(body["wizard_password_exists"], Value::Bool(false));
    assert_eq!(body["database_driver"], Value::from("sqlite"));
    assert_eq!(body["database_bound"], Value::Bool(true));
    assert_eq!(body["single_user"], Value::Bool(true));

    let mut keys: Vec<&str> = body
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec![
            "database_bound",
            "database_driver",
            "local_account",
            "setup_required",
            "single_user",
            "wizard_password_exists",
            "wizard_password_required"
        ]
    );
}

#[tokio::test]
async fn setup_write_paths_are_refused_with_the_single_user_code() {
    let app = build_router(AppState::for_tests());
    for uri in [
        "/api/setup/begin",
        "/api/setup/verify-password",
        "/api/setup/initial-admin",
        "/api/setup/finish",
        "/api/setup/database",
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .expect("router call");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body");
        let body: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(body["error"]["code"], "SINGLE_USER_UNSUPPORTED", "{uri}");
        assert!(body["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("单人模式"));
    }

    let (status, body) = get_json("/api/setup/validate-token").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["valid"], Value::Bool(false));
}

#[tokio::test]
async fn unmatched_api_routes_carry_the_not_found_envelope() {
    // Python answers every unmatched API path with a localized error envelope.
    // The Rust host must not leak axum's empty 404 body to clients that parse
    // `error.code` (including the retired single-user prefixes).
    for uri in [
        "/api/users",
        "/api/auth/ldap",
        "/api/agents/main/threads/missing/trajectory",
        "/api/does-not-exist",
    ] {
        let (status, body) = get_json(uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(body["error"]["code"], "NOT_FOUND", "{uri}");
        assert!(body["error"]["message"].as_str().is_some(), "{uri}");
    }
}
