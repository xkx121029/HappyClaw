//! `infra/knowledge/gate.py` + `infra/knowledge/params.py` — the capability
//! gate and the indexing knobs.
//!
//! Deviations, both rooted in the host/ sidecar split:
//!
//! * `deps_available` (fastembed importable) cannot be checked without the
//!   Python interpreter, so it reports the same disk gate as
//!   `model_downloaded`; the host refuses to claim a runtime it cannot inspect.
//! * `provider_ready` needs the `providers` table and provider probes, which are
//!   not ported yet (M6), so the remote backend is never "ready" here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

pub const FEATURE_ENABLED_KEY: &str = "knowledge_bases_enabled";
pub const EMBEDDING_BACKEND_KEY: &str = "knowledge_embedding_backend";
pub const EMBEDDING_MODEL_KEY: &str = "knowledge_embedding_model";
pub const EMBEDDING_PROVIDER_ID_KEY: &str = "knowledge_embedding_provider_id";

pub const CHUNK_SIZE_KEY: &str = "knowledge_chunk_size";
pub const CHUNK_OVERLAP_KEY: &str = "knowledge_chunk_overlap";
pub const RETRIEVAL_K_KEY: &str = "knowledge_retrieval_k";
pub const CONTEXT_CHAR_BUDGET_KEY: &str = "knowledge_context_char_budget";

/// `params.py::DEFAULT_*`.
pub const ADVANCED_DEFAULTS: (i64, i64, i64, i64) = (800, 120, 8, 6000);

const MIN_CHUNK_SIZE: i64 = 100;
const MAX_CHUNK_SIZE: i64 = 8000;
const MIN_RETRIEVAL_K: i64 = 1;
const MAX_RETRIEVAL_K: i64 = 20;
const MIN_CONTEXT_CHAR_BUDGET: i64 = 500;
const MAX_CONTEXT_CHAR_BUDGET: i64 = 50_000;

/// A settings reader: `settings_repo.get(key)`.
pub type Settings = BTreeMap<String, String>;

fn setting<'a>(settings: &'a Settings, key: &str) -> Option<&'a str> {
    settings
        .get(key)
        .map(String::as_str)
        .filter(|text| !text.trim().is_empty())
}

/// `gate.py::_as_bool` — JSON `true`/`false` or the strings `true`/`false`.
fn as_bool(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return false;
    };
    let trimmed = value.trim();
    let decoded: Value =
        serde_json::from_str(trimmed).unwrap_or_else(|_| Value::String(trimmed.into()));
    match decoded {
        Value::Bool(flag) => flag,
        other => match other {
            Value::String(text) => text.trim().eq_ignore_ascii_case("true"),
            _ => other.to_string().trim().eq_ignore_ascii_case("true"),
        },
    }
}

fn as_int(value: Option<&str>, default: i64, minimum: i64, maximum: i64) -> i64 {
    let Some(value) = value else {
        return default;
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return default;
    }
    match trimmed.parse::<i64>() {
        Ok(parsed) if (minimum..=maximum).contains(&parsed) => parsed,
        _ => default,
    }
}

/// `params.py::get_advanced_settings` — the four knobs, defaults applied.
pub fn advanced_settings(settings: &Settings) -> (i64, i64, i64, i64) {
    let (default_size, default_overlap, default_k, default_budget) = ADVANCED_DEFAULTS;
    let size = as_int(
        setting(settings, CHUNK_SIZE_KEY),
        default_size,
        MIN_CHUNK_SIZE,
        MAX_CHUNK_SIZE,
    );
    let mut overlap = as_int(
        setting(settings, CHUNK_OVERLAP_KEY),
        default_overlap,
        0,
        (size - 1).max(0),
    );
    if overlap >= size {
        overlap = if size > 1 {
            default_overlap.min(size - 1)
        } else {
            0
        };
    }
    (
        size,
        overlap,
        as_int(
            setting(settings, RETRIEVAL_K_KEY),
            default_k,
            MIN_RETRIEVAL_K,
            MAX_RETRIEVAL_K,
        ),
        as_int(
            setting(settings, CONTEXT_CHAR_BUDGET_KEY),
            default_budget,
            MIN_CONTEXT_CHAR_BUDGET,
            MAX_CONTEXT_CHAR_BUDGET,
        ),
    )
}

/// `onnx_service.py::model_cache_dir` / `_downloaded_marker_path` layout.
fn embedding_models_dir(home: &Path) -> PathBuf {
    home.join("embedding_models")
}

fn alias(name: &str) -> String {
    name.replace('/', "--")
}

fn cache_has_onnx_weights(path: &Path) -> bool {
    fn walk(dir: &Path, depth: usize) -> bool {
        if depth > 4 {
            return false;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if walk(&path, depth + 1) {
                    return true;
                }
            } else if path
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("onnx"))
                .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }
    path.is_dir() && walk(path, 0)
}

/// `onnx_service.py::is_model_downloaded` — weight files, not just a marker.
pub fn model_downloaded(home: &Path, model: &str) -> bool {
    if model.trim().is_empty() {
        return false;
    }
    let root = embedding_models_dir(home);
    let names = [model.to_string(), alias(model)];
    for name in &names {
        if cache_has_onnx_weights(&root.join(format!("models--{}", alias(name)))) {
            return true;
        }
        let suffix = name.rsplit('/').next().unwrap_or(name.as_str());
        for candidate in [root.join(suffix), root.join(format!("fast-{suffix}"))] {
            if cache_has_onnx_weights(&candidate) {
                return true;
            }
        }
    }
    false
}

/// The resolved capability, keyed the way `gate.py::get_capability` returns it.
#[derive(Debug, Clone)]
pub struct Capability {
    pub feature_enabled: bool,
    pub selected_model: String,
    pub backend: String,
    pub provider_id: String,
    pub prerequisites_ok: bool,
    /// Local checkpoint present on disk (only meaningful for the onnx backend).
    pub model_downloaded: bool,
}

impl Capability {
    pub fn usable(&self) -> bool {
        self.feature_enabled && self.prerequisites_ok
    }

    /// JSON body of `GET /api/knowledge-bases/capability` minus `ocr`/`limits`,
    /// which the router adds.
    pub fn to_json(&self, settings: &Settings) -> Value {
        let (chunk_size, chunk_overlap, retrieval_k, context_char_budget) =
            advanced_settings(settings);
        let mut payload = Map::new();
        payload.insert("feature_enabled".into(), json!(self.feature_enabled));
        payload.insert("selected_model".into(), json!(self.selected_model));
        payload.insert("backend".into(), json!(self.backend));
        payload.insert("provider_id".into(), json!(self.provider_id));
        payload.insert("prerequisites_ok".into(), json!(self.prerequisites_ok));
        payload.insert("usable".into(), json!(self.usable()));
        payload.insert(
            "checks".into(),
            json!({
                "model_selected": !self.selected_model.is_empty(),
                "model_downloaded": self.model_downloaded,
                "deps_available": self.prerequisites_ok,
                "provider_ready": false,
            }),
        );
        payload.insert("chunk_size".into(), json!(chunk_size));
        payload.insert("chunk_overlap".into(), json!(chunk_overlap));
        payload.insert("retrieval_k".into(), json!(retrieval_k));
        payload.insert("context_char_budget".into(), json!(context_char_budget));
        Value::Object(payload)
    }
}

/// `gate.py::get_capability`. `home` is only used for the disk probe.
pub fn capability(settings: &Settings, home: &Path) -> Capability {
    let selected_model = setting(settings, EMBEDDING_MODEL_KEY)
        .unwrap_or("")
        .trim()
        .to_string();
    let backend = match setting(settings, EMBEDDING_BACKEND_KEY)
        .unwrap_or("onnx")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "remote" => "remote",
        _ => "onnx",
    }
    .to_string();
    let provider_id = setting(settings, EMBEDDING_PROVIDER_ID_KEY)
        .unwrap_or("")
        .trim()
        .to_string();
    // Remote embeddings need a configured provider; providers are M6.
    let model_downloaded = model_downloaded(home, &selected_model);
    let prerequisites_ok = if backend == "remote" {
        false
    } else {
        model_downloaded
    };
    Capability {
        feature_enabled: as_bool(setting(settings, FEATURE_ENABLED_KEY)),
        selected_model,
        backend,
        provider_id,
        prerequisites_ok,
        model_downloaded,
    }
}

/// `gate.py::assert_knowledge_usable` — the two distinguishable failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateError {
    Disabled,
    Prerequisites,
}

impl GateError {
    pub fn code(&self) -> &'static str {
        "KNOWLEDGE_PREREQUISITES_FAILED"
    }

    pub fn message(&self) -> &'static str {
        match self {
            GateError::Disabled => "knowledge feature is disabled",
            GateError::Prerequisites => "knowledge embedding prerequisites are not satisfied",
        }
    }
}

pub fn assert_usable(settings: &Settings, home: &Path) -> Result<(), GateError> {
    let capability = capability(settings, home);
    if !capability.feature_enabled {
        return Err(GateError::Disabled);
    }
    if !capability.prerequisites_ok {
        return Err(GateError::Prerequisites);
    }
    Ok(())
}

pub const OCR_ENABLED_KEY: &str = "knowledge_ocr_enabled";
pub const OCR_BACKEND_KEY: &str = "knowledge_ocr_backend";
pub const OCR_MODEL_KEY: &str = "knowledge_ocr_model";
pub const OCR_PROVIDER_ID_KEY: &str = "knowledge_ocr_provider_id";

/// `ocr.py::get_ocr_capability`.
///
/// The local branch requires `pymupdf` + `rapidocr`, which live in the Python
/// sidecar; the host reports configuration readiness (`backend` + a model id)
/// instead of pretending to import them. The remote branch needs the provider
/// table (M6), so it is never ready here.
pub fn ocr_capability(settings: &Settings) -> Value {
    let enabled = as_bool(setting(settings, OCR_ENABLED_KEY));
    let backend = match setting(settings, OCR_BACKEND_KEY)
        .unwrap_or("onnx")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "remote" => "remote",
        _ => "onnx",
    };
    let model = setting(settings, OCR_MODEL_KEY)
        .unwrap_or("")
        .trim()
        .to_string();
    let provider_id = setting(settings, OCR_PROVIDER_ID_KEY)
        .unwrap_or("")
        .trim()
        .to_string();
    let prerequisites_ok = backend == "onnx" && !model.is_empty();
    json!({
        "enabled": enabled,
        "backend": backend,
        "model": model,
        "provider_id": provider_id,
        "prerequisites_ok": prerequisites_ok,
        "usable": enabled && prerequisites_ok,
        "checks": {
            "deps_available": prerequisites_ok,
            "provider_ready": false,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(pairs: &[(&str, &str)]) -> Settings {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn advanced_settings_default_and_clamp() {
        assert_eq!(advanced_settings(&Settings::new()), ADVANCED_DEFAULTS);
        let custom = settings(&[
            (CHUNK_SIZE_KEY, "1000"),
            (CHUNK_OVERLAP_KEY, "1500"),
            (RETRIEVAL_K_KEY, "99"),
            (CONTEXT_CHAR_BUDGET_KEY, "100"),
        ]);
        let (size, overlap, k, budget) = advanced_settings(&custom);
        assert_eq!(size, 1000);
        assert_eq!(overlap, 120, "overlap is clamped below chunk_size");
        assert_eq!(k, ADVANCED_DEFAULTS.2, "out-of-range falls back");
        assert_eq!(budget, ADVANCED_DEFAULTS.3);
    }

    #[test]
    fn capability_needs_the_feature_switch_and_a_downloaded_model() {
        let home = std::env::temp_dir().join(format!("hc-kb-{}", hc_core::ids::new_ulid()));
        let off = capability(&Settings::new(), &home);
        assert!(!off.feature_enabled);
        assert!(!off.usable());
        assert_eq!(
            assert_usable(&Settings::new(), &home),
            Err(GateError::Disabled)
        );

        let on_without_model = settings(&[
            (FEATURE_ENABLED_KEY, "true"),
            (EMBEDDING_MODEL_KEY, "BAAI/bge-small-zh-v1.5"),
        ]);
        let gate = capability(&on_without_model, &home);
        assert!(gate.feature_enabled);
        assert!(!gate.prerequisites_ok);
        assert_eq!(
            assert_usable(&on_without_model, &home),
            Err(GateError::Prerequisites)
        );

        // Weights on disk make the local backend usable.
        let dir = home
            .join("embedding_models")
            .join("models--BAAI--bge-small-zh-v1.5")
            .join("snapshots")
            .join("abc");
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("model.onnx"), b"stub").expect("write");
        assert!(model_downloaded(&home, "BAAI/bge-small-zh-v1.5"));
        assert!(assert_usable(&on_without_model, &home).is_ok());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn remote_backend_is_never_ready_in_this_host() {
        let home = std::env::temp_dir().join("hc-kb-remote");
        let remote = settings(&[
            (FEATURE_ENABLED_KEY, "true"),
            (EMBEDDING_BACKEND_KEY, "remote"),
            (EMBEDDING_MODEL_KEY, "text-embedding-3-small"),
            (EMBEDDING_PROVIDER_ID_KEY, "1"),
        ]);
        let gate = capability(&remote, &home);
        assert_eq!(gate.backend, "remote");
        assert!(!gate.prerequisites_ok);
        let payload = gate.to_json(&remote);
        assert_eq!(payload["checks"]["provider_ready"], json!(false));
    }
}
