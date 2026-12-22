//! Integration tests for the M5 surface: tool settings, the global env file,
//! knowledge-base metadata, and the terminal context.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use hc_api::{build_router, AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

struct TestApp {
    app: Router,
    state: AppState,
}

impl TestApp {
    fn new() -> Self {
        let state = AppState::for_tests();
        TestApp {
            app: build_router(state.clone()),
            state,
        }
    }

    async fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let builder = Request::builder().method(method).uri(uri);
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
            .call("POST", "/api/agents", Some(json!({"name": "工具测试"})))
            .await;
        assert_eq!(status, StatusCode::CREATED, "body={body}");
        body["agent_id"].as_str().expect("agent_id").to_string()
    }

    fn find_tool<'a>(&self, payload: &'a Value, name: &str) -> &'a Value {
        payload["tools"]
            .as_array()
            .expect("tools array")
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap_or_else(|| panic!("tool {name} missing"))
    }
}

#[tokio::test]
async fn tool_settings_project_the_catalog_and_persist_switches() {
    let app = TestApp::new();
    let agent_id = app.create_agent().await;
    let base = format!("/api/agents/{agent_id}/tool-settings");

    let (status, body) = app.call("GET", &base, None).await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    let tools = body["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 55, "builtin catalog size");

    let read_file = app.find_tool(&body, "read_file");
    assert_eq!(read_file["category"], "filesystem");
    assert_eq!(read_file["enabled"], json!(true));
    assert_eq!(read_file["disableable"], json!(false), "critical tool");
    assert_eq!(read_file["available"], json!(true));
    assert_eq!(
        read_file["label"], "读取文件",
        "zh label from the i18n bundle"
    );

    let adb = app.find_tool(&body, "adb_shell");
    assert_eq!(
        adb["available"],
        json!(hc_tools::probe::adb_binary().is_some()),
        "adb gated by a real binary probe"
    );
    let phone = app.find_tool(&body, "phone_tap");
    assert_eq!(phone["available"], json!(false), "device link not paired");

    // Disable one tool.
    let (status, body) = app
        .call(
            "PATCH",
            &format!("{base}/write_file"),
            Some(json!({"enabled": false})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    assert_eq!(app.find_tool(&body, "write_file")["enabled"], json!(false));

    // Critical tools are refused with FastAPI's bare `detail` body.
    let (status, body) = app
        .call(
            "PATCH",
            &format!("{base}/read_file"),
            Some(json!({"enabled": false})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["detail"]
        .as_str()
        .expect("detail")
        .contains("read_file"));
    assert!(body.get("error").is_none());

    // PUT replaces the denylist and silently drops critical names.
    let (status, body) = app
        .call(
            "PUT",
            &base,
            Some(json!({"disabled_builtin": ["git", " read_file", "execute"]})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    assert_eq!(app.find_tool(&body, "execute")["enabled"], json!(false));
    assert_eq!(app.find_tool(&body, "read_file")["enabled"], json!(true));
    assert_eq!(app.find_tool(&body, "write_file")["enabled"], json!(true));

    let (status, _) = app
        .call("GET", "/api/agents/agent-missing/tool-settings", None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn env_file_roundtrip_and_guard_rails() {
    let app = TestApp::new();

    let (status, body) = app.call("GET", "/api/envs", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_array());

    let (status, body) = app
        .call(
            "PUT",
            "/api/envs",
            Some(json!({"HC_M5_ALPHA": "1", "HC_M5_BETA": "two words"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    let entries = body.as_array().expect("entries");
    assert!(entries
        .iter()
        .any(|item| item["key"] == "HC_M5_ALPHA" && item["value"] == "1"));
    assert!(entries
        .iter()
        .any(|item| item["key"] == "HC_M5_BETA" && item["value"] == "two words"));

    // A key absent from the body is deleted.
    let (status, body) = app
        .call("PUT", "/api/envs", Some(json!({"HC_M5_ALPHA": "9"})))
        .await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    let keys: Vec<&str> = body
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|item| item["key"].as_str())
        .collect();
    assert!(keys.contains(&"HC_M5_ALPHA"));
    assert!(!keys.contains(&"HC_M5_BETA"));

    let (status, body) = app.call("DELETE", "/api/envs/HC_M5_ALPHA", None).await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    assert!(!body
        .as_array()
        .expect("entries")
        .iter()
        .any(|item| item["key"] == "HC_M5_ALPHA"));

    let (status, body) = app
        .call("PUT", "/api/envs", Some(json!({"bad-key": "x"})))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "SLASH_BAD_ARGS");

    let (status, body) = app
        .call("PUT", "/api/envs", Some(json!({"HAPPYCLAW_PORT": "9"})))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "body={body}");
    assert_eq!(body["error"]["code"], "SLASH_BAD_ARGS");
}

#[tokio::test]
async fn knowledge_metadata_lifecycle() {
    let app = TestApp::new();

    let (status, body) = app
        .call("GET", "/api/knowledge-bases/capability", None)
        .await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    assert_eq!(body["feature_enabled"], json!(false));
    assert_eq!(body["usable"], json!(false));
    assert!(body["ocr"].is_object(), "ocr block present");
    assert_eq!(body["limits"]["max_bases_per_owner"], json!(20));

    // Feature is off out of the box, so create is refused like Python does.
    let (status, body) = app
        .call(
            "POST",
            "/api/knowledge-bases",
            Some(json!({"name": "政策库"})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "body={body}");
    assert_eq!(body["error"]["code"], "KNOWLEDGE_FEATURE_DISABLED");

    let (status, body) = app.call("GET", "/api/knowledge-bases", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([]));

    let (status, body) = app.call("GET", "/api/knowledge-bases/ZZZZZZ", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "KNOWLEDGE_NOT_FOUND");

    let (status, body) = app
        .call("GET", "/api/knowledge-bases/default-open", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({"knowledge_base_ids": []}));

    // Turn the feature on and drop a checkpoint where the gate probes for it.
    let home = app.state.config.layout.root().to_path_buf();
    let weights = home
        .join("embedding_models")
        .join("models--BAAI--bge-small-zh-v1.5")
        .join("snapshots")
        .join("m5");
    std::fs::create_dir_all(&weights).expect("model dir");
    std::fs::write(weights.join("model.onnx"), b"stub").expect("weights");
    app.state
        .db
        .with(|conn| {
            hc_db::settings::put(conn, "knowledge_bases_enabled", "true")?;
            hc_db::settings::put(conn, "knowledge_embedding_model", "BAAI/bge-small-zh-v1.5")
        })
        .expect("settings");

    let (status, body) = app
        .call(
            "POST",
            "/api/knowledge-bases",
            Some(json!({"name": "政策库", "description": "内部文档", "default_open": true})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "body={body}");
    let kb_id = body["knowledge_base_id"]
        .as_str()
        .expect("knowledge_base_id")
        .to_string();
    assert_eq!(body["id"], kb_id);
    assert_eq!(body["name"], "政策库");
    assert_eq!(body["embedding_model"], "BAAI/bge-small-zh-v1.5");
    assert_eq!(body["doc_count"], json!(0));
    assert_eq!(body["max_documents"], json!(100));
    assert_eq!(body["visibility"], "owner");
    assert_eq!(body["owner_username"], json!("local-owner"));

    let (status, body) = app
        .call(
            "PATCH",
            &format!("/api/knowledge-bases/{kb_id}"),
            Some(json!({"name": "政策库（共享）", "visibility": "all", "max_documents": 50})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    assert_eq!(body["name"], "政策库（共享）");
    assert_eq!(body["shared"], json!(true));
    assert_eq!(body["visibility"], "all");
    assert_eq!(body["max_documents"], json!(50));

    let (status, body) = app
        .call("GET", "/api/knowledge-bases/default-open", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["knowledge_base_ids"], json!([kb_id]));

    let (status, body) = app.call("GET", "/api/knowledge-bases", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().expect("list").len(), 1);

    let (status, _) = app
        .call("DELETE", &format!("/api/knowledge-bases/{kb_id}"), None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = app
        .call("DELETE", &format!("/api/knowledge-bases/{kb_id}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn terminal_context_reports_workspace_and_support() {
    let app = TestApp::new();
    let agent_id = app.create_agent().await;

    let (status, body) = app
        .call(
            "GET",
            &format!("/api/agents/{agent_id}/terminal/context"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "body={body}");
    assert_eq!(body["agent_id"], agent_id);
    assert_eq!(body["agent_name"], "工具测试");
    let workspace = body["workspace_dir"].as_str().expect("workspace_dir");
    assert!(workspace.ends_with(&agent_id), "workspace={workspace}");
    assert!(
        std::path::Path::new(workspace).is_dir(),
        "workspace created"
    );
    assert_eq!(
        body["terminal_supported"],
        json!(!cfg!(windows)),
        "PTY only on unix"
    );
    if cfg!(windows) {
        assert!(body["terminal_unsupported_reason"]
            .as_str()
            .expect("reason")
            .contains("Windows"));
    }

    let (status, _) = app
        .call("GET", "/api/agents/agent-missing/terminal/context", None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
