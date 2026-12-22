//! Python sidecar pipeline — the production turn path.
//!
//! # Why a sidecar
//!
//! The agent brain lives in four vendored Python wheels that are not part of the
//! `happyclaw` repository and cannot be re-implemented in Rust in one step:
//! `happyclaw-harness` (LangGraph/LangChain), `happyclaw-memory`,
//! `happyclaw-gateway` (IM protocols) and `happyclaw-browser` (Chrome CDP).
//! During the migration the Rust host owns HTTP, WS, auth, storage and process
//! supervision, and delegates *turn execution* to a Python sidecar process.
//!
//! # Layers
//!
//! * `hc-sidecar` owns the process and the NDJSON protocol (see that crate's
//!   `frames` and `supervisor` modules for the wire contract, backpressure model
//!   and failure taxonomy).
//! * this module maps protocol frames onto [`Chunk`]s, so the HTTP/WS layer stays
//!   independent of how the brain is implemented.
//!
//! Mapping:
//!
//! | sidecar frame                          | chunk |
//! |----------------------------------------|-------|
//! | `chunk.kind = text`                    | [`Chunk::Delta`] |
//! | `chunk.kind = thinking`                | [`Chunk::Thinking`] |
//! | `chunk.kind = tool_call`               | [`Chunk::ToolCall`] (summary only) |
//! | `chunk.kind = approval_request`        | [`Chunk::Approval`] |
//! | `response.phase = finished, ok = true` | [`Chunk::Done`] |
//! | any error                             | `Err(PipelineError)` with the sidecar code |

use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use hc_sidecar::{ChunkKind, ResponsePhase, SidecarConfig, SidecarFrame, Supervisor};

use crate::pipeline::{Chunk, ChunkStream, PipelineError, TurnPipeline, UserTurn};

/// Re-exported so callers do not need to depend on `hc-sidecar` directly.
pub use hc_sidecar::{
    ChunkKind as SidecarChunkKind, SidecarError, SidecarFailure, SidecarMessage, SIDECAR_CMD_ENV,
};

/// Default per-turn silence budget when the caller does not set one.
pub const DEFAULT_DEADLINE_MS: u64 = 120_000;

#[derive(Clone)]
pub struct SidecarProcessor {
    supervisor: Arc<Supervisor>,
}

impl SidecarProcessor {
    pub fn new(config: SidecarConfig) -> Self {
        SidecarProcessor {
            supervisor: Arc::new(Supervisor::new(config)),
        }
    }

    /// Reuse an existing supervisor (tests, or a host that already probed it).
    pub fn with_supervisor(supervisor: Arc<Supervisor>) -> Self {
        SidecarProcessor { supervisor }
    }

    /// Build from `HAPPYCLAW_SIDECAR_CMD`.
    pub fn from_env() -> Self {
        SidecarProcessor::new(SidecarConfig::from_env())
    }

    /// Human-readable command line, used by logs and `hc doctor`.
    pub fn command_line(&self) -> String {
        self.supervisor.config().command_line()
    }

    pub fn supervisor(&self) -> Arc<Supervisor> {
        self.supervisor.clone()
    }

    /// Best-effort cancel of one turn id returned by [`Self::start_turn`] is not
    /// available here (the id is internal); hosts cancel by dropping the stream,
    /// which closes the route. This helper exists for the supervisor-level API.
    pub async fn cancel(&self, turn_id: &str, reason: Option<&str>) {
        self.supervisor.cancel(turn_id, reason).await;
    }

    pub async fn shutdown(&self) {
        self.supervisor.shutdown().await;
    }
}

impl std::fmt::Debug for SidecarProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidecarProcessor")
            .field("command", &self.command_line())
            .finish()
    }
}

#[async_trait]
impl TurnPipeline for SidecarProcessor {
    fn name(&self) -> &'static str {
        "sidecar"
    }

    async fn start_turn(&self, turn: UserTurn) -> Result<ChunkStream, PipelineError> {
        let request = SidecarFrame::Request {
            id: hc_core::ids::new_ulid(),
            agent_id: turn.agent_id.clone(),
            thread_id: turn.thread_id.clone(),
            text: turn.text.clone(),
            conversation: Vec::new(),
            tools: Vec::new(),
            model: None,
            deadline_ms: Some(DEFAULT_DEADLINE_MS),
        };
        let frames = self
            .supervisor
            .start_turn(request)
            .await
            .map_err(|err| PipelineError::new(err.code, err.message))?;

        let stream = frames.filter_map(|item| async move { map_item(item) });
        Ok(stream.boxed())
    }

    /// `chunk{kind:"approval_request"}` is answered with a `request` frame whose
    /// `id` is the `approval_id` (rewrite plan §4.5), so the paused turn keeps
    /// streaming its remaining chunks on the original route.
    async fn reply_approval(
        &self,
        agent_id: &str,
        approval_id: &str,
        choice: &str,
    ) -> Result<(), PipelineError> {
        let frame = SidecarFrame::Request {
            id: approval_id.to_string(),
            agent_id: agent_id.to_string(),
            thread_id: None,
            text: choice.to_string(),
            conversation: Vec::new(),
            tools: Vec::new(),
            model: None,
            deadline_ms: Some(DEFAULT_DEADLINE_MS),
        };
        self.supervisor
            .send_frame(frame)
            .await
            .map_err(|err| PipelineError::new(err.code, err.message))
    }
}

fn map_item(item: Result<SidecarFrame, SidecarError>) -> Option<Result<Chunk, PipelineError>> {
    match item {
        Err(err) => Some(Err(PipelineError::new(err.code, err.message))),
        Ok(frame) => map_frame(frame),
    }
}

/// Translate one protocol frame. `None` means "not a client-visible unit".
fn map_frame(frame: SidecarFrame) -> Option<Result<Chunk, PipelineError>> {
    match frame {
        SidecarFrame::Chunk {
            kind,
            delta,
            approval,
            ..
        } => match kind {
            ChunkKind::Text => delta.map(|text| Ok(Chunk::Delta(text))),
            ChunkKind::Thinking => delta.map(|text| Ok(Chunk::Thinking(text))),
            ChunkKind::ToolCall => delta.map(|summary| Ok(Chunk::ToolCall(summary))),
            ChunkKind::ApprovalRequest => approval.map(|request| Ok(Chunk::Approval(request))),
        },
        SidecarFrame::Response { phase, ok, .. } => {
            if phase == ResponsePhase::Finished && ok {
                Some(Ok(Chunk::Done))
            } else {
                // `started` is already implied by `start_turn` returning Ok.
                None
            }
        }
        SidecarFrame::Cancel { .. } => None,
        SidecarFrame::Request { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::collect_text;

    fn chunk(kind: ChunkKind, delta: Option<&str>) -> SidecarFrame {
        SidecarFrame::Chunk {
            id: "r1".into(),
            seq: 0,
            kind,
            delta: delta.map(str::to_string),
            approval: None,
        }
    }

    #[test]
    fn text_and_thinking_map_to_distinct_chunks() {
        assert_eq!(
            map_frame(chunk(ChunkKind::Text, Some("hi"))),
            Some(Ok(Chunk::Delta("hi".into())))
        );
        assert_eq!(
            map_frame(chunk(ChunkKind::Thinking, Some("想"))),
            Some(Ok(Chunk::Thinking("想".into())))
        );
        assert_eq!(
            map_frame(chunk(ChunkKind::ToolCall, Some("调用 browser"))),
            Some(Ok(Chunk::ToolCall("调用 browser".into())))
        );
        assert_eq!(map_frame(chunk(ChunkKind::Text, None)), None);
    }

    #[test]
    fn approval_frames_keep_the_request() {
        let frame = SidecarFrame::Chunk {
            id: "r1".into(),
            seq: 1,
            kind: ChunkKind::ApprovalRequest,
            delta: None,
            approval: Some(hc_sidecar::ApprovalRequest {
                approval_id: "a1".into(),
                question: "允许吗".into(),
                options: vec!["允许".into(), "拒绝".into()],
                default_option: Some("拒绝".into()),
                request: None,
            }),
        };
        match map_frame(frame) {
            Some(Ok(Chunk::Approval(request))) => {
                assert_eq!(request.approval_id, "a1");
                assert_eq!(request.options.len(), 2);
            }
            other => panic!("unexpected mapping: {other:?}"),
        }
    }

    #[test]
    fn terminal_response_maps_to_done_and_started_is_swallowed() {
        let finished = SidecarFrame::Response {
            id: "r1".into(),
            ok: true,
            phase: ResponsePhase::Finished,
            error: None,
        };
        assert_eq!(map_frame(finished), Some(Ok(Chunk::Done)));
        let started = SidecarFrame::Response {
            id: "r1".into(),
            ok: true,
            phase: ResponsePhase::Started,
            error: None,
        };
        assert_eq!(map_frame(started), None);
    }

    #[tokio::test]
    async fn missing_sidecar_fails_closed_with_its_code() {
        // `python` is not invoked: a bogus program makes `ensure_warm` fail, which
        // proves the pipeline never fabricates output when the brain is missing.
        let config = SidecarConfig::default().with_command(
            "definitely-not-a-real-sidecar-binary",
            vec!["--nope".into()],
        );
        let processor = SidecarProcessor::new(config);
        let err = collect_text(
            &processor,
            UserTurn {
                agent_id: "a".into(),
                thread_id: None,
                text: "hi".into(),
            },
        )
        .await
        .expect_err("must fail closed");
        assert_eq!(err.code, hc_sidecar::ERROR_UNAVAILABLE, "{err}");
    }
}
