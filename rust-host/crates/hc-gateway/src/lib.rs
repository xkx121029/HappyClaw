//! Turn processing boundary between the Rust host and the agent brain.
//!
//! The agent brain (LangGraph/LangChain harness, memory, IM gateway, Chrome CDP)
//! ships as vendored Python wheels and cannot be re-implemented in Rust in one
//! step. This crate therefore defines the *only* interface the HTTP/WS layer knows
//! about — [`TurnPipeline`] — and two implementations:
//!
//! * [`EchoProcessor`] — a dependency-free in-process pipeline used by the
//!   contract tests and by `hc run --pipeline echo`.
//! * [`SidecarProcessor`] — the production path: a Python sidecar process
//!   speaking NDJSON over stdio, supervised by `hc-sidecar`.

pub mod echo;
pub mod pipeline;
pub mod sidecar;

pub use echo::EchoProcessor;
pub use hc_sidecar::ApprovalRequest;
pub use pipeline::{
    collect_text, Chunk, ChunkStream, PipelineError, TurnPipeline, UserTurn,
    ERROR_APPROVAL_UNAVAILABLE,
};
pub use sidecar::SidecarProcessor;
