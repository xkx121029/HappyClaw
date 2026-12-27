//! Credentials and on-disk layout under the plugin data directory.
//!
//! Layout (host-provided, removed on plugin uninstall):
//! ```text
//! <root>/
//!   credentials.json
//!   wbi.json
//!   staging/<stage_id>.json
//!   reports/<YYYY-MM-DD>.md
//!   reports/index.json
//! ```

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{BiliError, BiliResult};
use crate::util::now_unix;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Credentials {
    #[serde(default)]
    pub sessdata: String,
    #[serde(default)]
    pub bili_jct: String,
    #[serde(default)]
    pub buvid3: String,
    #[serde(default)]
    pub dedeuserid: String,
    #[serde(default)]
    pub saved_at: i64,
}

impl Credentials {
    pub fn is_logged_in(&self) -> bool {
        !self.sessdata.is_empty()
    }

    pub fn cookie_header(&self) -> String {
        let mut parts = Vec::new();
        if !self.sessdata.is_empty() {
            parts.push(format!("SESSDATA={}", self.sessdata));
        }
        if !self.bili_jct.is_empty() {
            parts.push(format!("bili_jct={}", self.bili_jct));
        }
        if !self.buvid3.is_empty() {
            parts.push(format!("buvid3={}", self.buvid3));
        }
        if !self.dedeuserid.is_empty() {
            parts.push(format!("DedeUserID={}", self.dedeuserid));
        }
        parts.join("; ")
    }

    /// Parse `SESSDATA=...; bili_jct=...` (used by `BILI_COOKIE` overrides).
    pub fn from_cookie_header(raw: &str) -> Self {
        let mut creds = Credentials::default();
        for part in raw.split(';') {
            let mut bits = part.trim().splitn(2, '=');
            let key = bits.next().unwrap_or("").trim();
            let value = bits.next().unwrap_or("").trim().to_string();
            match key {
                "SESSDATA" => creds.sessdata = value,
                "bili_jct" => creds.bili_jct = value,
                "buvid3" => creds.buvid3 = value,
                "DedeUserID" => creds.dedeuserid = value,
                _ => {}
            }
        }
        creds.saved_at = now_unix();
        creds
    }

    /// Extract cookies from the `data.url` returned by the QR poll endpoint.
    pub fn from_login_url(url: &str) -> Self {
        let mut creds = Credentials::default();
        let query = url.split('?').nth(1).unwrap_or("");
        for pair in query.split('&') {
            let mut bits = pair.splitn(2, '=');
            let key = bits.next().unwrap_or("");
            let value = bits.next().unwrap_or("").to_string();
            match key {
                "SESSDATA" => creds.sessdata = value,
                "bili_jct" => creds.bili_jct = value,
                "buvid3" => creds.buvid3 = value,
                "DedeUserID" => creds.dedeuserid = value,
                _ => {}
            }
        }
        creds.saved_at = now_unix();
        creds
    }
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// `HAPPYCLAW_BILI_DATA_DIR` → `HAPPYCLAW_HOME/plugin-data/bilibili-tool` →
    /// `~/.happyclaw/plugin-data/bilibili-tool`.
    pub fn resolve() -> Self {
        if let Ok(custom) = std::env::var("HAPPYCLAW_BILI_DATA_DIR") {
            if !custom.trim().is_empty() {
                return Self {
                    root: PathBuf::from(custom),
                };
            }
        }
        if let Ok(home) = std::env::var("HAPPYCLAW_HOME") {
            if !home.trim().is_empty() {
                return Self {
                    root: PathBuf::from(home)
                        .join("plugin-data")
                        .join("bilibili-tool"),
                };
            }
        }
        Self {
            root: home_dir()
                .join(".happyclaw")
                .join("plugin-data")
                .join("bilibili-tool"),
        }
    }

    pub fn ensure(&self) -> BiliResult<()> {
        fs::create_dir_all(&self.root)?;
        Ok(())
    }

    pub fn credentials(&self) -> PathBuf {
        self.root.join("credentials.json")
    }

    pub fn wbi_cache(&self) -> PathBuf {
        self.root.join("wbi.json")
    }

    pub fn staging_dir(&self) -> PathBuf {
        self.root.join("staging")
    }

    pub fn reports_dir(&self) -> PathBuf {
        self.root.join("reports")
    }

    pub fn loop_dir(&self) -> PathBuf {
        self.root.join("loop")
    }
}

fn home_dir() -> PathBuf {
    if let Ok(value) = std::env::var("USERPROFILE") {
        if !value.trim().is_empty() {
            return PathBuf::from(value);
        }
    }
    if let Ok(value) = std::env::var("HOME") {
        if !value.trim().is_empty() {
            return PathBuf::from(value);
        }
    }
    PathBuf::from(".")
}

pub fn load_credentials(paths: &Paths) -> Credentials {
    if let Ok(raw) = std::env::var("BILI_COOKIE") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return Credentials::from_cookie_header(trimmed);
        }
    }
    let path = paths.credentials();
    let Ok(text) = fs::read_to_string(&path) else {
        return Credentials::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_credentials(paths: &Paths, creds: &Credentials) -> BiliResult<()> {
    paths.ensure()?;
    let path = paths.credentials();
    let payload = serde_json::to_vec_pretty(creds)?;
    write_atomic(&path, &payload)
}

pub fn clear_credentials(paths: &Paths) -> BiliResult<bool> {
    let path = paths.credentials();
    if path.is_file() {
        fs::remove_file(&path)?;
        return Ok(true);
    }
    Ok(false)
}

/// Write via a sibling temp file so a crash cannot truncate the target.
pub fn write_atomic(path: &Path, payload: &[u8]) -> BiliResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, payload)?;
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        BiliError::from(err)
    })
}

/// Render a login QR as a standalone SVG string.
pub fn qr_svg(content: &str) -> BiliResult<String> {
    use qrcode::render::svg;
    let code = qrcode::QrCode::new(content.as_bytes())
        .map_err(|err| BiliError::internal(format!("二维码生成失败: {err}"), "auth"))?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(180, 180)
        .quiet_zone(true)
        .build())
}

/// Cookie used by the `doctor` command without exposing secrets.
pub fn mask_cookie(cookie: &str) -> String {
    if cookie.is_empty() {
        return String::new();
    }
    cookie
        .split(';')
        .map(|part| {
            let mut bits = part.trim().splitn(2, '=');
            let key = bits.next().unwrap_or("");
            let value = bits.next().unwrap_or("");
            if value.len() <= 4 {
                format!("{key}=****")
            } else {
                format!("{key}=…{}", &value[value.len() - 4..])
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cookie_header() {
        let creds = Credentials::from_cookie_header("SESSDATA=abc; bili_jct=def; buvid3=x");
        assert!(creds.is_logged_in());
        assert_eq!(creds.bili_jct, "def");
        assert!(creds.cookie_header().contains("SESSDATA=abc"));
    }

    #[test]
    fn parses_login_url() {
        let creds = Credentials::from_login_url(
            "https://passport.bilibili.com/login?SESSDATA=a%2Cb&bili_jct=zz&DedeUserID=42",
        );
        assert_eq!(creds.sessdata, "a%2Cb");
        assert_eq!(creds.dedeuserid, "42");
    }

    #[test]
    fn renders_qr_svg() {
        let svg = qr_svg("https://passport.bilibili.com/h5-app/passport/login/scan?x=1").unwrap();
        assert!(svg.contains("<svg"));
    }
}
