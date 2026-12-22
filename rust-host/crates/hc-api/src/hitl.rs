//! Host-side HITL ledger.
//!
//! Python keeps `HitlPendingStore` next to its processor; the Rust host keeps
//! the same book here because two independent surfaces read it — the chat socket
//! (`approval_reply`) and the Home inbox (`GET .../chat/hitl/pending`,
//! `POST .../chat/hitl/resume`).
//!
//! The store is process-local and single-owner:
//!
//! * a pause is recorded when the pipeline emits `Chunk::Approval`;
//! * answering resolves the record (`approved` / `rejected` / `answered`) and
//!   forwards the choice to the pipeline, which writes it back to the harness
//!   with `id = approval_id`;
//! * a record older than [`PENDING_TTL_SECONDS`] is swept as `expired`. The
//!   sweep runs whenever a HITL endpoint or socket touches the store, so an
//!   install without a dashboard simply relies on the harness timeout instead of
//!   a background timer (documented deviation: Python arms an asyncio task).

use std::collections::HashMap;
use std::sync::Mutex;

use hc_gateway::ApprovalRequest;

/// `chat/routes.py` + rewrite plan §4.7: a pause waits ten minutes.
pub const PENDING_TTL_SECONDS: i64 = 600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Pending,
    Approved,
    Rejected,
    Answered,
    Expired,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Approved => "approved",
            Status::Rejected => "rejected",
            Status::Answered => "answered",
            Status::Expired => "expired",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRecord {
    pub pending_id: String,
    pub agent_id: String,
    pub thread_id: String,
    pub user_id: i64,
    pub question: String,
    pub options: Vec<String>,
    pub default_option: Option<String>,
    pub created_at: i64,
    pub status: Status,
    pub choice: Option<String>,
}

impl PendingRecord {
    /// `chat/routes.py::list_pending_hitl` item shape.
    pub fn to_item(&self, session_title: Option<&str>) -> serde_json::Value {
        let kind = if self.options.is_empty() {
            "approval"
        } else {
            "question"
        };
        let questions = if self.options.is_empty() {
            serde_json::json!([])
        } else {
            serde_json::json!([{
                "question": self.question,
                "options": self.options,
                "default": self.default_option,
            }])
        };
        serde_json::json!({
            "pendingId": self.pending_id,
            "agentId": self.agent_id,
            "threadId": self.thread_id,
            "sessionTitle": session_title,
            "createdAtMs": self.created_at * 1000,
            "kind": kind,
            "questions": questions,
            "actionRequests": [],
        })
    }
}

#[derive(Default)]
pub struct PendingStore {
    records: Mutex<HashMap<String, PendingRecord>>,
}

/// What a sweep produced: records that just expired, with their default answer
/// when the harness offered one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expired {
    pub record: PendingRecord,
}

impl PendingStore {
    pub fn new() -> Self {
        PendingStore::default()
    }

    /// Record a pause. Re-registering the same approval id keeps the original
    /// creation time and status — the harness often projects one interrupt twice.
    pub fn register(
        &self,
        agent_id: &str,
        thread_id: &str,
        user_id: i64,
        request: &ApprovalRequest,
    ) -> PendingRecord {
        let mut guard = self.records.lock().expect("hitl store poisoned");
        if let Some(existing) = guard.get(&request.approval_id) {
            return existing.clone();
        }
        let record = PendingRecord {
            pending_id: request.approval_id.clone(),
            agent_id: agent_id.to_string(),
            thread_id: thread_id.to_string(),
            user_id,
            question: request.question.clone(),
            options: request.options.clone(),
            default_option: request.default_option.clone(),
            created_at: hc_core::now_secs(),
            status: Status::Pending,
            choice: None,
        };
        guard.insert(record.pending_id.clone(), record.clone());
        record
    }

    pub fn get(&self, pending_id: &str) -> Option<PendingRecord> {
        self.records
            .lock()
            .expect("hitl store poisoned")
            .get(pending_id)
            .cloned()
    }

    /// Pending records for one agent, oldest first.
    pub fn list_pending_for_agent(&self, agent_id: &str) -> Vec<PendingRecord> {
        let guard = self.records.lock().expect("hitl store poisoned");
        let mut rows: Vec<PendingRecord> = guard
            .values()
            .filter(|record| record.agent_id == agent_id && record.status == Status::Pending)
            .cloned()
            .collect();
        rows.sort_by_key(|record| (record.created_at, record.pending_id.clone()));
        rows
    }

    /// The card to resume for a thread: an explicit id wins, otherwise the only
    /// pending one. Two open cards without an id is ambiguous, so nothing is
    /// returned and the caller reports "expired" like Python's
    /// `resolve_pending_for_thread` does.
    pub fn resolve_for_thread(
        &self,
        agent_id: &str,
        thread_id: &str,
        pending_id: Option<&str>,
    ) -> Option<PendingRecord> {
        let guard = self.records.lock().expect("hitl store poisoned");
        if let Some(pending_id) = pending_id.map(str::trim).filter(|id| !id.is_empty()) {
            return guard
                .get(pending_id)
                .filter(|record| record.status == Status::Pending)
                .cloned();
        }
        let mut matches: Vec<PendingRecord> = guard
            .values()
            .filter(|record| {
                record.status == Status::Pending
                    && record.agent_id == agent_id
                    && record.thread_id == thread_id
            })
            .cloned()
            .collect();
        matches.sort_by_key(|record| record.created_at);
        match matches.len() {
            1 => matches.pop(),
            _ => None,
        }
    }

    /// Close one record. Returns `None` when it was already closed or unknown,
    /// so a double answer cannot flip a decision after the fact.
    pub fn resolve(
        &self,
        pending_id: &str,
        status: Status,
        choice: Option<&str>,
    ) -> Option<PendingRecord> {
        let mut guard = self.records.lock().expect("hitl store poisoned");
        let record = guard.get_mut(pending_id)?;
        if record.status != Status::Pending {
            return None;
        }
        record.status = status;
        record.choice = choice.map(str::to_string);
        Some(record.clone())
    }

    /// Expire records past the TTL. The caller forwards `default_option` to the
    /// pipeline so the paused turn does not hang for the harness timeout.
    pub fn sweep(&self, now: i64) -> Vec<Expired> {
        let mut guard = self.records.lock().expect("hitl store poisoned");
        let mut expired = Vec::new();
        for record in guard.values_mut() {
            if record.status != Status::Pending {
                continue;
            }
            if now - record.created_at < PENDING_TTL_SECONDS {
                continue;
            }
            record.status = Status::Expired;
            expired.push(Expired {
                record: record.clone(),
            });
        }
        expired
    }

    /// Drop closed records; keeps memory flat on a long-lived install.
    pub fn prune_closed(&self) -> usize {
        let mut guard = self.records.lock().expect("hitl store poisoned");
        let before = guard.len();
        guard.retain(|_, record| record.status == Status::Pending);
        before - guard.len()
    }
}

/// Map one decision object (`{"type":"approve"|"reject"|"respond","message":…}`)
/// onto the store status and the text sent back to the harness.
pub fn decision_status_and_choice(decision: &serde_json::Value) -> (Status, String) {
    let kind = decision
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("respond")
        .trim()
        .to_ascii_lowercase();
    let message = decision
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_string();
    match kind.as_str() {
        "approve" | "approved" => (
            Status::Approved,
            if message.is_empty() {
                "approve".to_string()
            } else {
                message
            },
        ),
        "reject" | "rejected" => (
            Status::Rejected,
            if message.is_empty() {
                "reject".to_string()
            } else {
                message
            },
        ),
        _ => (Status::Answered, message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: &str) -> ApprovalRequest {
        ApprovalRequest {
            approval_id: id.to_string(),
            question: "继续吗".to_string(),
            options: vec!["继续".into(), "停止".into()],
            default_option: Some("停止".into()),
            request: None,
        }
    }

    #[test]
    fn register_list_and_resolve() {
        let store = PendingStore::new();
        let record = store.register("a1", "t1", 1, &request("p1"));
        assert_eq!(record.status, Status::Pending);
        assert_eq!(store.list_pending_for_agent("a1").len(), 1);
        assert!(store.list_pending_for_agent("a2").is_empty());

        let resolved = store
            .resolve("p1", Status::Approved, Some("继续"))
            .expect("resolved");
        assert_eq!(resolved.choice.as_deref(), Some("继续"));
        assert!(
            store.resolve("p1", Status::Rejected, None).is_none(),
            "closed once"
        );
        assert!(store.list_pending_for_agent("a1").is_empty());
        assert_eq!(store.prune_closed(), 1);
    }

    #[test]
    fn resolve_for_thread_needs_an_unambiguous_card() {
        let store = PendingStore::new();
        store.register("a1", "t1", 1, &request("p1"));
        assert_eq!(
            store
                .resolve_for_thread("a1", "t1", None)
                .map(|r| r.pending_id),
            Some("p1".to_string())
        );
        store.register("a1", "t1", 1, &request("p2"));
        assert!(store.resolve_for_thread("a1", "t1", None).is_none());
        assert_eq!(
            store
                .resolve_for_thread("a1", "t1", Some("p2"))
                .map(|r| r.pending_id),
            Some("p2".to_string())
        );
    }

    #[test]
    fn ttl_sweep_expires_with_the_default_option() {
        let store = PendingStore::new();
        store.register("a1", "t1", 1, &request("p1"));
        let record = store.get("p1").expect("record");
        assert!(store
            .sweep(record.created_at + PENDING_TTL_SECONDS - 1)
            .is_empty());
        let expired = store.sweep(record.created_at + PENDING_TTL_SECONDS);
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].record.default_option.as_deref(), Some("停止"));
        assert_eq!(store.get("p1").expect("record").status, Status::Expired);
        assert!(store
            .sweep(record.created_at + PENDING_TTL_SECONDS)
            .is_empty());
    }

    #[test]
    fn decisions_map_to_statuses() {
        let (status, text) = decision_status_and_choice(&serde_json::json!({"type": "approve"}));
        assert_eq!(status, Status::Approved);
        assert_eq!(text, "approve");
        let (status, text) =
            decision_status_and_choice(&serde_json::json!({"type": "reject", "message": "不行"}));
        assert_eq!(status, Status::Rejected);
        assert_eq!(text, "不行");
        let (status, text) =
            decision_status_and_choice(&serde_json::json!({"type": "respond", "message": "继续"}));
        assert_eq!(status, Status::Answered);
        assert_eq!(text, "继续");
    }

    #[test]
    fn pending_items_keep_the_python_key_names() {
        let store = PendingStore::new();
        let record = store.register("a1", "t1", 1, &request("p1"));
        let item = record.to_item(Some("对话"));
        assert_eq!(item["pendingId"], "p1");
        assert_eq!(item["agentId"], "a1");
        assert_eq!(item["sessionTitle"], "对话");
        assert_eq!(item["kind"], "question");
        assert_eq!(item["questions"][0]["options"][0], "继续");
        assert_eq!(item["actionRequests"], serde_json::json!([]));
    }
}
