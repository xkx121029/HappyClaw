//! Knowledge-base metadata (M5).
//!
//! The Rust host owns the control-plane rows — bases, their settings, the
//! visibility projection — and nothing else. Document blobs, chunking, OCR and
//! vector search stay in the Python sidecar: `knowledge_documents` rows are
//! written there, and the embedding runtime (`fastembed`, remote embedding
//! providers) is a Python dependency. [`gate`] therefore describes what the
//! *host* can verify and says so instead of pretending to import Python.

pub mod gate;
pub mod repo;

pub use gate::{
    advanced_settings, assert_usable, capability, ocr_capability, Capability, GateError,
    ADVANCED_DEFAULTS,
};
pub use repo::{
    create_base, delete_base, get_base, list_all, list_visible, require_owner, require_readable,
    update_base, KnowledgeBase, NewBase, UpdateBase, MAX_BASES_PER_OWNER, MAX_DOCS_PER_KB,
    MAX_KB_MAX_DOCUMENTS,
};
