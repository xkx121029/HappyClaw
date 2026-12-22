//! Environment probes the tool-settings surface needs.
//!
//! Three gates in `agent_tools.py` read process state instead of the database:
//! device-link pairing, local `adb` availability, and the effective web-search
//! source (`search/source.py`). They are collected here so the route handler
//! stays a pure projection.

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

use crate::catalog::Availability;

/// `<home>/device-link/credentials.json` written by a completed pairing
/// (`control/device_link/manager.py` + `client.py::Credentials.load`).
pub fn device_link_paired(home: &Path) -> bool {
    let path = home.join("device-link").join("credentials.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    let non_empty = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .map(|text| !text.is_empty())
            .unwrap_or(false)
    };
    non_empty("clientId") && non_empty("token")
}

/// `control/adb/runner.py::adb_binary`: `HAPPYCLAW_ADB_PATH`, then `PATH`, then
/// the SDK install locations.
pub fn adb_binary() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("HAPPYCLAW_ADB_PATH") {
        let explicit = explicit.trim();
        if !explicit.is_empty() {
            let path = PathBuf::from(explicit);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    if let Some(found) = find_in_path("adb") {
        return Some(found);
    }
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    let mut candidates: Vec<PathBuf> = Vec::new();
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(base) = env::var(key) {
            let base = base.trim();
            if !base.is_empty() {
                candidates.push(PathBuf::from(base).join("platform-tools").join(exe));
            }
        }
    }
    if let Ok(local) = env::var("LOCALAPPDATA") {
        let local = local.trim();
        if !local.is_empty() {
            candidates.push(
                PathBuf::from(local)
                    .join("Android")
                    .join("Sdk")
                    .join("platform-tools")
                    .join(exe),
            );
        }
    }
    candidates.into_iter().find(|candidate| candidate.is_file())
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_string())
            .split(';')
            .map(|ext| ext.trim().to_ascii_lowercase())
            .filter(|ext| !ext.is_empty())
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in env::split_paths(&path) {
        for ext in &exts {
            let name = if ext.is_empty() {
                binary.to_string()
            } else {
                format!("{binary}{ext}")
            };
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// `search/source.py::load_source(...).effective`.
///
/// Precedence: `HAPPYCLAW_SEARCH_SOURCE`, then the stored `search.source`
/// setting, then the legacy `HAPPYCLAW_HAPPYSEARCH_TOOL=0` switch, then
/// `happysearch`.
pub fn effective_search_source(settings: &BTreeMap<String, String>) -> String {
    if let Ok(raw) = env::var("HAPPYCLAW_SEARCH_SOURCE") {
        if let Some(source) = crate::settings::parse_search_source(&raw) {
            return source.to_string();
        }
    }
    if let Some(stored) = settings.get("search.source") {
        if let Some(source) = crate::settings::parse_search_source(stored) {
            return source.to_string();
        }
    }
    if let Ok(raw) = env::var("HAPPYCLAW_HAPPYSEARCH_TOOL") {
        let normalized = raw.trim().to_ascii_lowercase();
        if !matches!(normalized.as_str(), "1" | "true" | "yes" | "on") {
            return "searchfree".to_string();
        }
    }
    "happysearch".to_string()
}

/// Collect the three gates for one request.
///
/// The stored search source lives in the `settings` table; the caller passes the
/// values it already read so this stays a pure function of its inputs plus the
/// process environment.
pub fn availability(home: &Path, settings: &BTreeMap<String, String>) -> Availability {
    Availability {
        device_link_enabled: device_link_paired(home),
        adb_enabled: adb_binary().is_some(),
        search_source: effective_search_source(settings),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpaired_credentials_are_not_paired() {
        let dir = env::temp_dir().join(format!("hc-tools-{}", hc_core::ids::new_ulid()));
        std::fs::create_dir_all(dir.join("device-link")).expect("mkdir");
        assert!(!device_link_paired(&dir));
        std::fs::write(
            dir.join("device-link/credentials.json"),
            r#"{"clientId":""}"#,
        )
        .expect("write");
        assert!(!device_link_paired(&dir));
        std::fs::write(
            dir.join("device-link/credentials.json"),
            r#"{"clientId":"c","token":"t"}"#,
        )
        .expect("write");
        assert!(device_link_paired(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_source_prefers_settings_when_env_is_absent() {
        let mut settings = BTreeMap::new();
        settings.insert("search.source".to_string(), "both".to_string());
        if env::var("HAPPYCLAW_SEARCH_SOURCE").is_err() {
            assert_eq!(effective_search_source(&settings), "both");
        }
        assert_eq!(effective_search_source(&BTreeMap::new()), "happysearch");
    }
}
