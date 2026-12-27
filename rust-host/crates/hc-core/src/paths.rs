//! `$HAPPYCLAW_HOME` layout: `~/.happyclaw` by default.
//!
//! Mirrors `src/happyclaw/infra/utils/paths.py` for the subset the Rust side
//! needs today. The Python layout is the contract: both binaries must resolve
//! the same database file for the same home directory.

use std::env;
use std::path::{Path, PathBuf};

/// Default directory name under the user's home.
pub const DEFAULT_HOME_DIR: &str = ".happyclaw";
pub const DB_FILE: &str = "happyclaw.db";
pub const LOG_DIR: &str = "logs";
pub const LOG_FILE: &str = "happyclaw.log";
pub const CONFIG_FILE: &str = "config.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathLayout {
    root: PathBuf,
}

impl PathLayout {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        PathLayout { root: root.into() }
    }

    /// `HAPPYCLAW_HOME`, then the legacy `HAPPYCLAW_HOME`, then `~/.happyclaw`.
    pub fn from_env() -> Self {
        let raw = first_non_empty(&["HAPPYCLAW_HOME", "HAPPYCLAW_HOME"]);
        match raw {
            Some(value) => PathLayout::new(expand_user(&value)),
            None => PathLayout::new(user_home().join(DEFAULT_HOME_DIR)),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn db(&self) -> PathBuf {
        self.root.join(DB_FILE)
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join(LOG_DIR)
    }

    pub fn log(&self) -> PathBuf {
        self.logs_dir().join(LOG_FILE)
    }

    pub fn config(&self) -> PathBuf {
        self.root.join(CONFIG_FILE)
    }

    pub fn ensure_root(&self) -> std::io::Result<&Path> {
        std::fs::create_dir_all(&self.root)?;
        Ok(&self.root)
    }

    pub fn ensure_logs_dir(&self) -> std::io::Result<PathBuf> {
        let dir = self.logs_dir();
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }
}

fn first_non_empty(keys: &[&str]) -> Option<String> {
    keys.iter()
        .filter_map(|key| env::var(key).ok())
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
}

/// Expand a leading `~` the same way Python's `Path.expanduser()` does.
fn expand_user(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return user_home().join(rest);
    }
    if raw == "~" {
        return user_home();
    }
    PathBuf::from(raw)
}

/// `USERPROFILE` on Windows, `HOME` elsewhere.
fn user_home() -> PathBuf {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    match env::var(key) {
        Ok(value) if !value.trim().is_empty() => PathBuf::from(value),
        _ => env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(".")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_derives_child_paths() {
        let layout = PathLayout::new("C:/tmp/hc-home");
        assert_eq!(layout.db(), PathBuf::from("C:/tmp/hc-home/happyclaw.db"));
        assert_eq!(
            layout.log(),
            PathBuf::from("C:/tmp/hc-home/logs/happyclaw.log")
        );
        assert_eq!(layout.config(), PathBuf::from("C:/tmp/hc-home/config.json"));
    }
}
