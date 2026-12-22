//! Python sidecar supervision (protocol v1: NDJSON over stdio).
//!
//! This crate knows nothing about HTTP, WebSocket frames or turns: it speaks the
//! stdio protocol and returns frames. `hc-gateway` adapts those frames to the
//! `TurnPipeline` abstraction, which keeps the process supervisor testable on its
//! own.
//!
//! A reference implementation of the protocol ships in
//! `python/hc_sidecar_reference.py`; it exists so the supervisor's crash,
//! timeout, cancel and backpressure behaviour can be verified without the vendored
//! `happyclaw-harness` wheels, and it is *not* the production sidecar.

pub mod frames;
pub mod supervisor;

pub use frames::{
    parse_line, ApprovalRequest, ChunkKind, ResponsePhase, SidecarFailure, SidecarFrame,
    SidecarMessage, READY_ID,
};
pub use supervisor::{
    FrameStream, SidecarConfig, SidecarError, Supervisor, ERROR_CANCELLED, ERROR_PROTOCOL,
    ERROR_TIMEOUT, ERROR_UNAVAILABLE, SIDECAR_CMD_ENV,
};
