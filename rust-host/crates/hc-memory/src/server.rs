//! HTTP server — MCP-compatible JSON endpoint + health/stats, built on axum.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::error::MemoryError;
use crate::service::MemoryRuntime;

pub fn router(runtime: Arc<MemoryRuntime>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/stats", post(stats))
        .route("/mcp/tools", get(tools))
        .route("/mcp/call", post(call))
        .with_state(runtime)
}

async fn health(State(rt): State<Arc<MemoryRuntime>>) -> Json<Value> {
    let ns = rt.memory.namespace().to_string();
    Json(json!({ "ok": true, "namespace": ns, "version": "1.0.9-rust" }))
}

async fn stats(State(rt): State<Arc<MemoryRuntime>>) -> Json<Value> {
    match rt.stats(&json!({})) {
        Ok(v) => Json(v),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

async fn tools() -> Json<Value> {
    Json(json!({
        "tools": [
            "memory_search", "memory_get", "memory_save", "memory_capture",
            "memory_raws", "memory_promote", "stats", "reindex"
        ]
    }))
}

async fn call(
    State(rt): State<Arc<MemoryRuntime>>,
    Json(payload): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let tool = payload.get("tool").and_then(Value::as_str).unwrap_or("");
    let params = payload.get("params").cloned().unwrap_or(json!({}));
    match rt.dispatch(tool, &params) {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(MemoryError::NotFound(msg)) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": format!("not found: {msg}") })),
        ),
        Err(MemoryError::InvalidArgument(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": msg })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": e.to_string() })),
        ),
    }
}

pub async fn serve(runtime: MemoryRuntime, addr: SocketAddr) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router(Arc::new(runtime))).await
}
