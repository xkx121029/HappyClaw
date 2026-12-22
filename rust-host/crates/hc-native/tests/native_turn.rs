//! End-to-end turn test against a local OpenAI-compatible SSE server.
//!
//! No external network and no API key: the mock speaks the exact wire format the
//! native pipeline decodes, so a regression in request shape, SSE framing, the
//! tool loop or history assembly fails here.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::routing::post;
use axum::Router;
use hc_db::{agents, threads, users, Db};
use hc_gateway::{collect_text, UserTurn};
use hc_native::NativeProcessor;
use serde_json::{json, Value};

#[derive(Default)]
struct Capture {
    calls: AtomicUsize,
    bodies: Mutex<Vec<Value>>,
    authorization: Mutex<Option<String>>,
}

fn sse(body: &str) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream")
        .body(Body::from(body.to_string()))
        .expect("response")
}

async fn chat(State(capture): State<Arc<Capture>>, headers: HeaderMap, body: String) -> Response {
    let call = capture.calls.fetch_add(1, Ordering::SeqCst);
    let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    capture.bodies.lock().expect("bodies").push(parsed);
    if let Some(value) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
        *capture.authorization.lock().expect("auth") = Some(value.to_string());
    }

    if call == 0 {
        // First round: the model asks for the `echo` tool.
        sse(concat!(
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",",
            "\"type\":\"function\",\"function\":{\"name\":\"echo\",",
            "\"arguments\":\"{\\\"text\\\":\\\"hi\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ))
    } else {
        // Second round: the model answers after seeing the tool result.
        sse(concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"完成\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        ))
    }
}

async fn spawn_mock() -> (String, Arc<Capture>) {
    let capture = Arc::new(Capture::default());
    let app = Router::new()
        .route("/chat/completions", post(chat))
        .with_state(capture.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let address = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{address}"), capture)
}

fn seed(base_url: &str) -> Arc<Db> {
    let db = Db::open_in_memory().expect("open db");
    db.with(|conn| {
        let user_id = users::create(conn, "local-owner", "admin", None, "zh", "[]")?;
        agents::create(
            conn,
            &agents::NewAgent {
                agent_id: "agent-1",
                user_id: Some(user_id),
                name: "小助手",
                default_model: Some("mock/m1"),
                system_prompt: Some("你是测试助手。"),
                ..agents::NewAgent::default()
            },
        )?;
        conn.execute(
            "INSERT INTO providers (name, kind, base_url, api_key, extra_json, models_json,
                                    note, enabled, created_at, updated_at)
             VALUES ('mock', 'openai', ?1, 'sk-test', NULL, '[{\"id\":\"m1\"}]', NULL, 1, 0, 0)",
            [base_url],
        )
        .map_err(|err| hc_core::Error::db(err.to_string()))?;
        threads::create(
            conn,
            &threads::NewThread {
                thread_id: "thread-1",
                agent_id: "agent-1",
                user_id,
                channel_type: "dashboard",
                session_key: "dashboard:local",
                title: None,
            },
        )?;
        // `chat_ws` persists the user turn before starting the pipeline; the
        // processor must not append it a second time.
        threads::append_message(
            conn,
            "thread-1",
            "user",
            &json!({"role": "user", "text": "你好"}).to_string(),
            None,
        )?;
        Ok(())
    })
    .expect("seed");
    Arc::new(db)
}

#[tokio::test]
async fn native_turn_streams_text_and_runs_the_tool_loop() {
    let (base_url, capture) = spawn_mock().await;
    let processor = NativeProcessor::new(seed(&base_url));

    let text = collect_text(
        &processor,
        UserTurn {
            agent_id: "agent-1".into(),
            thread_id: Some("thread-1".into()),
            text: "你好".into(),
        },
    )
    .await
    .expect("turn");

    assert_eq!(text, "完成");
    assert_eq!(capture.calls.load(Ordering::SeqCst), 2);

    let bodies = capture.bodies.lock().expect("bodies");
    let first = &bodies[0];
    assert_eq!(first["model"], "m1");
    assert_eq!(first["stream"], true);
    assert_eq!(first["messages"][0]["role"], "system");
    assert_eq!(first["messages"][0]["content"], "你是测试助手。");
    // Exactly one user turn: the persisted row, not a duplicate.
    let user_turns: Vec<&Value> = first["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter(|message| message["role"] == "user")
        .collect();
    assert_eq!(user_turns.len(), 1);
    assert_eq!(user_turns[0]["content"], "你好");
    assert_eq!(first["tools"][1]["function"]["name"], "echo");

    // The second request carries the tool result back to the model.
    let second = &bodies[1];
    let tool_messages: Vec<&Value> = second["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter(|message| message["role"] == "tool")
        .collect();
    assert_eq!(tool_messages.len(), 1);
    assert_eq!(tool_messages[0]["tool_call_id"], "c1");
    assert_eq!(tool_messages[0]["content"], "hi");
    assert!(second["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .any(|message| message["tool_calls"][0]["function"]["name"] == "echo"));

    assert_eq!(
        capture.authorization.lock().expect("auth").as_deref(),
        Some("Bearer sk-test")
    );
}

#[tokio::test]
async fn native_turn_reports_unreachable_provider() {
    let db = seed("http://127.0.0.1:9");
    let processor = NativeProcessor::new(db);
    let err = collect_text(
        &processor,
        UserTurn {
            agent_id: "agent-1".into(),
            thread_id: Some("thread-1".into()),
            text: "你好".into(),
        },
    )
    .await
    .expect_err("unreachable provider");
    assert_eq!(err.code, hc_native::ERROR_UNREACHABLE);
}

#[tokio::test]
async fn missing_model_fails_closed_with_agent_no_model() {
    let db = Db::open_in_memory().expect("open db");
    db.with(|conn| {
        agents::create(
            conn,
            &agents::NewAgent {
                agent_id: "agent-1",
                name: "A",
                ..agents::NewAgent::default()
            },
        )?;
        Ok(())
    })
    .expect("agent");
    let processor = NativeProcessor::new(Arc::new(db));
    let err = collect_text(
        &processor,
        UserTurn {
            agent_id: "agent-1".into(),
            thread_id: None,
            text: "hi".into(),
        },
    )
    .await
    .expect_err("no model");
    assert_eq!(err.code, hc_native::ERROR_NO_MODEL);
}
