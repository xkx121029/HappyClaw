//! Python 路由表里剩下的内容面端点（插件静态资源、DSH 兼容层、专家库、知识库
//! 文档、技能包、语音/搜索、connector 配对、bridge/cloud）。
//!
//! 取舍与 `knowledge_writes.rs` 同一原则：本宿主能真实做完的就真做（读本地文件、
//! 读 SQLite 行、写 `profile_avatars`），需要 Python 运行时 / 网络 / 隧道 /
//! 插件进程的事情回 `HOST_NOT_IMPLEMENTED` 并说明原因，绝不 404 也绝不回假成功。
//!
//! * 插件 `ui` / `data` 是磁盘上的真实文件（`<home>/plugins/<id>`、
//!   `<home>/plugin-data/<id>`），与 `infra/agents/plugins/catalog.py` 同布局。
//! * 专家库模板（`infra/agents/experts/library`）不随 Rust 包分发，所以列表如实
//!   为空、详情如实 404；已发布专家用的是 `published_experts` +
//!   `control_files` 里 Python 写下的快照。
//! * 知识库文档列表/原文/原件都是真实的 `knowledge_documents` 行与
//!   `<home>/knowledge/<kb>/docs/<doc><ext>` 文件；上传写行 + 写文件。
//! * 技能包的 skill 树与单文件下载来自 `<home>/skill-packages/<pkg>/skills/`；
//!   打包导出需要 ZIP 写入器（本宿主没有），回 501。
//! * MBTI 预览由内嵌的 16 型数据按 Python `PersonaLoader` 的模板渲染。
//! * DSH 安装/升级/启停/路由转发、插件市场安装、专家市场安装、bridge 隧道、
//!   云主机、语音转写/合成、SkillHub 检索、connector 配对创建都要 Python 侧
//!   的运行时，全部 501。

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

use hc_knowledge::{gate, repo};

use crate::error::ApiError;
use crate::state::AppState;

/// `profile_avatars.owner_kind` for knowledge-base portraits.
const KB_AVATAR_KIND: &str = "knowledge_base";
/// `profile_avatars.owner_kind` for skill-package portraits.
const PACKAGE_AVATAR_KIND: &str = "skill_package";
/// `profile_avatars.owner_kind` for published-expert portraits (Python 用快照文件).
const PUBLISHED_EXPERT_NAMESPACE: &str = "published_expert";
const MAX_AVATAR_BYTES: usize = 5 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        // ── plugins ─────────────────────────────────────────────────────────
        .route("/api/plugins/upload", post(plugin_upload_unsupported))
        .route(
            "/api/plugins/market/bundled/{plugin_id}/install",
            post(plugin_market_install_unsupported),
        )
        .route(
            "/api/plugins/market/dsh/refresh",
            post(plugin_market_install_unsupported),
        )
        .route(
            "/api/plugins/market/{plugin_id}/install",
            post(plugin_market_install_unsupported),
        )
        .route(
            "/api/plugins/market/{plugin_id}/ui/{*file_path}",
            get(plugin_market_ui_unsupported),
        )
        .route(
            "/api/plugins/{plugin_id}/ui/{*file_path}",
            get(plugin_ui_asset),
        )
        .route(
            "/api/plugins/{plugin_id}/data/{*file_path}",
            get(plugin_data_file),
        )
        .route(
            "/api/plugins/{plugin_id}/tools/{tool_name}",
            post(plugin_tool_unsupported),
        )
        // ── dsh-compat ──────────────────────────────────────────────────────
        .route(
            "/api/dsh-compat/plugin-data/{native_id}/{*file_path}",
            get(dsh_runtime_unsupported),
        )
        .route(
            "/api/dsh-compat/route/{plugin_id}/{*path}",
            get(dsh_runtime_unsupported)
                .post(dsh_runtime_unsupported)
                .put(dsh_runtime_unsupported)
                .patch(dsh_runtime_unsupported)
                .delete(dsh_runtime_unsupported),
        )
        .route(
            "/api/dsh-compat/ui/{native_id}/client.js",
            get(dsh_runtime_unsupported),
        )
        // ── experts ─────────────────────────────────────────────────────────
        .route("/api/experts", get(list_experts))
        .route("/api/experts/{expert_id}", get(expert_detail))
        .route(
            "/api/experts/published/{expert_id}",
            delete(unpublish_expert),
        )
        .route(
            "/api/experts/published/{expert_id}/avatar",
            get(published_expert_avatar),
        )
        .route(
            "/api/experts/published/{expert_id}/install",
            post(published_expert_install_unsupported),
        )
        .route(
            "/api/experts/published/{expert_id}/refresh",
            post(published_expert_refresh_unsupported),
        )
        // ── knowledge bases：头像 + 文档 ────────────────────────────────────
        .route(
            "/api/knowledge-bases/{kb_id}/avatar",
            get(knowledge_base_avatar).post(upload_knowledge_base_avatar),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents",
            get(list_knowledge_documents).post(upload_knowledge_document),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/content",
            get(knowledge_document_content),
        )
        .route(
            "/api/knowledge-bases/{kb_id}/documents/{doc_id}/file",
            get(knowledge_document_file),
        )
        // ── mbti ────────────────────────────────────────────────────────────
        .route("/api/mbti/preview/{code}", get(mbti_preview))
        // ── search ──────────────────────────────────────────────────────────
        .route("/api/search/happy/status", get(search_happy_status))
        // ── skill packages ──────────────────────────────────────────────────
        .route(
            "/api/skill-packages/{package_id}/avatar",
            get(skill_package_avatar).post(upload_skill_package_avatar),
        )
        .route(
            "/api/skill-packages/{package_id}/export",
            get(skill_package_export_unsupported),
        )
        .route(
            "/api/skill-packages/{package_id}/skills/{slug}/download",
            get(skill_file_download),
        )
        .route(
            "/api/skill-packages/{package_id}/skills/{slug}/tree",
            get(skill_tree),
        )
        .route("/api/skills/hub/rankings", get(skillhub_unsupported))
        .route("/api/skills/hub/search", get(skillhub_unsupported))
        // ── connector 配对 ──────────────────────────────────────────────────
        .route(
            "/api/connector/pair/request",
            post(connector_pair_request_unsupported),
        )
        .route(
            "/api/connector/pair/request/{request_id}",
            get(connector_pair_poll),
        )
        .route(
            "/api/connector/pair/{request_id}/cancel",
            post(connector_pair_cancel),
        )
        .route(
            "/api/connector/pair/{request_id}/review",
            get(connector_pair_review),
        )
        // ── bridge / cloud / voice ──────────────────────────────────────────
        .route(
            "/api/bridge/connections/{connection_id}",
            get(bridge_connection_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/avatar",
            get(bridge_avatar_unsupported).post(bridge_avatar_unsupported),
        )
        .route(
            "/api/bridge/connections/{connection_id}/browser/harness-sessions",
            get(bridge_harness_unsupported),
        )
        .route("/api/cloud/instances", get(cloud_instances_unsupported))
        .route(
            "/api/cloud/metrics/batch",
            post(cloud_metrics_batch_unsupported),
        )
        .route("/api/voice/stt", post(voice_stt_unsupported))
        .route("/api/voice/tts", post(voice_tts_unsupported))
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

fn not_found(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("NOT_FOUND", message)
}

fn io_error(path: &FsPath, err: std::io::Error) -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "IO_ERROR",
        format!("cannot read {}: {err}", path.display()),
    )
}

fn read_file(path: &FsPath) -> Result<Vec<u8>, ApiError> {
    std::fs::read(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            not_found(format!("file not found: {}", path.display()))
        } else {
            io_error(path, err)
        }
    })
}

/// 只做 §5987 需要的最小转义（`filename*`）。
fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `api/middleware.py::content_disposition` 的同形实现。
fn content_disposition(disposition: &str, filename: &str) -> String {
    let plain = filename.is_ascii() && !filename.contains(['"', '\\', '\r', '\n']);
    if plain {
        return format!("{disposition}; filename=\"{filename}\"");
    }
    let fallback: String = filename
        .chars()
        .map(|ch| if ch.is_ascii() { ch } else { '_' })
        .collect();
    format!(
        "{disposition}; filename=\"{fallback}\"; filename*=UTF-8''{}",
        percent_encode(filename)
    )
}

fn mime_for(path: &FsPath) -> &'static str {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "md" => "text/markdown; charset=utf-8",
        "csv" => "text/csv; charset=utf-8",
        "txt" | "log" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn file_response(path: &FsPath, disposition: &str) -> Result<Response, ApiError> {
    let bytes = read_file(path)?;
    let filename = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("download");
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime_for(path).to_string()),
            (
                header::CONTENT_DISPOSITION,
                content_disposition(disposition, filename),
            ),
        ],
        bytes,
    )
        .into_response())
}

/// 单段路径 id 的安全检查（插件/技能包/知识库 id 都是 ULID 或 slug）。
fn safe_segment(raw: &str) -> Option<&str> {
    let value = raw.trim();
    if value.is_empty() || value == "." || value == ".." {
        return None;
    }
    if value.contains(['/', '\\', '\0']) {
        return None;
    }
    Some(value)
}

/// 把 `a/b/c` 逐段拼到 `base` 上（跨平台分隔符），已拒过 `..` 的调用方必须先过滤。
fn join_rel(base: &FsPath, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for part in rel.replace('\\', "/").split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        out.push(part);
    }
    out
}

fn has_parent_dir(rel: &str) -> bool {
    rel.replace('\\', "/").split('/').any(|part| part == "..")
}

// ── multipart（axum 未开 multipart feature，自己拆） ─────────────────────────

struct FormPart {
    name: String,
    filename: Option<String>,
    content_type: String,
    data: Vec<u8>,
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn part_attribute(header_line: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = header_line.find(&needle)? + needle.len();
    let rest = &header_line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn parse_part_headers(text: &str) -> (String, Option<String>, String) {
    let mut name = String::new();
    let mut filename = None;
    let mut content_type = String::new();
    for line in text
        .split(['\r', '\n'])
        .filter(|line| !line.trim().is_empty())
    {
        let lowered = line.to_ascii_lowercase();
        if lowered.starts_with("content-disposition:") {
            if let Some(value) = part_attribute(line, "name") {
                name = value;
            }
            filename = part_attribute(line, "filename");
        } else if lowered.starts_with("content-type:") {
            content_type = line
                .split_once(':')
                .map(|(_, value)| value.trim().to_string())
                .unwrap_or_default();
        }
    }
    (name, filename, content_type)
}

fn multipart_parts(headers: &HeaderMap, body: &Bytes) -> Result<Vec<FormPart>, ApiError> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !content_type.starts_with("multipart/form-data") {
        return Ok(vec![FormPart {
            name: "file".to_string(),
            filename: None,
            content_type: content_type.to_string(),
            data: body.to_vec(),
        }]);
    }
    let boundary = content_type
        .split("boundary=")
        .nth(1)
        .map(|value| value.trim().trim_matches('"').to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::code_zh("KNOWLEDGE_NAME_INVALID", "multipart body without boundary")
        })?;
    let needle = format!("--{boundary}");
    let text = body.as_ref();
    let mut parts = Vec::new();
    let mut cursor = 0usize;
    while let Some(start) = find_bytes(&text[cursor..], needle.as_bytes()) {
        let part_start = cursor + start + needle.len();
        let rest = &text[part_start..];
        if rest.starts_with(b"--") {
            break;
        }
        let Some(header_end) = find_bytes(rest, b"\r\n\r\n").or_else(|| find_bytes(rest, b"\n\n"))
        else {
            break;
        };
        let separator_len = if rest[header_end..].starts_with(b"\r\n\r\n") {
            4
        } else {
            2
        };
        let header_text = String::from_utf8_lossy(&rest[..header_end]).to_string();
        let data_start = part_start + header_end + separator_len;
        let boundary_at = find_bytes(&text[data_start..], needle.as_bytes()).ok_or_else(|| {
            ApiError::code_zh("KNOWLEDGE_NAME_INVALID", "unterminated multipart part")
        })?;
        let mut data_end = data_start + boundary_at;
        while data_end > data_start && matches!(text[data_end - 1], b'\r' | b'\n') {
            data_end -= 1;
        }
        let (name, filename, part_type) = parse_part_headers(&header_text);
        parts.push(FormPart {
            name,
            filename,
            content_type: part_type,
            data: text[data_start..data_end].to_vec(),
        });
        cursor = data_start + boundary_at;
    }
    Ok(parts)
}

fn form_text(parts: &[FormPart], name: &str) -> Option<String> {
    parts
        .iter()
        .find(|part| part.name == name && part.filename.is_none())
        .and_then(|part| String::from_utf8(part.data.clone()).ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

// ── plugins ─────────────────────────────────────────────────────────────────

/// `infra/agents/plugins/catalog.py::_DATA_FILE_SUFFIXES`。
const PLUGIN_DATA_SUFFIXES: [&str; 10] = [
    "md", "json", "txt", "csv", "log", "svg", "png", "jpg", "jpeg", "webp",
];

fn plugin_dir(state: &AppState, plugin_id: &str) -> Option<PathBuf> {
    let id = safe_segment(plugin_id)?;
    let dir = home(state).join("plugins").join(id);
    if dir.is_dir() && dir.join("plugin.yaml").is_file() {
        Some(dir)
    } else {
        None
    }
}

fn resolve_plugin_asset(plugin_dir: &FsPath, raw: &str) -> Result<PathBuf, ApiError> {
    let cleaned = raw.trim().trim_start_matches('/').replace('\\', "/");
    if cleaned.is_empty() || has_parent_dir(&cleaned) {
        return Err(not_found("invalid plugin UI path"));
    }
    let root = plugin_dir
        .canonicalize()
        .unwrap_or_else(|_| plugin_dir.to_path_buf());
    let mut candidates = vec![
        join_rel(&plugin_dir.join("ui"), &cleaned),
        join_rel(plugin_dir, &cleaned),
    ];
    if !cleaned.starts_with("ui/") && !cleaned.starts_with("dist/") {
        candidates.push(join_rel(&plugin_dir.join("ui").join("dist"), &cleaned));
    }
    for candidate in candidates {
        let Ok(resolved) = candidate.canonicalize() else {
            continue;
        };
        if !resolved.starts_with(&root) {
            return Err(not_found("invalid plugin UI path"));
        }
        if resolved.is_file() {
            return Ok(resolved);
        }
    }
    Err(not_found(format!("plugin UI asset not found: {cleaned}")))
}

/// `GET /api/plugins/{plugin_id}/ui/{path}`。
pub async fn plugin_ui_asset(
    State(state): State<AppState>,
    Path((plugin_id, file_path)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let dir = plugin_dir(&state, &plugin_id)
        .ok_or_else(|| not_found(format!("plugin not found: {plugin_id}")))?;
    let target = resolve_plugin_asset(&dir, &file_path)?;
    file_response(&target, "inline")
}

/// `GET /api/plugins/{plugin_id}/data/{path}`：只放行数据后缀。
pub async fn plugin_data_file(
    State(state): State<AppState>,
    Path((plugin_id, file_path)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let id = safe_segment(&plugin_id)
        .ok_or_else(|| not_found(format!("plugin not found: {plugin_id}")))?;
    let cleaned = file_path.trim().trim_start_matches('/').replace('\\', "/");
    if cleaned.is_empty() || has_parent_dir(&cleaned) {
        return Err(not_found("invalid plugin data path"));
    }
    let suffix = cleaned
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    let allowed = suffix
        .as_deref()
        .is_some_and(|ext| PLUGIN_DATA_SUFFIXES.contains(&ext));
    if !allowed {
        return Err(not_found("plugin data path is not an allowed data file"));
    }
    let root = home(&state).join("plugin-data").join(id);
    let target = join_rel(&root, &cleaned);
    let root_real = root.canonicalize().unwrap_or_else(|_| root.clone());
    let resolved = target
        .canonicalize()
        .map_err(|_| not_found(format!("plugin data file not found: {cleaned}")))?;
    if !resolved.starts_with(&root_real) || !resolved.is_file() {
        return Err(not_found(format!("plugin data file not found: {cleaned}")));
    }
    file_response(&resolved, "inline")
}

pub async fn plugin_upload_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "插件上传要落盘并校验 manifest、注册插件、重启插件进程，这些都依赖 Python 侧的插件运行时（infra/agents/plugins），本宿主没有该运行时",
    ))
}

pub async fn plugin_market_install_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "插件市场安装/刷新要从远端拉取插件包（DSH 市场 / 官方目录）并写入插件目录，本宿主没有市场拉取与插件安装能力",
    ))
}

pub async fn plugin_market_ui_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "插件市场的 UI 资源来自随包分发的市场目录（infra/agents/plugins/market），本宿主不随包分发该目录，没有可服务的市场资源",
    ))
}

pub async fn plugin_tool_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "插件工具调用要起插件进程走 JSON-RPC（infra/agents/plugins），本宿主没有插件运行时",
    ))
}

// ── dsh-compat ──────────────────────────────────────────────────────────────

pub async fn dsh_runtime_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "DSH 兼容层的路由转发、client.js 与插件数据目录都由 Python 侧的 DSH 运行时（infra/dsh）驱动，本宿主没有 DSH 运行时",
    ))
}

// ── experts ─────────────────────────────────────────────────────────────────

/// `GET /api/experts`：Python 读随包分发的专家模板库；本宿主不分发该目录，如实为空。
pub async fn list_experts() -> Result<Json<Value>, ApiError> {
    Ok(Json(json!([])))
}

/// `GET /api/experts/{expert_id}`：模板库为空时任何 id 都找不到。
pub async fn expert_detail(Path(expert_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(not_found(format!("expert {expert_id:?} not found")))
}

/// `DELETE /api/experts/published/{expert_id}`：删行 + 删快照文件。
pub async fn unpublish_expert(
    State(state): State<AppState>,
    Path(expert_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let expected_owner = state.owner.id.to_string();
    state.db.with(|conn| {
        let created_by: Option<String> = conn
            .query_row(
                "SELECT created_by FROM published_experts WHERE published_expert_id = ?1",
                [&expert_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(created_by) = created_by else {
            return Err(hc_core::Error::new(
                "NOT_FOUND",
                format!("published expert {expert_id:?} not found"),
            ));
        };
        if created_by != expected_owner {
            return Err(hc_core::Error::new(
                "FORBIDDEN",
                "published expert can only be modified by its creator",
            ));
        }
        conn.execute(
            "DELETE FROM published_experts WHERE published_expert_id = ?1",
            [&expert_id],
        )
        .map_err(db_err)?;
        conn.execute(
            "DELETE FROM control_files WHERE namespace = ?1 AND owner_id = ?2",
            rusqlite::params![PUBLISHED_EXPERT_NAMESPACE, expert_id],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// `infra/agents/experts/avatar.py::AVATAR_RELPATHS`。
const PUBLISHED_AVATAR_PATHS: [&str; 10] = [
    ".happyclaw/avatar.png",
    ".happyclaw/avatar.jpg",
    ".happyclaw/avatar.jpeg",
    ".happyclaw/avatar.webp",
    ".happyclaw/avatar.gif",
    "avatar.png",
    "avatar.jpg",
    "avatar.jpeg",
    "avatar.webp",
    "avatar.gif",
];

/// `GET /api/experts/published/{expert_id}/avatar`：读快照里的头像文件。
pub async fn published_expert_avatar(
    State(state): State<AppState>,
    Path(expert_id): Path<String>,
) -> Result<Response, ApiError> {
    let bytes = state.db.with(|conn| {
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM published_experts WHERE published_expert_id = ?1",
                [&expert_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_err)?;
        if exists.is_none() {
            return Err(hc_core::Error::new(
                "NOT_FOUND",
                format!("published expert {expert_id:?} not found"),
            ));
        }
        for rel in PUBLISHED_AVATAR_PATHS {
            let found: Option<Vec<u8>> = conn
                .query_row(
                    "SELECT content FROM control_files
                      WHERE namespace = ?1 AND owner_id = ?2 AND path = ?3",
                    rusqlite::params![PUBLISHED_EXPERT_NAMESPACE, expert_id, rel],
                    |row| row.get(0),
                )
                .optional()
                .map_err(db_err)?;
            if let Some(content) = found {
                return Ok(Some(content));
            }
        }
        Ok(None)
    })?;
    let Some(data) = bytes else {
        return Err(not_found("avatar not uploaded"));
    };
    let media_type = hc_db::avatars::sniff_media_type(&data).unwrap_or("application/octet-stream");
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, media_type.to_string()),
            (header::CACHE_CONTROL, "private, max-age=60".to_string()),
        ],
        data,
    )
        .into_response())
}

pub async fn published_expert_install_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "从已发布专家创建 agent 要把快照文件写成 agent 工作区并注册 agent，快照内容由 Python 侧的发布流程写入，本宿主没有该流程",
    ))
}

pub async fn published_expert_refresh_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "刷新已发布专家要重新扫描源 agent 工作区并重写快照（infra/agents/experts/snapshot），本宿主没有该流程",
    ))
}

// ── knowledge bases：头像 ───────────────────────────────────────────────────

fn knowledge_base_dir(state: &AppState, kb_id: &str) -> PathBuf {
    home(state).join("knowledge").join(kb_id)
}

fn avatar_media_type(data: &[u8]) -> Result<&'static str, ApiError> {
    if data.is_empty() {
        return Err(ApiError::code_zh("AVATAR_INVALID", "avatar file is empty"));
    }
    if data.len() > MAX_AVATAR_BYTES {
        return Err(ApiError::code_zh(
            "AVATAR_TOO_LARGE",
            "avatar exceeds the 5 MiB limit",
        ));
    }
    hc_db::avatars::sniff_media_type(data)
        .ok_or_else(|| ApiError::code_zh("AVATAR_INVALID", "avatar content is not a valid image"))
}

fn avatar_response(stored: hc_db::avatars::Avatar) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, stored.media_type),
            (header::CACHE_CONTROL, "private, max-age=60".to_string()),
        ],
        stored.content,
    )
        .into_response()
}

/// `GET /api/knowledge-bases/{kb_id}/avatar`。
pub async fn knowledge_base_avatar(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
) -> Result<Response, ApiError> {
    let stored = state.db.with(|conn| {
        repo::require_readable(conn, &kb_id, state.owner.id)?;
        hc_db::avatars::get(conn, KB_AVATAR_KIND, &kb_id)
    })?;
    stored
        .map(avatar_response)
        .ok_or_else(|| not_found("avatar not uploaded"))
}

/// `POST /api/knowledge-bases/{kb_id}/avatar`。
pub async fn upload_knowledge_base_avatar(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let payload = crate::routes::auth::multipart_file(&headers, &body)?;
    let media_type = avatar_media_type(payload)?;
    let api_path = format!("/api/knowledge-bases/{kb_id}/avatar");
    let url = state.db.with(|conn| {
        repo::require_owner(conn, &kb_id, state.owner.id)?;
        hc_db::avatars::put(conn, KB_AVATAR_KIND, &kb_id, payload, media_type)?;
        repo::update_base(
            conn,
            &kb_id,
            &repo::UpdateBase {
                icon_url: Some(api_path.clone()),
                ..Default::default()
            },
        )?;
        hc_db::avatars::url(conn, KB_AVATAR_KIND, &kb_id, &api_path)
    })?;
    Ok(Json(json!({ "icon_url": url.unwrap_or(api_path) })))
}

// ── knowledge bases：文档 ───────────────────────────────────────────────────

const DOC_COLUMNS: &str = "id, document_id, kb_id, path, filename, is_dir, content_type, \
                           byte_size, content_hash, status, error_message, chunk_count, \
                           created_at, updated_at";
const DIR_CONTENT_TYPE: &str = "application/x-directory";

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

/// `knowledge_bases.py::_row_payload`。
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

/// `knowledge/relpath.py::normalize_kb_path`。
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

fn ancestor_dirs(path: &str) -> Vec<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let mut out = Vec::new();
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

fn file_suffix(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!(".{}", ext.to_ascii_lowercase()),
        _ => String::new(),
    }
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

/// `KnowledgeRepo.ensure_folder`：补齐祖先目录，非目录冲突即报错。
fn ensure_folder(conn: &rusqlite::Connection, kb_id: &str, raw_path: &str) -> hc_core::Result<()> {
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
    Ok(())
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

fn has_original(state: &AppState, doc: &DocRow) -> bool {
    !doc.is_dir && document_file(state, &doc.kb_id, &doc.id, &doc.filename).is_file()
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

/// `service.py::_EXT_TO_CONTENT_TYPE`。
const KNOWLEDGE_EXT_TYPES: [(&str, &str); 24] = [
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("markdown", "text/markdown"),
    ("rst", "text/x-rst"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("json", "application/json"),
    ("jsonl", "application/jsonl"),
    ("yaml", "application/yaml"),
    ("yml", "application/yaml"),
    ("csv", "text/csv"),
    ("tsv", "text/tab-separated-values"),
    ("pdf", "application/pdf"),
    ("doc", "application/msword"),
    ("wps", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("xlsm", "application/vnd.ms-excel.sheet.macroEnabled.12"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("webp", "image/webp"),
];

/// `service.py::_ALLOWED_CONTENT_TYPES`（由上面的后缀表推出）。
fn allowed_knowledge_type(content_type: &str) -> bool {
    KNOWLEDGE_EXT_TYPES
        .iter()
        .any(|(_, mapped)| *mapped == content_type)
}

/// `service.py::_resolve_content_type`。
fn resolve_knowledge_content_type(filename: &str, provided: &str) -> String {
    let ext = file_suffix(filename);
    let ext = ext.trim_start_matches('.');
    if let Some((_, mapped)) = KNOWLEDGE_EXT_TYPES.iter().find(|(key, _)| *key == ext) {
        return (*mapped).to_string();
    }
    provided.trim().to_ascii_lowercase()
}

/// `ocr.py::OCR_IMAGE_SUFFIXES`。
const OCR_IMAGE_SUFFIXES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// `GET /api/knowledge-bases/{kb_id}/documents`（单层列举，`prefix` 可下钻）。
pub async fn list_knowledge_documents(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(|conn| {
        repo::require_readable(conn, &kb_id, state.owner.id)?;
        list_documents(conn, &kb_id)
    })?;
    let prefix = params.get("prefix").cloned();
    let mut items: Vec<Value> = Vec::new();
    for doc in rows {
        let included = match prefix.as_deref() {
            None => true,
            Some(prefix) => direct_child(doc.path.as_str(), prefix),
        };
        if !included {
            continue;
        }
        items.push(doc_payload(&doc, has_original(&state, &doc)));
    }
    Ok(Json(json!(items)))
}

/// `knowledge/relpath.py::path_is_direct_child`。
fn direct_child(path: &str, prefix: &str) -> bool {
    let prefix = prefix.trim_matches('/');
    if prefix.is_empty() {
        return !path.contains('/');
    }
    let Some(rest) = path
        .strip_prefix(prefix)
        .and_then(|tail| tail.strip_prefix('/'))
    else {
        return false;
    };
    !rest.is_empty() && !rest.contains('/')
}

/// `POST /api/knowledge-bases/{kb_id}/documents`：写行 + 写原件。
pub async fn upload_knowledge_document(
    State(state): State<AppState>,
    Path(kb_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let parts = multipart_parts(&headers, &body)?;
    let file = parts
        .iter()
        .find(|part| part.filename.is_some() || part.name == "file")
        .ok_or_else(|| {
            ApiError::code_zh(
                "KNOWLEDGE_NAME_INVALID",
                "document upload requires a file part",
            )
        })?;
    if file.data.is_empty() {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_NAME_INVALID",
            "document upload is empty",
        ));
    }
    if file.data.len() as u64 > state.config.max_upload_bytes() {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_DOC_TOO_LARGE",
            "knowledge document size exceeds the upload limit",
        ));
    }
    let filename = file
        .filename
        .clone()
        .unwrap_or_else(|| "document.txt".to_string());
    let fallback_name = path_basename(&filename.replace('\\', "/"));
    let requested = form_text(&parts, "path").unwrap_or(fallback_name);
    let rel = normalize_kb_path(&requested).ok_or_else(|| {
        ApiError::code_zh("KNOWLEDGE_NAME_INVALID", "invalid knowledge document path")
    })?;
    let name = path_basename(&rel);
    if name.is_empty() {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_NAME_INVALID",
            "invalid knowledge document filename",
        ));
    }
    let suffix = file_suffix(&name);
    if OCR_IMAGE_SUFFIXES.contains(&suffix.trim_start_matches('.')) {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_PREREQUISITES_FAILED",
            "knowledge OCR must be enabled for image documents",
        ));
    }
    let content_type = resolve_knowledge_content_type(&name, &file.content_type);
    if !allowed_knowledge_type(&content_type) {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_UNSUPPORTED_TYPE",
            "unsupported knowledge document content type",
        ));
    }

    state
        .db
        .with(|conn| require_usable(&state, conn))
        .map_err(knowledge_write_error)?;
    let byte_size = file.data.len() as i64;
    let doc = state
        .db
        .with(|conn| {
            let base = repo::require_owner(conn, &kb_id, state.owner.id)?;
            create_document(
                conn,
                &kb_id,
                &rel,
                &content_type,
                byte_size,
                base.max_documents,
            )
        })
        .map_err(knowledge_write_error)?;

    let target = document_file(&state, &kb_id, &doc.id, &doc.filename);
    if let Err(err) = write_document_file(&target, &file.data) {
        let doc_id = doc.id.clone();
        let _ = state.db.with(|conn| {
            conn.execute(
                "DELETE FROM knowledge_documents WHERE document_id = ?1",
                [&doc_id],
            )
            .map(|_| ())
            .map_err(db_err)
        });
        return Err(err);
    }
    Ok((StatusCode::CREATED, Json(doc_payload(&doc, true))))
}

fn require_document(
    conn: &rusqlite::Connection,
    kb_id: &str,
    doc_id: &str,
) -> hc_core::Result<DocRow> {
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

/// `GET /api/knowledge-bases/{kb_id}/documents/{doc_id}/content`：纯文本原文。
pub async fn knowledge_document_content(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let doc = state.db.with(|conn| {
        repo::require_readable(conn, &kb_id, state.owner.id)?;
        require_document(conn, &kb_id, &doc_id)
    })?;
    if !matches!(doc.content_type.as_str(), "text/plain" | "text/markdown") {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_UNSUPPORTED_TYPE",
            format!("document content is not plain text: {}", doc.content_type),
        ));
    }
    let path = document_file(&state, &kb_id, &doc.id, &doc.filename);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::code_zh(
                "KNOWLEDGE_NOT_FOUND",
                "knowledge document original is missing",
            ));
        }
        Err(err) => return Err(io_error(&path, err)),
    };
    let text = String::from_utf8(bytes).map_err(|_| {
        ApiError::code_zh(
            "KNOWLEDGE_UNSUPPORTED_TYPE",
            "knowledge document is not valid UTF-8 text",
        )
    })?;
    Ok(Json(json!({
        "id": doc.id,
        "filename": doc.filename,
        "content_type": doc.content_type,
        "text": text,
    })))
}

/// `GET /api/knowledge-bases/{kb_id}/documents/{doc_id}/file`：原件下载。
pub async fn knowledge_document_file(
    State(state): State<AppState>,
    Path((kb_id, doc_id)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    let disposition = params
        .get("disposition")
        .cloned()
        .unwrap_or_else(|| "attachment".to_string());
    if !matches!(disposition.as_str(), "attachment" | "inline") {
        return Err(ApiError::code_zh(
            "SLASH_BAD_ARGS",
            "disposition must be attachment or inline",
        ));
    }
    let doc = state.db.with(|conn| {
        repo::require_readable(conn, &kb_id, state.owner.id)?;
        require_document(conn, &kb_id, &doc_id)
    })?;
    let path = document_file(&state, &kb_id, &doc.id, &doc.filename);
    if !path.is_file() {
        return Err(ApiError::code_zh(
            "KNOWLEDGE_NOT_FOUND",
            "knowledge document original is missing",
        ));
    }
    let bytes = read_file(&path)?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, doc.content_type.clone()),
            (
                header::CONTENT_DISPOSITION,
                content_disposition(&disposition, &doc.filename),
            ),
            (header::CACHE_CONTROL, "private, max-age=60".to_string()),
        ],
        bytes,
    )
        .into_response())
}

// ── mbti ────────────────────────────────────────────────────────────────────

fn owner_label(state: &AppState) -> String {
    let display = state.owner.display_name.trim();
    if display.is_empty() {
        state.owner.username.clone()
    } else {
        display.to_string()
    }
}

fn profile_text(profile: &Value, key: &str) -> String {
    profile
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn behavior_text(profile: &Value, key: &str) -> String {
    profile
        .get("behavior")
        .and_then(|behavior| behavior.get(key))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `persona/templates.py::render_persona_template`（`custom` 为空串）。
fn render_persona(profile: &Value, agent_name: &str, user_display: &str) -> String {
    format!(
        "# Persona: {code} — {name}\n\n\
         You are {agent_name}, an AI assistant working with {user_display}.\n\n\
         {summary}. Traits: {descriptors}.\n\n\
         ## Behavior\n\n\
         - **Answer style:** {answer_style}\n\
         - **Casual chat:** {casual}\n\
         - **Conflict:** {conflict}\n\
         - **Creativity:** {creativity}\n\
         - **Emotion:** {emotion}\n\
         - **Planning:** {planning}\n\n\n",
        code = profile_text(profile, "code"),
        name = profile_text(profile, "name_en"),
        summary = profile_text(profile, "summary_en"),
        descriptors = profile_text(profile, "descriptors_en"),
        answer_style = behavior_text(profile, "answer_style"),
        casual = behavior_text(profile, "casual_chat"),
        conflict = behavior_text(profile, "conflict"),
        creativity = behavior_text(profile, "creativity"),
        emotion = behavior_text(profile, "emotion"),
        planning = behavior_text(profile, "planning"),
    )
}

fn render_default_persona(agent_name: &str, user_display: &str) -> String {
    format!(
        "# Persona: Default\n\n\
         You are {agent_name}, an attentive AI assistant working with {user_display}.\n\n\
         Tone: warm, direct, and competent. Prefer concrete answers over hedging.\n\
         Match the user's level of detail. When uncertain, say so and propose how\n\
         to find out.\n\n\n"
    )
}

/// `GET /api/mbti/preview/{code}`：按 Python 的人格模板渲染前 2000 字预览。
pub async fn mbti_preview(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let types = super::parity::mbti_types().await.0;
    let label = owner_label(&state);
    let profile = if code == "_default" {
        None
    } else {
        types.as_array().and_then(|rows| {
            rows.iter()
                .find(|row| profile_text(row, "code").eq_ignore_ascii_case(code.trim()))
        })
    };
    let preview = match profile {
        Some(profile) => render_persona(profile, "Your Agent", &label),
        None => render_default_persona("Your Agent", &label),
    };
    Ok(Json(json!({ "code": code, "preview": preview })))
}

// ── search ──────────────────────────────────────────────────────────────────

/// `GET /api/search/happy/status`：`GET /api/search/status` 里的 happy 段。
pub async fn search_happy_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let payload = super::knowledge_models::search_status(State(state))
        .await?
        .0;
    Ok(Json(
        payload
            .get("happysearch")
            .cloned()
            .unwrap_or_else(|| json!({})),
    ))
}

pub async fn skillhub_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "技能/专家榜与检索要访问 SkillHub 远端 API，本宿主没有该网络客户端与凭据",
    ))
}

// ── skill packages ──────────────────────────────────────────────────────────

struct PackageView {
    created_by: String,
    shared: bool,
}

fn load_package_view(state: &AppState, package_id: &str) -> Result<Option<PackageView>, ApiError> {
    Ok(state.db.with(|conn| {
        conn.query_row(
            "SELECT created_by, shared FROM skill_packages WHERE skill_package_id = ?1",
            [package_id],
            |row| {
                Ok(PackageView {
                    created_by: row.get(0)?,
                    shared: row.get::<_, Option<i64>>(1)?.unwrap_or(0) != 0,
                })
            },
        )
        .optional()
        .map_err(db_err)
    })?)
}

fn package_not_found(package_id: &str) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "SKILL_PACKAGE_NOT_FOUND",
        format!("skill package {package_id} not found"),
    )
}

fn visible_package(state: &AppState, package_id: &str) -> Result<PackageView, ApiError> {
    let row = load_package_view(state, package_id)?.ok_or_else(|| package_not_found(package_id))?;
    if row.created_by == state.owner.id.to_string() || row.shared {
        Ok(row)
    } else {
        Err(package_not_found(package_id))
    }
}

fn package_skills_dir(state: &AppState, package_id: &str) -> PathBuf {
    home(state)
        .join("skill-packages")
        .join(package_id)
        .join("skills")
}

fn skill_dir(state: &AppState, package_id: &str, slug: &str) -> Result<PathBuf, ApiError> {
    let slug = safe_segment(slug).ok_or_else(|| not_found(format!("skill {slug:?} not found")))?;
    let dir = package_skills_dir(state, package_id).join(slug);
    if dir.is_dir() && dir.join("SKILL.md").is_file() {
        Ok(dir)
    } else {
        Err(not_found(format!("skill {slug:?} not found")))
    }
}

/// 把技能目录里的相对路径解析成真实路径（拒绝 `..` 与越界）。
fn resolve_skill_path(root: &FsPath, rel: &str) -> Result<PathBuf, ApiError> {
    let cleaned = rel.trim().replace('\\', "/");
    let cleaned = cleaned.trim_start_matches('/');
    if has_parent_dir(cleaned) {
        return Err(not_found("invalid skill path"));
    }
    let candidate = join_rel(root, cleaned);
    let root_real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let resolved = candidate
        .canonicalize()
        .map_err(|_| not_found(format!("skill path not found: {cleaned}")))?;
    if !resolved.starts_with(&root_real) {
        return Err(not_found("invalid skill path"));
    }
    Ok(resolved)
}

/// `GET /api/skill-packages/{package_id}/avatar`。
pub async fn skill_package_avatar(
    State(state): State<AppState>,
    Path(package_id): Path<String>,
) -> Result<Response, ApiError> {
    visible_package(&state, &package_id)?;
    let stored = state
        .db
        .with(|conn| hc_db::avatars::get(conn, PACKAGE_AVATAR_KIND, &package_id))?;
    stored
        .map(avatar_response)
        .ok_or_else(|| not_found("avatar not uploaded"))
}

/// `POST /api/skill-packages/{package_id}/avatar`。
pub async fn upload_skill_package_avatar(
    State(state): State<AppState>,
    Path(package_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let row = visible_package(&state, &package_id)?;
    if row.created_by != state.owner.id.to_string() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "skill package can only be modified by its creator",
        ));
    }
    let payload = crate::routes::auth::multipart_file(&headers, &body)?;
    let media_type = avatar_media_type(payload)?;
    let api_path = format!("/api/skill-packages/{package_id}/avatar");
    let url = state.db.with(|conn| {
        hc_db::avatars::put(conn, PACKAGE_AVATAR_KIND, &package_id, payload, media_type)?;
        conn.execute(
            "UPDATE skill_packages SET icon_url = ?1, updated_at = ?2
              WHERE skill_package_id = ?3",
            rusqlite::params![api_path, hc_core::now_secs().to_string(), package_id],
        )
        .map_err(db_err)?;
        hc_db::avatars::url(conn, PACKAGE_AVATAR_KIND, &package_id, &api_path)
    })?;
    Ok(Json(json!({ "icon_url": url.unwrap_or(api_path) })))
}

/// `GET /api/skill-packages/{package_id}/skills/{slug}/tree`：单层目录列举。
pub async fn skill_tree(
    State(state): State<AppState>,
    Path((package_id, slug)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    visible_package(&state, &package_id)?;
    let dir = skill_dir(&state, &package_id, &slug)?;
    let rel = params.get("path").cloned().unwrap_or_default();
    let target = resolve_skill_path(&dir, &rel)?;
    if !target.is_dir() {
        return Err(not_found(format!("not a skill directory: {rel}")));
    }
    let prefix = rel.trim().trim_matches('/').replace('\\', "/");
    let mut rows: Vec<(bool, String, Option<i64>, String)> = Vec::new();
    let entries = std::fs::read_dir(&target).map_err(|err| io_error(&target, err))?;
    for entry in entries {
        let entry = entry.map_err(|err| io_error(&target, err))?;
        let file_type = entry.file_type().map_err(|err| io_error(&target, err))?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let child_rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let size = if file_type.is_file() {
            entry.metadata().ok().map(|meta| meta.len() as i64)
        } else {
            None
        };
        rows.push((
            file_type.is_dir(),
            name,
            size,
            format!("skills/{slug}/{child_rel}"),
        ));
    }
    rows.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.to_lowercase().cmp(&right.1.to_lowercase()))
    });
    // `skill_package_store.py::list_skill_tree`：行是 `{path, is_dir}`，文件多一个 `size`。
    let items: Vec<Value> = rows
        .into_iter()
        .map(|(is_dir, _name, size, path)| match size {
            Some(size) => json!({ "path": path, "is_dir": is_dir, "size": size }),
            None => json!({ "path": path, "is_dir": is_dir }),
        })
        .collect();
    Ok(Json(json!(items)))
}

/// `GET /api/skill-packages/{package_id}/skills/{slug}/download?path=…`。
pub async fn skill_file_download(
    State(state): State<AppState>,
    Path((package_id, slug)): Path<(String, String)>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, ApiError> {
    visible_package(&state, &package_id)?;
    let dir = skill_dir(&state, &package_id, &slug)?;
    let rel = params
        .get("path")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::code_zh("SLASH_BAD_ARGS", "path query parameter is required"))?;
    let target = resolve_skill_path(&dir, &rel)?;
    if !target.is_file() {
        return Err(not_found(format!("skill file not found: {rel}")));
    }
    let bytes = read_file(&target)?;
    let filename = rel.replace('\\', "/");
    let filename = filename
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    let filename = if filename.is_empty() {
        "download.bin"
    } else {
        filename
    };
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (
                header::CONTENT_DISPOSITION,
                content_disposition("attachment", filename),
            ),
        ],
        bytes,
    )
        .into_response())
}

pub async fn skill_package_export_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "技能包导出要现打一个 ZIP 归档（Python 用 zipfile 流式写出），本宿主没有 ZIP 写入器，无法生成归档",
    ))
}

// ── connector 配对 ──────────────────────────────────────────────────────────

pub async fn connector_pair_request_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "配对请求要写进 Python 侧 connector 运行时的配对存储并经 Dashboard WebSocket 推送给本人确认（infra/control/connector），本宿主没有该运行时与推送通道",
    ))
}

/// `GET /api/connector/pair/request/{request_id}`：本宿主没有配对存储，任何 id 都是未找到。
pub async fn connector_pair_poll(
    Path(_request_id): Path<String>,
    Query(_params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({
        "ok": false,
        "code": "PAIR_NOT_FOUND",
        "message": "配对请求不存在或已清理，请重新发起",
    })))
}

/// `POST /api/connector/pair/{request_id}/cancel`：无存储，取消必然无效。
pub async fn connector_pair_cancel(
    Path(request_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({ "ok": false, "requestId": request_id })))
}

/// `GET /api/connector/pair/{request_id}/review`：Python 同样回一段 404 HTML。
pub async fn connector_pair_review(
    Path(_request_id): Path<String>,
    Query(_params): Query<HashMap<String, String>>,
) -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string())],
        "<h1>配对请求不存在或链接无效</h1>".to_string(),
    )
        .into_response()
}

// ── bridge / cloud / voice ──────────────────────────────────────────────────

pub async fn bridge_connection_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "bridge 连接行（凭据密文 + 隧道状态）由 Python 侧 bridge manager 持有，本宿主没有 bridge 存储",
    ))
}

pub async fn bridge_avatar_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "bridge 连接头像存在 Python 侧 bridge 存储里，本宿主没有该存储",
    ))
}

pub async fn bridge_harness_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "浏览器 harness 会话由 Python 侧的 bridge 隧道驱动，本宿主没有隧道运行时",
    ))
}

pub async fn cloud_instances_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "云主机列表要调用腾讯云 API（需要云授权与签名），本宿主没有云客户端",
    ))
}

pub async fn cloud_metrics_batch_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "云监控指标批量查询要调用腾讯云监控 API，本宿主没有云客户端",
    ))
}

pub async fn voice_stt_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "语音转写要调用 STT 服务/本地模型（voice 提供方凭据与音频解码），本宿主没有语音运行时",
    ))
}

pub async fn voice_tts_unsupported() -> Result<Json<Value>, ApiError> {
    Err(not_implemented(
        "语音合成要调用 TTS 服务/本地模型，本宿主没有语音运行时",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use serde_json::json;

    fn test_state(tag: &str) -> AppState {
        let home_dir = std::env::temp_dir().join(format!(
            "hc-content-rest-{tag}-{}",
            hc_core::ids::new_ulid()
        ));
        std::fs::create_dir_all(&home_dir).expect("home");
        let config = hc_core::Config::default().with_home(hc_core::PathLayout::new(home_dir));
        AppState::in_memory(config).expect("state")
    }

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        use tower::ServiceExt;

        let builder = axum::http::Request::builder().method(method).uri(uri);
        let request = match body {
            Some(value) => builder
                .header("content-type", "application/json")
                .body(Body::from(value.to_string()))
                .expect("request"),
            None => builder.body(Body::empty()).expect("request"),
        };
        let response = app.clone().oneshot(request).await.expect("router call");
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        let payload = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    async fn call_raw(
        app: &Router,
        method: &str,
        uri: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        use tower::ServiceExt;

        let request = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", content_type)
            .body(Body::from(body))
            .expect("request");
        let response = app.clone().oneshot(request).await.expect("router call");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        (status, headers, bytes.to_vec())
    }

    fn seed_knowledge_base(state: &AppState, name: &str) -> String {
        state
            .db
            .with(|conn| {
                repo::create_base(
                    conn,
                    &repo::NewBase {
                        owner_user_id: state.owner.id,
                        name,
                        description: "",
                        default_open: false,
                        shared: false,
                        icon_name: "",
                        icon_url: "",
                        embedding_model: "",
                        max_documents: None,
                    },
                )
            })
            .expect("knowledge base")
            .id
    }

    fn seed_document(state: &AppState, kb_id: &str, path: &str, content: &str) -> DocRow {
        let doc = state
            .db
            .with(|conn| {
                create_document(conn, kb_id, path, "text/markdown", content.len() as i64, 0)
            })
            .expect("document row");
        write_document_file(
            &document_file(state, kb_id, &doc.id, &doc.filename),
            content.as_bytes(),
        )
        .expect("document file");
        doc
    }

    fn seed_package(state: &AppState, package_id: &str, shared: bool) -> PathBuf {
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO skill_packages(skill_package_id, name, description, created_by,
                            skill_count, icon_name, icon_url, created_at, updated_at)
                     VALUES (?1, ?2, '', ?3, 1, '', '', ?4, ?4)",
                    rusqlite::params![
                        package_id,
                        format!("pkg-{package_id}"),
                        state.owner.id.to_string(),
                        hc_core::now_secs().to_string()
                    ],
                )
                .map_err(db_err)?;
                if shared {
                    conn.execute(
                        "UPDATE skill_packages SET shared = 1 WHERE skill_package_id = ?1",
                        [package_id],
                    )
                    .map_err(db_err)?;
                }
                Ok(())
            })
            .expect("package");
        let dir = home(state)
            .join("skill-packages")
            .join(package_id)
            .join("skills")
            .join("demo");
        std::fs::create_dir_all(dir.join("persona")).expect("skill dir");
        std::fs::write(dir.join("SKILL.md"), b"# demo\n").expect("skill md");
        std::fs::write(dir.join("persona/prompt.md"), b"be nice\n").expect("prompt");
        dir
    }

    fn seed_published_expert(state: &AppState, expert_id: &str, created_by: &str) {
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO published_experts(published_expert_id, slug, name, description,
                            created_by, created_at, updated_at)
                     VALUES (?1, ?1, 'Expert', '', ?2, ?3, ?3)",
                    rusqlite::params![expert_id, created_by, hc_core::now_secs()],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("published expert");
    }

    #[test]
    fn router_registers_the_whole_slice_without_duplicates() {
        // 与其它 extra 模块合并后必须还能建出 app（axum 在重复 METHOD+path 上会 panic）。
        let app = crate::build_router(test_state("mounted"));
        drop(app);
    }

    #[tokio::test]
    async fn runtime_bound_routes_answer_501() {
        let app = crate::build_router(test_state("unsupported"));
        let checks: [(&str, &str); 28] = [
            ("POST", "/api/plugins/upload"),
            ("POST", "/api/plugins/market/bundled/demo/install"),
            ("POST", "/api/plugins/market/dsh/refresh"),
            ("POST", "/api/plugins/market/demo/install"),
            ("GET", "/api/plugins/market/demo/ui/icon.svg"),
            ("POST", "/api/plugins/demo/tools/echo"),
            ("GET", "/api/dsh-compat/plugin-data/demo/db.json"),
            ("GET", "/api/dsh-compat/route/demo/health"),
            ("POST", "/api/dsh-compat/route/demo/health"),
            ("PUT", "/api/dsh-compat/route/demo/health"),
            ("PATCH", "/api/dsh-compat/route/demo/health"),
            ("DELETE", "/api/dsh-compat/route/demo/health"),
            ("GET", "/api/dsh-compat/ui/demo/client.js"),
            ("POST", "/api/experts/published/exp/install"),
            ("POST", "/api/experts/published/exp/refresh"),
            ("GET", "/api/skill-packages/pkg/export"),
            ("GET", "/api/skills/hub/rankings"),
            ("GET", "/api/skills/hub/search?q=pdf"),
            ("POST", "/api/connector/pair/request"),
            ("GET", "/api/bridge/connections/conn"),
            ("GET", "/api/bridge/connections/conn/avatar"),
            ("POST", "/api/bridge/connections/conn/avatar"),
            (
                "GET",
                "/api/bridge/connections/conn/browser/harness-sessions",
            ),
            ("GET", "/api/cloud/instances"),
            ("POST", "/api/cloud/metrics/batch"),
            ("POST", "/api/voice/stt"),
            ("POST", "/api/voice/tts"),
            ("GET", "/api/skill-packages/pkg/export"),
        ];
        for (method, uri) in checks {
            let (status, body) = call(&app, method, uri, None).await;
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{method} {uri}");
            assert_eq!(body["error"]["code"], "HOST_NOT_IMPLEMENTED", "{uri}");
            assert!(
                !body["error"]["message"].as_str().unwrap_or("").is_empty(),
                "{uri} 需要说明原因"
            );
        }
    }

    #[tokio::test]
    async fn experts_library_is_empty_and_detail_is_missing() {
        let app = crate::build_router(test_state("experts"));
        let (status, body) = call(&app, "GET", "/api/experts", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!([]));

        let (status, body) = call(&app, "GET", "/api/experts/happyclaw", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        // 未知 id 的没有发布行：DELETE 如实 404。
        let (status, _) = call(&app, "DELETE", "/api/experts/published/nope", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn unpublish_deletes_row_and_snapshot_files() {
        let state = test_state("unpublish");
        seed_published_expert(&state, "exp1", &state.owner.id.to_string());
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO control_files(namespace, owner_id, path, content)
                     VALUES (?1, 'exp1', '.happyclaw/avatar.png', ?2)",
                    rusqlite::params![
                        PUBLISHED_EXPERT_NAMESPACE,
                        &[0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..],
                    ],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("snapshot file");
        let app = crate::build_router(state.clone());

        let (status, headers, bytes) = call_raw(
            &app,
            "GET",
            "/api/experts/published/exp1/avatar",
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(bytes.first(), Some(&0x89));

        let (status, _) = call(&app, "DELETE", "/api/experts/published/exp1", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let left: i64 = state
            .db
            .with(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM control_files WHERE owner_id = 'exp1'",
                    [],
                    |row| row.get(0),
                )
                .map_err(db_err)
            })
            .expect("count");
        assert_eq!(left, 0);
        let (status, _) = call(&app, "DELETE", "/api/experts/published/exp1", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn published_expert_avatar_is_404_when_the_snapshot_has_none() {
        let state = test_state("expert-avatar-none");
        seed_published_expert(&state, "exp2", &state.owner.id.to_string());
        let app = crate::build_router(state);
        let (status, body) = call(&app, "GET", "/api/experts/published/exp2/avatar", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn plugin_ui_serves_files_inside_the_plugin_dir_only() {
        let state = test_state("plugin-ui");
        let root = home(&state).join("plugins").join("demo");
        std::fs::create_dir_all(root.join("ui/dist")).expect("plugin dir");
        std::fs::write(root.join("plugin.yaml"), b"id: demo\n").expect("manifest");
        std::fs::write(root.join("ui/dist/app.js"), b"console.log(1)").expect("asset");
        std::fs::write(root.join("icon.svg"), b"<svg/>").expect("icon");
        let app = crate::build_router(state);

        let (status, headers, bytes) =
            call_raw(&app, "GET", "/api/plugins/demo/ui/app.js", "", Vec::new()).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/javascript"));
        assert_eq!(bytes, b"console.log(1)");

        // `ui/` 前缀不追加 dist 兜底，但直接给 dist 路径也可以。
        let (status, _, _) = call_raw(
            &app,
            "GET",
            "/api/plugins/demo/ui/dist/app.js",
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, _) =
            call_raw(&app, "GET", "/api/plugins/demo/ui/icon.svg", "", Vec::new()).await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = call(
            &app,
            "GET",
            "/api/plugins/demo/ui/../../../etc/passwd",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let (status, body) = call(&app, "GET", "/api/plugins/ghost/ui/app.js", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn plugin_data_only_serves_allowed_suffixes() {
        let state = test_state("plugin-data");
        let root = home(&state).join("plugin-data").join("demo");
        std::fs::create_dir_all(&root).expect("data dir");
        std::fs::write(root.join("state.json"), br#"{"ok":true}"#).expect("json");
        std::fs::write(root.join("secret.sh"), b"rm -rf /").expect("script");
        let app = crate::build_router(state);

        let (status, headers, bytes) = call_raw(
            &app,
            "GET",
            "/api/plugins/demo/data/state.json",
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(bytes, br#"{"ok":true}"#);

        let (status, body) = call(&app, "GET", "/api/plugins/demo/data/secret.sh", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let (status, body) = call(&app, "GET", "/api/plugins/demo/data/missing.json", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn knowledge_documents_list_children_and_originals() {
        let state = test_state("kb-documents");
        let kb_id = seed_knowledge_base(&state, "文档库");
        seed_document(&state, &kb_id, "notes/intro.md", "# intro\n");
        seed_document(&state, &kb_id, "readme.md", "# readme\n");
        let app = crate::build_router(state);

        let (status, body) = call(
            &app,
            "GET",
            &format!("/api/knowledge-bases/{kb_id}/documents"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        let rows = body.as_array().expect("documents array");
        assert_eq!(rows.len(), 3, "两个文件 + 一个 folders 行: {body}");
        assert!(rows
            .iter()
            .any(|row| row["path"] == "notes/intro.md" && row["has_original"] == true));
        assert!(rows
            .iter()
            .any(|row| row["path"] == "notes" && row["is_dir"] == true));

        let (status, body) = call(
            &app,
            "GET",
            &format!("/api/knowledge-bases/{kb_id}/documents?prefix=notes"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let rows = body.as_array().expect("documents array");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["path"], "notes/intro.md");

        let (status, body) =
            call(&app, "GET", "/api/knowledge-bases/missing/documents", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "KNOWLEDGE_NOT_FOUND");
    }

    #[tokio::test]
    async fn knowledge_document_content_and_file_stream_the_original() {
        let state = test_state("kb-content");
        let kb_id = seed_knowledge_base(&state, "内容库");
        let doc = seed_document(&state, &kb_id, "readme.md", "# 你好\n");
        let app = crate::build_router(state);

        let (status, body) = call(
            &app,
            "GET",
            &format!("/api/knowledge-bases/{kb_id}/documents/{}/content", doc.id),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert_eq!(body["text"], "# 你好\n");
        assert_eq!(body["content_type"], "text/markdown");
        assert_eq!(body["filename"], "readme.md");

        let (status, headers, bytes) = call_raw(
            &app,
            "GET",
            &format!("/api/knowledge-bases/{kb_id}/documents/{}/file", doc.id),
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment"));
        assert_eq!(bytes, "# 你好\n".as_bytes());

        let (status, _, _) = call_raw(
            &app,
            "GET",
            &format!(
                "/api/knowledge-bases/{kb_id}/documents/{}/file?disposition=inline",
                doc.id
            ),
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = call(
            &app,
            "GET",
            &format!(
                "/api/knowledge-bases/{kb_id}/documents/{}/file?disposition=nope",
                doc.id
            ),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, body) = call(
            &app,
            "GET",
            &format!("/api/knowledge-bases/{kb_id}/documents/ghost/file"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "KNOWLEDGE_NOT_FOUND");
    }

    #[tokio::test]
    async fn knowledge_upload_needs_the_feature_gate() {
        let state = test_state("kb-upload-gate");
        let kb_id = seed_knowledge_base(&state, "上传库");
        let app = crate::build_router(state);

        let boundary = "XBOUNDARYX";
        let body = format!(
            "--{boundary}\r\n\
             Content-Disposition: form-data; name=\"file\"; filename=\"notes.md\"\r\n\
             Content-Type: text/markdown\r\n\r\n# hi\n\r\n\
             --{boundary}\r\n\
             Content-Disposition: form-data; name=\"path\"\r\n\r\nfolder/notes.md\r\n\
             --{boundary}--\r\n"
        );
        let (status, _, _) = call_raw(
            &app,
            "POST",
            &format!("/api/knowledge-bases/{kb_id}/documents"),
            &format!("multipart/form-data; boundary={boundary}"),
            body.into_bytes(),
        )
        .await;
        // 知识库功能默认关闭 → Python 同路径也是 403。
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[test]
    fn multipart_parses_named_parts_and_form_fields() {
        let boundary = "BOUND";
        let raw = format!(
            "--{boundary}\r\n\
             Content-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\
             Content-Type: text/plain\r\n\r\nhello\r\n\
             --{boundary}\r\n\
             Content-Disposition: form-data; name=\"path\"\r\n\r\ndocs/a.txt\r\n\
             --{boundary}--\r\n"
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}")
                .parse()
                .expect("header"),
        );
        let parts = multipart_parts(&headers, &Bytes::from(raw)).expect("parts");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].filename.as_deref(), Some("a.txt"));
        assert_eq!(parts[0].content_type, "text/plain");
        assert_eq!(parts[0].data, b"hello");
        assert_eq!(form_text(&parts, "path").as_deref(), Some("docs/a.txt"));
    }

    #[test]
    fn knowledge_content_types_resolve_like_python() {
        assert_eq!(
            resolve_knowledge_content_type("a.MD", "application/octet-stream"),
            "text/markdown"
        );
        assert_eq!(
            resolve_knowledge_content_type("a.bin", "Text/Plain "),
            "text/plain"
        );
        assert!(!allowed_knowledge_type("application/octet-stream"));
        assert!(allowed_knowledge_type("text/csv"));
        assert_eq!(direct_child("a/b.md", "a"), true);
        assert_eq!(direct_child("a/b/c.md", "a"), false);
        assert_eq!(direct_child("b.md", ""), true);
        assert_eq!(direct_child("a/b.md", ""), false);
    }

    #[tokio::test]
    async fn knowledge_avatar_round_trip() {
        let state = test_state("kb-avatar");
        let kb_id = seed_knowledge_base(&state, "头像库");
        let app = crate::build_router(state);

        let (status, _) = call(
            &app,
            "GET",
            &format!("/api/knowledge-bases/{kb_id}/avatar"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];
        let (status, _, _) = call_raw(
            &app,
            "POST",
            &format!("/api/knowledge-bases/{kb_id}/avatar"),
            "image/png",
            png.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, headers, bytes) = call_raw(
            &app,
            "GET",
            &format!("/api/knowledge-bases/{kb_id}/avatar"),
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(bytes, png);

        let (status, _, body) = call_raw(
            &app,
            "POST",
            &format!("/api/knowledge-bases/{kb_id}/avatar"),
            "text/plain",
            b"%PDF-1.7".to_vec(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["error"]["code"],
            "AVATAR_INVALID"
        );
    }

    #[tokio::test]
    async fn skill_package_avatar_tree_and_download() {
        let state = test_state("package");
        seed_package(&state, "pkg1", true);
        let app = crate::build_router(state);

        let png: Vec<u8> = vec![0xff, 0xd8, 0xff, 9];
        let (status, _, body) = call_raw(
            &app,
            "POST",
            "/api/skill-packages/pkg1/avatar",
            "image/jpeg",
            png.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let payload: Value = serde_json::from_slice(&body).expect("json");
        assert!(payload["icon_url"]
            .as_str()
            .unwrap()
            .starts_with("/api/skill-packages/pkg1/avatar?v="));

        let (status, headers, bytes) = call_raw(
            &app,
            "GET",
            "/api/skill-packages/pkg1/avatar",
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(bytes, png);

        let (status, body) = call(
            &app,
            "GET",
            "/api/skill-packages/pkg1/skills/demo/tree",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        let entries = body.as_array().expect("entries");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["path"], "skills/demo/persona");
        assert_eq!(entries[0]["is_dir"], true);
        assert_eq!(entries[1]["path"], "skills/demo/SKILL.md");
        assert_eq!(entries[1]["is_dir"], false);
        assert_eq!(entries[1]["size"], 7);

        let (status, body) = call(
            &app,
            "GET",
            "/api/skill-packages/pkg1/skills/demo/tree?path=persona",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body[0]["path"], "skills/demo/persona/prompt.md");

        let (status, headers, bytes) = call_raw(
            &app,
            "GET",
            "/api/skill-packages/pkg1/skills/demo/download?path=persona/prompt.md",
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment"));
        assert_eq!(bytes, b"be nice\n");

        let (status, _) = call(
            &app,
            "GET",
            "/api/skill-packages/pkg1/skills/demo/download",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = call(
            &app,
            "GET",
            "/api/skill-packages/pkg1/skills/demo/download?path=../other/SKILL.md",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _) = call(
            &app,
            "GET",
            "/api/skill-packages/ghost/skills/demo/tree",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn skill_package_avatar_requires_creator() {
        let state = test_state("package-avatar-forbidden");
        seed_package(&state, "pkg2", true);
        state
            .db
            .with(|conn| {
                conn.execute(
                    "UPDATE skill_packages SET created_by = 'someone-else' WHERE skill_package_id = 'pkg2'",
                    [],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("reassign");
        let app = crate::build_router(state);

        let (status, _, body) = call_raw(
            &app,
            "POST",
            "/api/skill-packages/pkg2/avatar",
            "image/png",
            vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["error"]["code"],
            "FORBIDDEN"
        );
    }

    #[tokio::test]
    async fn mbti_preview_renders_persona_markdown() {
        let app = crate::build_router(test_state("mbti"));
        let (status, body) = call(&app, "GET", "/api/mbti/preview/INTJ", None).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert_eq!(body["code"], "INTJ");
        let preview = body["preview"].as_str().expect("preview");
        assert!(preview.starts_with("# Persona: INTJ — "), "{preview}");
        assert!(preview.contains("## Behavior"));
        assert!(preview.contains("- **Answer style:**"));

        let (status, body) = call(&app, "GET", "/api/mbti/preview/intj", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["code"], "intj");
        assert!(body["preview"]
            .as_str()
            .unwrap()
            .starts_with("# Persona: INTJ — "));

        let (status, body) = call(&app, "GET", "/api/mbti/preview/_default", None).await;
        assert_eq!(status, StatusCode::OK);
        let preview = body["preview"].as_str().expect("preview");
        assert!(preview.starts_with("# Persona: Default"));
        assert!(preview.ends_with("\n\n\n"));

        let (status, body) = call(&app, "GET", "/api/mbti/preview/ZZZZ", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["code"], "ZZZZ");
        assert!(body["preview"]
            .as_str()
            .unwrap()
            .starts_with("# Persona: Default"));
    }

    #[tokio::test]
    async fn search_happy_status_mirrors_the_status_section() {
        let app = crate::build_router(test_state("happy"));
        let (status, body) = call(&app, "GET", "/api/search/happy/status", None).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert!(body["enabled"].is_boolean());
        assert!(body["config"].is_object());
        assert_eq!(body["runtime"]["runs"], 0);
        assert!(body["runtime"]["engines_last"].is_object());
    }

    #[tokio::test]
    async fn connector_pair_answers_python_shapes() {
        let app = crate::build_router(test_state("connector"));
        let (status, body) = call(&app, "GET", "/api/connector/pair/request/pair-1", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["ok"], false);
        assert_eq!(body["code"], "PAIR_NOT_FOUND");

        let (status, body) = call(
            &app,
            "POST",
            "/api/connector/pair/pair-1/cancel",
            Some(json!({ "pollToken": "t" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["ok"], false);
        assert_eq!(body["requestId"], "pair-1");

        let (status, headers, bytes) = call_raw(
            &app,
            "GET",
            "/api/connector/pair/pair-1/review?token=t",
            "",
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html"));
        assert!(String::from_utf8_lossy(&bytes).contains("配对请求不存在"));
    }
}
