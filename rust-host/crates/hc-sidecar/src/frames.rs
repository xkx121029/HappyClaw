//! Sidecar protocol v1 — NDJSON over stdio.
//!
//! One JSON object per line, UTF-8, no pretty printing, no framing header.
//! `stdin`/`stdout` carry protocol frames; `stderr` carries human logs only and is
//! never parsed (it is drained to `tracing` so a chatty sidecar cannot fill the
//! pipe and deadlock).
//!
//! | type       | direction                                       | meaning |
//! |------------|-------------------------------------------------|---------|
//! | `request`  | host → sidecar (and sidecar → host for HITL)     | start a turn / continue an approval |
//! | `response` | sidecar → host (and host → sidecar for HITL)     | `phase:"started"` = accepted; `phase:"finished"` = terminal |
//! | `chunk`    | sidecar → host                                   | one ordered unit of output (`seq` monotonic per id) |
//! | `cancel`   | host → sidecar                                   | best-effort abort of one id |
//!
//! The host-side supervisor lives in [`supervisor`].

use serde::{Deserialize, Serialize};

/// Frame id used for the startup handshake.
pub const READY_ID: &str = "__ready__";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponsePhase {
    /// Turn accepted; `chunk` frames follow.
    Started,
    /// Turn over; no further frames for this `id`.
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChunkKind {
    /// Assistant-visible text, forwarded as the dashboard's `token` frame.
    Text,
    /// Chain-of-thought / progress note, rendered but not part of the answer.
    Thinking,
    /// A tool call was issued; `delta` holds a short human summary.
    ToolCall,
    /// Human-in-the-loop question.
    ApprovalRequest,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarFailure {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRequest {
    pub approval_id: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_option: Option<String>,
    /// Raw HITL payload from the Python brain (`action_requests`, `pending_id`).
    /// The host republishes it as the dashboard's `hitl_required` request so the
    /// approval card can render the same action list the Python dashboard shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidecarMessage {
    pub role: String,
    pub content: String,
}

/// One protocol frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SidecarFrame {
    Request {
        id: String,
        agent_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
        text: String,
        #[serde(default)]
        conversation: Vec<SidecarMessage>,
        #[serde(default)]
        tools: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        deadline_ms: Option<u64>,
    },
    Response {
        id: String,
        ok: bool,
        phase: ResponsePhase,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<SidecarFailure>,
    },
    Chunk {
        id: String,
        seq: u64,
        kind: ChunkKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delta: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        approval: Option<ApprovalRequest>,
    },
    Cancel {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

impl SidecarFrame {
    /// `id` of whichever variant this is — the routing key.
    pub fn id(&self) -> &str {
        match self {
            SidecarFrame::Request { id, .. }
            | SidecarFrame::Response { id, .. }
            | SidecarFrame::Chunk { id, .. }
            | SidecarFrame::Cancel { id, .. } => id,
        }
    }

    pub fn to_line(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

/// Deserialize exactly one line of protocol output.
pub fn parse_line(line: &str) -> Result<SidecarFrame, serde_json::Error> {
    serde_json::from_str(line)
}

/// Report whether a request is the startup handshake.
pub fn is_ready(frame: &SidecarFrame) -> bool {
    matches!(
        frame,
        SidecarFrame::Response { id, ok: true, phase: ResponsePhase::Started, .. } if id == READY_ID
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_as_ndjson() {
        let frame = SidecarFrame::Chunk {
            id: "01JD".into(),
            seq: 0,
            kind: ChunkKind::Text,
            delta: Some("hi".into()),
            approval: None,
        };
        let line = frame.to_line().expect("serialize");
        assert_eq!(
            line,
            r#"{"type":"chunk","id":"01JD","seq":0,"kind":"text","delta":"hi"}"#
        );
        assert_eq!(parse_line(&line).expect("deserialize"), frame);
    }

    #[test]
    fn request_omits_empty_optional_fields() {
        let frame = SidecarFrame::Request {
            id: "01JD".into(),
            agent_id: "a".into(),
            thread_id: None,
            text: "hi".into(),
            conversation: Vec::new(),
            tools: Vec::new(),
            model: None,
            deadline_ms: None,
        };
        let line = frame.to_line().expect("serialize");
        assert!(!line.contains("thread_id"), "{line}");
        assert!(!line.contains("deadline_ms"), "{line}");
        assert!(line.contains("\"conversation\":[]"), "{line}");
    }

    #[test]
    fn approval_chunk_carries_the_payload() {
        let line = r#"{"type":"chunk","id":"r1","seq":3,"kind":"approval_request",
            "approval":{"approval_id":"a1","question":"允许吗？","options":["允许","拒绝"],
            "default_option":"拒绝"}}"#;
        let parsed = parse_line(line).expect("parse");
        match parsed {
            SidecarFrame::Chunk { kind, approval, .. } => {
                assert_eq!(kind, ChunkKind::ApprovalRequest);
                let approval = approval.expect("approval");
                assert_eq!(approval.approval_id, "a1");
                assert_eq!(approval.options.len(), 2);
                assert_eq!(approval.default_option.as_deref(), Some("拒绝"));
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }

    #[test]
    fn handshake_is_recognized_only_for_the_ready_id() {
        let ready =
            parse_line(r#"{"type":"response","id":"__ready__","ok":true,"phase":"started"}"#)
                .expect("parse");
        assert!(is_ready(&ready));
        let other = parse_line(r#"{"type":"response","id":"x","ok":true,"phase":"started"}"#)
            .expect("parse");
        assert!(!is_ready(&other));
    }
}
