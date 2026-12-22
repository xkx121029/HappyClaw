//! Single-user profile endpoints (`api/routers/auth.py`).
//!
//! There is no login: every request is the local owner. These paths stay mounted
//! because dashboard builds still probe `/auth/me`, but nothing validates a
//! token. `POST /auth/login` therefore returns a placeholder bearer token.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// `auth.py::Local` role marker is produced by `hc_auth::LocalOwner::role()`.
pub async fn captcha() -> Json<Value> {
    Json(json!({ "provider": "none" }))
}

pub async fn login(State(state): State<AppState>) -> Json<Value> {
    // Resolve per request like `auth.py`'s `current_user` dependency so profile
    // edits are visible immediately.
    let owner = hc_auth::resolve_owner(&state.db).unwrap_or_else(|_| (*state.owner).clone());
    let user = hc_auth::me_payload(&state.db, &owner)
        .unwrap_or_else(|_| json!({ "id": owner.id, "username": owner.username }));
    Json(json!({
        "access_token": "local-owner",
        "token_type": "Bearer",
        "expires_in": 0,
        "user": user,
    }))
}

pub async fn logout() -> StatusCode {
    StatusCode::NO_CONTENT
}

pub async fn me(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let owner = hc_auth::resolve_owner(&state.db)?;
    Ok(Json(hc_auth::me_payload(&state.db, &owner)?))
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateMeBody {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
    #[serde(default)]
    pub avatar_icon: Option<String>,
}

pub async fn update_me(
    State(state): State<AppState>,
    Json(body): Json<UpdateMeBody>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let cleaned_icon = match &body.avatar_icon {
        Some(icon) => Some(clean_avatar_icon(icon)?),
        None => None,
    };
    state.db.with(|conn| {
        if let Some(name) = &body.display_name {
            hc_db::users::set_display_name(conn, owner_id, Some(name))?;
        }
        if let Some(locale) = &body.locale {
            hc_db::users::set_locale(conn, owner_id, Some(locale))?;
        }
        if let Some(cleaned) = &cleaned_icon {
            hc_db::users::set_avatar_icon(conn, owner_id, cleaned.as_deref())?;
            // A preset icon replaces an uploaded portrait (`update_me` deletes it).
            hc_db::avatars::delete(conn, hc_db::avatars::KIND_USER, &owner_id.to_string())?;
        }
        Ok(())
    })?;
    // Re-resolve so the response reflects the update (`auth.py` mutates the model).
    let owner = hc_auth::resolve_owner(&state.db)?;
    Ok(Json(hc_auth::me_payload(&state.db, &owner)?))
}

fn clean_avatar_icon(raw: &str) -> Result<Option<String>, ApiError> {
    let value = raw.trim().to_lowercase();
    if value.is_empty() {
        return Ok(None);
    }
    let valid = value.len() <= 32
        && value
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-');
    if !valid {
        return Err(ApiError::code_zh(
            "AVATAR_INVALID",
            "avatar icon is invalid",
        ));
    }
    Ok(Some(value))
}

/// `POST /auth/me/avatar` — body is the raw image (the Python route uses a
/// multipart field named `file`; both call the same store).
pub async fn upload_my_avatar(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let payload = multipart_file(&headers, &body)?;
    let media_type = hc_db::avatars::sniff_media_type(payload).ok_or_else(|| {
        ApiError::code_zh("AVATAR_INVALID", "avatar bytes are not a supported image")
    })?;
    let owner_id = state.owner.id;
    state.db.with(|conn| {
        hc_db::avatars::put(
            conn,
            hc_db::avatars::KIND_USER,
            &owner_id.to_string(),
            payload,
            media_type,
        )
    })?;
    let url = state.db.with(|conn| {
        hc_db::avatars::url(
            conn,
            hc_db::avatars::KIND_USER,
            &owner_id.to_string(),
            &format!("/api/users/{owner_id}/avatar"),
        )
    })?;
    Ok(Json(json!({ "avatar_url": url })))
}

pub async fn delete_my_avatar(State(state): State<AppState>) -> StatusCode {
    let owner_id = state.owner.id;
    let _ = state.db.with(|conn| {
        hc_db::avatars::delete(conn, hc_db::avatars::KIND_USER, &owner_id.to_string())
    });
    StatusCode::NO_CONTENT
}

/// `GET /api/users/{user_id}/avatar` — bytes from `profile_avatars`.
pub async fn user_avatar(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
) -> Result<Response, ApiError> {
    let stored = state
        .db
        .with(|conn| hc_db::avatars::get(conn, hc_db::avatars::KIND_USER, &user_id))?;
    let stored = stored.ok_or_else(|| ApiError::code_zh("NOT_FOUND", "avatar not uploaded"))?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, stored.media_type),
            (header::CACHE_CONTROL, "private, max-age=60".to_string()),
        ],
        stored.content,
    )
        .into_response())
}

/// Accept either a raw image body or a minimal multipart payload.
///
/// axum's built-in multipart extractor buffers whole parts; the browser sends one
/// `file` part for a handful of kilobytes, so splitting it by hand keeps the
/// dependency list unchanged and handles both shapes.
pub(crate) fn multipart_file<'a>(
    headers: &HeaderMap,
    body: &'a Bytes,
) -> Result<&'a [u8], ApiError> {
    let is_multipart = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("multipart/form-data"));
    if !is_multipart {
        return Ok(body);
    }
    let boundary = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split("boundary=").nth(1))
        .ok_or_else(|| ApiError::code_zh("AVATAR_INVALID", "multipart body without boundary"))?;
    let boundary = boundary.trim_matches('"');
    let needle = format!("--{boundary}");
    let text = body.as_ref();
    let mut cursor = 0usize;
    while let Some(start) = find(&text[cursor..], needle.as_bytes()) {
        let part_start = cursor + start + needle.len();
        let rest = &text[part_start..];
        let header_end = find(rest, b"\r\n\r\n").or_else(|| find(rest, b"\n\n"));
        let Some(header_end) = header_end else { break };
        let header_len = if rest[header_end..].starts_with(b"\r\n\r\n") {
            4
        } else {
            2
        };
        let data_start = part_start + header_end + header_len;
        let boundary_at = find(&text[data_start..], needle.as_bytes())
            .ok_or_else(|| ApiError::code_zh("AVATAR_INVALID", "unterminated multipart part"))?;
        let data_end = data_start + boundary_at;
        let payload = &text[data_start..data_end];
        let payload = strip_trailing_newline(payload);
        if !payload.is_empty() {
            return Ok(payload);
        }
        cursor = data_end;
    }
    Err(ApiError::code_zh(
        "AVATAR_INVALID",
        "no file part in multipart body",
    ))
}

fn strip_trailing_newline(payload: &[u8]) -> &[u8] {
    if let Some(stripped) = payload.strip_suffix(b"\r\n") {
        stripped
    } else if let Some(stripped) = payload.strip_suffix(b"\n") {
        stripped
    } else {
        payload
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_extraction_returns_the_file_payload() {
        let boundary = "X-BOUNDARY";
        let body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.png\"\r\n\
             Content-Type: image/png\r\n\r\nPNGDATA\r\n--{boundary}--\r\n"
        );
        let headers = HeaderMap::from_iter([(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}")
                .parse()
                .expect("header"),
        )]);
        let binding = Bytes::from(body);
        let payload = multipart_file(&headers, &binding).expect("payload");
        assert_eq!(payload, b"PNGDATA");
    }

    #[test]
    fn raw_body_passes_through() {
        let headers = HeaderMap::new();
        let binding = Bytes::from_static(b"RAW");
        let payload = multipart_file(&headers, &binding).expect("payload");
        assert_eq!(payload, b"RAW");
    }

    #[test]
    fn avatar_icon_validation_matches_the_python_pattern() {
        assert_eq!(
            clean_avatar_icon(" Cat ").expect("ok").as_deref(),
            Some("cat")
        );
        assert_eq!(clean_avatar_icon("   ").expect("empty").is_none(), true);
        assert!(clean_avatar_icon("bad icon").is_err());
        // `_` is not in the Python pattern `[a-z0-9-]`.
        assert!(clean_avatar_icon("UPPER_OK").is_err());
    }
}
