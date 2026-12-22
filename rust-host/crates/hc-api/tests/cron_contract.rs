//! Integration tests for the M4 scheduling surface: cron job CRUD, manual run,
//! and the run history endpoint.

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
            .call("POST", "/api/agents", Some(json!({"name": "调度测试"})))
            .await;
        assert_eq!(status, StatusCode::CREATED, "body={body}");
        body["agent_id"].as_str().expect("agent_id").to_string()
    }
}

#[tokio::test]
async fn cron_job_lifecycle() {
    let app = TestApp::new();
    let agent_id = app.create_agent().await;
    let base = format!("/api/agents/{agent_id}/cron");

    let (status, list) = app.call("GET", &base, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!([]));

    let (status, created) = app
        .call(
            "POST",
            &base,
            Some(json!({
                "name": "每日晨报",
                "schedule_spec": "0 9 * * *",
                "prompt": "汇总昨天的进展",
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "body={created}");
    let cron_id = created["cron_id"].as_str().expect("cron_id").to_string();
    assert_eq!(created["agent_id"], agent_id);
    assert_eq!(created["schedule_spec"], "0 9 * * *");
    assert_eq!(created["session_key"], format!("{agent_id}:dashboard:1:dm"));
    assert_eq!(created["enabled"], json!(true));
    assert_eq!(created["task_type"], "agent");
    assert_eq!(created["consecutive_failures"], json!(0));
    assert!(created["next_run_at"].as_i64().expect("next_run_at") > 0);

    let (status, jobs) = app.call("GET", &base, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(jobs.as_array().expect("array").len(), 1);

    let job_path = format!("{base}/{cron_id}");
    let (status, patched) = app
        .call(
            "PATCH",
            &job_path,
            Some(json!({"enabled": false, "name": "每日晨报（停用）"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "body={patched}");
    assert_eq!(patched["enabled"], json!(false));
    assert_eq!(patched["name"], "每日晨报（停用）");

    // A new rule moves the next fire; a bad rule is rejected before touching the row.
    let (status, patched) = app
        .call(
            "PATCH",
            &job_path,
            Some(json!({"schedule_spec": "*/15 * * * *"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "body={patched}");
    assert_eq!(patched["schedule_spec"], "*/15 * * * *");
    let (status, err) = app
        .call(
            "PATCH",
            &job_path,
            Some(json!({"schedule_spec": "61 * * * *"})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "CRON_SPEC_INVALID");

    // Manual run pulls the next fire to "now" so the scheduler claims it next tick.
    let (status, run) = app.call("POST", &format!("{job_path}/run"), None).await;
    assert_eq!(status, StatusCode::OK, "body={run}");
    assert_eq!(run["ok"], json!(true));
    assert_eq!(run["cron_id"], cron_id);
    assert!(run["next_run_at"].as_i64().expect("next_run_at") > 0);

    let (status, runs) = app.call("GET", &format!("{job_path}/runs"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(runs["ok"], json!(true));
    assert_eq!(runs["items"], json!([]));

    let (status, _) = app.call("DELETE", &job_path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, jobs) = app.call("GET", &base, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(jobs, json!([]));
}

#[tokio::test]
async fn cron_rejects_unknown_agent_and_missing_job() {
    let app = TestApp::new();
    let agent_id = app.create_agent().await;

    let (status, body) = app
        .call(
            "POST",
            "/api/agents/agent-missing/cron",
            Some(json!({"name": "x", "schedule_spec": "* * * * *", "prompt": "x"})),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "AGENT_NOT_FOUND");

    let (status, body) = app
        .call(
            "POST",
            &format!("/api/agents/{agent_id}/cron/run-missing/run"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let (status, _) = app
        .call(
            "DELETE",
            &format!("/api/agents/{agent_id}/cron/run-missing"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
