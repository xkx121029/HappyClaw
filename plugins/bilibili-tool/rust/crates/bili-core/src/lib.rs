//! Bilibili web API client used by the `bilibili-tool` plugin.
//!
//! All network/business logic lives here; the Python plugin entry only resolves
//! the shipped binary, runs it and forwards its JSON output.

pub mod api;
pub mod autoloop;
pub mod error;
pub mod frames;
pub mod http;
pub mod llm;
pub mod report;
pub mod social;
pub mod store;
pub mod upload;
pub mod util;
pub mod wbi;

pub use error::{BiliError, BiliResult};
pub use store::{Credentials, Paths};
