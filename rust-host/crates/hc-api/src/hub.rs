//! In-process turn registry and fan-out.
//!
//! Python's `ws_hub` does three things the dashboard depends on:
//!
//! 1. `is_turn_active(thread_id)` — history responses and `turn_status` frames
//!    report whether a turn is still streaming, so a reloaded client re-subscribes
//!    instead of guessing;
//! 2. fan-out — a second client subscribed to the same thread sees the same
//!    deltas;
//! 3. cancel — `{"type":"cancel"}` aborts the running turn for that thread.
//!
//! This module is the Rust equivalent, kept process-local on purpose: it holds no
//! durable state, so a restart simply means "no turn is active".

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::sync::broadcast;

/// Broadcast buffer per thread. A slow subscriber that falls this far behind gets
/// a `Lagged` error and re-syncs from `/history` instead of blocking the turn.
const BROADCAST_CAPACITY: usize = 256;

struct ThreadState {
    active: bool,
    cancel: Arc<AtomicBool>,
    tx: broadcast::Sender<String>,
}

/// Turn registry shared by the WS handler, history routes and `runtime/activity`.
#[derive(Default)]
pub struct TurnHub {
    threads: Mutex<HashMap<String, ThreadState>>,
}

/// Handle for one running turn.
pub struct TurnHandle {
    pub cancel: Arc<AtomicBool>,
}

impl TurnHandle {
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

impl TurnHub {
    pub fn new() -> Self {
        TurnHub::default()
    }

    /// Claim the thread for a new turn.
    ///
    /// Returns `None` when a turn is already running: the caller answers
    /// `turn.busy` instead of interleaving two streams on one thread.
    pub fn begin(&self, thread_id: &str) -> Option<TurnHandle> {
        let mut guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        let entry = guard
            .entry(thread_id.to_string())
            .or_insert_with(|| ThreadState {
                active: false,
                cancel: Arc::new(AtomicBool::new(false)),
                tx: broadcast::channel(BROADCAST_CAPACITY).0,
            });
        if entry.active {
            return None;
        }
        entry.active = true;
        entry.cancel = Arc::new(AtomicBool::new(false));
        Some(TurnHandle {
            cancel: entry.cancel.clone(),
        })
    }

    /// Mark the turn over. Subscribers stay attached for the next turn.
    pub fn finish(&self, thread_id: &str) {
        let mut guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(entry) = guard.get_mut(thread_id) {
            entry.active = false;
        }
    }

    pub fn is_active(&self, thread_id: &str) -> bool {
        let guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        guard.get(thread_id).is_some_and(|entry| entry.active)
    }

    /// Ask the running turn to stop. Returns false when nothing was running.
    pub fn cancel(&self, thread_id: &str) -> bool {
        let guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        match guard.get(thread_id) {
            Some(entry) if entry.active => {
                entry.cancel.store(true, Ordering::SeqCst);
                true
            }
            _ => false,
        }
    }

    /// Subscribe to a thread's frames, creating the channel when needed so a
    /// client can subscribe *before* the turn starts.
    pub fn subscribe(&self, thread_id: &str) -> broadcast::Receiver<String> {
        let mut guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        let entry = guard
            .entry(thread_id.to_string())
            .or_insert_with(|| ThreadState {
                active: false,
                cancel: Arc::new(AtomicBool::new(false)),
                tx: broadcast::channel(BROADCAST_CAPACITY).0,
            });
        entry.tx.subscribe()
    }

    /// Fan a frame out to every subscriber of `thread_id`.
    pub fn publish(&self, thread_id: &str, frame: &Value) {
        let payload = frame.to_string();
        let guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(entry) = guard.get(thread_id) {
            // `send` fails only when there are no subscribers; that is not an error.
            let _ = entry.tx.send(payload);
        }
    }

    pub fn subscriber_count(&self, thread_id: &str) -> usize {
        let guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        guard
            .get(thread_id)
            .map(|entry| entry.tx.receiver_count())
            .unwrap_or(0)
    }

    /// Threads with at least one subscriber (`runtime/activity`).
    pub fn threads_with_subscribers(&self) -> i64 {
        let guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        guard
            .values()
            .filter(|entry| entry.tx.receiver_count() > 0)
            .count() as i64
    }

    pub fn active_turns(&self) -> i64 {
        let guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        guard.values().filter(|entry| entry.active).count() as i64
    }

    pub fn dashboard_connections(&self) -> i64 {
        let guard = self.threads.lock().unwrap_or_else(|err| err.into_inner());
        guard
            .values()
            .map(|entry| entry.tx.receiver_count() as i64)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_turn_per_thread() {
        let hub = TurnHub::new();
        assert!(!hub.is_active("t1"));
        let handle = hub.begin("t1").expect("first turn");
        assert!(hub.is_active("t1"));
        assert!(hub.begin("t1").is_none(), "second turn must be refused");
        assert_eq!(hub.active_turns(), 1);
        assert!(!handle.is_cancelled());
        hub.finish("t1");
        assert!(!hub.is_active("t1"));
        assert_eq!(hub.active_turns(), 0);
        assert!(hub.begin("t1").is_some(), "thread is reusable after finish");
    }

    #[test]
    fn cancel_flags_the_running_turn_only() {
        let hub = TurnHub::new();
        let handle = hub.begin("t1").expect("turn");
        assert!(!hub.cancel("t2"));
        assert!(hub.cancel("t1"));
        assert!(handle.is_cancelled());
    }

    #[tokio::test]
    async fn subscribers_receive_frames_and_survive_turns() {
        let hub = TurnHub::new();
        let mut rx = hub.subscribe("t1");
        assert_eq!(hub.subscriber_count("t1"), 1);
        hub.publish("t1", &json!({"type": "assistant_delta", "text": "a"}));
        assert_eq!(
            rx.recv().await.expect("frame"),
            r#"{"text":"a","type":"assistant_delta"}"#
        );
        let handle = hub.begin("t1").expect("turn");
        assert!(handle.cancel.load(std::sync::atomic::Ordering::SeqCst) == false);
        hub.finish("t1");
        // The receiver keeps working after the turn ended.
        hub.publish("t1", &json!({"type": "done"}));
        assert!(rx.recv().await.expect("frame").contains("done"));
        assert_eq!(hub.threads_with_subscribers(), 1);
    }

    #[test]
    fn publishing_without_subscribers_is_silent() {
        let hub = TurnHub::new();
        hub.publish("nobody", &json!({"type": "done"}));
        assert_eq!(hub.subscriber_count("nobody"), 0);
    }
}
