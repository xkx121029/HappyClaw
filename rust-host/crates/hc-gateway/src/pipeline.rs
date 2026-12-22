//! The turn boundary.
//!
//! A [`TurnPipeline`] consumes one [`UserTurn`] and produces a stream of
//! [`Chunk`]s. The HTTP/WS layer never sees tool calls, memory writes or
//! LangGraph state; it only forwards chunks as WebSocket frames and terminates
//! with `done`. That keeps the wire contract stable while the brain behind the
//! trait moves from echo → Python sidecar → (eventually) native Rust agents.

use async_trait::async_trait;
use futures::stream::BoxStream;
use futures::StreamExt;

/// One user message entering the pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserTurn {
    pub agent_id: String,
    pub thread_id: Option<String>,
    pub text: String,
}

/// Items produced while a turn runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chunk {
    /// A piece of assistant-visible text (`{"type":"token","content":…}`).
    Delta(String),
    /// Chain-of-thought / progress note; rendered separately from the answer.
    Thinking(String),
    /// A tool call happened; holds a short human summary, not the raw arguments.
    ToolCall(String),
    /// Human-in-the-loop question awaiting an answer.
    Approval(crate::ApprovalRequest),
    /// Terminal marker (`{"type":"done"}`). Always the last item.
    Done,
}

/// Stable, machine-readable pipeline failure. `code` travels to the client as
/// `error_code`, mirroring `happyclaw.infra.errors.ErrorCode` on the Python side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineError {
    pub code: String,
    pub message: String,
}

impl PipelineError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        PipelineError {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for PipelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PipelineError {}

pub type ChunkStream = BoxStream<'static, Result<Chunk, PipelineError>>;

#[async_trait]
pub trait TurnPipeline: Send + Sync {
    /// Short name used in logs and `hc doctor`.
    fn name(&self) -> &'static str;

    /// Start a turn. Failing here means no chunk was produced at all; failures
    /// after the first chunk arrive as `Err` items inside the stream.
    async fn start_turn(&self, turn: UserTurn) -> Result<ChunkStream, PipelineError>;

    /// Answer a HITL pause. Only a pipeline that can talk back to the harness
    /// implements this; the echo pipeline says so with
    /// [`ERROR_APPROVAL_UNAVAILABLE`] instead of pretending the answer landed.
    async fn reply_approval(
        &self,
        _agent_id: &str,
        _approval_id: &str,
        _choice: &str,
    ) -> Result<(), PipelineError> {
        Err(PipelineError::new(
            ERROR_APPROVAL_UNAVAILABLE,
            "this pipeline cannot resume a HITL pause",
        ))
    }
}

/// Raised when an approval reply reaches a pipeline with no HITL channel.
pub const ERROR_APPROVAL_UNAVAILABLE: &str = "HITL_RESUME_UNAVAILABLE";

/// Drain a pipeline into a single answer string — used by tests and `hc doctor`.
///
/// Thinking/tool-call/approval chunks are not part of the answer.
pub async fn collect_text(
    pipeline: &dyn TurnPipeline,
    turn: UserTurn,
) -> Result<String, PipelineError> {
    let mut stream = pipeline.start_turn(turn).await?;
    let mut out = String::new();
    while let Some(item) = stream.next().await {
        match item? {
            Chunk::Delta(text) => out.push_str(&text),
            Chunk::Done => break,
            Chunk::Thinking(_) | Chunk::ToolCall(_) | Chunk::Approval(_) => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::EchoProcessor;

    #[tokio::test]
    async fn collect_text_ignores_non_answer_chunks() {
        let pipeline = EchoProcessor::default();
        let text = collect_text(
            &pipeline,
            UserTurn {
                agent_id: "a".into(),
                thread_id: None,
                text: "你好".into(),
            },
        )
        .await
        .expect("echo");
        assert_eq!(text, "你好");
    }
}
