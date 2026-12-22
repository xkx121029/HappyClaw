//! `WS /api/notifications/ws` — the dashboard-wide notification socket.
//!
//! The Python host pushes cron/proactive-care/connector frames here. This host
//! has no such producers yet, so the socket only keeps the connection healthy
//! (the SPA pings every 25 s and treats an unreachable socket as "local service
//! offline"). Adding a producer later means registering a broadcast receiver and
//! forwarding frames without changing the frame vocabulary.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use serde_json::json;
use tracing::debug;

pub async fn notifications_ws(upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(handle_socket)
}

async fn handle_socket(mut socket: WebSocket) {
    while let Some(message) = socket.recv().await {
        let raw = match message {
            Ok(Message::Text(text)) => text.as_str().to_string(),
            Ok(Message::Binary(bytes)) => match String::from_utf8(bytes.to_vec()) {
                Ok(text) => text,
                Err(_) => continue,
            },
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(err) => {
                debug!(error = %err, "notifications ws receive failed");
                break;
            }
        };
        if !is_ping(&raw) {
            continue;
        }
        if socket
            .send(Message::Text(json!({ "type": "pong" }).to_string().into()))
            .await
            .is_err()
        {
            break;
        }
    }
}

/// The SPA sends `{"type":"ping"}`; anything else is ignored like Python does.
fn is_ping(raw: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(raw)
        .ok()
        .and_then(|value| {
            value
                .get("type")
                .and_then(|kind| kind.as_str())
                .map(|kind| kind == "ping")
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::is_ping;

    #[test]
    fn only_ping_frames_are_answered() {
        assert!(is_ping(r#"{"type":"ping"}"#));
        assert!(!is_ping(r#"{"type":"pong"}"#));
        assert!(!is_ping("ping"));
        assert!(!is_ping(""));
    }
}
