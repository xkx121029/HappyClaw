//! HTTP error mapping.
//!
//! Shape follows the FastAPI exception handler in `api/app.py`:
//!
//! ```json
//! {"error": {"code": "AGENT_NOT_FOUND", "message": "…", "details": {}}}
//! ```
//!
//! `message` is localized from `errors.<CODE>` in the embedded i18n bundle when a
//! translation exists, mirroring `HappyClawError.to_envelope(locale=…)`.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use hc_core::Error;
use hc_gateway::PipelineError;
use serde_json::json;

use crate::i18n;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
    /// Resolved `Accept-Language` value used to localize `message`.
    pub locale: &'static str,
}

impl ApiError {
    pub fn new(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        let code = code.into();
        let locale = "zh";
        ApiError {
            status,
            message: localized_or(&code, locale, message.into()),
            code,
            locale,
        }
    }

    /// Build from a Python error code, deriving status and message the way
    /// `HappyClawError.__post_init__` / `to_envelope` do.
    pub fn code(locale: &'static str, code: &str, fallback_message: impl Into<String>) -> Self {
        ApiError {
            status: status_for(code),
            message: localized_or(code, locale, fallback_message.into()),
            code: code.to_string(),
            locale,
        }
    }

    /// Same as [`ApiError::code`] with the default (Chinese) locale.
    pub fn code_zh(code: &str, fallback_message: impl Into<String>) -> Self {
        ApiError::code("zh", code, fallback_message)
    }

    pub fn with_locale(mut self, locale: &'static str) -> Self {
        if self.message.is_empty() {
            self.message = localized_or(&self.code, locale, String::new());
        }
        self.locale = locale;
        self
    }
}

fn localized_or(code: &str, locale: &str, fallback: String) -> String {
    i18n::error_message(code, locale).unwrap_or(fallback)
}

/// `infra/errors.py::_DEFAULT_STATUS` for the codes the Rust host raises.
pub fn status_for(code: &str) -> StatusCode {
    let status = match code {
        // Rust-native degradation code (Python has no such enum member): every
        // route that hands its work to the Python brain must answer 501, not
        // the 400 that status_for's catch-all used to produce. Several handlers
        // go through ApiError::code_zh("HOST_NOT_IMPLEMENTED", ..) instead of
        // ApiError::new(NOT_IMPLEMENTED, ..), so map it here to keep them
        // consistent with the handlers that set 501 explicitly.
        "HOST_NOT_IMPLEMENTED" => 501,
        "AUTH_FAILED" | "TOKEN_EXPIRED" => 401,
        "FORBIDDEN"
        | "USER_DISABLED"
        | "RESOURCE_NOT_ALLOWED"
        | "KNOWLEDGE_FEATURE_DISABLED"
        | "KNOWLEDGE_FORBIDDEN" => 403,
        "NOT_FOUND" | "AGENT_NOT_FOUND" | "CONNECTOR_NOT_FOUND" | "KNOWLEDGE_NOT_FOUND" => 404,
        "SETUP_REQUIRED"
        | "AGENT_NOT_RUNNING"
        | "AGENT_NO_MODEL"
        | "AGENT_BUSY"
        | "AGENT_NAME_TAKEN"
        | "AGENT_ID_TAKEN"
        | "ACCOUNT_TAKEN"
        | "KNOWLEDGE_PREREQUISITES_FAILED"
        | "KNOWLEDGE_PREREQUISITES_RESTART_REQUIRED"
        | "KNOWLEDGE_DOC_LIMIT"
        | "KNOWLEDGE_BASE_LIMIT"
        | "KNOWLEDGE_NAME_TAKEN"
        | "KNOWLEDGE_MOVE_NAME_TAKEN" => 409,
        "ATTACHMENT_TOO_LARGE" | "AVATAR_TOO_LARGE" | "KNOWLEDGE_DOC_TOO_LARGE" => 413,
        "LOGIN_LOCKED" | "SETUP_RATE_LIMITED" => 429,
        "INTERNAL_ERROR" | "SINGLE_USER_INIT_FAILED" | "DB_ERROR" | "IO_ERROR" => 500,
        _ => 400,
    };
    StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST)
}

impl From<Error> for ApiError {
    fn from(err: Error) -> Self {
        let status = status_for(err.code());
        ApiError {
            status,
            code: err.code().to_string(),
            message: err.to_string(),
            locale: "zh",
        }
    }
}

impl From<PipelineError> for ApiError {
    fn from(err: PipelineError) -> Self {
        let status = match err.code.as_str() {
            "SIDECAR_UNAVAILABLE" => StatusCode::SERVICE_UNAVAILABLE,
            "SIDECAR_TIMEOUT" => StatusCode::GATEWAY_TIMEOUT,
            "CANCELLED" => StatusCode::CONFLICT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        ApiError::new(status, err.code, err.message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({
                "error": {
                    "code": self.code,
                    "message": self.message,
                    "details": {},
                }
            })),
        )
            .into_response()
    }
}

/// FastAPI `HTTPException` body: `{"detail": "…"}`, not the error envelope.
///
/// `agent_tools.py` deliberately raises bare `HTTPException(400, detail=…)` for
/// "cannot disable a critical tool" and friends, so the dashboard reads
/// `detail`. Keeping the two shapes apart here avoids teaching the UI a second
/// parse path.
#[derive(Debug)]
pub struct DetailError {
    pub status: StatusCode,
    pub detail: String,
}

impl DetailError {
    pub fn bad_request(detail: impl Into<String>) -> Self {
        DetailError {
            status: StatusCode::BAD_REQUEST,
            detail: detail.into(),
        }
    }

    pub fn unprocessable(detail: impl Into<String>) -> Self {
        DetailError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            detail: detail.into(),
        }
    }
}

impl IntoResponse for DetailError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "detail": self.detail }))).into_response()
    }
}

/// Handler error that can carry either shape.
///
/// Most routers answer with the HappyClaw envelope, but a few Python handlers
/// (`agent_tools.py`, the HITL resume validation) raise bare `HTTPException`, so
/// those surfaces need both in one `Result`.
#[derive(Debug)]
pub enum RouteError {
    Envelope(ApiError),
    Detail(DetailError),
}

impl From<ApiError> for RouteError {
    fn from(err: ApiError) -> Self {
        RouteError::Envelope(err)
    }
}

impl From<Error> for RouteError {
    fn from(err: Error) -> Self {
        RouteError::Envelope(err.into())
    }
}

impl From<PipelineError> for RouteError {
    fn from(err: PipelineError) -> Self {
        RouteError::Envelope(err.into())
    }
}

impl From<DetailError> for RouteError {
    fn from(err: DetailError) -> Self {
        RouteError::Detail(err)
    }
}

impl IntoResponse for RouteError {
    fn into_response(self) -> Response {
        match self {
            RouteError::Envelope(err) => err.into_response(),
            RouteError::Detail(err) => err.into_response(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_match_python_for_the_codes_we_raise() {
        assert_eq!(status_for("NOT_FOUND"), StatusCode::NOT_FOUND);
        // Degradation routes must report 501 regardless of which ApiError
        // constructor the handler used (code_zh vs new(NOT_IMPLEMENTED, ..)).
        assert_eq!(
            status_for("HOST_NOT_IMPLEMENTED"),
            StatusCode::NOT_IMPLEMENTED
        );
        assert_eq!(status_for("AGENT_NOT_FOUND"), StatusCode::NOT_FOUND);
        assert_eq!(status_for("AGENT_NAME_TAKEN"), StatusCode::CONFLICT);
        assert_eq!(
            status_for("SINGLE_USER_UNSUPPORTED"),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            status_for("BACKUP_SCHEMA_INCOMPATIBLE"),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            status_for("INTERNAL_ERROR"),
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[test]
    fn messages_are_localized_from_the_bundle() {
        let zh = ApiError::code("zh", "NOT_FOUND", "fallback");
        assert_ne!(zh.message, "fallback");
        let en = ApiError::code("en", "NOT_FOUND", "fallback");
        assert_ne!(en.message, zh.message);
    }
}
