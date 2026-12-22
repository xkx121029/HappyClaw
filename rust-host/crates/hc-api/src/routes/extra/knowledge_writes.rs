//! 知识库与模型写面：documents CRUD/重建索引、folders、onnx/ollama 下载与配置、embedding、settings 写入、mbti 提交、voice、search
//!
//! 每条路由对应 `api/routers/*.py` 的同名端点。取舍只有一条原则：能在本宿主
//! 真实完成的事情就真的做掉（SQLite 行 + 磁盘文件 + `settings` KV），需要
//! Python 运行时/网络/GPU 的事情一律回 `HOST_NOT_IMPLEMENTED`，绝不 404、也
//! 绝不回一个假成功：
//!
//! * 文档与文件夹是真实的 `knowledge_documents` 行，原文写在
//!   `<home>/knowledge/<kb>/docs/<doc><ext>`（与 `knowledge/files.py` 同布局）。
//! * `chunks` 直接读 Python 侧写下的 `<home>/knowledge/<kb>/index.sqlite`
//!   （本宿主不建索引，所以没有索引文件时如实回空切片）。
//! * `preview` 只能直接给出 md/txt 原文；PDF/DOC/图片需要 Python 的解析器与
//!   OCR，回 501。
//! * `reindex` 只把行标回 `pending`：本宿主没有索引 worker，行状态就是真实状态。
//! * ONNX/Ollama 的下载、探测、删除模型（守护进程）与 Laya 进程管理、搜索
//!   provider 探测、设置项里的 Fernet 加密（captcha/key 密文）都需要本宿主没有
//!   的能力，全部 501 并说明原因。

use std::collections::{BTreeMap, HashMap};
use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::{ApiError, DetailError, RouteError};
use crate::state::AppState;

use hc_knowledge::{gate, repo};

use super::knowledge_models;
use super::parity;

/// `profile_avatars.owner_kind` for knowledge-base portraits.
const KB_AVATAR_KIND: &str = "knowledge_base";

pub fn router() -> Router<AppState> {
    Router::new()
        // ── knowledge bases ─────────────────────────────────────────────────
        .route("/api/knowledge-bases/feature", put(put_feature))
        .route("/api/knowledge-bases/onnx-activate", post(kb_onnx_activate))
        .route("/api/knowledge-bases/onnx-download", post(kb_onnx_download))
        .route("/api/knowledge-bases/onnx-test", post(kb_onnx_test))
        .route(
            "/api/knowledge-bases/{kb_id}/avatar",
            delete(delete_kb_avatar),
        )
        .route("/api/knowledge-bases/{kb_id}/folders", post(create_folder))
        .route("/api/knowledge-bases/{kb_id}/reindex", post(reindex_base))
        .route(
            "/api/knowledge-bases/{kb_id}/documents/text",
            post(create_text_document),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}",
            delete(delete_document),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/chunks",
            get(list_document_chunks),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/preview",
            get(preview_document),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/content",
            put(update_text_document),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/reindex",
            post(reindex_document),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/rename",
            post(rename_document),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/move",
            post(move_document),
        )
        // ── ONNX / Ollama ───────────────────────────────────────────────────
        // `{*model_name}` 是 Python 的 `{model_name:path}`：目录 id 里带 `/`。
        .route(
            "/api/onnx-models/models/{*model_name}",
            get(onnx_model_meta),
        )
        .route(
            "/api/onnx-models/local/{*model_name}",
            delete(delete_local_model),
        )
        .route("/api/onnx-models/config", put(put_onnx_config))
        .route("/api/onnx-models/download", post(onnx_download))
        .route("/api/onnx-models/test", post(onnx_test))
        .route("/api/ollama-models/download", post(ollama_download))
        .route(
            "/api/ollama-models/download/{*task_id}",
            delete(ollama_cancel_download),
        )
        .route("/api/ollama-models/service", put(put_ollama_service))
        .route("/api/ollama-models/{*name}", delete(ollama_delete_model))
        // ── MBTI ────────────────────────────────────────────────────────────
        .route("/api/mbti/types/{code}", get(mbti_type))
        .route("/api/mbti/apply", post(mbti_apply))
        .route("/api/mbti/test/submit", post(mbti_test_submit))
        // ── 搜索 / 设置 / 语音 ──────────────────────────────────────────────
        .route("/api/search/{provider_id}/test", post(search_test))
        .route("/api/settings/captcha", put(put_captcha))
        .route("/api/settings/webauthn", put(put_webauthn))
        .route("/api/settings/decision", put(put_decision))
        .route(
            "/api/settings/decision/laya/start",
            post(laya_start_not_implemented),
        )
        .route(
            "/api/settings/decision/laya/stop",
            post(laya_stop_not_implemented),
        )
        .route("/api/settings/decision/test", post(decision_test))
        .route("/api/settings/search-source", put(put_search_source))
        .route("/api/voice/active", put(put_voice_active))
}

// ── 通用小工具 ──────────────────────────────────────────────────────────────

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn home(state: &AppState) -> &FsPath {
    state.config.layout.root()
}

fn not_implemented(message: &str) -> ApiError {
    ApiError::new(StatusCode::NOT_IMPLEMENTED, "HOST_NOT_IMPLEMENTED", message)
}

fn doc_not_found() -> hc_core::Error {
    hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge document not found")
}

/// `knowledge/relpath.py::normalize_kb_path`；`None` 表示路径里出现了 `..`。
fn normalize_kb_path(raw: &str) -> Option<String> {
    let text = raw.replace('\\', "/");
    let text = text.trim();
    if text.is_empty() || text == "." {
        return Some(String::new());
    }
    let text = text.strip_prefix('/').unwrap_or(text);
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        parts.push(part);
    }
    Some(parts.join("/"))
}

fn path_basename(path: &str) -> String {
    path.rsplit('/').next().unwrap_or("").to_string()
}

fn path_parent(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    }
}

fn ancestor_dirs(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 2 {
        return out;
    }
    let mut acc: Vec<&str> = Vec::new();
    for part in &parts[..parts.len() - 1] {
        acc.push(part);
        out.push(acc.join("/"));
    }
    out
}

/// 文档原件的后缀（`knowledge/files.py::document_path`）。
fn file_suffix(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!(".{}", ext.to_ascii_lowercase()),
        _ => String::new(),
    }
}

fn knowledge_base_dir(state: &AppState, kb_id: &str) -> PathBuf {
    home(state).join("knowledge").join(kb_id)
}

fn document_file(state: &AppState, kb_id: &str, doc_id: &str, filename: &str) -> PathBuf {
    knowledge_base_dir(state, kb_id)
        .join("docs")
        .join(format!("{doc_id}{}", file_suffix(filename)))
}

fn write_document_file(path: &FsPath, content: &[u8]) -> Result<(), ApiError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "IO_ERROR",
                format!("cannot create {}: {err}", parent.display()),
            )
        })?;
    }
    std::fs::write(path, content).map_err(|err| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "IO_ERROR",
            format!("cannot write {}: {err}", path.display()),
        )
    })
}

fn read_text_file(path: &FsPath) -> Result<Option<String>, ApiError> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| {
            ApiError::code_zh(
                "KNOWLEDGE_UNSUPPORTED_TYPE",
                "knowledge document is not valid UTF-8 text",
            )
        }),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "IO_ERROR",
            format!("cannot read {}: {err}", path.display()),
        )),
    }
}

/// 门禁失败（`knowledge/gate.py`）：禁用态在 Python 是 403，其余是 409。
/// 这里在 `hc_core::Error` 里带上同样的 code，出口再按 Python 的状态码映射。
fn require_usable(state: &AppState, conn: &rusqlite::Connection) -> hc_core::Result<()> {
    let settings = repo::read_settings(conn)?;
    gate::assert_usable(&settings, home(state)).map_err(|err| match err {
        gate::GateError::Disabled => hc_core::Error::new(
            "KNOWLEDGE_FEATURE_DISABLED",
            "knowledge feature is disabled",
        ),
        gate::GateError::Prerequisites => hc_core::Error::new(
            "KNOWLEDGE_PREREQUISITES_FAILED",
            "knowledge embedding prerequisites are not satisfied",
        ),
    })
}

fn knowledge_write_error(err: hc_core::Error) -> ApiError {
    if err.code() == "KNOWLEDGE_FEATURE_DISABLED" {
        return ApiError::new(
            StatusCode::FORBIDDEN,
            "KNOWLEDGE_FEATURE_DISABLED",
            "knowledge feature is disabled",
        );
    }
    ApiError::from(err)
}

fn max_upload_bytes(state: &AppState) -> u64 {
    state.config.max_upload_bytes()
}

// ── 文档行 ──────────────────────────────────────────────────────────────────

const DOC_COLUMNS: &str = "id, document_id, kb_id, path, filename, is_dir, content_type, \
                           byte_size, content_hash, status, error_message, chunk_count, \
                           created_at, updated_at";

const DIR_CONTENT_TYPE: &str = "application/x-directory";
const TEXT_CONTENT_TYPES: [&str; 2] = ["text/plain", "text/markdown"];
const MAX_PREVIEW_CHARS: usize = 200_000;

#[derive(Debug, Clone)]
struct DocRow {
    pk: i64,
    id: String,
    kb_id: String,
    path: String,
    filename: String,
    is_dir: bool,
    content_type: String,
    byte_size: i64,
    content_hash: String,
    status: String,
    error_message: String,
    chunk_count: i64,
    created_at: i64,
    updated_at: i64,
}

fn doc_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DocRow> {
    Ok(DocRow {
        pk: row.get(0)?,
        id: row.get(1)?,
        kb_id: row.get(2)?,
        path: row.get(3)?,
        filename: row.get(4)?,
        is_dir: row.get::<_, i64>(5)? != 0,
        content_type: row.get(6)?,
        byte_size: row.get(7)?,
        content_hash: row.get(8)?,
        status: row.get(9)?,
        error_message: row.get(10)?,
        chunk_count: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

/// `knowledge_bases.py::_row_payload`：行的全部字段 + `document_id` + `has_original`。
fn doc_payload(doc: &DocRow, has_original: bool) -> Value {
    json!({
        "id": doc.id,
        "pk": doc.pk,
        "kb_id": doc.kb_id,
        "path": doc.path,
        "filename": doc.filename,
        "is_dir": doc.is_dir,
        "content_type": doc.content_type,
        "byte_size": doc.byte_size,
        "content_hash": doc.content_hash,
        "status": doc.status,
        "error_message": doc.error_message,
        "chunk_count": doc.chunk_count,
        "created_at": doc.created_at,
        "updated_at": doc.updated_at,
        "document_id": doc.id,
        "has_original": has_original,
    })
}

fn get_document(conn: &rusqlite::Connection, doc_id: &str) -> hc_core::Result<Option<DocRow>> {
    conn.query_row(
        &format!("SELECT {DOC_COLUMNS} FROM knowledge_documents WHERE document_id = ?1"),
        [doc_id],
        doc_row,
    )
    .optional()
    .map_err(db_err)
}

fn get_document_by_path(
    conn: &rusqlite::Connection,
    kb_id: &str,
    path: &str,
) -> hc_core::Result<Option<DocRow>> {
    conn.query_row(
        &format!("SELECT {DOC_COLUMNS} FROM knowledge_documents WHERE kb_id = ?1 AND path = ?2"),
        rusqlite::params![kb_id, path],
        doc_row,
    )
    .optional()
    .map_err(db_err)
}

fn list_documents(conn: &rusqlite::Connection, kb_id: &str) -> hc_core::Result<Vec<DocRow>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {DOC_COLUMNS} FROM knowledge_documents WHERE kb_id = ?1 \
             ORDER BY is_dir DESC, path"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([kb_id], doc_row)
        .map_err(db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// `KnowledgeRepo.ensure_folder`：补齐所有祖先目录，非目录冲突即报错。
fn ensure_folder(
    conn: &rusqlite::Connection,
    kb_id: &str,
    raw_path: &str,
) -> hc_core::Result<DocRow> {
    let rel = normalize_kb_path(raw_path).ok_or_else(|| {
        hc_core::Error::new("KNOWLEDGE_NAME_INVALID", "invalid knowledge folder path")
    })?;
    if rel.is_empty() {
        return Err(hc_core::Error::new(
            "KNOWLEDGE_NAME_INVALID",
            "invalid knowledge folder path",
        ));
    }
    let ts = hc_core::now_secs();
    let mut targets = ancestor_dirs(&rel);
    targets.push(rel.clone());
    for folder in targets {
        if let Some(existing) = get_document_by_path(conn, kb_id, &folder)? {
            if !existing.is_dir {
                return Err(hc_core::Error::new(
                    "KNOWLEDGE_NAME_TAKEN",
                    format!("path exists and is not a folder: {folder}"),
                ));
            }
            continue;
        }
        conn.execute(
            "INSERT INTO knowledge_documents(document_id, kb_id, path, filename, is_dir,
                    content_type, byte_size, content_hash, status, error_message, chunk_count,
                    created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, 0, '', 'ready', '', 0, ?6, ?6)",
            rusqlite::params![
                hc_core::ids::new_ulid(),
                kb_id,
                folder,
                path_basename(&folder),
                DIR_CONTENT_TYPE,
                ts
            ],
        )
        .map_err(db_err)?;
    }
    get_document_by_path(conn, kb_id, &rel)?
        .ok_or_else(|| hc_core::Error::db(format!("knowledge folder insert failed: {rel}")))
}

/// `KnowledgeRepo.create_document`：行 + `doc_count` 自增（`0` 表示不限）。
fn create_document(
    conn: &rusqlite::Connection,
    kb_id: &str,
    rel_path: &str,
    content_type: &str,
    byte_size: i64,
    max_documents: i64,
) -> hc_core::Result<DocRow> {
    let rel = normalize_kb_path(rel_path).ok_or_else(|| {
        hc_core::Error::new("KNOWLEDGE_NAME_INVALID", "invalid knowledge document path")
    })?;
    if rel.is_empty() {
        return Err(hc_core::Error::new(
            "KNOWLEDGE_NAME_INVALID",
            "invalid knowledge document path",
        ));
    }
    for folder in ancestor_dirs(&rel) {
        ensure_folder(conn, kb_id, &folder)?;
    }
    let doc_id = hc_core::ids::new_ulid();
    let ts = hc_core::now_secs();
    if max_documents > 0 {
        let bumped = conn
            .execute(
                "UPDATE knowledge_bases SET doc_count = doc_count + 1, updated_at = ?1
                 WHERE knowledge_base_id = ?2 AND doc_count < ?3",
                rusqlite::params![ts, kb_id, max_documents],
            )
            .map_err(db_err)?;
        if bumped != 1 {
            return Err(hc_core::Error::new(
                "KNOWLEDGE_DOC_LIMIT",
                format!("knowledge bases support at most {max_documents} documents"),
            ));
        }
    } else {
        conn.execute(
            "UPDATE knowledge_bases SET doc_count = doc_count + 1, updated_at = ?1
             WHERE knowledge_base_id = ?2",
            rusqlite::params![ts, kb_id],
        )
        .map_err(db_err)?;
    }
    conn.execute(
        "INSERT INTO knowledge_documents(document_id, kb_id, path, filename, is_dir,
                content_type, byte_size, content_hash, status, error_message, chunk_count,
                created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, '', 'pending', '', 0, ?7, ?7)",
        rusqlite::params![
            doc_id,
            kb_id,
            rel,
            path_basename(&rel),
            content_type,
            byte_size,
            ts
        ],
    )
    .map_err(db_err)?;
    get_document(conn, &doc_id)?
        .ok_or_else(|| hc_core::Error::db(format!("knowledge document insert failed: {doc_id}")))
}

/// 改名/移动共用的搬迁：目录会带着子树一起改前缀。
fn relocate_document(
    conn: &rusqlite::Connection,
    doc: &DocRow,
    new_path: &str,
) -> hc_core::Result<DocRow> {
    let ts = hc_core::now_secs();
    if doc.is_dir {
        let prefix = format!("{}/", doc.path);
        conn.execute(
            "UPDATE knowledge_documents SET path = ?1 || substr(path, ?2), updated_at = ?3
             WHERE kb_id = ?4 AND substr(path, 1, ?5) = ?6",
            rusqlite::params![
                new_path,
                doc.path.chars().count() as i64 + 1,
                ts,
                doc.kb_id,
                prefix.chars().count() as i64,
                prefix
            ],
        )
        .map_err(db_err)?;
    }
    conn.execute(
        "UPDATE knowledge_documents SET filename = ?1, path = ?2, updated_at = ?3
         WHERE document_id = ?4",
        rusqlite::params![path_basename(new_path), new_path, ts, doc.id],
    )
    .map_err(db_err)?;
    get_document(conn, &doc.id)?
        .ok_or_else(|| hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge document not found"))
}

/// `KnowledgeRepo.delete_document`：目录连带子树，返回被删掉的行。
fn delete_document_rows(conn: &rusqlite::Connection, doc: &DocRow) -> hc_core::Result<Vec<DocRow>> {
    let removed = if doc.is_dir {
        let prefix = format!("{}/", doc.path);
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {DOC_COLUMNS} FROM knowledge_documents
                  WHERE kb_id = ?1 AND (path = ?2 OR substr(path, 1, ?3) = ?4)"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(
                rusqlite::params![doc.kb_id, doc.path, prefix.chars().count() as i64, prefix],
                doc_row,
            )
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows
    } else {
        vec![doc.clone()]
    };
    let ids: Vec<String> = removed.iter().map(|row| row.id.clone()).collect();
    let placeholders = vec!["?"; ids.len()].join(", ");
    let mut values: Vec<&dyn rusqlite::ToSql> = Vec::new();
    for id in &ids {
        values.push(id);
    }
    conn.execute(
        &format!("DELETE FROM knowledge_documents WHERE document_id IN ({placeholders})"),
        values.as_slice(),
    )
    .map_err(db_err)?;
    let file_count = removed.iter().filter(|row| !row.is_dir).count() as i64;
    if file_count > 0 {
        conn.execute(
            "UPDATE knowledge_bases SET doc_count = CASE
               WHEN doc_count > ?1 THEN doc_count - ?1 ELSE 0 END, updated_at = ?2
             WHERE knowledge_base_id = ?3",
            rusqlite::params![file_count, hc_core::now_secs(), doc.kb_id],
        )
        .map_err(db_err)?;
    }
    Ok(removed)
}

fn mark_pending(conn: &rusqlite::Connection, doc_id: &str) -> hc_core::Result<()> {
    conn.execute(
        "UPDATE knowledge_documents SET status = 'pending', error_message = '',
                chunk_count = 0, updated_at = ?1
         WHERE document_id = ?2",
        rusqlite::params![hc_core::now_secs(), doc_id],
    )
    .map_err(db_err)?;
    Ok(())
}

/// 文档原件的真实存在性（目录永远没有原件）。
fn has_original(state: &AppState, doc: &DocRow) -> bool {
    !doc.is_dir && document_file(state, &doc.kb_id, &doc.id, &doc.filename).is_file()
}

// ── 知识库：feature / onnx ──────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
pub struct FeatureBody {
    pub enabled: bool,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub ocr_enabled: Option<bool>,
    #[serde(default)]
    pub ocr_backend: Option<String>,
    #[serde(default)]
    pub ocr_model: Option<String>,
    #[serde(default)]
    pub ocr_provider_id: Option<String>,
}

fn backend_of(raw: Option<&str>, label: &str) -> Result<&'static str, ApiError> {
    match raw
        .map(str::trim)
        .unwrap_or("onnx")
        .to_ascii_lowercase()
        .as_str()
    {
        "onnx" => Ok("onnx"),
        "remote" => Ok("remote"),
        _ => Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            format!("knowledge {label} backend must be onnx or remote"),
        )),
    }
}

/// `PUT /api/knowledge-bases/feature`（`knowledge_bases.py::put_feature`）。
///
/// 只把开关写进 `settings` KV：本宿主没有 fastembed，也没有 OCR 组件，所以
/// 远程 embedding / 本地 ONNX / 本地 OCR 的"可用"检查一律不通过（409），
/// 这与 `GET /api/knowledge-bases/capability` 报的 `prerequisites_ok` 一致。
pub async fn put_feature(
    State(state): State<AppState>,
    Json(body): Json<FeatureBody>,
) -> Result<Json<Value>, ApiError> {
    let mut writes: Vec<(&'static str, String)> = Vec::new();
    if body.enabled {
        let backend = backend_of(body.backend.as_deref(), "embedding")?;
        let model = body.model.as_deref().unwrap_or("").trim().to_string();
        if model.is_empty() {
            return Err(ApiError::code_zh(
                "SLASH_BAD_ARGS",
                "enabling knowledge bases requires an embedding model",
            ));
        }
        if backend == "remote" {
            return Err(ApiError::code_zh(
                "KNOWLEDGE_PREREQUISITES_FAILED",
                "knowledge remote embedding provider is not ready",
            ));
        }
        if onnx_catalog_entry(&model).is_none() {
            return Err(ApiError::code_zh(
                "SLASH_BAD_ARGS",
                format!("unknown ONNX model: {model}"),
            ));
        }
        if !gate::model_downloaded(home(&state), &model) {
            return Err(ApiError::code_zh(
                "KNOWLEDGE_PREREQUISITES_FAILED",
                "ONNX embedding model is not configured or not downloaded",
            ));
        }
        writes.push((gate::EMBEDDING_BACKEND_KEY, backend.to_string()));
        writes.push((gate::EMBEDDING_MODEL_KEY, model));
        writes.push((gate::EMBEDDING_PROVIDER_ID_KEY, String::new()));
        writes.push((gate::FEATURE_ENABLED_KEY, "true".to_string()));
    } else {
        writes.push((gate::FEATURE_ENABLED_KEY, "false".to_string()));
        if let Some(model) = body.model.as_deref() {
            writes.push((gate::EMBEDDING_MODEL_KEY, model.trim().to_string()));
        }
        if let Some(backend) = body.backend.as_deref() {
            writes.push((gate::EMBEDDING_BACKEND_KEY, backend.trim().to_string()));
        }
        if let Some(provider_id) = body.provider_id.as_deref() {
            writes.push((
                gate::EMBEDDING_PROVIDER_ID_KEY,
                provider_id.trim().to_string(),
            ));
        }
    }

    if let Some(enabled) = body.ocr_enabled {
        let backend = backend_of(body.ocr_backend.as_deref(), "OCR")?;
        if enabled && backend == "onnx" {
            // `pymupdf` + `rapidocr` 只有 Python 侧装了才有。
            return Err(ApiError::code_zh(
                "KNOWLEDGE_PREREQUISITES_FAILED",
                "knowledge local OCR prerequisites are not satisfied",
            ));
        }
        if enabled && backend == "remote" {
            return Err(ApiError::code_zh(
                "KNOWLEDGE_PREREQUISITES_FAILED",
                "knowledge remote OCR provider is not ready",
            ));
        }
        let model = body.ocr_model.as_deref().unwrap_or("").trim().to_string();
        let provider_id = body
            .ocr_provider_id
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_string();
        writes.push((
            gate::OCR_ENABLED_KEY,
            if enabled { "true" } else { "false" }.to_string(),
        ));
        writes.push((gate::OCR_BACKEND_KEY, backend.to_string()));
        writes.push((
            gate::OCR_MODEL_KEY,
            if backend == "remote" {
                model
            } else {
                "rapidocr".to_string()
            },
        ));
        writes.push((
            gate::OCR_PROVIDER_ID_KEY,
            if backend == "remote" {
                provider_id
            } else {
                String::new()
            },
        ));
    }

    state.db.with(|conn| {
        for (key, value) in &writes {
            hc_db::settings::put(conn, key, value)?;
        }
        Ok(())
    })?;
    crate::routes::knowledge::capability(State(state)).await
}

fn knowledge_onnx_not_implemented(action: &str) -> ApiError {
    not_implemented(&format!(
        "{action}需要本地 ONNX/fastembed 运行时与模型下载器，本宿主未实现；请使用 Python 宿主"
    ))
}

/// `POST /api/knowledge-bases/onnx-download`。
pub async fn kb_onnx_download() -> Result<Json<Value>, ApiError> {
    Err(knowledge_onnx_not_implemented("下载 ONNX embedding 模型"))
}

/// `POST /api/knowledge-bases/onnx-activate`：先装依赖、再启用本地服务。
pub async fn kb_onnx_activate() -> Result<Json<Value>, ApiError> {
    Err(knowledge_onnx_not_implemented(
        "启用本地 ONNX embedding 服务",
    ))
}

/// `POST /api/knowledge-bases/onnx-test`：真实跑一次本地 embedding。
pub async fn kb_onnx_test() -> Result<Json<Value>, ApiError> {
    Err(knowledge_onnx_not_implemented(
        "探测本地 ONNX embedding 模型",
    ))
}

// ── 知识库头像 ──────────────────────────────────────────────────────────────

/// `DELETE /api/knowledge-bases/{kb_id}/avatar`：删掉 SQLite 里的头像行，
/// 并把 `icon_url` 清空（Python 走 `delete_profile_avatar` + `update_base`）。
pub async fn delete_kb_avatar(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let owner_id = state.owner.id;
    state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, owner_id)?;
        hc_db::avatars::delete(conn, KB_AVATAR_KIND, &kb_id)?;
        repo::update_base(
            conn,
            &kb_id,
            &repo::UpdateBase {
                icon_url: Some(String::new()),
                ..repo::UpdateBase::default()
            },
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

// ── 文件夹与文本文档 ────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
pub struct FolderBody {
    #[serde(default)]
    pub path: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct TextDocBody {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ContentBody {
    #[serde(default)]
    pub content: String,
}

/// `POST /api/knowledge-bases/{kb_id}/folders`。
pub async fn create_folder(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
    Json(body): Json<FolderBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let owner_id = state.owner.id;
    let payload = state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, owner_id)?;
        let folder = ensure_folder(conn, &kb_id, &body.path)?;
        Ok(doc_payload(&folder, false))
    })?;
    Ok((StatusCode::CREATED, Json(payload)))
}

/// `POST /api/knowledge-bases/{kb_id}/documents/text`。
pub async fn create_text_document(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
    Json(body): Json<TextDocBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let owner_id = state.owner.id;
    let format = body.format.trim().to_ascii_lowercase();
    let format = format.trim_start_matches('.').to_string();
    let (ext, content_type) = match format.as_str() {
        "md" => (".md", "text/markdown"),
        "txt" => (".txt", "text/plain"),
        _ => {
            return Err(ApiError::code_zh(
                "KNOWLEDGE_UNSUPPORTED_TYPE",
                format!(
                    "unsupported knowledge document content type: {}",
                    body.format
                ),
            ))
        }
    };
    let cleaned = body.name.trim();
    if cleaned.is_empty() {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_NAME_INVALID",
            "invalid knowledge document filename",
        ));
    }
    // 只取基名，并按 format 修正后缀（`service.py::create_text_document`）。
    let stem = cleaned.rsplit(['/', '\\']).next().unwrap_or(cleaned);
    let lower = stem.to_ascii_lowercase();
    let stem = if lower.ends_with(".md") || lower.ends_with(".txt") {
        match stem.rsplit_once('.') {
            Some((base, _)) => format!("{base}{ext}"),
            None => format!("{stem}{ext}"),
        }
    } else {
        format!("{stem}{ext}")
    };
    let content = body.content.clone().unwrap_or_default();
    let bytes = content.as_bytes();
    if bytes.len() as u64 > max_upload_bytes(&state) {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_DOC_TOO_LARGE",
            format!(
                "knowledge document size exceeds maximum of {} bytes",
                max_upload_bytes(&state)
            ),
        ));
    }
    let relative = match body.path.as_deref() {
        Some(parent) if !parent.trim().is_empty() => {
            let parent = normalize_kb_path(parent).ok_or_else(|| {
                ApiError::code_zh("KNOWLEDGE_NAME_INVALID", "invalid knowledge document path")
            })?;
            if parent.is_empty() {
                stem.clone()
            } else {
                format!("{parent}/{stem}")
            }
        }
        _ => stem.clone(),
    };

    let owner = owner_id;
    let doc = state
        .db
        .with(|conn| {
            repo::require_owner(conn, &kb_id, owner)?;
            require_usable(&state, conn)?;
            let base = repo::require_owner(conn, &kb_id, owner)?;
            create_document(
                conn,
                &kb_id,
                &relative,
                content_type,
                bytes.len() as i64,
                base.max_documents,
            )
        })
        .map_err(knowledge_write_error)?;
    let path = document_file(&state, &kb_id, &doc.id, &doc.filename);
    if let Err(err) = write_document_file(&path, bytes) {
        let _ = state.db.with(|conn| {
            delete_document_rows(conn, &doc)?;
            Ok(())
        });
        return Err(err);
    }
    Ok((StatusCode::CREATED, Json(doc_payload(&doc, true))))
}

/// `PUT /api/knowledge-bases/{kb_id}/documents/{doc_id}/content`。
pub async fn update_text_document(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
    Json(body): Json<ContentBody>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let doc = state
        .db
        .with(|conn| {
            repo::require_owner(conn, &kb_id, owner_id)?;
            require_usable(&state, conn)?;
            let doc = get_document(conn, &doc_id)?.ok_or_else(doc_not_found)?;
            if doc.kb_id != kb_id {
                return Err(hc_core::Error::new(
                    "KNOWLEDGE_NOT_FOUND",
                    "knowledge document not found",
                ));
            }
            if doc.is_dir {
                return Err(hc_core::Error::new(
                    "KNOWLEDGE_NOT_FOUND",
                    "knowledge document not found",
                ));
            }
            if !TEXT_CONTENT_TYPES.contains(&doc.content_type.as_str()) {
                return Err(hc_core::Error::new(
                    "KNOWLEDGE_UNSUPPORTED_TYPE",
                    "unsupported knowledge document content type: not editable text",
                ));
            }
            Ok(doc)
        })
        .map_err(knowledge_write_error)?;
    let bytes = body.content.as_bytes();
    if bytes.len() as u64 > max_upload_bytes(&state) {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_DOC_TOO_LARGE",
            format!(
                "knowledge document size exceeds maximum of {} bytes",
                max_upload_bytes(&state)
            ),
        ));
    }
    let path = document_file(&state, &kb_id, &doc.id, &doc.filename);
    write_document_file(&path, bytes)?;
    let updated = state.db.with(|conn| {
        conn.execute(
            "UPDATE knowledge_documents SET byte_size = ?1, status = 'pending',
                    error_message = '', chunk_count = 0, updated_at = ?2
             WHERE document_id = ?3",
            rusqlite::params![bytes.len() as i64, hc_core::now_secs(), doc.id],
        )
        .map_err(db_err)?;
        get_document(conn, &doc.id)?
            .ok_or_else(|| hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "not found"))
    })?;
    Ok(Json(doc_payload(&updated, true)))
}

#[derive(Debug, Default, Deserialize)]
pub struct RenameBody {
    #[serde(default)]
    pub new_name: String,
}

/// `POST /api/knowledge-bases/{kb_id}/documents/{doc_id}/rename`。
pub async fn rename_document(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
    Json(body): Json<RenameBody>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let cleaned = body.new_name.trim();
    if cleaned.is_empty() || cleaned.contains('/') || cleaned.contains('\\') {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_NAME_INVALID",
            "invalid knowledge document name",
        ));
    }
    let payload = state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, owner_id)?;
        let doc = get_document(conn, &doc_id)?.ok_or_else(|| {
            hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge document not found")
        })?;
        if doc.kb_id != kb_id {
            return Err(hc_core::Error::new(
                "KNOWLEDGE_NOT_FOUND",
                "knowledge document not found",
            ));
        }
        let parent = path_parent(&doc.path);
        let new_path = normalize_kb_path(&format!("{parent}/{cleaned}")).ok_or_else(|| {
            hc_core::Error::new("KNOWLEDGE_NAME_INVALID", "invalid knowledge document name")
        })?;
        if new_path == doc.path {
            return Ok(doc_payload(&doc, has_original(&state, &doc)));
        }
        if get_document_by_path(conn, &kb_id, &new_path)?.is_some() {
            return Err(hc_core::Error::new(
                "KNOWLEDGE_NAME_TAKEN",
                "a knowledge document with this name already exists",
            ));
        }
        let moved = relocate_document(conn, &doc, &new_path)?;
        Ok(doc_payload(&moved, has_original(&state, &moved)))
    })?;
    Ok(Json(payload))
}

#[derive(Debug, Default, Deserialize)]
pub struct MoveBody {
    #[serde(default)]
    pub target_folder: String,
}

/// `POST /api/knowledge-bases/{kb_id}/documents/{doc_id}/move`。
pub async fn move_document(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let payload = state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, owner_id)?;
        let doc = get_document(conn, &doc_id)?.ok_or_else(|| {
            hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge document not found")
        })?;
        if doc.kb_id != kb_id {
            return Err(hc_core::Error::new(
                "KNOWLEDGE_NOT_FOUND",
                "knowledge document not found",
            ));
        }
        let target = normalize_kb_path(&body.target_folder).ok_or_else(|| {
            hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge folder not found")
        })?;
        if !target.is_empty() {
            match get_document_by_path(conn, &kb_id, &target)? {
                Some(folder) if folder.is_dir => {}
                _ => {
                    return Err(hc_core::Error::new(
                        "KNOWLEDGE_NOT_FOUND",
                        "knowledge folder not found",
                    ))
                }
            }
        }
        if doc.is_dir && (target == doc.path || target.starts_with(&format!("{}/", doc.path))) {
            return Err(hc_core::Error::new(
                "KNOWLEDGE_MOVE_INVALID",
                "a folder cannot be moved into itself or one of its subfolders",
            ));
        }
        if target == path_parent(&doc.path) {
            return Ok(doc_payload(&doc, has_original(&state, &doc)));
        }
        let new_path = normalize_kb_path(&format!("{target}/{}", path_basename(&doc.path)))
            .ok_or_else(|| {
                hc_core::Error::new("KNOWLEDGE_MOVE_INVALID", "invalid knowledge document path")
            })?;
        if get_document_by_path(conn, &kb_id, &new_path)?.is_some() {
            return Err(hc_core::Error::new(
                "KNOWLEDGE_MOVE_NAME_TAKEN",
                "the target folder already has an item with this name",
            ));
        }
        let moved = relocate_document(conn, &doc, &new_path)?;
        Ok(doc_payload(&moved, has_original(&state, &moved)))
    })?;
    Ok(Json(payload))
}

/// `DELETE /api/knowledge-bases/{kb_id}/documents/{doc_id}`。
pub async fn delete_document(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let owner_id = state.owner.id;
    let removed = state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, owner_id)?;
        let doc = get_document(conn, &doc_id)?.ok_or_else(|| {
            hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge document not found")
        })?;
        if doc.kb_id != kb_id {
            return Err(hc_core::Error::new(
                "KNOWLEDGE_NOT_FOUND",
                "knowledge document not found",
            ));
        }
        delete_document_rows(conn, &doc)
    })?;
    for row in &removed {
        if row.is_dir {
            continue;
        }
        let path = document_file(&state, &kb_id, &row.id, &row.filename);
        let _ = std::fs::remove_file(path);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ── 切片 / 预览 / 重建索引 ──────────────────────────────────────────────────

fn readable_document(
    conn: &rusqlite::Connection,
    kb_id: &str,
    doc_id: &str,
    owner_id: i64,
) -> hc_core::Result<DocRow> {
    repo::require_readable(conn, kb_id, owner_id)?;
    let doc = get_document(conn, doc_id)?.ok_or_else(|| {
        hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge document not found")
    })?;
    if doc.kb_id != kb_id || doc.is_dir {
        return Err(hc_core::Error::new(
            "KNOWLEDGE_NOT_FOUND",
            "knowledge document not found",
        ));
    }
    Ok(doc)
}

/// 读 Python 侧写下的 `<home>/knowledge/<kb>/index.sqlite`。
///
/// 本宿主不建索引，所以文件不存在（或不是本宿主的库）时如实回空切片，
/// 而不是编造 chunk。
fn stored_chunks(state: &AppState, kb_id: &str, doc_id: &str) -> Vec<Value> {
    let index_path = knowledge_base_dir(state, kb_id).join("index.sqlite");
    if !index_path.is_file() {
        return Vec::new();
    }
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        &index_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return Vec::new();
    };
    let Ok(mut stmt) =
        conn.prepare("SELECT ordinal, text FROM chunks WHERE doc_id = ?1 ORDER BY ordinal")
    else {
        return Vec::new();
    };
    stmt.query_map([doc_id], |row| {
        Ok(json!({
            "ordinal": row.get::<_, i64>(0)?,
            "text": row.get::<_, String>(1)?,
        }))
    })
    .map(|rows| rows.flatten().collect::<Vec<Value>>())
    .unwrap_or_default()
}

/// `GET /api/knowledge-bases/{kb_id}/documents/{doc_id}/chunks`。
pub async fn list_document_chunks(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let doc = state
        .db
        .with(|conn| readable_document(conn, &kb_id, &doc_id, owner_id))?;
    Ok(Json(json!({
        "id": doc.id,
        "filename": doc.filename,
        "chunks": stored_chunks(&state, &kb_id, &doc.id),
    })))
}

/// `GET /api/knowledge-bases/{kb_id}/documents/{doc_id}/preview`。
///
/// md/txt 直接读原件；其他类型的文本抽取（PDF/DOC/PPTX 解析、图片 OCR）在
/// Python 侧的 `knowledge/parse.py`，本宿主没有，回 501。
pub async fn preview_document(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let doc = state
        .db
        .with(|conn| readable_document(conn, &kb_id, &doc_id, owner_id))?;
    if !TEXT_CONTENT_TYPES.contains(&doc.content_type.as_str()) {
        return Err(not_implemented(
            "预览 PDF/DOC/PPTX/图片文本需要 Python 侧的文档解析器与 OCR，本宿主未实现",
        ));
    }
    let path = document_file(&state, &kb_id, &doc.id, &doc.filename);
    let text = match read_text_file(&path)? {
        Some(text) => text,
        None => {
            return Err(ApiError::code_zh(
                "KNOWLEDGE_NOT_FOUND",
                "knowledge document original file not found",
            ))
        }
    };
    let text: String = text.chars().take(MAX_PREVIEW_CHARS).collect();
    Ok(Json(json!({
        "id": doc.id,
        "filename": doc.filename,
        "text": text,
    })))
}

/// `POST /api/knowledge-bases/{kb_id}/documents/{doc_id}/reindex`。
///
/// 只把行标回 `pending`：索引由 Python 侧的 worker 消费，本宿主不排任务，
/// 所以行状态就是真实状态（不会假装已重建）。
pub async fn reindex_document(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let payload = state
        .db
        .with(|conn| {
            repo::require_owner(conn, &kb_id, owner_id)?;
            require_usable(&state, conn)?;
            let doc = get_document(conn, &doc_id)?.ok_or_else(|| {
                hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "knowledge document not found")
            })?;
            if doc.kb_id != kb_id {
                return Err(hc_core::Error::new(
                    "KNOWLEDGE_NOT_FOUND",
                    "knowledge document not found",
                ));
            }
            if doc.is_dir {
                return Err(hc_core::Error::new(
                    "KNOWLEDGE_DATA_INVALID",
                    "folders cannot be reindexed",
                ));
            }
            mark_pending(conn, &doc.id)?;
            let refreshed = get_document(conn, &doc.id)?
                .ok_or_else(|| hc_core::Error::new("KNOWLEDGE_NOT_FOUND", "not found"))?;
            Ok(doc_payload(&refreshed, has_original(&state, &refreshed)))
        })
        .map_err(knowledge_write_error)?;
    Ok(Json(payload))
}

/// `POST /api/knowledge-bases/{kb_id}/reindex`——把该库所有文件标回 `pending`。
pub async fn reindex_base(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let owner_id = state.owner.id;
    let enqueued = state
        .db
        .with(|conn| {
            repo::require_owner(conn, &kb_id, owner_id)?;
            require_usable(&state, conn)?;
            let docs = list_documents(conn, &kb_id)?;
            let files = docs.iter().filter(|doc| !doc.is_dir).count();
            conn.execute(
                "UPDATE knowledge_documents SET status = 'pending', error_message = '',
                    chunk_count = 0, updated_at = ?1
             WHERE kb_id = ?2 AND is_dir = 0",
                rusqlite::params![hc_core::now_secs(), kb_id],
            )
            .map_err(db_err)?;
            Ok(files)
        })
        .map_err(knowledge_write_error)?;
    Ok(Json(json!({ "enqueued": enqueued })))
}

// ── ONNX 模型目录 ───────────────────────────────────────────────────────────

/// `onnx_catalog.py` 的静态回退表：`(id, size_gb, hf_source)`。
const ONNX_CATALOG: [(&str, f64, Option<&str>); 12] = [
    (
        "BAAI/bge-small-zh-v1.5",
        0.09,
        Some("Qdrant/bge-small-zh-v1.5"),
    ),
    ("jinaai/jina-embeddings-v2-base-zh", 0.32, None),
    (
        "intfloat/multilingual-e5-large",
        1.2,
        Some("qdrant/multilingual-e5-large-onnx"),
    ),
    (
        "BAAI/bge-small-en-v1.5",
        0.13,
        Some("qdrant/bge-small-en-v1.5-onnx-q"),
    ),
    (
        "BAAI/bge-base-en-v1.5",
        0.21,
        Some("qdrant/bge-base-en-v1.5-onnx-q"),
    ),
    (
        "BAAI/bge-large-en-v1.5",
        0.53,
        Some("qdrant/bge-large-en-v1.5-onnx"),
    ),
    (
        "jinaai/jina-embeddings-v2-base-en",
        0.32,
        Some("xenova/jina-embeddings-v2-base-en"),
    ),
    (
        "jinaai/jina-embeddings-v2-small-en",
        0.13,
        Some("xenova/jina-embeddings-v2-small-en"),
    ),
    (
        "sentence-transformers/all-MiniLM-L6-v2",
        0.09,
        Some("qdrant/all-MiniLM-L6-v2-onnx"),
    ),
    (
        "sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2",
        0.12,
        Some("qdrant/paraphrase-multilingual-MiniLM-L12-v2-onnx-Q"),
    ),
    ("thenlper/gte-base", 0.22, None),
    ("thenlper/gte-large", 0.67, Some("qdrant/gte-large-onnx")),
];

const ONNX_SERVICE_KEY: &str = "onnx_local_service";

fn onnx_catalog_entry(model: &str) -> Option<(&'static str, f64, Option<&'static str>)> {
    ONNX_CATALOG
        .iter()
        .find(|entry| entry.0 == model.trim())
        .copied()
}

/// `GET /api/onnx-models/models/{model_name}/meta`。目录 id 带 `/`，路由用
/// 通配符匹配，这里把 `meta` 后缀摘掉（其余后缀不是本宿主的路由）。
pub async fn onnx_model_meta(
    State(state): State<AppState>,
    Path(rest): Path<String>,
) -> Result<Json<Value>, RouteError> {
    let model = match rest.strip_suffix("/meta") {
        Some(model) => model.to_string(),
        None => {
            return Err(DetailError {
                status: StatusCode::NOT_FOUND,
                detail: format!("unknown ONNX route: {rest}"),
            }
            .into())
        }
    };
    let Some((id, size_gb, hf_source)) = onnx_catalog_entry(&model) else {
        return Err(DetailError {
            status: StatusCode::BAD_REQUEST,
            detail: format!("unknown ONNX model: {model}"),
        }
        .into());
    };
    Ok(Json(json!({
        "id": id,
        "size_gb": size_gb,
        "hf_source": hf_source,
        // 没有 fastembed 就列举不出它的元数据，Python 此时同样是 false。
        "supported": false,
        "downloaded": gate::model_downloaded(home(&state), id),
    })))
}

/// `DELETE /api/onnx-models/local/{model_name}`：删掉缓存权重目录。
fn model_cache_dirs(state: &AppState, model: &str) -> Vec<PathBuf> {
    let root = home(state).join("embedding_models");
    let alias = model.replace('/', "--");
    let suffix = model.rsplit('/').next().unwrap_or(model);
    vec![
        root.join(format!("models--{alias}")),
        root.join(suffix),
        root.join(format!("fast-{suffix}")),
    ]
}

pub async fn delete_local_model(
    State(state): State<AppState>,
    Path(model): Path<String>,
) -> Result<Json<Value>, RouteError> {
    let Some((id, _, _)) = onnx_catalog_entry(&model) else {
        return Err(DetailError {
            status: StatusCode::BAD_REQUEST,
            detail: format!("unknown ONNX model: {model}"),
        }
        .into());
    };
    let mut removed = false;
    for dir in model_cache_dirs(&state, id) {
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir).map_err(|err| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "IO_ERROR",
                    format!("cannot remove {}: {err}", dir.display()),
                )
            })?;
            removed = true;
        }
    }
    let status = knowledge_models::onnx_status(State(state)).await?;
    Ok(Json(json!({
        "ok": true,
        "removed": removed,
        "status": status.0,
    })))
}

#[derive(Debug, Default, Deserialize)]
pub struct OnnxConfigBody {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub download_if_missing: Option<bool>,
}

/// `PUT /api/onnx-models/config`：把开关与选中模型写进 `settings` KV。
///
/// `enabled=true` 且权重不在磁盘时 Python 会去下载；本宿主没有下载器，
/// 因此在写任何东西之前就回 501，避免留下一个永远 ready=false 的配置。
pub async fn put_onnx_config(
    State(state): State<AppState>,
    Json(body): Json<OnnxConfigBody>,
) -> Result<Json<Value>, RouteError> {
    let model = body.model.trim().to_string();
    let Some((id, _, _)) = onnx_catalog_entry(&model) else {
        return Err(DetailError {
            status: StatusCode::BAD_REQUEST,
            detail: format!("unknown ONNX model: {model}"),
        }
        .into());
    };
    let downloaded = gate::model_downloaded(home(&state), id);
    let download_if_missing = body.download_if_missing.unwrap_or(true);
    if body.enabled && !download_if_missing && !downloaded {
        return Err(DetailError {
            status: StatusCode::CONFLICT,
            detail: "ONNX embedding model is not downloaded yet; download it before enabling"
                .to_string(),
        }
        .into());
    }
    if body.enabled && download_if_missing && !downloaded {
        return Err(not_implemented(
            "启用需要先下载 ONNX 权重，本宿主没有模型下载器；请使用 Python 宿主",
        )
        .into());
    }
    let blob = json!({ "enabled": body.enabled, "model": id });
    state
        .db
        .with(|conn| hc_db::settings::put(conn, ONNX_SERVICE_KEY, &blob.to_string()))?;
    let mut status = knowledge_models::onnx_status(State(state)).await?.0;
    if let Some(object) = status.as_object_mut() {
        object.insert("download_started".into(), json!(false));
        object.insert("deps_just_installed".into(), json!(false));
    }
    Ok(Json(status))
}

/// `POST /api/onnx-models/download`。
pub async fn onnx_download() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "下载 ONNX 权重需要 Hugging Face 网络与 fastembed 缓存管理器，本宿主未实现",
    ))
}

/// `POST /api/onnx-models/test`：需要真的跑一次本地推理。
pub async fn onnx_test() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "探测 ONNX 模型需要本地 onnxruntime/fastembed 推理，本宿主未实现",
    ))
}

// ── Ollama ──────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
pub struct OllamaDownloadBody {
    #[serde(default)]
    pub name: String,
}

/// `POST /api/ollama-models/download`：pull 由 Ollama 守护进程执行。
pub async fn ollama_download(
    Json(_body): Json<OllamaDownloadBody>,
) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "Ollama 模型拉取需要 Ollama 守护进程与 ollama SDK，本宿主未实现",
    ))
}

/// `DELETE /api/ollama-models/download/{task_id}`：本宿主从不创建下载任务。
pub async fn ollama_cancel_download() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "本宿主不驱动 Ollama 下载，没有可取消的下载任务",
    ))
}

/// `DELETE /api/ollama-models/{name}`：删除由 Ollama 守护进程执行。
pub async fn ollama_delete_model() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "删除 Ollama 模型需要 Ollama 守护进程，本宿主未实现",
    ))
}

#[derive(Debug, Default, Deserialize)]
pub struct OllamaServiceBody {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub models_dir: Option<String>,
}

/// `PUT /api/ollama-models/service`：只存开关与模型目录。
///
/// 本宿主不托管 Ollama 守护进程（不拉起、不停止、不探测），所以返回的
/// `running` 恒为 false——这是真实状态，不是"启动成功"。
pub async fn put_ollama_service(
    State(state): State<AppState>,
    Json(body): Json<OllamaServiceBody>,
) -> Result<Json<Value>, ApiError> {
    let mut writes: Vec<(&'static str, String)> = Vec::new();
    if let Some(raw) = body.models_dir.as_deref() {
        let text = raw.trim();
        if text.is_empty() {
            writes.push(("ollama_models_dir", String::new()));
        } else {
            let expanded = expand_home(text);
            if !expanded.is_absolute() {
                return Err(ApiError::code_zh(
                    "SLASH_BAD_ARGS",
                    "Ollama models directory must be an absolute path",
                ));
            }
            writes.push(("ollama_models_dir", expanded.to_string_lossy().to_string()));
        }
    }
    if let Some(enabled) = body.enabled {
        writes.push((
            "ollama_service_enabled",
            if enabled { "true" } else { "false" }.to_string(),
        ));
    }
    state.db.with(|conn| {
        for (key, value) in &writes {
            hc_db::settings::put(conn, key, value)?;
        }
        Ok(())
    })?;
    knowledge_models::ollama_service(State(state)).await
}

fn expand_home(raw: &str) -> PathBuf {
    if raw == "~" {
        return PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| "~".into()));
    }
    match raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        Some(rest) => PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(rest),
        None => PathBuf::from(raw),
    }
}

// ── MBTI ────────────────────────────────────────────────────────────────────

/// 16 型产品数据来自 `parity` 里捆绑的同一份 Python 响应，不另抄一遍。
async fn mbti_types() -> Value {
    parity::mbti_types().await.0
}

async fn mbti_questions() -> Value {
    parity::mbti_test_questions().await.0
}

async fn mbti_profile(code: &str) -> Option<Value> {
    let payload = mbti_types().await;
    let wanted = code.trim().to_ascii_uppercase();
    payload
        .as_array()?
        .iter()
        .find(|item| {
            item.get("code")
                .and_then(Value::as_str)
                .map(|value| value.eq_ignore_ascii_case(&wanted))
                .unwrap_or(false)
        })
        .cloned()
}

/// `GET /api/mbti/types/{code}`。
pub async fn mbti_type(Path(code): Path<String>) -> Result<Json<Value>, RouteError> {
    match mbti_profile(&code).await {
        Some(profile) => Ok(Json(profile)),
        None => Err(DetailError {
            status: StatusCode::NOT_FOUND,
            detail: format!("Unknown MBTI type: {code}"),
        }
        .into()),
    }
}

fn agent_header(headers: &HeaderMap) -> Option<String> {
    headers
        .get("X-HappyClaw-Agent-Id")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// 把 MBTI 写回 `agents.persona_mbti` 与 `config_json.persona`
/// （`agent_registry.apply_persona_mbti` 的两个落点；本宿主不重写 `SOUL.md`）。
fn persist_persona(conn: &rusqlite::Connection, agent_id: &str, code: &str) -> hc_core::Result<()> {
    let row = hc_db::agents::get(conn, agent_id)?.ok_or_else(|| {
        hc_core::Error::new("AGENT_NOT_FOUND", format!("agent {agent_id} not found"))
    })?;
    let mut config: Map<String, Value> = row
        .config_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    config.insert("persona".into(), json!(code));
    conn.execute(
        "UPDATE agents SET persona_mbti = ?1, config_json = ?2, updated_at = ?3
         WHERE agent_id = ?4",
        rusqlite::params![
            code,
            Value::Object(config).to_string(),
            hc_core::now_secs(),
            agent_id
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
pub struct ApplyBody {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub language: Option<String>,
}

/// `POST /api/mbti/apply`。
pub async fn mbti_apply(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ApplyBody>,
) -> Result<Json<Value>, RouteError> {
    let code = body.code.trim().to_ascii_uppercase();
    let Some(profile) = mbti_profile(&code).await else {
        return Err(DetailError {
            status: StatusCode::NOT_FOUND,
            detail: format!("Unknown MBTI type: {code}"),
        }
        .into());
    };
    let Some(agent_id) = agent_header(&headers) else {
        return Err(DetailError::unprocessable("X-HappyClaw-Agent-Id header required").into());
    };
    state
        .db
        .with(|conn| persist_persona(conn, &agent_id, &code))?;
    let name_en = profile
        .get("name_en")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok(Json(json!({
        "success": true,
        "code": code,
        "message": format!("Applied {code} ({name_en}) to agent persona"),
    })))
}

#[derive(Debug, Default, Deserialize)]
pub struct TestSubmitBody {
    #[serde(default)]
    pub answers: HashMap<String, String>,
    #[serde(default)]
    pub auto_apply: bool,
    #[serde(default)]
    pub language: Option<String>,
}

struct DimensionVotes {
    a: i64,
    b: i64,
    a_pole: String,
    b_pole: String,
}

/// `mbti.py::_score_answers`：每题 A/B 记一票，整轴缺答时取第一极、50%。
fn score_answers(
    questions: &Value,
    answers: &HashMap<String, String>,
) -> Option<(String, [(String, i64); 4])> {
    let items = questions.as_array()?;
    let mut counts: BTreeMap<String, DimensionVotes> = BTreeMap::new();
    let mut answered = 0i64;
    for (qid, choice) in answers {
        let Some(question) = items.iter().find(|item| {
            item.get("id")
                .and_then(Value::as_i64)
                .map(|id| id.to_string() == *qid)
                .unwrap_or(false)
        }) else {
            continue;
        };
        let text = |key: &str| {
            question
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let entry = counts
            .entry(text("dimension"))
            .or_insert_with(|| DimensionVotes {
                a: 0,
                b: 0,
                a_pole: text("a_pole"),
                b_pole: text("b_pole"),
            });
        match choice.trim().to_ascii_uppercase().as_str() {
            "A" => {
                entry.a += 1;
                answered += 1;
            }
            "B" => {
                entry.b += 1;
                answered += 1;
            }
            _ => {}
        }
    }
    if answered < 20 {
        return None;
    }
    let axes = ["EI", "SN", "TF", "JP"];
    let mut code = String::new();
    let mut dimensions: [(String, i64); 4] = [
        (String::new(), 50),
        (String::new(), 50),
        (String::new(), 50),
        (String::new(), 50),
    ];
    for (index, axis) in axes.iter().enumerate() {
        let entry = counts.get(*axis);
        let (dominant, pct) = match entry {
            Some(votes) if votes.a + votes.b > 0 => {
                let total = votes.a + votes.b;
                let (pole, count) = if votes.a >= votes.b {
                    (&votes.a_pole, votes.a)
                } else {
                    (&votes.b_pole, votes.b)
                };
                let pct =
                    ((50.0 + count as f64 / total as f64 * 35.0).round() as i64).clamp(50, 85);
                (pole.clone(), pct)
            }
            _ => (
                match *axis {
                    "EI" => "E",
                    "SN" => "S",
                    "TF" => "T",
                    _ => "J",
                }
                .to_string(),
                50,
            ),
        };
        code.push_str(&dominant);
        dimensions[index] = (dominant, pct);
    }
    Some((code, dimensions))
}

/// `POST /api/mbti/test/submit`。评分是纯本地逻辑（题库与 16 型数据都是
/// 内置产品数据），不需要模型。
pub async fn mbti_test_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<TestSubmitBody>,
) -> Result<Json<Value>, RouteError> {
    let questions = mbti_questions().await;
    let total = questions.as_array().map(Vec::len).unwrap_or(0);
    // 重新计一遍已回答题数，用于 Python 同一条报错文案。
    let known: Vec<String> = questions
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_i64))
                .map(|id| id.to_string())
                .collect()
        })
        .unwrap_or_default();
    let answered = body
        .answers
        .iter()
        .filter(|(qid, choice)| {
            known.contains(qid) && matches!(choice.trim().to_ascii_uppercase().as_str(), "A" | "B")
        })
        .count();
    let Some((code, dimensions)) = score_answers(&questions, &body.answers) else {
        return Err(DetailError::bad_request(format!(
            "Too few answers ({answered}/{total}). At least 20 required."
        ))
        .into());
    };
    let Some(profile) = mbti_profile(&code).await else {
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            format!("Profile not found for {code}"),
        )
        .into());
    };
    let mut applied = false;
    if body.auto_apply {
        let Some(agent_id) = agent_header(&headers) else {
            return Err(DetailError::bad_request(
                "X-HappyClaw-Agent-Id header required when auto_apply is true",
            )
            .into());
        };
        state
            .db
            .with(|conn| persist_persona(conn, &agent_id, &code))?;
        applied = true;
    }
    Ok(Json(json!({
        "code": code,
        "profile": profile,
        "dimensions": {
            "ei": [dimensions[0].0, dimensions[0].1],
            "sn": [dimensions[1].0, dimensions[1].1],
            "tf": [dimensions[2].0, dimensions[2].1],
            "jp": [dimensions[3].0, dimensions[3].1],
        },
        "applied": applied,
    })))
}

// ── 搜索 ────────────────────────────────────────────────────────────────────

/// `POST /api/search/{provider_id}/test`：真的打一次 web 搜索 API。
pub async fn search_test(Path(_provider_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "搜索 provider 连通性测试需要真实发起一次外部搜索请求，本宿主未实现",
    ))
}

// ── 设置写入 ────────────────────────────────────────────────────────────────

const CAPTCHA_SETTINGS_KEY: &str = "captcha.settings";
const CAPTCHA_SLUGS: [&str; 7] = [
    "slider",
    "tencent",
    "turnstile",
    "hcaptcha",
    "recaptcha",
    "recaptcha-v3",
    "geetest-v4",
];

#[derive(Debug, Default, Deserialize)]
pub struct CaptchaPairBody {
    #[serde(default)]
    pub site_key: Option<String>,
    #[serde(default)]
    pub secret: Option<String>,
    #[serde(default)]
    pub cam_secret_id: Option<String>,
    #[serde(default)]
    pub cam_secret: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct CaptchaPutBody {
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub providers: Option<HashMap<String, Option<CaptchaPairBody>>>,
}

fn captcha_slug(raw: &str) -> Result<String, ApiError> {
    let slug = raw.trim().to_ascii_lowercase();
    if slug.is_empty() {
        return Ok("slider".to_string());
    }
    if CAPTCHA_SLUGS.contains(&slug.as_str()) {
        return Ok(slug);
    }
    Err(ApiError::code_zh(
        "SLASH_BAD_ARGS",
        format!("unknown captcha provider: {raw}"),
    ))
}

/// `PUT /api/settings/captcha`：合并 `captcha.settings` 的站点密钥与 active。
///
/// 密钥字段（`secret` / `cam_secret`）必须以 Fernet 密文落库，本宿主没有加密
/// 能力，所以一旦请求里带了非空密钥就整体回 501（不写一半）。
pub async fn put_captcha(
    State(state): State<AppState>,
    Json(body): Json<CaptchaPutBody>,
) -> Result<Json<Value>, ApiError> {
    let active = match body.active.as_deref() {
        Some(raw) => Some(captcha_slug(raw)?),
        None => None,
    };
    if let Some(providers) = body.providers.as_ref() {
        for pair in providers.values().flatten() {
            let has_secret = pair
                .secret
                .as_deref()
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false);
            let has_cam = pair
                .cam_secret
                .as_deref()
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false);
            if has_secret || has_cam {
                return Err(not_implemented(
                    "captcha 密钥需要 Fernet 加密后落库，本宿主没有该加密能力；请使用 Python 宿主保存密钥",
                ));
            }
        }
    }

    let blob = state
        .db
        .with(|conn| hc_db::settings::get(conn, CAPTCHA_SETTINGS_KEY))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({ "active": "slider", "providers": {} }));
    let mut providers: Map<String, Value> = blob
        .get("providers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(incoming) = body.providers.as_ref() {
        for (raw_slug, pair) in incoming {
            let slug = captcha_slug(raw_slug)?;
            match pair {
                None => {
                    providers.remove(&slug);
                }
                Some(pair) => {
                    let mut row = providers
                        .get(&slug)
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    if let Some(site_key) = pair.site_key.as_deref() {
                        row.insert("site_key".into(), json!(site_key.trim()));
                    }
                    if let Some(cam_id) = pair.cam_secret_id.as_deref() {
                        row.insert("cam_secret_id".into(), json!(cam_id.trim()));
                    }
                    providers.insert(slug, Value::Object(row));
                }
            }
        }
    }
    let active = active.unwrap_or_else(|| {
        blob.get("active")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("slider")
            .to_string()
    });
    // `slider` 之外的 provider 都需要一对完整的站点密钥 + 密钥。
    if active != "slider" {
        let complete = providers
            .get(&active)
            .and_then(Value::as_object)
            .map(|row| {
                let site_key = row
                    .get("site_key")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let secret = row.get("secret_enc").and_then(Value::as_str).unwrap_or("");
                !site_key.is_empty() && !secret.is_empty()
            })
            .unwrap_or(false);
        if !complete {
            return Err(ApiError::code_zh(
                "SLASH_BAD_ARGS",
                "strong captcha provider needs a complete site key and secret",
            ));
        }
    }
    let blob = json!({ "active": active, "providers": providers });
    state
        .db
        .with(|conn| hc_db::settings::put(conn, CAPTCHA_SETTINGS_KEY, &blob.to_string()))?;
    knowledge_models::settings_captcha(State(state)).await
}

const WEBAUTHN_SETTINGS_KEY: &str = "webauthn.settings";

#[derive(Debug, Default, Deserialize)]
pub struct WebauthnPutBody {
    #[serde(default)]
    pub rp_id: Option<Value>,
    #[serde(default)]
    pub origins: Option<Value>,
    #[serde(default)]
    pub passwordless_login: Option<Value>,
}

/// Chromium 拒绝 IP 字面量作为 RP ID（`mfa/settings.py::_is_ip_literal`）。
fn is_ip_literal(text: &str) -> bool {
    if text.contains(':') {
        return true;
    }
    !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
}

/// `PUT /api/settings/webauthn`：合并 `webauthn.settings`。
pub async fn put_webauthn(
    State(state): State<AppState>,
    Json(body): Json<WebauthnPutBody>,
) -> Result<Json<Value>, ApiError> {
    let mut blob = state
        .db
        .with(|conn| hc_db::settings::get(conn, WEBAUTHN_SETTINGS_KEY))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let object = blob.as_object_mut().expect("object checked above");
    if let Some(raw) = body.rp_id.as_ref() {
        let rp_id = raw.as_str().unwrap_or("").trim().to_string();
        if !rp_id.is_empty() && is_ip_literal(&rp_id) {
            return Err(ApiError::code_zh(
                "WEBAUTHN_INVALID_DOMAIN",
                "WebAuthn cannot use an IP address; open the app via http://localhost",
            ));
        }
        object.insert("rp_id".into(), json!(rp_id));
    }
    if let Some(raw) = body.origins.as_ref() {
        let origins: Vec<String> = match raw {
            Value::Array(items) => items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect(),
            Value::String(text) => text
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        };
        object.insert("origins".into(), json!(origins));
    }
    if let Some(raw) = body.passwordless_login.as_ref() {
        object.insert(
            "passwordless_login".into(),
            json!(raw == &Value::Bool(true)),
        );
    }
    state
        .db
        .with(|conn| hc_db::settings::put(conn, WEBAUTHN_SETTINGS_KEY, &blob.to_string()))?;
    knowledge_models::settings_webauthn(State(state)).await
}

const DECISION_SETTINGS_KEY: &str = "decision_model";
const DECISION_SECRET_KEY: &str = "decision_api_key";
const DECISION_PROVIDERS: [&str; 4] = ["jev", "microsoft", "laya", "custom"];

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DecisionServiceBody {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DecisionPutBody {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_decision_provider")]
    pub provider: String,
    #[serde(default)]
    pub endpoint: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub services: Option<Vec<DecisionServiceBody>>,
    #[serde(default = "default_true")]
    pub skills: bool,
    #[serde(default = "default_true")]
    pub tools: bool,
    #[serde(default = "default_true")]
    pub team: bool,
    #[serde(default = "default_threshold")]
    pub threshold: f64,
    #[serde(default = "default_tool_min_count")]
    pub tool_min_count: i64,
    #[serde(default)]
    pub api_key: Option<String>,
}

fn default_decision_provider() -> String {
    "laya".to_string()
}

fn default_true() -> bool {
    true
}

fn default_threshold() -> f64 {
    0.6
}

fn default_tool_min_count() -> i64 {
    8
}

fn decision_provider(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim().to_ascii_lowercase();
    if DECISION_PROVIDERS.contains(&name.as_str()) {
        return Ok(name);
    }
    Err(ApiError::code_zh(
        "SLASH_BAD_ARGS",
        "unknown decision provider",
    ))
}

fn validate_decision_service(
    provider: &str,
    endpoint: &str,
    model: &str,
    required: bool,
) -> Result<(), ApiError> {
    let looks_like_url = endpoint.starts_with("http://") || endpoint.starts_with("https://");
    if !endpoint.is_empty() && !looks_like_url {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "endpoint must start with http:// or https://",
        ));
    }
    if !required {
        return Ok(());
    }
    if !looks_like_url {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "endpoint is required when the decision model is enabled",
        ));
    }
    if matches!(provider, "jev" | "microsoft") && model.trim().is_empty() {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "model is required for this decision provider",
        ));
    }
    Ok(())
}

/// `PUT /api/settings/decision`（`settings/decision.py::DecisionSettingsStore.save`）。
///
/// 除 `api_key` 之外都是 `decision_model` 这份 JSON：密钥要 Fernet 加密后写进
/// `secrets` 表，本宿主没有该能力，所以带非空密钥时整体 501；传空串表示"清除"，
/// 这里直接删掉对应的密文行（真实生效，且不需要加密）。
pub async fn put_decision(
    State(state): State<AppState>,
    Json(body): Json<DecisionPutBody>,
) -> Result<Json<Value>, ApiError> {
    let provider = decision_provider(&body.provider)?;
    if body.enabled && !(body.skills || body.tools || body.team) {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "enable at least one of skills, tools, or team",
        ));
    }
    if !(body.threshold > 0.0 && body.threshold < 1.0) {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "threshold must be between 0 and 1",
        ));
    }
    if body.tool_min_count < 1 {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "tool_min_count must be at least 1",
        ));
    }

    let stored = state
        .db
        .with(|conn| hc_db::settings::get(conn, DECISION_SETTINGS_KEY))?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let mut current: BTreeMap<String, (String, String)> = DECISION_PROVIDERS
        .iter()
        .map(|name| ((*name).to_string(), (String::new(), String::new())))
        .collect();
    if let Some(services) = stored.get("services").and_then(Value::as_object) {
        for (name, item) in services {
            if !DECISION_PROVIDERS.contains(&name.as_str()) {
                continue;
            }
            let Some(item) = item.as_object() else {
                continue;
            };
            current.insert(
                name.clone(),
                (
                    item.get("endpoint")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                    item.get("model")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string(),
                ),
            );
        }
    } else {
        let endpoint = stored
            .get("endpoint")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let model = stored
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if !endpoint.is_empty() || !model.is_empty() {
            current.insert(provider.clone(), (endpoint, model));
        }
    }

    let updates: Vec<DecisionServiceBody> = match body.services.clone() {
        Some(items) => items,
        None => vec![DecisionServiceBody {
            provider: provider.clone(),
            endpoint: body.endpoint.clone(),
            model: body.model.clone(),
            api_key: body.api_key.clone(),
        }],
    };
    // 先把所有校验做完，再落库（与 Python 的"校验全部通过才写"一致）。
    let mut plan: Vec<(String, String, String, Option<String>)> = Vec::new();
    for item in &updates {
        let name = decision_provider(&item.provider)?;
        let endpoint = item.endpoint.trim().to_string();
        let model = item.model.trim().to_string();
        validate_decision_service(&name, &endpoint, &model, body.enabled && name == provider)?;
        plan.push((name, endpoint, model, item.api_key.clone()));
    }
    for (_, _, _, api_key) in &plan {
        if api_key
            .as_deref()
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
        {
            return Err(not_implemented(
                "决策模型 API key 需要 Fernet 加密后写入 secrets 表，本宿主没有该加密能力；请使用 Python 宿主保存密钥",
            ));
        }
    }

    let mut cleared: Vec<String> = Vec::new();
    for (name, endpoint, model, api_key) in plan {
        let previous = current.get(&name).cloned().unwrap_or_default();
        let endpoint_changed = !previous.0.is_empty() && previous.0 != endpoint;
        current.insert(name.clone(), (endpoint, model));
        if api_key.is_some() || endpoint_changed {
            cleared.push(format!("{DECISION_SECRET_KEY}:{name}"));
        }
    }
    let (endpoint, model) = current.get(&provider).cloned().unwrap_or_default();
    let services: Map<String, Value> = current
        .iter()
        .map(|(name, (endpoint, model))| {
            (
                name.clone(),
                json!({ "endpoint": endpoint, "model": model }),
            )
        })
        .collect();
    let payload = json!({
        "enabled": body.enabled,
        "provider": provider,
        "endpoint": endpoint,
        "model": model,
        "services": services,
        "skills": body.skills,
        "tools": body.tools,
        "team": body.team,
        "threshold": body.threshold,
        "tool_min_count": body.tool_min_count,
    });
    let blob = payload.to_string();
    state.db.with(|conn| {
        for key in &cleared {
            conn.execute("DELETE FROM secrets WHERE k = ?1", [key])
                .map_err(db_err)?;
        }
        hc_db::settings::put(conn, DECISION_SETTINGS_KEY, &blob)
    })?;
    knowledge_models::settings_decision(State(state)).await
}

/// `POST /api/settings/decision/test`：真的向决策端点发一次打分请求。
pub async fn decision_test() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "决策端点连通性测试需要真实发起 HTTP 打分请求，本宿主未实现",
    ))
}

/// `POST /api/settings/decision/laya/start`：托管 Python 进程。
pub async fn laya_start_not_implemented() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "拉起 laya-serve 需要本宿主托管 Python 虚拟环境与子进程，本宿主未实现",
    ))
}

/// `POST /api/settings/decision/laya/stop`。
pub async fn laya_stop_not_implemented() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "停止 Laya 服务需要本宿主托管的子进程句柄，本宿主未实现",
    ))
}

const SEARCH_SOURCE_KEY: &str = "search.source";

/// `infra/search/source.py::parse_source` 的别名归一。
fn parse_search_source(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "happysearch" | "happy" | "happy_search" => Some("happysearch"),
        "searchfree" | "native" | "native_search" => Some("searchfree"),
        "both" | "combined" | "mix" => Some("both"),
        _ => None,
    }
}

/// `PUT /api/settings/search-source`。
pub async fn put_search_source(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, ApiError> {
    let raw = body.get("source").and_then(Value::as_str).unwrap_or("");
    let Some(source) = parse_search_source(raw) else {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            format!("unsupported search source: {raw}"),
        ));
    };
    state
        .db
        .with(|conn| hc_db::settings::put(conn, SEARCH_SOURCE_KEY, source))?;
    knowledge_models::settings_search_source(State(state)).await
}

// ── 语音 ────────────────────────────────────────────────────────────────────

const VOICE_PRESET_NAMES: [&str; 6] = [
    "browser", "edge", "tencent", "openai", "mimo-stt", "mimo-tts",
];

#[derive(Debug, Default, Deserialize)]
pub struct ActiveVoiceBody {
    #[serde(default)]
    pub stt: Option<String>,
    #[serde(default)]
    pub tts: Option<String>,
}

fn validate_voice_provider(
    conn: &rusqlite::Connection,
    name: &str,
    capability: &str,
) -> hc_core::Result<()> {
    if VOICE_PRESET_NAMES.contains(&name) {
        if name == "edge" && capability == "stt" {
            return Err(hc_core::Error::new(
                "VOICE_CAPABILITY_MISMATCH",
                "Edge TTS does not support STT",
            ));
        }
        return Ok(());
    }
    let row: Option<(String, Option<String>, i64)> = conn
        .query_row(
            "SELECT capability, note, COALESCE(enabled, 1) FROM voice_providers WHERE name = ?1",
            [name],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(db_err)?;
    let Some((cap, _note, enabled)) = row else {
        return Err(hc_core::Error::new(
            "NOT_FOUND",
            format!("voice provider {name:?} not found"),
        ));
    };
    if enabled == 0 {
        return Err(hc_core::Error::new(
            "VOICE_PROVIDER_DISABLED",
            format!("voice provider {name:?} is disabled"),
        ));
    }
    if cap != "both" && cap != capability {
        return Err(hc_core::Error::new(
            "VOICE_CAPABILITY_MISMATCH",
            format!(
                "provider {name:?} does not support {}",
                capability.to_ascii_uppercase()
            ),
        ));
    }
    Ok(())
}

fn setting_of(conn: &rusqlite::Connection, key: &str) -> String {
    hc_db::settings::get(conn, key)
        .ok()
        .flatten()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "browser".to_string())
}

/// `VoiceManager.realtime_stt_config` 的可判定子集：只有腾讯云 provider 配了
/// `realtime_stt` 与 `app_id` 才认为流式可用（凭据本宿主不解析）。
fn stt_realtime(conn: &rusqlite::Connection, stt: &str) -> bool {
    if VOICE_PRESET_NAMES.contains(&stt) {
        return false;
    }
    let row: Option<(String, Option<String>, i64)> = conn
        .query_row(
            "SELECT kind, extra_json, COALESCE(enabled, 1) FROM voice_providers WHERE name = ?1",
            [stt],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .ok()
        .flatten();
    let Some((kind, extra, enabled)) = row else {
        return false;
    };
    if kind != "tencent" || enabled == 0 {
        return false;
    }
    let extra: Map<String, Value> = extra
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    let realtime = matches!(
        extra.get("realtime_stt"),
        Some(Value::Bool(true)) | Some(Value::String(_))
    ) && extra
        .get("realtime_stt")
        .map(|value| match value {
            Value::Bool(flag) => *flag,
            Value::String(text) => matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            ),
            _ => false,
        })
        .unwrap_or(false);
    let app_id = extra
        .get("app_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some();
    realtime && app_id
}

/// `PUT /api/voice/active`：把选中的 STT/TTS provider 名写进 `settings` KV。
pub async fn put_voice_active(
    State(state): State<AppState>,
    Json(body): Json<ActiveVoiceBody>,
) -> Result<Json<Value>, ApiError> {
    let mut writes: Vec<(&'static str, String)> = Vec::new();
    if let Some(stt) = body.stt.as_deref() {
        writes.push(("active_stt_provider", stt.trim().to_string()));
    }
    if let Some(tts) = body.tts.as_deref() {
        writes.push(("active_tts_provider", tts.trim().to_string()));
    }
    let payload = state.db.with(|conn| {
        for (key, value) in &writes {
            let capability = if *key == "active_stt_provider" {
                "stt"
            } else {
                "tts"
            };
            validate_voice_provider(conn, value, capability)?;
        }
        for (key, value) in &writes {
            hc_db::settings::put(conn, key, value)?;
        }
        let stt = setting_of(conn, "active_stt_provider");
        let tts = setting_of(conn, "active_tts_provider");
        let realtime = stt_realtime(conn, &stt);
        Ok(json!({
            "stt": stt,
            "tts": tts,
            "stt_realtime": realtime,
        }))
    })?;
    Ok(Json(payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use hc_core::{Config, PathLayout};

    /// 门禁用模型：与既有用例断言的 `bge-small-zh` 错开，避免共享临时 home 时互相干扰。
    const TEST_MODEL: &str = "thenlper/gte-base";
    /// "未下载"断言要用独占的目录 id：用例是并行跑的，谁先写权重谁就赢。
    const FEATURE_MODEL: &str = "intfloat/multilingual-e5-large";
    const CONFIG_MODEL: &str = "thenlper/gte-large";

    /// 独立的 home：这些用例会真的往磁盘写权重目录与文档原件，不能污染
    /// `AppState::for_tests()` 那个共享 home（别的用例在那里断言"未下载"）。
    fn state() -> AppState {
        let config = Config::default()
            .with_bind(Some("127.0.0.1".to_string()), Some(0))
            .with_home(PathLayout::new(
                std::env::temp_dir().join("hc-api-knowledge-writes-tests"),
            ));
        AppState::in_memory(config).expect("in-memory app state")
    }

    fn seed_usable(state: &AppState) {
        state
            .db
            .with(|conn| {
                hc_db::settings::put(conn, gate::FEATURE_ENABLED_KEY, "true")?;
                hc_db::settings::put(conn, gate::EMBEDDING_BACKEND_KEY, "onnx")?;
                hc_db::settings::put(conn, gate::EMBEDDING_MODEL_KEY, TEST_MODEL)
            })
            .expect("seed knowledge gate");
        seed_weights(state, TEST_MODEL);
    }

    fn seed_weights(state: &AppState, model: &str) {
        let dir = home(state)
            .join("embedding_models")
            .join(format!("models--{}", model.replace('/', "--")))
            .join("onnx");
        std::fs::create_dir_all(&dir).expect("model dir");
        std::fs::write(dir.join("model.onnx"), b"stub").expect("model weights");
    }

    /// 临时 home 在两次 `cargo test` 之间是保留的，"未下载"的断言必须先清干净。
    fn clear_weights(state: &AppState, model: &str) {
        for dir in model_cache_dirs(state, model) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    fn open_base(state: &AppState) -> String {
        state
            .db
            .with(|conn| {
                repo::create_base(
                    conn,
                    &repo::NewBase {
                        owner_user_id: state.owner.id,
                        name: "测试库",
                        description: "",
                        default_open: false,
                        shared: false,
                        icon_name: "",
                        icon_url: "",
                        embedding_model: TEST_MODEL,
                        max_documents: None,
                    },
                )
            })
            .expect("base")
            .id
    }

    fn docs(kb: &str, doc: &str) -> Path<(String, String)> {
        Path((kb.to_string(), doc.to_string()))
    }

    fn status_of(err: RouteError) -> StatusCode {
        match err {
            RouteError::Envelope(err) => err.status,
            RouteError::Detail(err) => err.status,
        }
    }

    fn create_agent(state: &AppState, agent_id: &str) {
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &hc_db::agents::NewAgent {
                        agent_id,
                        user_id: Some(state.owner.id),
                        name: "小雨",
                        description: None,
                        default_model: None,
                        system_prompt: None,
                        icon: None,
                        config_json: Some("{}"),
                        kind: None,
                    },
                )
            })
            .expect("agent");
    }

    #[test]
    fn router_builds_without_path_conflicts() {
        // 通配路由（`{*model_name}`）与既有静态路由共存时必须还能建树。
        let _ = crate::build_router(state());
    }

    #[tokio::test]
    async fn http_routes_resolve_wildcards_and_static_siblings() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt;

        let app = crate::build_router(state());
        let call = |method: &'static str, uri: &'static str| {
            let app = app.clone();
            async move {
                app.oneshot(
                    Request::builder()
                        .method(method)
                        .uri(uri)
                        .body(Body::empty())
                        .expect("request"),
                )
                .await
                .expect("response")
            }
        };

        let response = call("GET", "/api/onnx-models/models/BAAI/bge-small-zh-v1.5/meta").await;
        assert_eq!(response.status(), StatusCode::OK, "带 / 的模型 id");

        let response = call("GET", "/api/ollama-models/service").await;
        assert_eq!(response.status(), StatusCode::OK, "静态路由优先");

        // `/download/{task_id}` 必须命中取消任务，而不是 `{*name}`。
        let response = call("DELETE", "/api/ollama-models/download/task-1").await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body");
        let payload: Value = serde_json::from_slice(&body).expect("json");
        assert!(
            payload["error"]["message"]
                .as_str()
                .expect("message")
                .contains("下载"),
            "unexpected handler: {payload}"
        );

        let response = call("DELETE", "/api/ollama-models/qwen3:8b").await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
        let response = call("PUT", "/api/voice/active").await;
        assert!(
            response.status().is_client_error(),
            "PUT /api/voice/active 已注册（空 body 应被拒绝）"
        );
    }

    #[tokio::test]
    async fn documents_lifecycle_writes_rows_and_files() {
        let state = state();
        seed_usable(&state);
        let kb = open_base(&state);

        let (status, Json(folder)) = create_folder(
            State(state.clone()),
            Path(kb.clone()),
            Json(FolderBody {
                path: "资料/子目录".into(),
            }),
        )
        .await
        .expect("folder");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(folder["path"], json!("资料/子目录"));
        assert_eq!(folder["is_dir"], json!(true));

        let (status, Json(doc)) = create_text_document(
            State(state.clone()),
            Path(kb.clone()),
            Json(TextDocBody {
                name: "笔记".into(),
                format: "md".into(),
                content: Some("# 标题".into()),
                path: Some("资料/子目录".into()),
            }),
        )
        .await
        .expect("text document");
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(doc["path"], json!("资料/子目录/笔记.md"));
        assert_eq!(doc["content_type"], json!("text/markdown"));
        assert_eq!(doc["has_original"], json!(true));
        let doc_id = doc["document_id"].as_str().expect("id").to_string();
        let file = document_file(&state, &kb, &doc_id, "笔记.md");
        assert_eq!(std::fs::read_to_string(&file).expect("blob"), "# 标题");

        let Json(updated) = update_text_document(
            State(state.clone()),
            docs(&kb, &doc_id),
            Json(ContentBody {
                content: "# 新标题".into(),
            }),
        )
        .await
        .expect("content");
        assert_eq!(updated["status"], json!("pending"));
        assert_eq!(updated["byte_size"], json!("# 新标题".len() as i64));
        assert_eq!(updated["has_original"], json!(true));

        let Json(renamed) = rename_document(
            State(state.clone()),
            docs(&kb, &doc_id),
            Json(RenameBody {
                new_name: "改名.md".into(),
            }),
        )
        .await
        .expect("rename");
        assert_eq!(renamed["path"], json!("资料/子目录/改名.md"));
        // 原件按 document_id 命名，改名不动磁盘，`has_original` 仍为真。
        assert_eq!(renamed["has_original"], json!(true));

        let missing = move_document(
            State(state.clone()),
            docs(&kb, &doc_id),
            Json(MoveBody {
                target_folder: "不存在的目录".into(),
            }),
        )
        .await
        .expect_err("missing folder");
        assert_eq!(missing.code, "KNOWLEDGE_NOT_FOUND");
        assert_eq!(missing.status, StatusCode::NOT_FOUND);

        let Json(moved) = move_document(
            State(state.clone()),
            docs(&kb, &doc_id),
            Json(MoveBody {
                target_folder: String::new(),
            }),
        )
        .await
        .expect("move to root");
        assert_eq!(moved["path"], json!("改名.md"));

        let Json(reindexed) = reindex_document(State(state.clone()), docs(&kb, &doc_id))
            .await
            .expect("reindex");
        assert_eq!(reindexed["status"], json!("pending"));

        let code = delete_document(State(state.clone()), docs(&kb, &doc_id))
            .await
            .expect("delete");
        assert_eq!(code, StatusCode::NO_CONTENT);
        assert!(!file.exists(), "blob removed with the row");
        let gone = state
            .db
            .with(|conn| get_document(conn, &doc_id))
            .expect("query");
        assert!(gone.is_none());
        let base = state
            .db
            .with(|conn| repo::get_base(conn, &kb))
            .expect("base")
            .expect("row");
        assert_eq!(base.doc_count, 0, "doc_count rolled back");
    }

    #[tokio::test]
    async fn preview_reads_text_and_chunks_read_the_python_index() {
        let state = state();
        seed_usable(&state);
        let kb = open_base(&state);
        let (_, Json(doc)) = create_text_document(
            State(state.clone()),
            Path(kb.clone()),
            Json(TextDocBody {
                name: "说明".into(),
                format: "txt".into(),
                content: Some("第一行\n第二行".into()),
                path: None,
            }),
        )
        .await
        .expect("document");
        let doc_id = doc["document_id"].as_str().expect("id").to_string();

        let Json(preview) = preview_document(State(state.clone()), docs(&kb, &doc_id))
            .await
            .expect("preview");
        assert_eq!(preview["text"], json!("第一行\n第二行"));
        assert_eq!(preview["filename"], json!("说明.txt"));

        let Json(empty) = list_document_chunks(State(state.clone()), docs(&kb, &doc_id))
            .await
            .expect("chunks");
        assert_eq!(empty["chunks"], json!([]), "no index in this host yet");

        // 模拟 Python 侧写下的索引边车（本宿主只读）。
        let dir = knowledge_base_dir(&state, &kb);
        std::fs::create_dir_all(&dir).expect("kb dir");
        let index = dir.join("index.sqlite");
        {
            let conn = rusqlite::Connection::open(&index).expect("index");
            conn.execute_batch(
                "CREATE TABLE chunks (chunk_id TEXT, doc_id TEXT, ordinal INTEGER, text TEXT);
                 INSERT INTO chunks VALUES ('c1', 'DOC', 1, '第二片');
                 INSERT INTO chunks VALUES ('c0', 'DOC', 0, '第一片');",
            )
            .expect("seed index");
            conn.execute("UPDATE chunks SET doc_id = ?1", [&doc_id])
                .expect("retarget");
        }
        let Json(chunks) = list_document_chunks(State(state.clone()), docs(&kb, &doc_id))
            .await
            .expect("chunks");
        assert_eq!(chunks["chunks"][0]["ordinal"], json!(0));
        assert_eq!(chunks["chunks"][0]["text"], json!("第一片"));
        assert_eq!(chunks["chunks"][1]["text"], json!("第二片"));

        // PDF 等非文本原件需要 Python 侧的解析器。
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO knowledge_documents(document_id, kb_id, path, filename, is_dir,
                            content_type, byte_size, content_hash, status, error_message,
                            chunk_count, created_at, updated_at)
                     VALUES ('pdf-1', ?1, '手册.pdf', '手册.pdf', 0, 'application/pdf', 10, '',
                             'ready', '', 0, 1, 1)",
                    [&kb],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("pdf row");
        let err = preview_document(State(state), docs(&kb, "pdf-1"))
            .await
            .expect_err("pdf preview");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
    }

    #[tokio::test]
    async fn reindex_base_counts_documents_only() {
        let state = state();
        seed_usable(&state);
        let kb = open_base(&state);
        let _ = create_folder(
            State(state.clone()),
            Path(kb.clone()),
            Json(FolderBody {
                path: "空目录".into(),
            }),
        )
        .await
        .expect("folder");
        for name in ["a", "b"] {
            let _ = create_text_document(
                State(state.clone()),
                Path(kb.clone()),
                Json(TextDocBody {
                    name: name.into(),
                    format: "txt".into(),
                    content: Some("x".into()),
                    path: None,
                }),
            )
            .await
            .expect("document");
        }
        let Json(payload) = reindex_base(State(state), Path(kb))
            .await
            .expect("reindex base");
        assert_eq!(payload["enqueued"], json!(2));
    }

    #[tokio::test]
    async fn avatar_delete_clears_the_icon_url() {
        let state = state();
        let kb = open_base(&state);
        state
            .db
            .with(|conn| {
                hc_db::avatars::put(
                    conn,
                    KB_AVATAR_KIND,
                    &kb,
                    &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0],
                    "image/png",
                )?;
                repo::update_base(
                    conn,
                    &kb,
                    &repo::UpdateBase {
                        icon_url: Some("/api/knowledge-bases/x/avatar?v=1".into()),
                        ..repo::UpdateBase::default()
                    },
                )
            })
            .expect("seed avatar");

        let code = delete_kb_avatar(State(state.clone()), Path(kb.clone()))
            .await
            .expect("delete avatar");
        assert_eq!(code, StatusCode::NO_CONTENT);
        let (avatar, icon) = state
            .db
            .with(|conn| {
                let avatar = hc_db::avatars::get(conn, KB_AVATAR_KIND, &kb)?;
                let base =
                    repo::get_base(conn, &kb)?.ok_or_else(|| hc_core::Error::db("missing base"))?;
                Ok((avatar.is_some(), base.icon_url))
            })
            .expect("read back");
        assert!(!avatar);
        assert_eq!(icon, "");
    }

    #[tokio::test]
    async fn feature_switch_needs_downloaded_weights() {
        let state = state();
        clear_weights(&state, FEATURE_MODEL);
        let err = put_feature(
            State(state.clone()),
            Json(FeatureBody {
                enabled: true,
                model: Some(FEATURE_MODEL.into()),
                ..FeatureBody::default()
            }),
        )
        .await
        .expect_err("no weights yet");
        assert_eq!(err.code, "KNOWLEDGE_PREREQUISITES_FAILED");
        assert_eq!(err.status, StatusCode::CONFLICT);

        let err = put_feature(
            State(state.clone()),
            Json(FeatureBody {
                enabled: true,
                model: Some(FEATURE_MODEL.into()),
                backend: Some("remote".into()),
                ..FeatureBody::default()
            }),
        )
        .await
        .expect_err("remote never ready");
        assert_eq!(err.code, "KNOWLEDGE_PREREQUISITES_FAILED");

        let err = put_feature(
            State(state.clone()),
            Json(FeatureBody {
                enabled: true,
                model: Some("unknown/model".into()),
                ..FeatureBody::default()
            }),
        )
        .await
        .expect_err("unknown model");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        seed_weights(&state, FEATURE_MODEL);
        let Json(cap) = put_feature(
            State(state.clone()),
            Json(FeatureBody {
                enabled: true,
                model: Some(FEATURE_MODEL.into()),
                ..FeatureBody::default()
            }),
        )
        .await
        .expect("enable");
        assert_eq!(cap["feature_enabled"], json!(true));
        assert_eq!(cap["selected_model"], json!(FEATURE_MODEL));
        assert_eq!(cap["usable"], json!(true));

        let err = put_feature(
            State(state.clone()),
            Json(FeatureBody {
                enabled: true,
                model: Some(FEATURE_MODEL.into()),
                ocr_enabled: Some(true),
                ..FeatureBody::default()
            }),
        )
        .await
        .expect_err("local ocr needs the python runtime");
        assert_eq!(err.code, "KNOWLEDGE_PREREQUISITES_FAILED");

        let Json(cap) = put_feature(
            State(state),
            Json(FeatureBody {
                enabled: false,
                ..FeatureBody::default()
            }),
        )
        .await
        .expect("disable");
        assert_eq!(cap["feature_enabled"], json!(false));
    }

    #[tokio::test]
    async fn onnx_meta_and_local_delete_are_real() {
        let state = state();
        let Json(meta) = onnx_model_meta(
            State(state.clone()),
            Path("BAAI/bge-small-zh-v1.5/meta".into()),
        )
        .await
        .expect("meta");
        assert_eq!(meta["id"], json!("BAAI/bge-small-zh-v1.5"));
        assert_eq!(meta["size_gb"], json!(0.09));
        assert_eq!(meta["hf_source"], json!("Qdrant/bge-small-zh-v1.5"));
        assert_eq!(meta["supported"], json!(false));

        let err = onnx_model_meta(State(state.clone()), Path("nope/model/meta".into()))
            .await
            .expect_err("unknown model");
        assert_eq!(status_of(err), StatusCode::BAD_REQUEST);

        let err = onnx_model_meta(State(state.clone()), Path("BAAI/bge-small-zh-v1.5".into()))
            .await
            .expect_err("wrong suffix");
        assert_eq!(status_of(err), StatusCode::NOT_FOUND);

        seed_weights(&state, "jinaai/jina-embeddings-v2-small-en");
        let Json(payload) = delete_local_model(
            State(state.clone()),
            Path("jinaai/jina-embeddings-v2-small-en".into()),
        )
        .await
        .expect("delete weights");
        assert_eq!(payload["removed"], json!(true));
        assert_eq!(payload["ok"], json!(true));

        let Json(again) = delete_local_model(
            State(state),
            Path("jinaai/jina-embeddings-v2-small-en".into()),
        )
        .await
        .expect("delete again");
        assert_eq!(again["removed"], json!(false));
    }

    #[tokio::test]
    async fn onnx_config_refuses_to_pretend_a_download() {
        let state = state();
        clear_weights(&state, CONFIG_MODEL);
        let err = put_onnx_config(
            State(state.clone()),
            Json(OnnxConfigBody {
                enabled: true,
                model: CONFIG_MODEL.into(),
                download_if_missing: Some(true),
            }),
        )
        .await
        .expect_err("no downloader");
        assert_eq!(status_of(err), StatusCode::NOT_IMPLEMENTED);

        let err = put_onnx_config(
            State(state.clone()),
            Json(OnnxConfigBody {
                enabled: true,
                model: CONFIG_MODEL.into(),
                download_if_missing: Some(false),
            }),
        )
        .await
        .expect_err("weights missing");
        assert_eq!(status_of(err), StatusCode::CONFLICT);

        seed_weights(&state, CONFIG_MODEL);
        let Json(status) = put_onnx_config(
            State(state.clone()),
            Json(OnnxConfigBody {
                enabled: true,
                model: CONFIG_MODEL.into(),
                download_if_missing: Some(true),
            }),
        )
        .await
        .expect("config saved");
        assert_eq!(status["enabled"], json!(true));
        assert_eq!(status["model"], json!(CONFIG_MODEL));
        assert_eq!(status["download_started"], json!(false));

        let err = put_onnx_config(
            State(state),
            Json(OnnxConfigBody {
                enabled: true,
                model: "nope/model".into(),
                download_if_missing: None,
            }),
        )
        .await
        .expect_err("unknown model");
        assert_eq!(status_of(err), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn runtime_bound_model_ops_answer_501() {
        for err in [
            kb_onnx_download().await.expect_err("kb download"),
            kb_onnx_activate().await.expect_err("kb activate"),
            kb_onnx_test().await.expect_err("kb test"),
            onnx_download().await.expect_err("onnx download"),
            onnx_test().await.expect_err("onnx test"),
            ollama_download(Json(OllamaDownloadBody {
                name: "qwen3".into(),
            }))
            .await
            .expect_err("ollama download"),
            ollama_cancel_download().await.expect_err("ollama cancel"),
            ollama_delete_model().await.expect_err("ollama delete"),
            decision_test().await.expect_err("decision test"),
            laya_start_not_implemented().await.expect_err("laya start"),
            laya_stop_not_implemented().await.expect_err("laya stop"),
        ] {
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
        }
        let err = search_test(Path("p1".into()))
            .await
            .expect_err("search probe");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
    }

    #[tokio::test]
    async fn ollama_service_stores_the_switch_only() {
        let state = state();
        let err = put_ollama_service(
            State(state.clone()),
            Json(OllamaServiceBody {
                enabled: Some(true),
                models_dir: Some("relative/models".into()),
            }),
        )
        .await
        .expect_err("relative dir");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let dir = home(&state).join("ollama-models");
        let Json(payload) = put_ollama_service(
            State(state.clone()),
            Json(OllamaServiceBody {
                enabled: Some(true),
                models_dir: Some(dir.to_string_lossy().to_string()),
            }),
        )
        .await
        .expect("service saved");
        assert_eq!(payload["enabled"], json!(true));
        assert_eq!(payload["running"], json!(false), "no daemon here");
        assert_eq!(payload["models_dir"], json!(dir.to_string_lossy()));
    }

    #[tokio::test]
    async fn mbti_type_lookup_and_apply() {
        let state = state();
        let Json(profile) = mbti_type(Path("intj".into())).await.expect("type");
        assert_eq!(profile["code"], json!("INTJ"));
        assert_eq!(profile["name_en"], json!("Architect"));

        let err = mbti_type(Path("XXXX".into()))
            .await
            .expect_err("unknown type");
        assert_eq!(status_of(err), StatusCode::NOT_FOUND);

        let err = mbti_apply(
            State(state.clone()),
            HeaderMap::new(),
            Json(ApplyBody {
                code: "INTJ".into(),
                language: None,
            }),
        )
        .await
        .expect_err("missing agent header");
        assert_eq!(status_of(err), StatusCode::UNPROCESSABLE_ENTITY);

        create_agent(&state, "agent-1");
        let mut headers = HeaderMap::new();
        headers.insert("x-happyclaw-agent-id", HeaderValue::from_static("agent-1"));
        let Json(applied) = mbti_apply(
            State(state.clone()),
            headers,
            Json(ApplyBody {
                code: "intj".into(),
                language: None,
            }),
        )
        .await
        .expect("apply");
        assert_eq!(applied["success"], json!(true));
        assert_eq!(applied["code"], json!("INTJ"));
        let persona: String = state
            .db
            .with(|conn| {
                conn.query_row(
                    "SELECT persona_mbti FROM agents WHERE agent_id = 'agent-1'",
                    [],
                    |row| row.get(0),
                )
                .map_err(db_err)
            })
            .expect("persona");
        assert_eq!(persona, "INTJ");

        let err = mbti_apply(
            State(state),
            HeaderMap::new(),
            Json(ApplyBody {
                code: "ZZZZ".into(),
                language: None,
            }),
        )
        .await
        .expect_err("unknown code wins over the header check");
        assert_eq!(status_of(err), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn mbti_submit_scores_locally() {
        let state = state();
        create_agent(&state, "agent-1");
        let questions = mbti_questions().await;
        let answers: HashMap<String, String> = questions
            .as_array()
            .expect("questions")
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_i64))
            .map(|id| (id.to_string(), "A".to_string()))
            .collect();
        assert!(!answers.is_empty());

        let err = mbti_test_submit(
            State(state.clone()),
            HeaderMap::new(),
            Json(TestSubmitBody {
                answers: HashMap::new(),
                auto_apply: false,
                language: None,
            }),
        )
        .await
        .expect_err("too few answers");
        assert_eq!(status_of(err), StatusCode::BAD_REQUEST);

        let mut headers = HeaderMap::new();
        headers.insert("x-happyclaw-agent-id", HeaderValue::from_static("agent-1"));
        let Json(result) = mbti_test_submit(
            State(state.clone()),
            headers,
            Json(TestSubmitBody {
                answers,
                auto_apply: true,
                language: None,
            }),
        )
        .await
        .expect("submit");
        assert_eq!(result["code"], json!("ESTJ"));
        assert_eq!(result["dimensions"]["ei"][0], json!("E"));
        assert_eq!(result["applied"], json!(true));
        assert_eq!(result["profile"]["code"], json!("ESTJ"));
        let persona: String = state
            .db
            .with(|conn| {
                conn.query_row(
                    "SELECT persona_mbti FROM agents WHERE agent_id = 'agent-1'",
                    [],
                    |row| row.get(0),
                )
                .map_err(db_err)
            })
            .expect("persona");
        assert_eq!(persona, "ESTJ");
    }

    #[tokio::test]
    async fn captcha_and_webauthn_settings_merge_into_kv() {
        let state = state();
        let Json(view) = put_captcha(
            State(state.clone()),
            Json(CaptchaPutBody {
                active: Some("slider".into()),
                providers: None,
            }),
        )
        .await
        .expect("captcha");
        assert_eq!(view["active"], json!("slider"));
        assert_eq!(view["source"], json!("settings"));

        let err = put_captcha(
            State(state.clone()),
            Json(CaptchaPutBody {
                active: Some("nope".into()),
                providers: None,
            }),
        )
        .await
        .expect_err("unknown provider");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let mut providers: HashMap<String, Option<CaptchaPairBody>> = HashMap::new();
        providers.insert(
            "turnstile".into(),
            Some(CaptchaPairBody {
                secret: Some("s3cret".into()),
                ..CaptchaPairBody::default()
            }),
        );
        let err = put_captcha(
            State(state.clone()),
            Json(CaptchaPutBody {
                active: None,
                providers: Some(providers),
            }),
        )
        .await
        .expect_err("secret needs fernet");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);

        let Json(view) = put_webauthn(
            State(state.clone()),
            Json(WebauthnPutBody {
                rp_id: Some(json!("app.example.com")),
                origins: Some(json!(["http://localhost:3000"])),
                passwordless_login: Some(json!(true)),
            }),
        )
        .await
        .expect("webauthn");
        assert_eq!(view["rp_id"], json!("app.example.com"));
        assert_eq!(view["origins"], json!(["http://localhost:3000"]));
        assert_eq!(view["passwordless_login"], json!(true));

        let err = put_webauthn(
            State(state),
            Json(WebauthnPutBody {
                rp_id: Some(json!("127.0.0.1")),
                origins: None,
                passwordless_login: None,
            }),
        )
        .await
        .expect_err("ip literal");
        assert_eq!(err.code, "WEBAUTHN_INVALID_DOMAIN");
    }

    #[tokio::test]
    async fn decision_settings_validate_before_writing() {
        let state = state();
        let body = |enabled: bool, endpoint: &str, api_key: Option<String>| DecisionPutBody {
            enabled,
            provider: "laya".into(),
            endpoint: endpoint.into(),
            model: "laya-skill".into(),
            services: None,
            skills: true,
            tools: true,
            team: true,
            threshold: 0.6,
            tool_min_count: 8,
            api_key,
        };

        let err = put_decision(State(state.clone()), Json(body(true, "", None)))
            .await
            .expect_err("endpoint required");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let err = put_decision(
            State(state.clone()),
            Json(body(true, "http://127.0.0.1:8100", Some("sk-test".into()))),
        )
        .await
        .expect_err("api key needs fernet");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);

        let Json(view) = put_decision(
            State(state.clone()),
            Json(body(true, "http://127.0.0.1:8100", None)),
        )
        .await
        .expect("save");
        assert_eq!(view["enabled"], json!(true));
        assert_eq!(view["provider"], json!("laya"));
        assert_eq!(view["endpoint"], json!("http://127.0.0.1:8100"));
        assert_eq!(view["active"], json!(true));

        let Json(cleared) = put_decision(
            State(state),
            Json(body(true, "http://127.0.0.1:8100", Some(String::new()))),
        )
        .await
        .expect("empty key clears");
        assert_eq!(cleared["api_key_set"], json!(false));
    }

    #[tokio::test]
    async fn search_source_and_voice_active_persist() {
        let state = state();
        let Json(view) = put_search_source(State(state.clone()), Json(json!({"source": "both"})))
            .await
            .expect("search source");
        assert_eq!(view["stored"], json!("both"));

        let err = put_search_source(State(state.clone()), Json(json!({"source": "nope"})))
            .await
            .expect_err("unknown source");
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        let Json(active) = put_voice_active(
            State(state.clone()),
            Json(ActiveVoiceBody {
                stt: Some("browser".into()),
                tts: Some("edge".into()),
            }),
        )
        .await
        .expect("voice active");
        assert_eq!(active["stt"], json!("browser"));
        assert_eq!(active["tts"], json!("edge"));
        assert_eq!(active["stt_realtime"], json!(false));

        let err = put_voice_active(
            State(state.clone()),
            Json(ActiveVoiceBody {
                stt: Some("edge".into()),
                tts: None,
            }),
        )
        .await
        .expect_err("edge has no stt");
        assert_eq!(err.code, "VOICE_CAPABILITY_MISMATCH");

        let err = put_voice_active(
            State(state),
            Json(ActiveVoiceBody {
                stt: None,
                tts: Some("不存在的 provider".into()),
            }),
        )
        .await
        .expect_err("unknown provider");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
    }
}
