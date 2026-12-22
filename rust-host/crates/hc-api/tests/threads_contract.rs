//! Integration tests for the M3 session surface: threads, history, HITL stubs.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use hc_api::{build_router, AppState};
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

    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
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

    async fn create_agent(&self) -> String {
        let (status, body) = self
            .call("POST", "/api/agents", Some(json!({"name": "会话测试"})))
            .await;
        assert_eq!(status, StatusCode::CREATED, "body={body}");
        body["agent_id"].as_str().expect("agent_id").to_string()
    }
}

#[tokio::test]
async fn thread_lifecycle_and_history() {
    let app = TestApp::new();
    let agent_id = app.create_agent().await;

    let (status, list) = app
        .call("GET", &format!("/api/agents/{agent_id}/threads"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!([]));

    let (status, created) = app
        .call("POST", &format!("/api/agents/{agent_id}/threads"), None)
        .await;
    assert_eq!(status, StatusCode::CREATED, "body={created}");
    let thread_id = created["thread_id"].as_str().expect("thread").to_string();
    assert_eq!(created["session_key"], format!("{agent_id}:dashboard:1:dm"));

    let (_, list) = app
        .call("GET", &format!("/api/agents/{agent_id}/threads"), None)
        .await;
    let rows = list.as_array().expect("array");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["thread_id"], thread_id);
    assert_eq!(rows[0]["is_active"], true);
    assert_eq!(rows[0]["owned"], true);
    // `threads.new_chat_title` from the embedded bundle (zh).
    assert_eq!(rows[0]["title"], "新会话");
    assert_eq!(rows[0]["has_messages"], false);
    assert_eq!(rows[0]["turn_active"], false);
    assert_eq!(rows[0]["conversation_mode"], "craft");

    let (status, history) = app
        .call(
            "GET",
            &format!("/api/agents/{agent_id}/threads/{thread_id}/history"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["thread_id"], thread_id);
    assert_eq!(history["messages"], json!([]));
    assert_eq!(history["has_more"], false);
    assert_eq!(history["history_status"], "ready");
    assert_eq!(history["history_loading"], false);
    assert_eq!(history["turn_active"], false);
    assert_eq!(history["limit"], 30);

    let (status, patched) = app
        .call(
            "PATCH",
            &format!("/api/agents/{agent_id}/threads/{thread_id}"),
            Some(json!({"title": "改过的标题", "pinned": true})),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(patched["title"], "改过的标题");
    assert_eq!(patched["pinned"], true);

    let (status, _) = app
        .call(
            "POST",
            &format!("/api/agents/{agent_id}/threads/{thread_id}/read"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, cancelled) = app
        .call(
            "POST",
            &format!("/api/agents/{agent_id}/threads/{thread_id}/cancel"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cancelled["cancelled"], false);

    let (status, _) = app
        .call(
            "DELETE",
            &format!("/api/agents/{agent_id}/threads/{thread_id}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, list) = app
        .call("GET", &format!("/api/agents/{agent_id}/threads"), None)
        .await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn unknown_agent_or_thread_is_404() {
    let app = TestApp::new();
    let (status, body) = app.call("GET", "/api/agents/nope/threads", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "AGENT_NOT_FOUND");

    let agent_id = app.create_agent().await;
    let (status, body) = app
        .call(
            "GET",
            &format!("/api/agents/{agent_id}/threads/missing/history"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    // `project_id` is a query knob; an unknown project is rejected before the
    // thread row is created.
    let (status, body) = app
        .call(
            "POST",
            &format!("/api/agents/{agent_id}/threads?project_id=missing"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn rebind_false_keeps_the_active_thread() {
    let app = TestApp::new();
    let agent_id = app.create_agent().await;
    let base = format!("/api/agents/{agent_id}/threads");

    let (_, first) = app.call("POST", &base, None).await;
    let first_id = first["thread_id"].as_str().expect("thread").to_string();
    let (status, second) = app
        .call("POST", &format!("{base}?rebind=false"), None)
        .await;
    assert_eq!(status, StatusCode::CREATED, "body={second}");
    assert_ne!(second["thread_id"], first_id);

    let (_, list) = app.call("GET", &base, None).await;
    let rows = list.as_array().expect("array");
    assert_eq!(rows.len(), 2);
    let active: Vec<&str> = rows
        .iter()
        .filter(|row| row["is_active"] == true)
        .filter_map(|row| row["thread_id"].as_str())
        .collect();
    assert_eq!(active, vec![first_id.as_str()]);
}

#[tokio::test]
async fn hitl_endpoints_report_the_empty_state() {
    let app = TestApp::new();
    let agent_id = app.create_agent().await;

    let (status, body) = app
        .call(
            "GET",
            &format!("/api/agents/{agent_id}/chat/hitl/pending"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert_eq!(body["items"], json!([]));

    let response = app
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/agents/{agent_id}/chat/hitl/resume"))
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .expect("resume");
    assert_eq!(
        response.status(),
        StatusCode::UNPROCESSABLE_ENTITY,
        "pydantic parity: thread_id/decisions are required"
    );

    let (_, thread) = app
        .call("POST", &format!("/api/agents/{agent_id}/threads"), None)
        .await;
    let thread_id = thread["thread_id"].as_str().expect("thread");
    let response = app
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/agents/{agent_id}/chat/hitl/resume"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "thread_id": thread_id,
                        "decisions": [{"type": "approve"}],
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .expect("resume");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("text/event-stream")
    );
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let text = String::from_utf8(bytes.to_vec()).expect("utf-8");
    assert!(text.starts_with("event: chunk\n"), "{text}");
    assert!(text.contains("\"type\":\"error\""), "{text}");
}
