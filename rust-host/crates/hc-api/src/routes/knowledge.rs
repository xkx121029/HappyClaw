//! `api/routers/knowledge_bases.py` — metadata CRUD for knowledge bases.
//!
//! Implemented: list / create / get / patch / delete, `default-open`, and the
//! capability payload. Not implemented here (documented in the README):
//! documents (upload, folders, text documents, preview, chunks, download),
//! avatars, `feature` / `embedding-options` / `ocr-options` / ONNX downloads.
//! Those need the Python embedding runtime and the model downloader.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

use hc_knowledge::{gate, repo};

#[derive(Debug, Default, Deserialize)]
pub struct CreateBody {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default_open: bool,
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub group_ids: Option<Vec<String>>,
    #[serde(default)]
    pub icon_name: String,
    #[serde(default)]
    pub icon_url: String,
    #[serde(default)]
    pub max_documents: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct PatchBody {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub default_open: Option<bool>,
    #[serde(default)]
    pub shared: Option<bool>,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub group_ids: Option<Vec<String>>,
    #[serde(default)]
    pub icon_name: Option<String>,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub max_documents: Option<i64>,
}

/// `visibility` overrides `shared` the way the Python router spells it out.
fn resolve_shared(visibility: Option<&str>, shared: bool) -> bool {
    match visibility {
        Some("owner") => false,
        Some("all") | Some("groups") => true,
        _ => shared,
    }
}

fn home(state: &AppState) -> &std::path::Path {
    state.config.layout.root()
}

pub async fn list_bases(State(state): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let payloads = state.db.with(|conn| {
        // The local owner is the instance admin, so this is Python's
        // `is_admin=True` branch: every base.
        let bases = repo::list_all(conn)?;
        bases
            .iter()
            .map(|base| repo::base_payload(conn, base))
            .collect()
    })?;
    Ok(Json(payloads))
}

pub async fn create_base(
    State(state): State<AppState>,
    Json(body): Json<CreateBody>,
) -> Result<Response, ApiError> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
            "name: String should have at least 1 character",
        ));
    }
    if name.chars().count() > 200 {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "VALIDATION_ERROR",
            "name: String should have at most 200 characters",
        ));
    }
    let owner_id = state.owner.id;
    let payload = state.db.with(|conn| {
        let settings = repo::read_settings(conn)?;
        gate::assert_usable(&settings, home(&state)).map_err(|err| {
            hc_core::Error::new(
                match err {
                    gate::GateError::Disabled => "KNOWLEDGE_FEATURE_DISABLED",
                    gate::GateError::Prerequisites => "KNOWLEDGE_PREREQUISITES_FAILED",
                },
                err.message(),
            )
        })?;
        let embedding_model = settings
            .get(gate::EMBEDDING_MODEL_KEY)
            .map(String::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let base = repo::create_base(
            conn,
            &repo::NewBase {
                owner_user_id: owner_id,
                name: &name,
                description: body.description.trim(),
                default_open: body.default_open,
                shared: resolve_shared(body.visibility.as_deref(), body.shared),
                icon_name: body.icon_name.trim(),
                icon_url: body.icon_url.trim(),
                embedding_model: &embedding_model,
                max_documents: Some(body.max_documents.unwrap_or(repo::MAX_DOCS_PER_KB)),
            },
        )?;
        repo::base_payload(conn, &base)
    })?;
    Ok((StatusCode::CREATED, Json(payload)).into_response())
}

pub async fn default_open_bases(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let ids = state.db.with(|conn| {
        let bases = repo::list_all(conn)?;
        Ok(bases
            .into_iter()
            .filter(|base| base.default_open && base.owner_user_id == owner_id)
            .map(|base| Value::String(base.id))
            .collect::<Vec<_>>())
    })?;
    Ok(Json(json!({ "knowledge_base_ids": ids })))
}

pub async fn get_base(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let payload = state.db.with(|conn| {
        repo::require_readable(conn, &kb_id, owner_id)
            .and_then(|base| repo::base_payload(conn, &base))
    })?;
    Ok(Json(payload))
}

pub async fn update_base(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
    Json(body): Json<PatchBody>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let payload = state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, owner_id)?;
        let shared = match (body.visibility.as_deref(), body.shared) {
            (Some(visibility), _) => Some(resolve_shared(Some(visibility), false)),
            (None, value) => value,
        };
        repo::update_base(
            conn,
            &kb_id,
            &repo::UpdateBase {
                name: body.name.as_ref().map(|text| text.trim().to_string()),
                description: body
                    .description
                    .as_ref()
                    .map(|text| text.trim().to_string()),
                default_open: body.default_open,
                shared,
                icon_name: body.icon_name.as_ref().map(|text| text.trim().to_string()),
                icon_url: body.icon_url.as_ref().map(|text| text.trim().to_string()),
                max_documents: body.max_documents,
            },
        )?;
        let base = repo::require_owner(conn, &kb_id, owner_id)?;
        repo::base_payload(conn, &base)
    })?;
    Ok(Json(payload))
}

pub async fn delete_base(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = state.owner.id;
    state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, owner_id)?;
        repo::delete_base(conn, &kb_id)?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn capability(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let payload = state.db.with(|conn| {
        let settings = repo::read_settings(conn)?;
        let mut payload = gate::capability(&settings, home(&state)).to_json(&settings);
        if let Some(object) = payload.as_object_mut() {
            object.insert("ocr".into(), gate::ocr_capability(&settings));
            object.insert(
                "limits".into(),
                json!({
                    "max_bases_per_owner": repo::MAX_BASES_PER_OWNER,
                    "max_docs_per_kb": repo::MAX_DOCS_PER_KB,
                    "max_document_bytes": state.config.max_upload_bytes(),
                }),
            );
        }
        Ok(payload)
    });
    Ok(Json(payload?))
}

pub fn routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new()
        .route("/api/knowledge-bases", get(list_bases).post(create_base))
        .route("/api/knowledge-bases/capability", get(capability))
        .route("/api/knowledge-bases/default-open", get(default_open_bases))
        .route(
            "/api/knowledge-bases/{kb_id}",
            get(get_base).patch(update_base).delete(delete_base),
        )
}
