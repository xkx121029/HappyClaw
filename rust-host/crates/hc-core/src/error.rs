//! One error type for the whole workspace.
//!
//! The Python source distinguishes domain errors by `ErrorCode` enum values that
//! travel over HTTP/WS as `error_code`. We keep the same idea: every variant
//! carries a stable machine-readable `code()` string.

use std::fmt;
use std::path::PathBuf;

#[derive(Debug)]
pub enum Error {
    /// Bad or missing configuration value.
    Config(String),
    /// Filesystem failure, with the path that failed.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Database failure (SQLite in M0).
    Db(String),
    /// Protocol-level failure carrying a stable error code.
    Protocol { code: &'static str, message: String },
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Stable, snake-case error code used on the wire.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Config(_) => "CONFIG_INVALID",
            Error::Io { .. } => "IO_ERROR",
            Error::Db(_) => "DB_ERROR",
            Error::Protocol { code, .. } => code,
        }
    }

    pub fn config(message: impl Into<String>) -> Self {
        Error::Config(message.into())
    }

    pub fn db(message: impl Into<String>) -> Self {
        Error::Db(message.into())
    }

    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }

    pub fn protocol(code: &'static str, message: impl Into<String>) -> Self {
        Error::Protocol {
            code,
            message: message.into(),
        }
    }

    /// Alias for [`Error::protocol`] that reads better at call sites which carry
    /// a Python `ErrorCode` value (for example `BACKUP_SCHEMA_INCOMPATIBLE`).
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Error::protocol(code, message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Config(message) => write!(f, "config error: {message}"),
            Error::Io { path, source } => write!(f, "io error at {}: {source}", path.display()),
            Error::Db(message) => write!(f, "db error: {message}"),
            Error::Protocol { code, message } => write!(f, "{code}: {message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
