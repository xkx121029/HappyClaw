//! Operations surface (M6): archives, self-check, TLS material.
//!
//! * [`manifest`] / [`archive`] — the `happyclaw-backup-<ts>.tar.gz` format.
//!   Byte layout matches `infra/backup/system_archive.py` so an archive written
//!   by either host restores into the other: `manifest.json`, `db/happyclaw.db`,
//!   `config/{config.json,env}`, `workspaces/<agent_id>/…`, `skill-packages/`,
//!   `plugins/`, `knowledge/`, `projects/`, `sessions/`.
//! * [`selfcheck`] — the diagnostics payload behind `GET /api/health/selfcheck`.
//! * [`tls`] — certificate discovery for `~/.happyclaw/ssl`.

pub mod archive;
pub mod manifest;
pub mod selfcheck;
pub mod tls;

pub use archive::{
    backups_dir, create, delete, list, normalize_filename, resolve_path, restore,
    suggested_filename, verify, BackupFile, CreateOptions, RestoreOutcome,
};
pub use manifest::{AgentBackupEntry, BackupManifest, ExternalProjectEntry, MANIFEST_VERSION};
pub use selfcheck::{run_selfcheck, SelfCheckPaths};
pub use tls::{certificate_pair, TlsMaterial};
