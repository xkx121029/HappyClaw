//! `WS /api/agents/{agent_id}/chat/ws` — the chat turn socket.
//!
//! Frame vocabulary copied from `api/routers/chat/ws.py` plus the frames the
//! rewrite plan requires for re-subscription:
//!
//! * client → server: `user_turn` (a bare string body is also accepted, like the
//!   Python handler), `ping`, `subscribe`, `cancel`, `approval_reply`.
//! * server → client: `token`, `reasoning`, `tool_call_chunk`, `hitl_required`, `done`,
//!   `error`, `pong`, `turn_status`, `turn.busy`.
//!
//! # Fan-out
//!
//! Every socket writes through a single mpsc queue fed by its subscription to
//! [`crate::hub::TurnHub`]. The turn itself only publishes to the hub, so:
//!
//! * the socket that started the turn and any other socket subscribed to the same
//!   thread receive exactly the same frames, in order;
//! * a reconnecting client re-subscribes and gets `turn_status` + the remaining
//!   deltas instead of a dead stream;
//! * `cancel` aborts the in-flight turn for the whole thread.
//!
//! Turn text is persisted into `thread_messages` (the dashboard projection created
//! by migration 010) so `/history` reflects what the client just saw.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use futures::{SinkExt, StreamExt};
use hc_db::threads::{self, NewThread};
use hc_db::{agents, sessions};
use hc_gateway::{Chunk, UserTurn};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use crate::hub::TurnHub;
use crate::state::AppState;

const OUTGOING_CAPACITY: usize = 256;

pub async fn chat_ws(
    upgrade: WebSocketUpgrade,
    Path(agent_id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    upgrade.on_upgrade(move |socket| handle_socket(socket, agent_id, state))
}

async fn handle_socket(socket: WebSocket, agent_id: String, state: AppState) {
    info!(agent_id = %agent_id, pipeline = state.pipeline.name(), "chat ws connected");
    let (mut sink, mut stream) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(OUTGOING_CAPACITY);
    let writer = tokio::spawn(async move {
        while let Some(message) = out_rx.recv().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
    });

    let mut subscriptions: HashMap<String, JoinHandle<()>> = HashMap::new();

    while let Some(incoming) = stream.next().await {
        let text = match incoming {
            Ok(Message::Text(text)) => text.as_str().to_string(),
            Ok(Message::Binary(bytes)) => match String::from_utf8(bytes.to_vec()) {
                Ok(text) => text,
                Err(err) => {
                    warn!(agent_id = %agent_id, error = %err, "binary frame is not utf-8");
                    continue;
                }
            },
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(err) => {
                debug!(agent_id = %agent_id, error = %err, "ws receive failed");
                break;
            }
        };
        if !handle_frame(&state, &agent_id, &text, &out_tx, &mut subscriptions).await {
            break;
        }
    }

    for (_, task) in subscriptions.drain() {
        task.abort();
    }
    drop(out_tx);
    let _ = writer.await;
    info!(agent_id = %agent_id, "chat ws closed");
}

async fn send_direct(out: &mpsc::Sender<Message>, frame: Value) -> bool {
    out.send(Message::Text(frame.to_string().into()))
        .await
        .is_ok()
}

/// Subscribe this socket to a thread exactly once.
fn subscribe_thread(
    hub: &Arc<TurnHub>,
    thread_id: &str,
    out: &mpsc::Sender<Message>,
    subscriptions: &mut HashMap<String, JoinHandle<()>>,
) {
    if subscriptions.contains_key(thread_id) {
        return;
    }
    let mut rx = hub.subscribe(thread_id);
    let out = out.clone();
    let task = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(payload) => {
                    if out.send(Message::Text(payload.into())).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    warn!(
                        skipped,
                        "ws subscriber lagged; client should re-fetch history"
                    );
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    subscriptions.insert(thread_id.to_string(), task);
}

/// Returns `false` when the socket must be closed.
async fn handle_frame(
    state: &AppState,
    agent_id: &str,
    raw: &str,
    out: &mpsc::Sender<Message>,
    subscriptions: &mut HashMap<String, JoinHandle<()>>,
) -> bool {
    // A non-JSON body is treated as a plain user turn (Python does the same).
    let payload: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({ "text": raw }));
    let msg_type = payload
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("user_turn")
        .to_string();

    match msg_type.as_str() {
        "ping" => send_direct(out, json!({ "type": "pong" })).await,
        "subscribe" => {
            let Some(thread_id) = payload.get("thread_id").and_then(Value::as_str) else {
                return send_direct(
                    out,
                    json!({ "type": "error", "message": "subscribe needs thread_id" }),
                )
                .await;
            };
            subscribe_thread(&state.hub, thread_id, out, subscriptions);
            send_direct(
                out,
                json!({
                    "type": "turn_status",
                    "thread_id": thread_id,
                    "active": state.hub.is_active(thread_id),
                }),
            )
            .await
        }
        "cancel" => {
            let thread_id = payload
                .get("thread_id")
                .and_then(Value::as_str)
                .map(str::to_string);
            let cancelled = thread_id
                .as_deref()
                .map(|thread_id| state.hub.cancel(thread_id))
                .unwrap_or(false);
            send_direct(
                out,
                json!({ "type": "turn_status", "cancelled": cancelled, "active": false }),
            )
            .await
        }
        "user_turn" | "" => {
            let text = payload
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let thread_id = payload
                .get("thread_id")
                .and_then(Value::as_str)
                .map(str::to_string);

            if text.trim().is_empty() {
                send_direct(out, json!({ "type": "error", "message": "empty message" })).await;
                return send_direct(out, json!({ "type": "done" })).await;
            }

            match resolve_thread(state, agent_id, thread_id) {
                Ok(thread_id) => {
                    subscribe_thread(&state.hub, &thread_id, out, subscriptions);
                    start_turn(state, agent_id, &thread_id, text).await
                }
                Err(err) => {
                    send_direct(
                        out,
                        json!({ "type": "error", "message": err.message, "error_code": err.code }),
                    )
                    .await;
                    send_direct(out, json!({ "type": "done" })).await
                }
            }
        }
        "approval_reply" => {
            let approval_id = payload
                .get("approval_id")
                .or_else(|| payload.get("approvalId"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let choice = payload
                .get("choice")
                .or_else(|| payload.get("answer"))
                .or_else(|| payload.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Some(record) = state.hitl.get(&approval_id) else {
                return send_direct(
                    out,
                    json!({
                        "type": "error",
                        "message": "approval is unknown or already closed",
                        "error_code": "HITL_EXPIRED",
                    }),
                )
                .await;
            };
            if record.agent_id != agent_id {
                return send_direct(
                    out,
                    json!({
                        "type": "error",
                        "message": "approval belongs to another agent",
                        "error_code": "NOT_FOUND",
                    }),
                )
                .await;
            }
            match state
                .pipeline
                .reply_approval(&record.agent_id, &record.pending_id, &choice)
                .await
            {
                Ok(()) => {
                    state.hitl.resolve(
                        &record.pending_id,
                        crate::hitl::Status::Answered,
                        Some(&choice),
                    );
                    let _ = state.db.with(|conn| {
                        hc_db::settings::audit(
                            conn,
                            Some("local-owner"),
                            "hitl.reply",
                            Some(&record.pending_id),
                            Some(&json!({ "choice": choice }).to_string()),
                        )
                    });
                    true
                }
                Err(err) => {
                    send_direct(
                        out,
                        json!({
                            "type": "error",
                            "message": err.message,
                            "error_code": err.code,
                        }),
                    )
                    .await
                }
            }
        }
        other => {
            send_direct(
                out,
                json!({ "type": "error", "message": format!("unknown message type: {other}") }),
            )
            .await
        }
    }
}

/// Use the given thread, else the bound dashboard session, else create one.
fn resolve_thread(
    state: &AppState,
    agent_id: &str,
    requested: Option<String>,
) -> Result<String, crate::error::ApiError> {
    if let Some(thread_id) = requested {
        return Ok(thread_id);
    }
    let owner_id = state.owner.id;
    let session_key = sessions::dashboard_key(agent_id, owner_id);
    state
        .db
        .with(|conn| {
            if let Some(session) = sessions::get(conn, &session_key)? {
                return Ok(session.thread_id);
            }
            if agents::get(conn, agent_id)?.is_none() {
                return Err(hc_core::Error::new("AGENT_NOT_FOUND", "agent not found"));
            }
            let thread_id = hc_core::ids::new_ulid();
            threads::create(
                conn,
                &NewThread {
                    thread_id: &thread_id,
                    agent_id,
                    user_id: owner_id,
                    channel_type: sessions::CHANNEL_DASHBOARD,
                    session_key: &session_key,
                    title: None,
                },
            )?;
            sessions::bind(
                conn,
                &session_key,
                agent_id,
                owner_id,
                sessions::CHANNEL_DASHBOARD,
                sessions::CHAT_TYPE_DM,
                &thread_id,
            )?;
            Ok(thread_id)
        })
        .map_err(Into::into)
}

/// Start a turn on the hub. Returns `false` only if the socket must close.
async fn start_turn(state: &AppState, agent_id: &str, thread_id: &str, text: String) -> bool {
    let Some(handle) = state.hub.begin(thread_id) else {
        state.hub.publish(
            thread_id,
            &json!({ "type": "turn.busy", "thread_id": thread_id }),
        );
        return true;
    };

    // Persist the user turn once, before the brain starts.
    let user_seq = state.db.with(|conn| {
        threads::append_message(
            conn,
            thread_id,
            "user",
            &json!({ "role": "user", "text": text }).to_string(),
            None,
        )
    });
    if let Err(err) = &user_seq {
        warn!(thread_id, error = %err, "cannot persist the user message");
    }

    let hub = state.hub.clone();
    let pipeline = state.pipeline.clone();
    let db = state.db.clone();
    let hitl = state.hitl.clone();
    let user_id = state.owner.id;
    let agent_id = agent_id.to_string();
    let thread_id = thread_id.to_string();
    let text_for_brain = text.clone();

    tokio::spawn(async move {
        let turn = UserTurn {
            agent_id: agent_id.clone(),
            thread_id: Some(thread_id.clone()),
            text: text_for_brain,
        };
        let mut answer = String::new();
        let mut failed: Option<(String, String)> = None;
        let mut hitl_paused = false;

        match pipeline.start_turn(turn).await {
            Ok(mut stream) => loop {
                if handle.is_cancelled() {
                    hub.publish(&thread_id, &json!({ "type": "done", "cancelled": true }));
                    break;
                }
                let Some(item) = stream.next().await else {
                    break;
                };
                match item {
                    Ok(Chunk::Delta(delta)) => {
                        answer.push_str(&delta);
                        // Dashboard contract (`parseHarnessChunk`): text arrives
                        // as `token` with `content`, not `assistant_delta`.
                        hub.publish(
                            &thread_id,
                            &json!({ "type": "token", "node": "agent", "content": delta }),
                        );
                    }
                    Ok(Chunk::Thinking(note)) => {
                        hub.publish(&thread_id, &json!({ "type": "reasoning", "content": note }))
                    }
                    Ok(Chunk::ToolCall(summary)) => hub.publish(
                        &thread_id,
                        &json!({ "type": "tool_call_chunk", "name": summary, "index": 0 }),
                    ),
                    Ok(Chunk::Approval(request)) => {
                        // Ledger first: a Home-inbox answer arrives on a different
                        // connection than this turn, so the record must exist
                        // before the card is published.
                        hitl.register(&agent_id, &thread_id, user_id, &request);
                        hitl_paused = true;
                        let payload = request.request.clone().unwrap_or_else(|| {
                            json!({
                                "pending_id": request.approval_id,
                                "action_requests": [{
                                    "name": "tool",
                                    "args": {},
                                    "description": request.question,
                                }],
                            })
                        });
                        hub.publish(
                            &thread_id,
                            &json!({ "type": "hitl_required", "request": payload }),
                        );
                    }
                    Ok(Chunk::Done) => break,
                    Err(err) => {
                        failed = Some((err.code.clone(), err.message.clone()));
                        hub.publish(
                            &thread_id,
                            &json!({
                                "type": "error",
                                "message": err.message,
                                "error_code": err.code,
                            }),
                        );
                        break;
                    }
                }
            },
            Err(err) => {
                warn!(agent_id = %agent_id, code = %err.code, "turn rejected");
                failed = Some((err.code.clone(), err.message.clone()));
                hub.publish(
                    &thread_id,
                    &json!({ "type": "error", "message": err.message, "error_code": err.code }),
                );
            }
        }

        if !answer.is_empty() {
            let message = json!({ "role": "assistant", "text": answer, "error": failed.as_ref().map(|(code, message)| json!({ "code": code, "message": message })) });
            if let Err(err) = db.with(|conn| {
                threads::append_message(conn, &thread_id, "assistant", &message.to_string(), None)
            }) {
                warn!(thread_id = %thread_id, error = %err, "cannot persist the assistant message");
            }
        }

        if hitl_paused {
            // The dashboard keeps the approval card mounted while the turn is
            // parked at an interrupt; `hitl_paused` is how it learns that.
            hub.publish(&thread_id, &json!({ "type": "done", "hitl_paused": true }));
        } else {
            hub.publish(&thread_id, &json!({ "type": "done" }));
        }
        hub.publish(
            &thread_id,
            &json!({ "type": "turn_status", "thread_id": thread_id, "active": false }),
        );
        hub.finish(&thread_id);
    });

    true
}
