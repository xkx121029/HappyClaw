//! `infra/backup/manifest.py` — the archive manifest.
//!
//! Key order in `to_json` follows the Python dataclass so a diff of two archives
//! written by the two hosts stays readable.

use serde::{Deserialize, Serialize};

pub const MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentBackupEntry {
    pub agent_id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub workspace_included: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalProjectEntry {
    pub project_id: String,
    pub root_dir: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub manifest_version: u32,
    pub happyclaw_version: String,
    pub schema_version: i64,
    pub created_at: String,
    pub home: String,
    #[serde(default = "default_db_file")]
    pub db_file: String,
    #[serde(default = "default_driver")]
    pub database_driver: String,
    #[serde(default = "default_dump_format")]
    pub database_dump_format: String,
    #[serde(default)]
    pub agents: Vec<AgentBackupEntry>,
    #[serde(default = "default_true")]
    pub includes_config: bool,
    #[serde(default)]
    pub includes_env: bool,
    #[serde(default = "default_true")]
    pub includes_skill_packages: bool,
    #[serde(default)]
    pub includes_plugins: bool,
    #[serde(default)]
    pub includes_knowledge: bool,
    #[serde(default)]
    pub includes_projects: bool,
    #[serde(default)]
    pub includes_sessions: bool,
    #[serde(default)]
    pub includes_projects_external: bool,
    #[serde(default)]
    pub external_projects: Vec<ExternalProjectEntry>,
    #[serde(default = "default_true")]
    pub includes_chats: bool,
}

fn default_db_file() -> String {
    "db/happyclaw.db".to_string()
}

fn default_driver() -> String {
    "sqlite".to_string()
}

fn default_dump_format() -> String {
    "sqlite_file".to_string()
}

impl BackupManifest {
    /// `manifest.to_json()` — pretty, non-ASCII preserved.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn from_json(text: &str) -> serde_json::Result<Self> {
        serde_json::from_str(text)
    }

    /// `_is_lightclaw_migration_archive`.
    pub fn is_lightclaw_migration(&self) -> bool {
        self.happyclaw_version.ends_with("-migrated-from-lightclaw")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_and_keeps_python_defaults() {
        let manifest = BackupManifest {
            manifest_version: MANIFEST_VERSION,
            happyclaw_version: "1.0.0".into(),
            schema_version: 24,
            created_at: "2026-11-27T00:00:00Z".into(),
            home: "/home/u/.happyclaw".into(),
            db_file: default_db_file(),
            database_driver: default_driver(),
            database_dump_format: default_dump_format(),
            agents: vec![AgentBackupEntry {
                agent_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHE".into(),
                name: "助手".into(),
                workspace_included: true,
            }],
            includes_config: true,
            includes_env: true,
            includes_skill_packages: true,
            includes_plugins: false,
            includes_knowledge: true,
            includes_projects: false,
            includes_sessions: false,
            includes_projects_external: false,
            external_projects: Vec::new(),
            includes_chats: true,
        };
        let text = manifest.to_json();
        assert!(text.contains("\"includes_knowledge\": true"));
        assert!(text.contains("助手"), "non-ASCII is not escaped");
        assert_eq!(BackupManifest::from_json(&text).expect("parse"), manifest);
    }

    #[test]
    fn missing_optional_keys_fall_back_to_defaults() {
        let manifest = BackupManifest::from_json(
            r#"{"manifest_version":1,"happyclaw_version":"1.0.0","schema_version":1,
                "created_at":"2026-11-27T00:00:00Z","home":"/tmp/home"}"#,
        )
        .expect("parse");
        assert_eq!(manifest.database_driver, "sqlite");
        assert_eq!(manifest.db_file, "db/happyclaw.db");
        assert!(manifest.includes_config && manifest.includes_skill_packages);
        assert!(!manifest.includes_env, "env is opt-in");
        assert!(manifest.includes_chats, "chats default to included");
        assert!(!manifest.is_lightclaw_migration());
    }
}
