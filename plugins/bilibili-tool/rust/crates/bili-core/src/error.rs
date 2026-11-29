//! Structured errors with a stable code/exit-code contract.
//!
//! The CLI prints exactly one JSON document on stdout. Failures use
//! `{"error":{"code","message","retryable","phase"}}`.

use serde_json::{json, Value};

pub const CODE_NOT_LOGGED_IN: &str = "BILI_NOT_LOGGED_IN";
pub const CODE_RISK: &str = "BILI_RISK_CONTROL";
pub const CODE_NOT_FOUND: &str = "BILI_NOT_FOUND";
pub const CODE_NETWORK: &str = "BILI_NETWORK";
pub const CODE_USAGE: &str = "BILI_USAGE";
pub const CODE_FFMPEG_MISSING: &str = "BILI_FFMPEG_MISSING";
pub const CODE_UPLOAD_CONFLICT: &str = "BILI_UPLOAD_CONFLICT";
pub const CODE_INTERNAL: &str = "BILI_INTERNAL";

#[derive(Debug, Clone, thiserror::Error)]
#[error("{code}: {message}")]
pub struct BiliError {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    pub phase: &'static str,
    pub exit_code: i32,
}

pub type BiliResult<T> = Result<T, BiliError>;

impl BiliError {
    pub fn new(
        code: &'static str,
        message: impl Into<String>,
        phase: &'static str,
        exit_code: i32,
        retryable: bool,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            retryable,
            phase,
            exit_code,
        }
    }

    /// 3 — cookies missing or rejected by Bilibili.
    pub fn not_logged_in(phase: &'static str) -> Self {
        Self::new(
            CODE_NOT_LOGGED_IN,
            "未登录：请先在「B站 · 账号」页扫码登录",
            phase,
            3,
            false,
        )
    }

    /// 4 — risk control / upstream refusal.
    pub fn risk(message: impl Into<String>, phase: &'static str) -> Self {
        Self::new(CODE_RISK, message, phase, 4, true)
    }

    /// 5 — resource missing or private.
    pub fn not_found(message: impl Into<String>, phase: &'static str) -> Self {
        Self::new(CODE_NOT_FOUND, message, phase, 5, false)
    }

    /// 6 — timeout / DNS / connection reset.
    pub fn network(message: impl Into<String>, phase: &'static str) -> Self {
        Self::new(CODE_NETWORK, message, phase, 6, true)
    }

    /// 2 — bad CLI arguments.
    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(CODE_USAGE, message, "cli", 2, false)
    }

    /// 7 — `ffmpeg` is not on PATH.
    pub fn ffmpeg_missing() -> Self {
        Self::new(
            CODE_FFMPEG_MISSING,
            "未找到 ffmpeg，抽帧需要本地安装 ffmpeg 并加入 PATH",
            "frames",
            7,
            false,
        )
    }

    /// 8 — upload conflict (hash changed, already committed, expired).
    pub fn upload_conflict(message: impl Into<String>) -> Self {
        Self::new(CODE_UPLOAD_CONFLICT, message, "upload", 8, false)
    }

    /// 10 — unexpected internal failure.
    pub fn internal(message: impl Into<String>, phase: &'static str) -> Self {
        Self::new(CODE_INTERNAL, message, phase, 10, false)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "error": {
                "code": self.code,
                "message": self.message,
                "retryable": self.retryable,
                "phase": self.phase,
            }
        })
    }
}

impl From<std::io::Error> for BiliError {
    fn from(err: std::io::Error) -> Self {
        BiliError::internal(format!("I/O 错误: {err}"), "io")
    }
}

impl From<serde_json::Error> for BiliError {
    fn from(err: serde_json::Error) -> Self {
        BiliError::internal(format!("JSON 解析失败: {err}"), "json")
    }
}
