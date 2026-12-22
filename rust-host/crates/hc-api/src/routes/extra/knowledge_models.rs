//! 知识库/模型周边：embedding 与 OCR 选项、ONNX 目录与状态、Ollama、语音、搜索状态、
//! 登录相关设置（captcha / webauthn / decision / search-source）以及文本辅助。
//!
//! 本宿主**没有** ONNX / fastembed 运行时，不探测 Ollama 守护进程，也不调用模型做
//! 文本改写。因此这里的读取一律返回 Python 宿主同一路径在"没有运行时"时的真实状态：
//!
//! * ONNX 目录来自 `onnx_catalog.py` 的静态表（fastembed 不可用时 Python 用的也是
//!   这张表），但 `downloaded` 恒为 false、`local_models` 恒为空、`deps_available`
//!   恒为 false，下载进度恒为 `idle` —— 不伪造已下载模型，也不伪造下载进度。
//! * `GET /api/ollama-models` 返回空数组：本宿主不探测 Ollama，不会编造模型行。
//! * `POST /api/text/assist` 需要 harness 的模型调用，返回 `HOST_NOT_IMPLEMENTED`，
//!   不做无模型的假补全。
//! * 设置类读取只读 `settings` KV 与环境变量。`decision_api_key*` 与 captcha 的
//!   `secret_enc` 是 Fernet 密文，本宿主没有解密能力，只能报告密文是否存在。

use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use rusqlite::OptionalExtension;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/knowledge-bases/embedding-options",
            get(embedding_options),
        )
        .route("/api/knowledge-bases/ocr-options", get(ocr_options))
        .route(
            "/api/knowledge-bases/onnx-download-status",
            get(knowledge_onnx_download_status),
        )
        .route("/api/onnx-models/status", get(onnx_status))
        .route("/api/onnx-models/catalog", get(onnx_catalog))
        .route(
            "/api/onnx-models/download-status",
            get(onnx_download_status),
        )
        .route("/api/ollama-models", get(ollama_models))
        .route("/api/ollama-models/service", get(ollama_service))
        .route("/api/voice/presets", get(voice_presets))
        .route("/api/voice/providers", get(voice_providers))
        .route("/api/admin/voice/providers", get(voice_providers))
        .route("/api/search/status", get(search_status))
        .route("/api/settings/captcha", get(settings_captcha))
        .route("/api/settings/webauthn", get(settings_webauthn))
        .route("/api/settings/search-source", get(settings_search_source))
        .route("/api/settings/decision", get(settings_decision))
        .route("/api/text/assist", post(text_assist))
}

// ── 通用小工具 ──────────────────────────────────────────────────────────────

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

fn setting(state: &AppState, key: &str) -> Option<String> {
    state
        .db
        .with(|conn| hc_db::settings::get(conn, key))
        .ok()
        .flatten()
}

/// `settings` 里的一行 JSON 对象（坏数据按"没有配置"处理，与 Python 一致）。
fn setting_json(state: &AppState, key: &str) -> Option<Map<String, Value>> {
    let raw = setting(state, key)?;
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|value| value.as_object().cloned())
}

fn env_text(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// `_bool`：只有 `1/true/yes/on` 算开。
fn truthy(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn env_truthy(key: &str) -> bool {
    std::env::var(key)
        .ok()
        .map(|raw| truthy(&raw))
        .unwrap_or(false)
}

fn env_f64(key: &str, default: f64) -> f64 {
    env_text(key)
        .and_then(|raw| raw.parse::<f64>().ok())
        .unwrap_or(default)
}

fn env_i64(key: &str, default: i64) -> i64 {
    env_text(key)
        .and_then(|raw| raw.parse::<i64>().ok())
        .unwrap_or(default)
}

fn text_field(object: &Map<String, Value>, key: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

// ── ONNX 目录（`onnx_catalog.py` 的静态回退表） ─────────────────────────────

/// `ONNX_PRESET_MODEL_IDS`：Finnie Memory 默认推荐的三款。
const ONNX_PRESETS: [&str; 3] = [
    "BAAI/bge-small-zh-v1.5",
    "jinaai/jina-embeddings-v2-base-zh",
    "intfloat/multilingual-e5-large",
];

/// `onnx_catalog.py::_FALLBACK_SIZE_GB` / `_HF_SOURCE_FALLBACK` 的目录项。
///
/// 本宿主没有 fastembed，拿不到它列举的模型元数据，所以用的是 Python 在没有
/// fastembed 时同样会用的这张静态表。
struct CatalogEntry {
    id: &'static str,
    size_gb: f64,
    hf_source: Option<&'static str>,
    recommended: bool,
}

const ONNX_CATALOG: [CatalogEntry; 12] = [
    CatalogEntry {
        id: "BAAI/bge-small-zh-v1.5",
        size_gb: 0.09,
        hf_source: Some("Qdrant/bge-small-zh-v1.5"),
        recommended: true,
    },
    CatalogEntry {
        id: "jinaai/jina-embeddings-v2-base-zh",
        size_gb: 0.32,
        hf_source: None,
        recommended: true,
    },
    CatalogEntry {
        id: "intfloat/multilingual-e5-large",
        size_gb: 1.2,
        hf_source: Some("qdrant/multilingual-e5-large-onnx"),
        recommended: true,
    },
    CatalogEntry {
        id: "BAAI/bge-small-en-v1.5",
        size_gb: 0.13,
        hf_source: Some("qdrant/bge-small-en-v1.5-onnx-q"),
        recommended: false,
    },
    CatalogEntry {
        id: "BAAI/bge-base-en-v1.5",
        size_gb: 0.21,
        hf_source: Some("qdrant/bge-base-en-v1.5-onnx-q"),
        recommended: false,
    },
    CatalogEntry {
        id: "BAAI/bge-large-en-v1.5",
        size_gb: 0.53,
        hf_source: Some("qdrant/bge-large-en-v1.5-onnx"),
        recommended: false,
    },
    CatalogEntry {
        id: "jinaai/jina-embeddings-v2-base-en",
        size_gb: 0.32,
        hf_source: Some("xenova/jina-embeddings-v2-base-en"),
        recommended: false,
    },
    CatalogEntry {
        id: "jinaai/jina-embeddings-v2-small-en",
        size_gb: 0.13,
        hf_source: Some("xenova/jina-embeddings-v2-small-en"),
        recommended: false,
    },
    CatalogEntry {
        id: "sentence-transformers/all-MiniLM-L6-v2",
        size_gb: 0.09,
        hf_source: Some("qdrant/all-MiniLM-L6-v2-onnx"),
        recommended: false,
    },
    CatalogEntry {
        id: "sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2",
        size_gb: 0.12,
        hf_source: Some("qdrant/paraphrase-multilingual-MiniLM-L12-v2-onnx-Q"),
        recommended: false,
    },
    CatalogEntry {
        id: "thenlper/gte-base",
        size_gb: 0.22,
        hf_source: None,
        recommended: false,
    },
    CatalogEntry {
        id: "thenlper/gte-large",
        size_gb: 0.67,
        hf_source: Some("qdrant/gte-large-onnx"),
        recommended: false,
    },
];

const ONNX_SERVICE_KEY: &str = "onnx_local_service";

fn embedding_models_dir(state: &AppState) -> std::path::PathBuf {
    state.config.layout.root().join("embedding_models")
}

/// `OnnxDownloadState.to_dict()` 的空闲态。本宿主不会启动下载。
fn idle_download_state() -> Value {
    json!({
        "status": "idle",
        "progress": 0.0,
        "error": Value::Null,
        "model_name": "",
        "task_id": "",
    })
}

/// `OnnxCatalogItem`（`GET /api/onnx-models/catalog`）。
fn catalog_item(entry: &CatalogEntry) -> Value {
    json!({
        "id": entry.id,
        "name": entry.id,
        "recommended": entry.recommended,
        "downloaded": false,
        "size_gb": entry.size_gb,
        "hf_source": entry.hf_source,
    })
}

/// `_onnx_options_for_knowledge` 的一条：目录项 + `downloaded`。
fn knowledge_onnx_option(entry: &CatalogEntry) -> Value {
    json!({
        "id": entry.id,
        "name": entry.id,
        "recommended": entry.recommended,
        "size_gb": entry.size_gb,
        "hf_source": entry.hf_source,
        "downloaded": false,
    })
}

// ── provider 模型标记（`model_flags.py` 的最小镜像） ────────────────────────

const EMBEDDING_NAME_HINTS: [&str; 4] = ["embed", "bge-", "e5-", "gte-"];
const VISION_NAME_HINTS: [&str; 6] = ["-vl", "vision", "-image", "gpt-4o", "gpt-4.1", "claude-3"];

fn model_id(model: &Value) -> &str {
    model.get("id").and_then(Value::as_str).unwrap_or("")
}

fn model_name(model: &Value) -> String {
    model
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| model_id(model).trim().to_string())
}

fn is_rerank_model(model: &Value) -> bool {
    if let Some(task) = model.get("task").and_then(Value::as_str) {
        if task.trim().eq_ignore_ascii_case("rerank") {
            return true;
        }
    }
    model_id(model).to_ascii_lowercase().contains("rerank")
}

/// `is_embedding_model`：显式标记优先，再看命名约定，reranker 先排除。
fn is_embedding_model(model: &Value) -> bool {
    if model.get("embedding").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    if let Some(task) = model.get("task").and_then(Value::as_str) {
        if task.trim().eq_ignore_ascii_case("embedding") {
            return true;
        }
    }
    if is_rerank_model(model) {
        return false;
    }
    let id = model_id(model).to_ascii_lowercase();
    EMBEDDING_NAME_HINTS.iter().any(|hint| id.contains(hint))
}

/// `is_vision_model`：声明了 image 输入，或命中常见的多模态命名。
fn is_vision_model(model: &Value) -> bool {
    let declares_image = model
        .get("input")
        .and_then(Value::as_array)
        .map(|modalities| {
            modalities.iter().any(|modality| {
                modality
                    .as_str()
                    .map(|text| text.trim().eq_ignore_ascii_case("image"))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false);
    if declares_image {
        return true;
    }
    let id = model_id(model).to_ascii_lowercase();
    VISION_NAME_HINTS.iter().any(|hint| id.contains(hint))
}

/// `is_onnx_local_provider`：LocalServiceCard 建出来的本地 ONNX 预设行。
fn is_onnx_local_provider(row: &hc_db::providers::ProviderRow) -> bool {
    let key = row
        .api_key
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if key == "onnx" {
        return true;
    }
    matches!(
        row.name.trim().to_ascii_lowercase().as_str(),
        "onnx" | "onnx (local)"
    )
}

fn remote_embedding_options(rows: &[hc_db::providers::ProviderRow]) -> Vec<Value> {
    rows.iter()
        .filter(|row| !is_onnx_local_provider(row))
        .filter_map(|row| {
            let models: Vec<Value> = row
                .models()
                .iter()
                .filter(|model| !model_id(model).trim().is_empty() && is_embedding_model(model))
                .map(|model| json!({ "id": model_id(model).trim(), "name": model_name(model) }))
                .collect();
            if models.is_empty() {
                return None;
            }
            Some(json!({
                "provider_id": row.id.to_string(),
                "provider_name": row.name,
                "models": models,
            }))
        })
        .collect()
}

fn remote_ocr_options(rows: &[hc_db::providers::ProviderRow]) -> Vec<Value> {
    rows.iter()
        .filter(|row| {
            row.enabled
                && row
                    .api_key
                    .as_deref()
                    .map(|key| !key.trim().is_empty())
                    .unwrap_or(false)
                && row
                    .base_url
                    .as_deref()
                    .map(|url| !url.trim().is_empty())
                    .unwrap_or(false)
        })
        .filter_map(|row| {
            let models: Vec<Value> = row
                .models()
                .iter()
                .filter(|model| {
                    !model_id(model).trim().is_empty()
                        && hc_native::provider::chat_eligible(row, model)
                        && is_vision_model(model)
                })
                .map(|model| json!({ "id": model_id(model).trim(), "name": model_name(model) }))
                .collect();
            if models.is_empty() {
                return None;
            }
            Some(json!({
                "provider_id": row.id.to_string(),
                "provider_name": row.name,
                "models": models,
            }))
        })
        .collect()
}

// ── 知识库 embedding / OCR 选项与 ONNX 下载状态 ─────────────────────────────

/// `GET /api/knowledge-bases/embedding-options`。
pub async fn embedding_options(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let include_all = params
        .get("all_onnx")
        .map(|raw| truthy(raw))
        .unwrap_or(false);
    let onnx: Vec<Value> = ONNX_CATALOG
        .iter()
        .filter(|entry| include_all || entry.recommended)
        .map(knowledge_onnx_option)
        .collect();
    let providers = state.db.with(hc_db::providers::list)?;
    Ok(Json(json!({
        "onnx": onnx,
        "remote": remote_embedding_options(&providers),
    })))
}

/// `GET /api/knowledge-bases/ocr-options`。
pub async fn ocr_options(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let providers = state.db.with(hc_db::providers::list)?;
    Ok(Json(json!({
        "local": { "id": "rapidocr", "name": "RapidOCR (ONNX)" },
        "remote": remote_ocr_options(&providers),
    })))
}

/// `GET /api/knowledge-bases/onnx-download-status`。
pub async fn knowledge_onnx_download_status() -> Json<Value> {
    Json(idle_download_state())
}

/// `GET /api/onnx-models/download-status`。
pub async fn onnx_download_status() -> Json<Value> {
    Json(idle_download_state())
}

/// `GET /api/onnx-models/status`：`enabled` / `model` 来自设置 KV，运行时能力恒不可用。
pub async fn onnx_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let config = setting_json(&state, ONNX_SERVICE_KEY);
    let enabled = config
        .as_ref()
        .and_then(|object| object.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let model = config
        .as_ref()
        .map(|object| text_field(object, "model"))
        .filter(|model| !model.is_empty())
        .unwrap_or_else(|| ONNX_PRESETS[0].to_string());
    Ok(Json(onnx_status_payload(&state, enabled, &model)))
}

fn onnx_status_payload(state: &AppState, enabled: bool, model: &str) -> Value {
    // 没有 fastembed / ONNX 运行时：模型既不会被加载，也不会被标记为已下载。
    json!({
        "enabled": enabled,
        "model": model,
        "ready": false,
        "downloaded": false,
        "cache_dir": embedding_models_dir(state).to_string_lossy(),
        "download": idle_download_state(),
        "local_models": [],
        "presets": ONNX_PRESETS,
        "deps_available": false,
    })
}

/// `GET /api/onnx-models/catalog`。
pub async fn onnx_catalog() -> Json<Value> {
    Json(json!(ONNX_CATALOG
        .iter()
        .map(catalog_item)
        .collect::<Vec<_>>()))
}

// ── Ollama（本宿主不探测守护进程） ─────────────────────────────────────────

/// `GET /api/ollama-models`。Ollama 模型列表只能由守护进程给出，本宿主不探测，
/// 因此回答空列表，而不是编一行不存在的模型。
pub async fn ollama_models() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/ollama-models/service`：开关与模型目录来自设置 KV，`running` 需要
/// 探测守护进程，本宿主恒为 false。
pub async fn ollama_service(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let enabled = setting(&state, "ollama_service_enabled")
        .map(|raw| truthy(&raw))
        .unwrap_or(false);
    let models_dir = setting(&state, "ollama_models_dir").unwrap_or_default();
    Ok(Json(json!({
        "enabled": enabled,
        "running": false,
        "models_dir": models_dir,
    })))
}

// ── 语音 ────────────────────────────────────────────────────────────────────

/// `infra/voice/presets.py::load_voice_presets`。
fn voice_preset_list() -> Vec<Value> {
    vec![
        json!({
            "id": "browser",
            "name": "Browser Native",
            "kind": "browser",
            "capability": "both",
            "free": true,
            "requires_key": false,
            "description": "Uses the browser Web Speech API — zero configuration.",
        }),
        json!({
            "id": "edge",
            "name": "Edge TTS",
            "kind": "edge",
            "capability": "tts",
            "free": true,
            "requires_key": false,
            "description": "Free Microsoft Edge neural voices via edge-tts.",
        }),
        json!({
            "id": "tencent",
            "name": "Tencent Cloud",
            "kind": "tencent",
            "capability": "both",
            "free": true,
            "requires_key": true,
            "description": "Tencent ASR + TTS with free trial quota for new accounts.",
        }),
        json!({
            "id": "openai",
            "name": "OpenAI",
            "kind": "openai",
            "capability": "both",
            "free": false,
            "requires_key": true,
            "description": "Whisper STT and OpenAI TTS.",
        }),
        json!({
            "id": "mimo-stt",
            "name": "Xiaomi MiMo STT",
            "kind": "mimo",
            "capability": "stt",
            "free": false,
            "requires_key": true,
            "description": "Xiaomi MiMo ASR (mimo-v2.5-asr). Pay-as-you-go.",
        }),
        json!({
            "id": "mimo-tts",
            "name": "Xiaomi MiMo TTS",
            "kind": "mimo",
            "capability": "tts",
            "free": false,
            "limited_free": true,
            "requires_key": true,
            "description": "Xiaomi MiMo TTS (mimo-v2.5-tts). Limited-time free.",
        }),
    ]
}

/// `GET /api/voice/presets`。
pub async fn voice_presets() -> Json<Value> {
    Json(json!(voice_preset_list()))
}

fn extra_json_object(raw: Option<String>) -> Value {
    raw.as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(|value| value.is_object())
        .unwrap_or_else(|| json!({}))
}

/// `GET /api/voice/providers` 与 `GET /api/admin/voice/providers`：
/// 两者读同一张 `voice_providers` 表（Python 侧也是同一个 `_row_to_dict`）。
pub async fn voice_providers(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT id, name, kind, capability, base_url, api_key, extra_json, note, enabled
                 FROM voice_providers ORDER BY name",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "name": row.get::<_, String>(1)?,
                    "kind": row.get::<_, String>(2)?,
                    "capability": row.get::<_, String>(3)?,
                    "base_url": row.get::<_, Option<String>>(4)?,
                    "api_key": row.get::<_, Option<String>>(5)?,
                    "extra": extra_json_object(row.get::<_, Option<String>>(6)?),
                    "note": row.get::<_, Option<String>>(7)?,
                    "enabled": row.get::<_, Option<i64>>(8)?.unwrap_or(1) != 0,
                }))
            })
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows)
    })?;
    Ok(Json(json!(rows)))
}

// ── 搜索来源与状态 ─────────────────────────────────────────────────────────

const SEARCH_SOURCE_KEY: &str = "search.source";
const SEARCH_SOURCE_ENV: &str = "HAPPYCLAW_SEARCH_SOURCE";
const DEFAULT_SEARCH_SOURCE: &str = "happysearch";

const DEFAULT_ENGINES: [&str; 14] = [
    "ddg_html",
    "ddg_lite",
    "ddg_instant",
    "wikipedia",
    "bing_html",
    "bing_rss",
    "so360_html",
    "baidu_html",
    "mojeek",
    "searx",
    "hn",
    "arxiv",
    "google_news",
    "bing_news",
];

const DEFAULT_SEARX_URLS: [&str; 3] = [
    "https://searx.be",
    "https://priv.au",
    "https://search.bus-hit.me",
];

/// `source.py::parse_source`：别名归一，非法值返回 `None`。
fn parse_search_source(raw: &str) -> Option<&'static str> {
    let normalized = raw.trim().to_ascii_lowercase();
    let canonical = match normalized.as_str() {
        "happy" | "happy_search" => "happysearch",
        "native" | "native_search" => "searchfree",
        "combined" | "mix" => "both",
        other => other,
    };
    match canonical {
        "happysearch" => Some("happysearch"),
        "searchfree" => Some("searchfree"),
        "both" => Some("both"),
        _ => None,
    }
}

struct SearchSource {
    effective: &'static str,
    stored: Option<&'static str>,
    env: Option<&'static str>,
    origin: &'static str,
}

/// `source.py::load_source`：环境变量 > 设置 KV > 旧开关 > 默认值。
fn resolve_search_source(state: &AppState) -> SearchSource {
    let stored_raw = setting(state, SEARCH_SOURCE_KEY);
    let stored = stored_raw.as_deref().and_then(parse_search_source);
    let env_raw = env_text(SEARCH_SOURCE_ENV);
    let env = env_raw.as_deref().and_then(parse_search_source);

    if let Some(env_value) = env {
        return SearchSource {
            effective: env_value,
            stored,
            env,
            origin: "env",
        };
    }
    if let Some(stored_value) = stored {
        return SearchSource {
            effective: stored_value,
            stored,
            env: None,
            origin: "settings",
        };
    }
    // `HAPPYCLAW_HAPPYSEARCH_TOOL=0` 曾经表示"不挂载 HappySearch"。
    if std::env::var("HAPPYCLAW_HAPPYSEARCH_TOOL")
        .map(|raw| !truthy(&raw))
        .unwrap_or(false)
    {
        return SearchSource {
            effective: "searchfree",
            stored: None,
            env: None,
            origin: "env",
        };
    }
    SearchSource {
        effective: DEFAULT_SEARCH_SOURCE,
        stored: None,
        env: None,
        origin: "default",
    }
}

fn happysearch_engines() -> Vec<&'static str> {
    let Some(raw) = env_text("HAPPYCLAW_HAPPYSEARCH_ENGINES") else {
        return DEFAULT_ENGINES.to_vec();
    };
    let mut names: Vec<&'static str> = Vec::new();
    for part in raw.split(',') {
        let name = part.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        if name == "all" {
            return DEFAULT_ENGINES.to_vec();
        }
        if let Some(known) = DEFAULT_ENGINES
            .iter()
            .find(|engine| **engine == name.as_str())
        {
            if !names.contains(known) {
                names.push(known);
            }
        }
    }
    if names.is_empty() {
        return DEFAULT_ENGINES.to_vec();
    }
    names
}

fn happysearch_searx_urls() -> Vec<String> {
    let Some(raw) = env_text("HAPPYCLAW_HAPPYSEARCH_SEARX_URLS") else {
        return DEFAULT_SEARX_URLS
            .iter()
            .map(|url| url.to_string())
            .collect();
    };
    let urls: Vec<String> = raw
        .split(',')
        .map(|part| part.trim().trim_end_matches('/').to_string())
        .filter(|url| !url.is_empty())
        .collect();
    if urls.is_empty() {
        return DEFAULT_SEARX_URLS
            .iter()
            .map(|url| url.to_string())
            .collect();
    }
    urls
}

fn short_env(key: &str, default: &str) -> String {
    let raw = env_text(key).unwrap_or_else(|| default.to_string());
    raw.chars().take(8).collect()
}

/// `happy/config.py::snapshot`。
fn happysearch_config() -> Value {
    json!({
        "enabled": env_truthy("HAPPYCLAW_HAPPYSEARCH_TOOL"),
        "engines": happysearch_engines(),
        "timeout_s": env_f64("HAPPYCLAW_HAPPYSEARCH_TIMEOUT", 8.0).max(1.0),
        "engine_timeout_s": env_f64("HAPPYCLAW_HAPPYSEARCH_ENGINE_TIMEOUT", 3.0).max(0.5),
        "max_concurrency": env_i64("HAPPYCLAW_HAPPYSEARCH_CONCURRENCY", 8).max(1),
        "language": short_env("HAPPYCLAW_HAPPYSEARCH_LANGUAGE", "zh"),
        "region": short_env("HAPPYCLAW_HAPPYSEARCH_REGION", "cn"),
        "searx_urls": happysearch_searx_urls(),
    })
}

/// `GET /api/search/status`。计数器本宿主没有运行过搜索，全部为零；第三方搜索
/// provider 的表在 harness 里，本宿主也没有，所以 `commercial_providers` 为空。
pub async fn search_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let source = resolve_search_source(&state);
    let happy_enabled = matches!(source.effective, "happysearch" | "both");
    let tools_visible = if happy_enabled {
        json!(["happysearch_search"])
    } else {
        json!(["searchfree_search"])
    };
    Ok(Json(json!({
        "source": {
            "effective": source.effective,
            "stored": source.stored,
            "env": source.env,
            "origin": source.origin,
        },
        "tools_visible": tools_visible,
        "commercial_providers": [],
        "happysearch": {
            "enabled": happy_enabled,
            "config": happysearch_config(),
            "runtime": {
                "runs": 0,
                "fallbacks": 0,
                "errors": 0,
                "in_flight": 0,
                "last": Value::Null,
                "engines_last": {},
            },
        },
        "searchfree": {
            "enabled": true,
            "runtime": {
                "runs": 0,
                "errors": 0,
                "in_flight": 0,
                "last": Value::Null,
            },
        },
        "last": Value::Null,
    })))
}

/// `GET /api/settings/search-source`。`applied` 在 Python 的读取模型里默认 true。
pub async fn settings_search_source(
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let source = resolve_search_source(&state);
    Ok(Json(json!({
        "effective": source.effective,
        "stored": source.stored,
        "env": source.env,
        "origin": source.origin,
        "applied": true,
    })))
}

// ── 登录相关设置 ───────────────────────────────────────────────────────────

const CAPTCHA_SETTINGS_KEY: &str = "captcha.settings";
const CAPTCHA_AVAILABLE: [&str; 6] = [
    "slider",
    "tencent",
    "turnstile",
    "hcaptcha",
    "recaptcha-v3",
    "geetest-v4",
];

struct CaptchaEnv {
    provider: String,
    site_key: String,
    secret: String,
    v3_min_score: f64,
    cam_secret_id: String,
    cam_secret_key: String,
}

/// `captcha/config.py::snapshot_env`。
fn captcha_env() -> CaptchaEnv {
    let provider = match env_text("HAPPYCLAW_CAPTCHA_PROVIDER") {
        Some(raw) => raw.to_ascii_lowercase(),
        None => "slider".to_string(),
    };
    CaptchaEnv {
        provider,
        site_key: env_text("HAPPYCLAW_CAPTCHA_SITE_KEY").unwrap_or_default(),
        secret: env_text("HAPPYCLAW_CAPTCHA_SECRET").unwrap_or_default(),
        v3_min_score: env_f64("HAPPYCLAW_CAPTCHA_V3_MIN_SCORE", 0.5),
        cam_secret_id: env_text("HAPPYCLAW_CAPTCHA_CAM_SECRET_ID").unwrap_or_default(),
        cam_secret_key: env_text("HAPPYCLAW_CAPTCHA_CAM_SECRET_KEY").unwrap_or_default(),
    }
}

/// `_pair_view`。
fn captcha_pair(site_key: String, has_secret: bool, cam_id: String, has_cam: bool) -> Value {
    json!({
        "site_key": site_key,
        "has_secret": has_secret,
        "cam_secret_id": cam_id,
        "has_cam_secret": has_cam,
    })
}

/// `store.py::load_view`。密文无法解密，`has_secret` 表示密文字段存在。
fn captcha_view(state: &AppState) -> Value {
    let env = captcha_env();
    let Some(blob) = setting_json(state, CAPTCHA_SETTINGS_KEY) else {
        let mut providers = Map::new();
        if env.provider != "slider" && !env.site_key.is_empty() && !env.secret.is_empty() {
            providers.insert(
                env.provider.clone(),
                captcha_pair(
                    env.site_key.clone(),
                    true,
                    env.cam_secret_id.clone(),
                    !env.cam_secret_key.is_empty(),
                ),
            );
        }
        let active = if env.provider.is_empty() {
            "slider".to_string()
        } else {
            env.provider.clone()
        };
        return json!({
            "active": active,
            "available": CAPTCHA_AVAILABLE,
            "providers": providers,
            "source": "env",
            "v3_min_score": env.v3_min_score,
        });
    };

    let raw_active = text_field(&blob, "active");
    let mut providers = Map::new();
    if let Some(stored) = blob.get("providers").and_then(Value::as_object) {
        for (slug, pair) in stored {
            let Some(pair) = pair.as_object() else {
                continue;
            };
            let site_key = text_field(pair, "site_key");
            let has_secret = !text_field(pair, "secret_enc").is_empty();
            let cam_id = text_field(pair, "cam_secret_id");
            let has_cam = !text_field(pair, "cam_secret_enc").is_empty();
            if site_key.is_empty() && !has_secret {
                continue;
            }
            providers.insert(
                slug.clone(),
                captcha_pair(site_key, has_secret, cam_id, has_cam),
            );
        }
    }
    let active = if raw_active.is_empty() {
        "slider".to_string()
    } else {
        raw_active
    };
    json!({
        "active": active,
        "available": CAPTCHA_AVAILABLE,
        "providers": providers,
        "source": "settings",
        "v3_min_score": env.v3_min_score,
    })
}

/// `GET /api/settings/captcha` —— 只回站点密钥与"是否有密钥"，从不回密钥本身。
pub async fn settings_captcha(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(captcha_view(&state)))
}

const WEBAUTHN_SETTINGS_KEY: &str = "webauthn.settings";

/// `mfa/settings.py::load_view`。
fn webauthn_view(state: &AppState) -> Value {
    let blob = setting_json(state, WEBAUTHN_SETTINGS_KEY).unwrap_or_default();
    let rp_id = text_field(&blob, "rp_id");
    let origins: Vec<String> = match blob.get("origins") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
            .map(str::to_string)
            .collect(),
        Some(Value::String(raw)) => raw
            .split(',')
            .map(str::trim)
            .filter(|origin| !origin.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    let rp_id = if rp_id.is_empty() {
        Value::Null
    } else {
        Value::String(rp_id)
    };
    json!({
        "rp_id": rp_id,
        "origins": origins,
        "passwordless_login": blob.get("passwordless_login") == Some(&Value::Bool(true)),
    })
}

/// `GET /api/settings/webauthn`。
pub async fn settings_webauthn(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(webauthn_view(&state)))
}

const DECISION_SETTINGS_KEY: &str = "decision_model";
const DECISION_PROVIDERS: [&str; 4] = ["jev", "microsoft", "laya", "custom"];

/// `secrets` 表里是否存在这行密文。Fernet 密文本宿主解不开，只能回答"有没有配置"。
fn secret_present(state: &AppState, key: &str) -> bool {
    state
        .db
        .with(|conn| {
            let found: Option<i64> = conn
                .query_row("SELECT 1 FROM secrets WHERE k = ?1", [key], |row| {
                    row.get(0)
                })
                .optional()
                .map_err(db_err)?;
            Ok(found.is_some())
        })
        .unwrap_or(false)
}

fn threshold_of(value: Option<&Value>) -> f64 {
    let parsed = value.and_then(|raw| match raw {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    });
    match parsed {
        Some(number) if number > 0.0 && number < 1.0 => number,
        _ => 0.6,
    }
}

fn tool_min_count_of(value: Option<&Value>) -> i64 {
    let parsed = value.and_then(|raw| match raw {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    });
    match parsed {
        Some(number) if number >= 1 => number,
        _ => 8,
    }
}

fn bool_of(object: &Map<String, Value>, key: &str, default: bool) -> bool {
    object.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// `settings/decision.py::DecisionSettingsStore.load` 的视图。
fn decision_view(state: &AppState) -> Value {
    let data = setting_json(state, DECISION_SETTINGS_KEY).unwrap_or_default();

    let raw_provider = text_field(&data, "provider").to_ascii_lowercase();
    let provider = DECISION_PROVIDERS
        .iter()
        .find(|name| **name == raw_provider.as_str())
        .copied()
        .unwrap_or("laya");

    let services_is_map = data
        .get("services")
        .map(|value| value.is_object())
        .unwrap_or(false);
    // 旧的单服务配置(没有 services 映射)允许回落到遗留的 `decision_api_key`。
    let legacy_owner = if services_is_map {
        None
    } else {
        Some(provider)
    };

    let mut services: Vec<(&'static str, String, String)> = DECISION_PROVIDERS
        .iter()
        .map(|name| (*name, String::new(), String::new()))
        .collect();

    if let Some(stored) = data.get("services").and_then(Value::as_object) {
        for entry in &mut services {
            if let Some(item) = stored.get(entry.0).and_then(Value::as_object) {
                entry.1 = text_field(item, "endpoint");
                entry.2 = text_field(item, "model");
            }
        }
    } else {
        let endpoint = text_field(&data, "endpoint");
        let model = text_field(&data, "model");
        if !endpoint.is_empty() || !model.is_empty() {
            for entry in &mut services {
                if entry.0 == provider {
                    entry.1 = endpoint.clone();
                    entry.2 = model.clone();
                }
            }
        }
    }

    let payloads: Vec<Value> = services
        .iter()
        .map(|(name, endpoint, model)| {
            let scoped = secret_present(state, &format!("decision_api_key:{name}"));
            let legacy = legacy_owner == Some(*name) && secret_present(state, "decision_api_key");
            json!({
                "provider": name,
                "endpoint": endpoint,
                "model": model,
                "api_key_set": scoped || legacy,
            })
        })
        .collect();

    let selected = services
        .iter()
        .position(|entry| entry.0 == provider)
        .unwrap_or(0);
    let (_, endpoint, model) = &services[selected];

    let enabled = bool_of(&data, "enabled", false);
    let skills = bool_of(&data, "skills", true);
    let tools = bool_of(&data, "tools", false);
    let team = bool_of(&data, "team", true);
    let threshold = threshold_of(data.get("threshold"));
    let tool_min_count = tool_min_count_of(data.get("tool_min_count"));
    let api_key_set = payloads[selected]["api_key_set"] == Value::Bool(true);
    let active = enabled && !endpoint.is_empty() && (skills || tools || team);

    json!({
        "enabled": enabled,
        "provider": provider,
        "endpoint": endpoint,
        "model": model,
        "services": payloads,
        "skills": skills,
        "tools": tools,
        "team": team,
        "threshold": threshold,
        "tool_min_count": tool_min_count,
        "api_key_set": api_key_set,
        "active": active,
    })
}

/// `GET /api/settings/decision`。
pub async fn settings_decision(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(decision_view(&state)))
}

// ── 文本辅助（需要模型调用） ───────────────────────────────────────────────

/// `POST /api/text/assist` 要真实调用一次模型（`run_text_assist` + `require_host_models`），
/// 本宿主没有运行时，也不做无模型的假补全，所以明确回 `HOST_NOT_IMPLEMENTED`。
pub async fn text_assist() -> Result<Json<Value>, ApiError> {
    Err(ApiError::new(
        StatusCode::NOT_IMPLEMENTED,
        "HOST_NOT_IMPLEMENTED",
        "文本润色/生成需要 harness 的模型调用，本宿主未实现；请使用 Python 宿主",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        )
    }

    #[tokio::test]
    async fn embedding_options_offer_presets_and_never_claim_a_download() {
        let state = AppState::for_tests();
        let payload = embedding_options(State(state.clone()), query(&[]))
            .await
            .expect("embedding options")
            .0;
        let onnx = payload["onnx"].as_array().expect("onnx list");
        assert_eq!(onnx.len(), 3);
        assert_eq!(onnx[0]["id"], "BAAI/bge-small-zh-v1.5");
        assert_eq!(onnx[0]["recommended"], true);
        assert_eq!(onnx[0]["downloaded"], false);
        assert_eq!(onnx[2]["id"], "intfloat/multilingual-e5-large");
        assert_eq!(payload["remote"], json!([]));

        let all = embedding_options(State(state), query(&[("all_onnx", "true")]))
            .await
            .expect("full catalogue")
            .0;
        assert_eq!(all["onnx"].as_array().expect("onnx list").len(), 12);
    }

    #[tokio::test]
    async fn ocr_options_report_the_local_engine_only() {
        let payload = ocr_options(State(AppState::for_tests()))
            .await
            .expect("ocr options")
            .0;
        assert_eq!(payload["local"]["id"], "rapidocr");
        assert_eq!(payload["local"]["name"], "RapidOCR (ONNX)");
        assert_eq!(payload["remote"], json!([]));
    }

    #[tokio::test]
    async fn onnx_download_states_are_idle_on_both_paths() {
        let knowledge = knowledge_onnx_download_status().await.0;
        let models = onnx_download_status().await.0;
        assert_eq!(knowledge, models);
        assert_eq!(knowledge["status"], "idle");
        assert_eq!(knowledge["progress"], 0.0);
        assert_eq!(knowledge["error"], Value::Null);
        assert_eq!(knowledge["model_name"], "");
        assert_eq!(knowledge["task_id"], "");
    }

    #[tokio::test]
    async fn onnx_status_reports_the_missing_runtime() {
        let state = AppState::for_tests();
        let payload = onnx_status(State(state.clone()))
            .await
            .expect("onnx status")
            .0;
        assert_eq!(payload["enabled"], false);
        assert_eq!(payload["model"], ONNX_PRESETS[0]);
        assert_eq!(payload["ready"], false);
        assert_eq!(payload["downloaded"], false);
        assert_eq!(payload["deps_available"], false);
        assert_eq!(payload["local_models"], json!([]));
        assert_eq!(payload["presets"].as_array().expect("presets").len(), 3);
        assert_eq!(payload["download"]["status"], "idle");
        assert!(payload["cache_dir"]
            .as_str()
            .expect("cache dir")
            .ends_with("embedding_models"));

        state
            .db
            .with(|conn| {
                hc_db::settings::put(
                    conn,
                    ONNX_SERVICE_KEY,
                    r#"{"enabled":true,"model":"thenlper/gte-base"}"#,
                )
            })
            .expect("seed onnx config");
        let enabled = onnx_status(State(state)).await.expect("onnx status").0;
        assert_eq!(enabled["enabled"], true);
        assert_eq!(enabled["model"], "thenlper/gte-base");
        // 开关打开也仍是 ready=false:本宿主没有运行时。
        assert_eq!(enabled["ready"], false);
    }

    #[tokio::test]
    async fn onnx_catalog_is_the_static_fallback_table() {
        let payload = onnx_catalog().await.0;
        let entries = payload.as_array().expect("catalogue");
        assert_eq!(entries.len(), 12);
        assert_eq!(entries[0]["id"], "BAAI/bge-small-zh-v1.5");
        assert_eq!(entries[0]["recommended"], true);
        assert_eq!(entries[0]["hf_source"], "Qdrant/bge-small-zh-v1.5");
        assert_eq!(entries[3]["recommended"], false);
        // gte-base 在 Python 的回退表里没有 HF 仓库,这里如实给 null。
        assert_eq!(entries[10]["id"], "thenlper/gte-base");
        assert_eq!(entries[10]["hf_source"], Value::Null);
        assert!(entries
            .iter()
            .all(|entry| entry["downloaded"] == Value::Bool(false)));
    }

    #[tokio::test]
    async fn ollama_is_empty_without_a_daemon_probe() {
        assert_eq!(ollama_models().await.0, json!([]));

        let state = AppState::for_tests();
        let service = ollama_service(State(state.clone()))
            .await
            .expect("ollama service")
            .0;
        assert_eq!(service["enabled"], false);
        assert_eq!(service["running"], false);
        assert_eq!(service["models_dir"], "");

        state
            .db
            .with(|conn| {
                hc_db::settings::put(conn, "ollama_service_enabled", "true")?;
                hc_db::settings::put(conn, "ollama_models_dir", "D:/ollama/models")
            })
            .expect("seed ollama settings");
        let enabled = ollama_service(State(state)).await.expect("service").0;
        assert_eq!(enabled["enabled"], true);
        assert_eq!(enabled["models_dir"], "D:/ollama/models");
        // 没有探测能力,running 永远是 false。
        assert_eq!(enabled["running"], false);
    }

    #[tokio::test]
    async fn voice_presets_match_the_python_catalogue() {
        let payload = voice_presets().await.0;
        let presets = payload.as_array().expect("presets");
        assert_eq!(presets.len(), 6);
        assert_eq!(presets[0]["id"], "browser");
        assert_eq!(presets[0]["capability"], "both");
        assert_eq!(presets[2]["requires_key"], true);
        assert_eq!(presets[4]["limited_free"], Value::Null);
        assert_eq!(presets[5]["id"], "mimo-tts");
        assert_eq!(presets[5]["limited_free"], true);
    }

    #[tokio::test]
    async fn voice_providers_are_empty_on_a_fresh_database() {
        let state = AppState::for_tests();
        let providers = voice_providers(State(state.clone()))
            .await
            .expect("voice providers")
            .0;
        assert_eq!(providers, json!([]));

        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO voice_providers(name, kind, capability, base_url, api_key,
                     extra_json, note, enabled, created_at, updated_at)
                     VALUES ('mimo', 'mimo', 'both', NULL, NULL, '{\"voice\":\"v1\"}', NULL, 1, 1, 1)",
                    [],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("seed voice provider");
        let rows = voice_providers(State(state)).await.expect("rows").0;
        assert_eq!(rows[0]["name"], "mimo");
        assert_eq!(rows[0]["capability"], "both");
        assert_eq!(rows[0]["extra"]["voice"], "v1");
        assert_eq!(rows[0]["enabled"], true);
    }

    #[tokio::test]
    async fn search_status_has_no_recorded_runs() {
        let state = AppState::for_tests();
        state
            .db
            .with(|conn| hc_db::settings::put(conn, SEARCH_SOURCE_KEY, "both"))
            .expect("seed search source");
        let payload = search_status(State(state)).await.expect("search status").0;
        assert_eq!(payload["source"]["stored"], "both");
        assert_eq!(payload["last"], Value::Null);
        assert_eq!(payload["commercial_providers"], json!([]));
        assert_eq!(payload["happysearch"]["runtime"]["runs"], 0);
        assert_eq!(payload["happysearch"]["runtime"]["engines_last"], json!({}));
        assert_eq!(payload["searchfree"]["enabled"], true);
        assert_eq!(payload["searchfree"]["runtime"]["last"], Value::Null);
        assert_eq!(payload["tools_visible"].as_array().expect("tools").len(), 1);
        assert_eq!(
            payload["happysearch"]["config"]["engines"]
                .as_array()
                .unwrap()
                .len(),
            14
        );
        assert_eq!(payload["happysearch"]["config"]["timeout_s"], 8.0);
    }

    #[tokio::test]
    async fn search_source_aliases_normalize_and_invalid_values_are_dropped() {
        assert_eq!(parse_search_source("  HAPPY "), Some("happysearch"));
        assert_eq!(parse_search_source("native_search"), Some("searchfree"));
        assert_eq!(parse_search_source("mix"), Some("both"));
        assert_eq!(parse_search_source("web"), None);

        let state = AppState::for_tests();
        state
            .db
            .with(|conn| hc_db::settings::put(conn, SEARCH_SOURCE_KEY, "combined"))
            .expect("seed search source");
        let payload = settings_search_source(State(state))
            .await
            .expect("search source")
            .0;
        assert_eq!(payload["stored"], "both");
        assert_eq!(payload["applied"], true);
        assert_eq!(payload["origin"].as_str().is_some(), true);
    }

    #[tokio::test]
    async fn captcha_settings_read_the_stored_blob_without_secrets() {
        let state = AppState::for_tests();
        let env_view = settings_captcha(State(state.clone()))
            .await
            .expect("captcha")
            .0;
        assert_eq!(env_view["source"], "env");
        assert_eq!(
            env_view["available"].as_array().expect("providers").len(),
            6
        );
        assert_eq!(env_view["v3_min_score"], 0.5);
        assert!(env_view["providers"].is_object());

        state
            .db
            .with(|conn| {
                hc_db::settings::put(
                    conn,
                    CAPTCHA_SETTINGS_KEY,
                    r#"{"active":"turnstile","providers":{"turnstile":
                       {"site_key":"0x-site","secret_enc":"cipher","cam_secret_id":"cam",
                        "cam_secret_enc":""}}}"#,
                )
            })
            .expect("seed captcha settings");
        let stored = settings_captcha(State(state)).await.expect("captcha").0;
        assert_eq!(stored["source"], "settings");
        assert_eq!(stored["active"], "turnstile");
        assert_eq!(stored["providers"]["turnstile"]["site_key"], "0x-site");
        // 只回"密文存在",不回密文本身。
        assert_eq!(stored["providers"]["turnstile"]["has_secret"], true);
        assert_eq!(stored["providers"]["turnstile"]["cam_secret_id"], "cam");
        assert_eq!(stored["providers"]["turnstile"]["has_cam_secret"], false);
        assert!(stored["providers"]["turnstile"].get("secret_enc").is_none());
    }

    #[tokio::test]
    async fn webauthn_settings_default_to_unconfigured_and_read_the_blob() {
        let state = AppState::for_tests();
        let empty = settings_webauthn(State(state.clone()))
            .await
            .expect("webauthn")
            .0;
        assert_eq!(empty["rp_id"], Value::Null);
        assert_eq!(empty["origins"], json!([]));
        assert_eq!(empty["passwordless_login"], false);

        state
            .db
            .with(|conn| {
                hc_db::settings::put(
                    conn,
                    WEBAUTHN_SETTINGS_KEY,
                    r#"{"rp_id":"happyclaw.local","origins":["https://happyclaw.local"],
                       "passwordless_login":true}"#,
                )
            })
            .expect("seed webauthn");
        let stored = settings_webauthn(State(state)).await.expect("webauthn").0;
        assert_eq!(stored["rp_id"], "happyclaw.local");
        assert_eq!(stored["origins"], json!(["https://happyclaw.local"]));
        assert_eq!(stored["passwordless_login"], true);
    }

    #[tokio::test]
    async fn decision_settings_default_to_the_laya_switch() {
        let state = AppState::for_tests();
        let defaults = settings_decision(State(state.clone()))
            .await
            .expect("decision")
            .0;
        assert_eq!(defaults["enabled"], false);
        assert_eq!(defaults["provider"], "laya");
        assert_eq!(defaults["endpoint"], "");
        assert_eq!(defaults["model"], "");
        assert_eq!(defaults["skills"], true);
        assert_eq!(defaults["tools"], false);
        assert_eq!(defaults["team"], true);
        assert_eq!(defaults["threshold"], 0.6);
        assert_eq!(defaults["tool_min_count"], 8);
        assert_eq!(defaults["api_key_set"], false);
        assert_eq!(defaults["active"], false);
        let services = defaults["services"].as_array().expect("services");
        assert_eq!(services.len(), 4);
        assert_eq!(services[0]["provider"], "jev");
        assert_eq!(services[2]["provider"], "laya");

        state
            .db
            .with(|conn| {
                hc_db::settings::put(
                    conn,
                    DECISION_SETTINGS_KEY,
                    r#"{"enabled":true,"provider":"jev","skills":true,"tools":true,
                        "team":true,"threshold":0.7,"tool_min_count":6,
                        "services":{"jev":{"endpoint":"https://jev.test/","model":"m1"}}}"#,
                )?;
                conn.execute(
                    "INSERT INTO secrets(k, v, created_at)
                     VALUES ('decision_api_key:jev', 'cipher', 1)",
                    [],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("seed decision settings");
        let saved = settings_decision(State(state)).await.expect("decision").0;
        assert_eq!(saved["enabled"], true);
        assert_eq!(saved["provider"], "jev");
        assert_eq!(saved["endpoint"], "https://jev.test/");
        assert_eq!(saved["model"], "m1");
        assert_eq!(saved["threshold"], 0.7);
        assert_eq!(saved["tool_min_count"], 6);
        // 密文行存在即视为"已配置密钥"(本宿主无法解密比对内容)。
        assert_eq!(saved["api_key_set"], true);
        assert_eq!(saved["active"], true);
        assert_eq!(saved["services"][0]["provider"], "jev");
        assert_eq!(saved["services"][0]["api_key_set"], true);
        assert_eq!(saved["services"][1]["api_key_set"], false);
    }

    #[tokio::test]
    async fn text_assist_is_not_implemented() {
        let err = text_assist().await.expect_err("no model runtime");
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");
    }
}
