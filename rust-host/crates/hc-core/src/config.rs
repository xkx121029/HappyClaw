//! Process-level configuration: `config.json` + `HAPPYCLAW_*` environment overrides.
//!
//! Precedence matches `src/happyclaw/config.py`: CLI flags > environment >
//! `$HAPPYCLAW_HOME/config.json` > built-in defaults. Unknown keys in the file
//! are ignored (never rejected) so an existing Python config keeps working.

use std::fs;
use std::path::Path;

use serde::Deserialize;
use tracing::warn;

use crate::error::{Error, Result};
use crate::paths::PathLayout;

pub const DEFAULT_BIND_HOST: &str = "127.0.0.1";
pub const DEFAULT_PORT: u16 = 8088;
pub const DEFAULT_LOG_LEVEL: &str = "info";
/// `config.py::DEFAULT_MAX_UPLOAD_MB`.
pub const DEFAULT_MAX_UPLOAD_MB: u32 = 100;
pub const MIN_MAX_UPLOAD_MB: u32 = 1;
pub const MAX_MAX_UPLOAD_MB: u32 = 1024;
pub const DEFAULT_TIMEZONE: &str = "Asia/Shanghai";

/// Resolved runtime configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub layout: PathLayout,
    pub bind_host: String,
    pub port: u16,
    pub log_level: String,
    /// IANA timezone used for display and cron evaluation (`default_timezone`).
    pub default_timezone: String,
    /// Upload cap in MiB (`max_upload_mb`).
    pub max_upload_mb: u32,
    /// Kept for `/api/setup/status` parity; single-user mode never asks for it.
    pub require_setup_password: bool,
    pub enable_dashboard: bool,
    pub enable_api_docs: bool,
    /// `HAPPYCLAW_CORS_ORIGINS`, comma separated in the environment.
    pub cors_origins: Vec<String>,
    /// Optional shared secret gating remote clients (`HAPPYCLAW_ACCESS_TOKEN`).
    pub access_token: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            layout: PathLayout::from_env(),
            bind_host: DEFAULT_BIND_HOST.to_string(),
            port: DEFAULT_PORT,
            log_level: DEFAULT_LOG_LEVEL.to_string(),
            default_timezone: DEFAULT_TIMEZONE.to_string(),
            max_upload_mb: DEFAULT_MAX_UPLOAD_MB,
            require_setup_password: true,
            enable_dashboard: true,
            enable_api_docs: false,
            cors_origins: Vec::new(),
            access_token: None,
        }
    }
}

impl Config {
    /// Load `$HAPPYCLAW_HOME/config.json` (when present) and apply env overrides.
    pub fn load() -> Result<Self> {
        Self::load_with(PathLayout::from_env(), |key| std::env::var(key).ok())
    }

    /// Same as [`Config::load`] but with an injectable environment lookup so the
    /// parsing rules can be unit-tested without mutating process globals.
    pub fn load_with(layout: PathLayout, lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let file = read_config_file(&layout.config())?;
        let mut config = Config {
            layout,
            ..Config::default()
        };

        if let Some(value) = file.bind_host.filter(|value| !value.trim().is_empty()) {
            config.bind_host = value;
        }
        if let Some(raw) = file.port {
            config.port = coerce_port(raw, config.port);
        }
        if let Some(value) = file.log_level.filter(|value| !value.trim().is_empty()) {
            config.log_level = value;
        }
        if let Some(value) = file
            .default_timezone
            .filter(|value| !value.trim().is_empty())
        {
            config.default_timezone = value;
        }
        if let Some(raw) = file.max_upload_mb {
            config.max_upload_mb = parse_max_upload_mb(raw, DEFAULT_MAX_UPLOAD_MB);
        }
        if let Some(value) = file.require_setup_password {
            config.require_setup_password = value;
        }
        if let Some(value) = file.enable_dashboard {
            config.enable_dashboard = value;
        }
        if let Some(value) = file.enable_api_docs {
            config.enable_api_docs = value;
        }
        if let Some(origins) = file.cors_origins {
            config.cors_origins = origins
                .into_iter()
                .map(|origin| origin.trim().to_string())
                .filter(|origin| !origin.is_empty())
                .collect();
        }
        if let Some(token) = file.access_token.filter(|value| !value.trim().is_empty()) {
            config.access_token = Some(token);
        }

        if let Some(value) = env_value(&lookup, "HAPPYCLAW_BIND_HOST") {
            config.bind_host = value;
        }
        if let Some(value) = env_value(&lookup, "HAPPYCLAW_PORT") {
            match value.parse::<i64>() {
                Ok(raw) => config.port = coerce_port(raw, config.port),
                Err(_) => {
                    // Do not log the raw value: it may be a secret-bearing key.
                    warn!(
                        key = "HAPPYCLAW_PORT",
                        "env value is not an integer; ignoring"
                    );
                }
            }
        }
        if let Some(value) = env_value(&lookup, "HAPPYCLAW_LOG_LEVEL") {
            config.log_level = value;
        }
        if let Some(value) = env_value(&lookup, "HAPPYCLAW_DEFAULT_TIMEZONE")
            .or_else(|| env_value(&lookup, "HAPPYCLAW_CRON_TIMEZONE"))
        {
            config.default_timezone = value;
        }
        if let Some(value) = env_value(&lookup, "HAPPYCLAW_MAX_UPLOAD_MB") {
            match value.parse::<i64>() {
                Ok(raw) => config.max_upload_mb = parse_max_upload_mb(raw, config.max_upload_mb),
                Err(_) => warn!(key = "HAPPYCLAW_MAX_UPLOAD_MB", "not an integer; ignoring"),
            }
        }
        if let Some(value) = env_value(&lookup, "HAPPYCLAW_CORS_ORIGINS") {
            config.cors_origins = value
                .split(',')
                .map(|origin| origin.trim().to_string())
                .filter(|origin| !origin.is_empty())
                .collect();
        }
        if let Some(value) = env_value(&lookup, "HAPPYCLAW_ACCESS_TOKEN") {
            config.access_token = Some(value);
        }
        if let Some(value) = env_bool(&lookup, "HAPPYCLAW_ENABLE_DASHBOARD") {
            config.enable_dashboard = value;
        }
        if let Some(value) = env_bool(&lookup, "HAPPYCLAW_ENABLE_API_DOCS") {
            config.enable_api_docs = value;
        }
        if let Some(value) = env_bool(&lookup, "HAPPYCLAW_REQUIRE_SETUP_PASSWORD") {
            config.require_setup_password = value;
        }

        Ok(config)
    }

    /// `host:port` pair used for logging and for `TcpListener::bind`.
    pub fn bind_addr(&self) -> String {
        format!("{}:{}", self.bind_host, self.port)
    }

    /// `config.py::max_upload_bytes` — MiB converted with 1024.
    pub fn max_upload_bytes(&self) -> u64 {
        u64::from(self.max_upload_mb) * 1024 * 1024
    }

    pub fn with_bind(mut self, host: Option<String>, port: Option<u16>) -> Self {
        if let Some(host) = host.filter(|value| !value.trim().is_empty()) {
            self.bind_host = host;
        }
        if let Some(port) = port {
            self.port = port;
        }
        self
    }

    pub fn with_home(mut self, layout: PathLayout) -> Self {
        self.layout = layout;
        self
    }
}

#[derive(Debug, Default, Deserialize)]
struct FileConfig {
    #[serde(default)]
    bind_host: Option<String>,
    #[serde(default)]
    port: Option<i64>,
    #[serde(default)]
    log_level: Option<String>,
    #[serde(default)]
    default_timezone: Option<String>,
    /// Legacy key accepted by `config.py` (`cron_timezone` folded into
    /// `default_timezone` only when the new key is absent).
    #[serde(default)]
    cron_timezone: Option<String>,
    #[serde(default)]
    max_upload_mb: Option<i64>,
    #[serde(default)]
    require_setup_password: Option<bool>,
    #[serde(default)]
    enable_dashboard: Option<bool>,
    #[serde(default)]
    enable_api_docs: Option<bool>,
    #[serde(default)]
    cors_origins: Option<Vec<String>>,
    #[serde(default)]
    access_token: Option<String>,
}

fn read_config_file(path: &Path) -> Result<FileConfig> {
    if !path.exists() {
        return Ok(FileConfig::default());
    }
    let raw = fs::read_to_string(path).map_err(|err| Error::io(path, err))?;
    if raw.trim().is_empty() {
        return Ok(FileConfig::default());
    }
    let mut parsed: FileConfig = serde_json::from_str(&raw).map_err(|err| {
        Error::config(format!(
            "{} is not a valid JSON object: {err}; fix it and retry — no settings were changed",
            path.display()
        ))
    })?;
    if parsed.default_timezone.is_none() {
        parsed.default_timezone = parsed.cron_timezone.take();
    }
    Ok(parsed)
}

/// Python accepts `0` ("let the OS pick a port") and rejects anything outside
/// `0..=65535`; out-of-range values fall back to the previous value with a warning.
fn coerce_port(raw: i64, fallback: u16) -> u16 {
    if (0..=65535).contains(&raw) {
        raw as u16
    } else {
        warn!(value = raw, "port out of range 0-65535; ignoring");
        fallback
    }
}

/// `config.py::parse_max_upload_mb` — clamp to `1..=1024`, non-int falls back.
fn parse_max_upload_mb(raw: i64, fallback: u32) -> u32 {
    if raw < i64::from(MIN_MAX_UPLOAD_MB) {
        warn!(value = raw, "max_upload_mb below minimum; using default");
        return fallback;
    }
    if raw > i64::from(MAX_MAX_UPLOAD_MB) {
        warn!(value = raw, "max_upload_mb above maximum; clamping");
        return MAX_MAX_UPLOAD_MB;
    }
    raw as u32
}

fn env_value(lookup: &impl Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    lookup(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// `config.py::_coerce_bool`: accepts the same true/false spellings.
fn env_bool(lookup: &impl Fn(&str) -> Option<String>, key: &str) -> Option<bool> {
    let raw = env_value(lookup, key)?;
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => {
            warn!(key, "not a boolean; ignoring");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn empty_home() -> PathLayout {
        // A home that is guaranteed not to contain config.json.
        PathLayout::new(PathBuf::from(
            "target/nonexistent-home",
        ))
    }

    #[test]
    fn defaults_when_no_env_and_no_file() {
        let config = Config::load_with(empty_home(), |_| None).expect("load defaults");
        assert_eq!(config.bind_host, DEFAULT_BIND_HOST);
        assert_eq!(config.port, DEFAULT_PORT);
        assert_eq!(config.log_level, DEFAULT_LOG_LEVEL);
        assert_eq!(config.bind_addr(), "127.0.0.1:8088");
        assert_eq!(config.default_timezone, DEFAULT_TIMEZONE);
        assert_eq!(config.max_upload_mb, DEFAULT_MAX_UPLOAD_MB);
        assert_eq!(config.max_upload_bytes(), 100 * 1024 * 1024);
    }

    #[test]
    fn env_overrides_win_and_invalid_port_is_ignored() {
        let env: HashMap<&str, &str> = HashMap::from([
            ("HAPPYCLAW_BIND_HOST", "0.0.0.0"),
            ("HAPPYCLAW_PORT", "18088"),
            ("HAPPYCLAW_LOG_LEVEL", "debug"),
            ("HAPPYCLAW_DEFAULT_TIMEZONE", "UTC"),
            ("HAPPYCLAW_MAX_UPLOAD_MB", "4096"),
            ("HAPPYCLAW_CORS_ORIGINS", "http://a.test, http://b.test"),
            ("HAPPYCLAW_ENABLE_DASHBOARD", "false"),
        ]);
        let config = Config::load_with(empty_home(), |key| {
            env.get(key).map(|value| value.to_string())
        })
        .expect("load from env");
        assert_eq!(config.bind_host, "0.0.0.0");
        assert_eq!(config.port, 18088);
        assert_eq!(config.log_level, "debug");
        assert_eq!(config.default_timezone, "UTC");
        // Clamped like Python's parse_max_upload_mb.
        assert_eq!(config.max_upload_mb, MAX_MAX_UPLOAD_MB);
        assert_eq!(config.cors_origins, vec!["http://a.test", "http://b.test"]);
        assert!(!config.enable_dashboard);

        let bad: HashMap<&str, &str> = HashMap::from([("HAPPYCLAW_PORT", "not-a-port")]);
        let config = Config::load_with(empty_home(), |key| {
            bad.get(key).map(|value| value.to_string())
        })
        .expect("load with bad port");
        assert_eq!(config.port, DEFAULT_PORT);
    }

    #[test]
    fn cli_overrides_apply_last() {
        let config = Config::load_with(empty_home(), |_| None)
            .expect("load defaults")
            .with_bind(Some("127.0.0.2".to_string()), Some(19000));
        assert_eq!(config.bind_addr(), "127.0.0.2:19000");
    }

    #[test]
    fn config_file_values_are_read() {
        let dir = std::env::temp_dir().join(format!("hc-config-{}", crate::ids::new_ulid()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(
            dir.join("config.json"),
            r#"{"cron_timezone":"Europe/Berlin","max_upload_mb":5,"enable_api_docs":true}"#,
        )
        .expect("write");
        let config =
            Config::load_with(PathLayout::new(dir.clone()), |_| None).expect("load from file");
        assert_eq!(config.default_timezone, "Europe/Berlin");
        assert_eq!(config.max_upload_mb, 5);
        assert!(config.enable_api_docs);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
