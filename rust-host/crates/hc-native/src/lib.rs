//! Native turn pipeline — the Rust replacement for the Python agent brain.
//!
//! The crate speaks directly to OpenAI-compatible and Anthropic model APIs over
//! SSE and implements the small loop the dashboard needs:
//!
//! ```text
//! history (thread_messages) → model stream → tool calls → tool results → model …
//! ```
//!
//! It implements [`hc_gateway::TurnPipeline`], so the HTTP/WS layer does not know
//! whether a turn is served by this crate, the Python sidecar or the echo stub.
//! Scope is deliberately narrow: browser chat turns. IM channels, knowledge-base
//! retrieval, plugins and browser/desktop execution stay in Python.

pub mod agent;
pub mod llm;
pub mod provider;
pub mod sse;
pub mod tools;

pub use agent::NativeProcessor;
pub use llm::{
    ChatMessage, LlmEvent, LlmRequest, Role, ToolCall, ToolSpec, ERROR_AUTH, ERROR_HTTP,
    ERROR_STREAM, ERROR_UNREACHABLE,
};
pub use provider::{
    protocol_for_kind, resolve, split_ref, Protocol, ResolvedProvider, ERROR_NO_MODEL,
};
pub use tools::{NativeTool, ToolRegistry, ERROR_TOOL_FAILED};
