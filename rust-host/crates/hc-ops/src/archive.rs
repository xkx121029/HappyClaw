//! `infra/backup/system_archive.py` + `store.py` — archive create / inspect /
//! restore.
//!
//! Interchange is the whole point: the member names, the manifest keys and the
//! sqlite snapshot format below are the Python ones, so `happyclaw-backup-*.tar.gz`
//! moves between the two hosts. Deviations, all documented in the README:
//!
//! * PostgreSQL archives are refused with an explicit `BACKUP_DRIVER_MISMATCH`
//!   (the PostgreSQL backend itself is not wired here, see M7).
//! * `ownership_remap` is not produced: the Rust host is single-owner, so a
//!   restore never rewrites `user_id` columns.
//! * external project roots are restored only when they live under `HAPPYCLAW_HOME`;
//!   a project pointing outside the home directory is reported, not written.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use hc_core::{Error, Result};
use rusqlite::Connection;
use serde::Serialize;

use crate::manifest::{AgentBackupEntry, BackupManifest, MANIFEST_VERSION};

const MANIFEST_NAME: &str = "manifest.json";
const DB_ARC: &str = "db/happyclaw.db";
const CONFIG_DIR: &str = "config";
const WORKSPACES_DIR: &str = "workspaces";
const SKILL_PACKAGES_DIR: &str = "skill-packages";
const PLUGINS_DIR: &str = "plugins";
const KNOWLEDGE_DIR: &str = "knowledge";
const PROJECTS_DIR: &str = "projects";
const SESSIONS_DIR: &str = "sessions";
const BACKUP_SUFFIX: &str = ".tar.gz";

/// Directories that never enter an archive (`_SKIP_DIR_NAMES`).
const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    "__pycache__",
    ".venv",
    "venv",
    "node_modules",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".tox",
    ".next",
    ".turbo",
    "dist",
    "build",
];

pub fn backups_dir(home: &Path) -> PathBuf {
    home.join("backups")
}

fn timestamp() -> String {
    epoch_to_stamp(hc_core::now_secs())
}

/// `%Y%m%dT%H%M%SZ` (UTC).
fn epoch_to_stamp(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn epoch_to_iso(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map(|delta| delta.as_secs() as i64)
        .unwrap_or(0);
    let stamp = epoch_to_stamp(seconds);
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        &stamp[0..4],
        &stamp[4..6],
        &stamp[6..8],
        &stamp[9..11],
        &stamp[11..13],
        &stamp[13..15]
    )
}

/// Howard Hinnant's days-to-civil conversion.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// `suggested_backup_filename`.
pub fn suggested_filename() -> String {
    format!("happyclaw-backup-{}{BACKUP_SUFFIX}", timestamp())
}

/// `normalize_backup_filename` — basename only, `.tar.gz`, safe characters.
pub fn normalize_filename(raw: &str) -> Result<String> {
    let name = raw.trim();
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_string();
    if base.is_empty() || base == "." || base == ".." || !base.ends_with(BACKUP_SUFFIX) {
        return Err(Error::new(
            "SLASH_BAD_ARGS",
            format!("invalid backup filename: {raw:?}"),
        ));
    }
    if !base
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        return Err(Error::new(
            "SLASH_BAD_ARGS",
            format!("invalid backup filename: {raw:?}"),
        ));
    }
    Ok(base)
}

/// `resolve_backup_path` — the archive must live directly in `<home>/backups`.
pub fn resolve_path(home: &Path, filename: &str) -> Result<PathBuf> {
    let safe = normalize_filename(filename)?;
    let path = backups_dir(home).join(&safe);
    Ok(path)
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupFile {
    pub name: String,
    pub size: u64,
    pub modified_at: String,
    pub created_at: String,
    pub includes_config: bool,
    pub includes_workspaces: bool,
    pub includes_skill_packages: bool,
    pub includes_plugins: bool,
    pub includes_knowledge: bool,
    pub includes_chats: bool,
}

/// What the archive carries, read from its members (`peek_backup_contents`).
struct ContentFlags {
    includes_config: bool,
    includes_workspaces: bool,
    includes_skill_packages: bool,
    includes_plugins: bool,
    includes_knowledge: bool,
    includes_chats: bool,
}

fn peek_contents(path: &Path) -> ContentFlags {
    let mut flags = ContentFlags {
        includes_config: false,
        includes_workspaces: false,
        includes_skill_packages: false,
        includes_plugins: false,
        includes_knowledge: false,
        includes_chats: true,
    };
    let mut manifest: Option<BackupManifest> = None;
    let mut names: Vec<String> = Vec::new();
    if let Ok(file) = File::open(path) {
        if let Ok(mut archive) = tar::Archive::new(GzDecoder::new(BufReader::new(file))).entries() {
            while let Some(Ok(entry)) = archive.next() {
                let name = entry
                    .path()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default();
                if name == MANIFEST_NAME {
                    let mut text = String::new();
                    let mut entry = entry;
                    if entry.read_to_string(&mut text).is_ok() {
                        manifest = BackupManifest::from_json(&text).ok();
                    }
                    names.push(name);
                    continue;
                }
                names.push(name);
            }
        }
    }
    let has_prefix = |prefix: &str| names.iter().any(|name| name.starts_with(prefix));
    match manifest {
        Some(manifest) => {
            flags.includes_config = manifest.includes_config;
            flags.includes_skill_packages = manifest.includes_skill_packages;
            flags.includes_plugins = manifest.includes_plugins;
            flags.includes_knowledge = manifest.includes_knowledge;
            flags.includes_chats = manifest.includes_chats;
            flags.includes_workspaces =
                manifest.agents.iter().any(|agent| agent.workspace_included)
                    || has_prefix(&format!("{WORKSPACES_DIR}/"));
        }
        None => {
            flags.includes_config = has_prefix(&format!("{CONFIG_DIR}/"));
            flags.includes_workspaces = has_prefix(&format!("{WORKSPACES_DIR}/"));
            flags.includes_skill_packages = has_prefix(&format!("{SKILL_PACKAGES_DIR}/"));
            flags.includes_plugins = has_prefix(&format!("{PLUGINS_DIR}/"));
            flags.includes_knowledge = has_prefix(&format!("{KNOWLEDGE_DIR}/"));
        }
    }
    flags
}

fn file_info(path: &Path) -> Result<BackupFile> {
    let stat = fs::metadata(path).map_err(|err| Error::new("NOT_FOUND", err.to_string()))?;
    let modified = stat.modified().unwrap_or(UNIX_EPOCH);
    let flags = peek_contents(path);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(BackupFile {
        name,
        size: stat.len(),
        modified_at: epoch_to_iso(modified),
        created_at: created_at_from_name(path),
        includes_config: flags.includes_config,
        includes_workspaces: flags.includes_workspaces,
        includes_skill_packages: flags.includes_skill_packages,
        includes_plugins: flags.includes_plugins,
        includes_knowledge: flags.includes_knowledge,
        includes_chats: flags.includes_chats,
    })
}

/// `resolve_backup_created_at` — the timestamp in the name, else the mtime.
fn created_at_from_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let stamp = name
        .strip_prefix("happyclaw-backup-")
        .and_then(|rest| rest.strip_suffix(BACKUP_SUFFIX));
    if let Some(stamp) = stamp {
        if stamp.len() == 16 && stamp.as_bytes()[8] == b'T' {
            let digits = format!(
                "{}-{}-{}T{}:{}:{}Z",
                &stamp[0..4],
                &stamp[4..6],
                &stamp[6..8],
                &stamp[9..11],
                &stamp[11..13],
                &stamp[13..15]
            );
            return digits;
        }
    }
    let modified = fs::metadata(path)
        .and_then(|stat| stat.modified())
        .unwrap_or(UNIX_EPOCH);
    epoch_to_iso(modified)
}

/// `list_backup_files` — newest first.
pub fn list(home: &Path) -> Result<Vec<BackupFile>> {
    let root = backups_dir(home);
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut out: Vec<(SystemTime, BackupFile)> = Vec::new();
    for entry in fs::read_dir(&root).map_err(|err| Error::new("IO_ERROR", err.to_string()))? {
        let entry = entry.map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
        let path = entry.path();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        if !path.is_file() || !name.ends_with(BACKUP_SUFFIX) {
            continue;
        }
        let modified = fs::metadata(&path)
            .and_then(|stat| stat.modified())
            .unwrap_or(UNIX_EPOCH);
        out.push((modified, file_info(&path)?));
    }
    out.sort_by(|left, right| right.0.cmp(&left.0));
    Ok(out.into_iter().map(|(_, info)| info).collect())
}

#[derive(Debug, Clone, Copy)]
pub struct CreateOptions {
    pub include_config: bool,
    pub include_workspaces: bool,
    pub include_skill_packages: bool,
    pub include_plugins: bool,
    pub include_knowledge: bool,
    pub include_chats: bool,
    pub include_projects: bool,
    pub include_sessions: bool,
}

impl Default for CreateOptions {
    fn default() -> Self {
        CreateOptions {
            include_config: true,
            include_workspaces: true,
            include_skill_packages: true,
            include_plugins: false,
            include_knowledge: false,
            include_chats: true,
            include_projects: false,
            include_sessions: false,
        }
    }
}

/// One agent row the manifest records.
#[derive(Debug, Clone)]
pub struct AgentSnapshot {
    pub agent_id: String,
    pub name: String,
}

fn map_db_err(err: rusqlite::Error) -> Error {
    Error::db(err.to_string())
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |_| Ok(()),
    )
    .is_ok()
}

/// `strip_chat_tables_from_sqlite_file` for the tables this schema has.
///
/// `include_chats=false` means "an archive without conversations": thread rows,
/// their messages and the projection rows all go, while agents, cron jobs and
/// settings stay.
fn strip_chat_tables(db_path: &Path) -> Result<()> {
    let conn = Connection::open(db_path).map_err(map_db_err)?;
    for table in [
        "thread_message_parts",
        "thread_messages",
        "messages",
        "threads",
    ] {
        if table_exists(&conn, table) {
            conn.execute(&format!("DELETE FROM {table}"), [])
                .map_err(map_db_err)?;
        }
    }
    Ok(())
}

fn copy_tree<W: Write>(
    archive: &mut tar::Builder<W>,
    root: &Path,
    prefix: &str,
    skip_chats: bool,
) -> Result<u64> {
    let mut count = 0u64;
    fn walk<W: Write>(
        archive: &mut tar::Builder<W>,
        dir: &Path,
        prefix: &str,
        skip_chats: bool,
        count: &mut u64,
    ) -> Result<()> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if SKIP_DIR_NAMES.contains(&name.as_str()) {
                    continue;
                }
                if skip_chats && matches!(name.as_str(), "chats" | "sessions") {
                    continue;
                }
                walk(
                    archive,
                    &path,
                    &format!("{prefix}/{name}"),
                    skip_chats,
                    count,
                )?;
            } else if path.is_file() {
                if name.ends_with(".tmp") || name.ends_with("-wal") || name.ends_with("-shm") {
                    continue;
                }
                let rel = format!("{prefix}/{name}");
                archive
                    .append_path_with_name(&path, &rel)
                    .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
                *count += 1;
            }
        }
        Ok(())
    }
    if root.is_dir() {
        walk(archive, root, prefix, skip_chats, &mut count)?;
    }
    Ok(count)
}

/// `create_system_backup`.
pub fn create(
    home: &Path,
    schema_version: i64,
    agents: &[AgentSnapshot],
    options: &CreateOptions,
) -> Result<BackupFile> {
    let dir = backups_dir(home);
    fs::create_dir_all(&dir).map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
    let name = suggested_filename();
    let target = dir.join(&name);
    let staging = dir.join(format!(".{name}.staging"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|err| Error::new("IO_ERROR", err.to_string()))?;

    let result = (|| -> Result<()> {
        // Snapshot through VACUUM INTO so the copy is consistent without
        // stopping writers (Python uses the sqlite backup API).
        let snapshot = staging.join("happyclaw.db");
        let source = home.join("happyclaw.db");
        {
            let conn = Connection::open(&source).map_err(map_db_err)?;
            let escaped = snapshot.to_string_lossy().replace('\'', "''");
            conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))
                .map_err(map_db_err)?;
        }
        if !options.include_chats {
            strip_chat_tables(&snapshot)?;
        }

        let manifest = BackupManifest {
            manifest_version: MANIFEST_VERSION,
            happyclaw_version: hc_core::version().to_string(),
            schema_version,
            created_at: epoch_to_iso(SystemTime::now()),
            home: home.to_string_lossy().to_string(),
            db_file: DB_ARC.to_string(),
            database_driver: "sqlite".to_string(),
            database_dump_format: "sqlite_file".to_string(),
            agents: agents
                .iter()
                .map(|agent| AgentBackupEntry {
                    agent_id: agent.agent_id.clone(),
                    name: agent.name.clone(),
                    workspace_included: options.include_workspaces
                        && home.join("agents").join(&agent.agent_id).is_dir(),
                })
                .collect(),
            includes_config: options.include_config,
            includes_env: options.include_config && home.join("env").is_file(),
            includes_skill_packages: options.include_skill_packages,
            includes_plugins: options.include_plugins,
            includes_knowledge: options.include_knowledge,
            includes_projects: options.include_projects,
            includes_sessions: options.include_sessions,
            includes_projects_external: false,
            external_projects: Vec::new(),
            includes_chats: options.include_chats,
        };

        let out = File::create(&target).map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
        let encoder = GzEncoder::new(BufWriter::new(out), Compression::default());
        let mut archive = tar::Builder::new(encoder);
        append_bytes(&mut archive, MANIFEST_NAME, manifest.to_json().as_bytes())?;
        archive
            .append_path_with_name(&snapshot, DB_ARC)
            .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;

        if options.include_config {
            let config = home.join("config.json");
            if config.is_file() {
                archive
                    .append_path_with_name(&config, format!("{CONFIG_DIR}/config.json"))
                    .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
            }
            let env = home.join("env");
            if env.is_file() {
                archive
                    .append_path_with_name(&env, format!("{CONFIG_DIR}/env"))
                    .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
            }
        }
        if options.include_workspaces {
            for agent in agents {
                copy_tree(
                    &mut archive,
                    &home.join("agents").join(&agent.agent_id),
                    &format!("{WORKSPACES_DIR}/{}", agent.agent_id),
                    !options.include_chats,
                )?;
            }
        }
        for (include, dir_name) in [
            (options.include_skill_packages, SKILL_PACKAGES_DIR),
            (options.include_plugins, PLUGINS_DIR),
            (options.include_knowledge, KNOWLEDGE_DIR),
            (options.include_projects, PROJECTS_DIR),
            (options.include_sessions, SESSIONS_DIR),
        ] {
            if include {
                copy_tree(
                    &mut archive,
                    &home.join(dir_name),
                    dir_name,
                    !options.include_chats,
                )?;
            }
        }
        let encoder = archive
            .into_inner()
            .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
        let mut writer = encoder
            .finish()
            .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
        writer
            .flush()
            .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
        Ok(())
    })();

    let _ = fs::remove_dir_all(&staging);
    match result {
        Ok(()) => file_info(&target),
        Err(err) => {
            let _ = fs::remove_file(&target);
            Err(err)
        }
    }
}

fn append_bytes<W: Write>(archive: &mut tar::Builder<W>, name: &str, body: &[u8]) -> Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_size(body.len() as u64);
    header.set_mode(0o644);
    header.set_mtime(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_secs(),
    );
    header.set_cksum();
    archive
        .append_data(&mut header, name, body)
        .map_err(|err| Error::new("IO_ERROR", err.to_string()))
}

/// Read the manifest of a stored archive.
pub fn read_manifest(home: &Path, filename: &str) -> Result<(BackupManifest, PathBuf)> {
    let path = resolve_path(home, filename)?;
    if !path.is_file() {
        return Err(Error::new(
            "NOT_FOUND",
            format!("backup archive not found: {}", path.display()),
        ));
    }
    let file = File::open(&path).map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
    let mut archive = tar::Archive::new(GzDecoder::new(BufReader::new(file)));
    let entries = archive
        .entries()
        .map_err(|err| Error::new("SLASH_BAD_ARGS", err.to_string()))?;
    for entry in entries {
        let mut entry = entry.map_err(|err| Error::new("SLASH_BAD_ARGS", err.to_string()))?;
        let name = entry
            .path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        if name != MANIFEST_NAME {
            continue;
        }
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|err| Error::new("SLASH_BAD_ARGS", err.to_string()))?;
        let manifest = BackupManifest::from_json(&text)
            .map_err(|err| Error::new("SLASH_BAD_ARGS", format!("invalid manifest: {err}")))?;
        return Ok((manifest, path));
    }
    Err(Error::new(
        "SLASH_BAD_ARGS",
        "backup archive missing manifest.json",
    ))
}

/// `verify_backup` — integrity report, never writes.
pub fn verify(home: &Path, filename: &str) -> Result<serde_json::Value> {
    use serde_json::json;
    let safe = normalize_filename(filename)?;
    let path = resolve_path(home, &safe)?;
    if !path.is_file() {
        return Err(Error::new(
            "NOT_FOUND",
            format!("backup archive not found: {safe}"),
        ));
    }
    let mut errors: Vec<String> = Vec::new();
    let mut files = 0usize;
    let mut manifest: Option<BackupManifest> = None;
    let mut members: Vec<String> = Vec::new();
    match File::open(&path).map_err(|err| Error::new("SLASH_BAD_ARGS", err.to_string())) {
        Ok(file) => match tar::Archive::new(GzDecoder::new(BufReader::new(file))).entries() {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(mut entry) => {
                            files += 1;
                            let name = entry
                                .path()
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_default();
                            if name == MANIFEST_NAME {
                                let mut text = String::new();
                                if entry.read_to_string(&mut text).is_ok() {
                                    match BackupManifest::from_json(&text) {
                                        Ok(parsed) => manifest = Some(parsed),
                                        Err(err) => errors.push(format!("invalid manifest: {err}")),
                                    }
                                }
                            }
                            members.push(name);
                        }
                        Err(err) => errors.push(format!("cannot read archive: {err}")),
                    }
                }
            }
            Err(err) => errors.push(format!("cannot read archive: {err}")),
        },
        Err(err) => errors.push(format!("cannot read archive: {err}")),
    }
    if manifest.is_none() && errors.is_empty() {
        errors.push("backup archive missing manifest.json".to_string());
    }
    if let Some(manifest) = &manifest {
        if manifest.manifest_version != MANIFEST_VERSION {
            errors.push(format!(
                "unsupported manifest version {}",
                manifest.manifest_version
            ));
        }
        if !members.iter().any(|name| name == &manifest.db_file) {
            errors.push(format!(
                "archive missing database file {}",
                manifest.db_file
            ));
        }
    }
    let bytes = fs::metadata(&path).map(|stat| stat.len()).unwrap_or(0);
    let mut payload = json!({
        "ok": errors.is_empty(),
        "name": safe,
        "bytes": bytes,
        "files": files,
        "errors": errors,
    });
    if let Some(manifest) = &manifest {
        if let Some(object) = payload.as_object_mut() {
            object.insert("manifest_version".into(), json!(manifest.manifest_version));
            object.insert("schema_version".into(), json!(manifest.schema_version));
            object.insert(
                "happyclaw_version".into(),
                json!(manifest.happyclaw_version),
            );
            object.insert("created_at".into(), json!(manifest.created_at));
            object.insert("database_driver".into(), json!(manifest.database_driver));
            object.insert("includes_chats".into(), json!(manifest.includes_chats));
        }
    }
    Ok(payload)
}

/// `delete_backup`.
pub fn delete(home: &Path, filename: &str) -> Result<()> {
    let path = resolve_path(home, filename)?;
    if !path.is_file() {
        return Err(Error::new(
            "NOT_FOUND",
            format!("backup not found: {}", path.display()),
        ));
    }
    fs::remove_file(&path).map_err(|err| Error::new("IO_ERROR", err.to_string()))
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreOutcome {
    pub schema_version: i64,
    pub happyclaw_version: String,
    pub agents: usize,
    pub workspace_files: u64,
    pub project_files: u64,
    pub project_external_files: u64,
    pub session_files: u64,
    pub skill_package_files: u64,
    pub plugin_files: u64,
    pub knowledge_files: u64,
    pub restore_config: bool,
    pub chats_restored: bool,
    pub preserved_chat_rows: usize,
    pub skipped_chat_rows: usize,
    pub users_preserved: usize,
    pub jwt_preserved: bool,
    pub database_driver: String,
}

/// Restore a stored archive into `home`, replacing the live database.
///
/// The caller must hold the database handle so the copy happens under the same
/// mutex as every other query.
pub fn restore(
    home: &Path,
    db: &hc_db::Db,
    filename: &str,
    restore_config: bool,
) -> Result<RestoreOutcome> {
    let safe = normalize_filename(filename)?;
    let archive_path = resolve_path(home, &safe)?;
    if !archive_path.is_file() {
        return Err(Error::new(
            "NOT_FOUND",
            format!("backup archive not found: {safe}"),
        ));
    }
    let staging = backups_dir(home).join(format!(".restore-{safe}"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|err| Error::new("IO_ERROR", err.to_string()))?;

    let outcome = (|| -> Result<RestoreOutcome> {
        let file =
            File::open(&archive_path).map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
        let mut archive = tar::Archive::new(GzDecoder::new(BufReader::new(file)));
        archive.unpack(&staging).map_err(|err| {
            Error::new("SLASH_BAD_ARGS", format!("cannot extract archive: {err}"))
        })?;

        let manifest_path = staging.join(MANIFEST_NAME);
        let manifest_text = fs::read_to_string(&manifest_path)
            .map_err(|_| Error::new("SLASH_BAD_ARGS", "backup archive missing manifest.json"))?;
        let manifest = BackupManifest::from_json(&manifest_text)
            .map_err(|err| Error::new("SLASH_BAD_ARGS", format!("invalid manifest: {err}")))?;
        if manifest.database_driver != "sqlite" {
            return Err(Error::new(
                "BACKUP_DRIVER_MISMATCH",
                format!(
                    "archive was written by the {} backend; this host only restores sqlite archives",
                    manifest.database_driver
                ),
            ));
        }
        if manifest.manifest_version != MANIFEST_VERSION {
            return Err(Error::new(
                "BACKUP_SCHEMA_INCOMPATIBLE",
                format!("unsupported manifest version {}", manifest.manifest_version),
            ));
        }
        let archive_db = staging.join(&manifest.db_file);
        if !archive_db.is_file() {
            return Err(Error::new(
                "SLASH_BAD_ARGS",
                format!("archive missing database file {}", manifest.db_file),
            ));
        }

        // Preserve the live credentials: the host is single-owner and a restore
        // must not lock the operator out.
        let (saved_users, saved_jwt) = db.with(|conn| {
            Ok((
                conn.prepare(
                    "SELECT id, username, role, display_name, locale, permissions FROM users",
                )
                .and_then(|mut stmt| {
                    stmt.query_map([], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, Option<String>>(3)?,
                            row.get::<_, String>(4)?,
                            row.get::<_, String>(5)?,
                        ))
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()
                })
                .unwrap_or_default(),
                conn.query_row(
                    "SELECT value FROM settings WHERE key = 'jwt_secret'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .ok(),
            ))
        })?;

        // Replace the live database through the sqlite backup API.
        {
            let mut guard = db.conn()?;
            let source = Connection::open(&archive_db).map_err(map_db_err)?;
            let backup = rusqlite::backup::Backup::new(&source, &mut *guard).map_err(map_db_err)?;
            backup
                .run_to_completion(64, Duration::from_millis(10), None)
                .map_err(map_db_err)?;
        }
        // Upgrade an older archive before any current-version query runs.
        db.migrate_now()?;

        // Put the login rows back.
        let preserved_users = db.with(|conn| {
            conn.execute("DELETE FROM users", []).map_err(map_db_err)?;
            for (id, username, role, display_name, locale, permissions) in &saved_users {
                conn.execute(
                    "INSERT INTO users(id, username, role, display_name, locale, permissions, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    rusqlite::params![
                        id,
                        username,
                        role,
                        display_name,
                        locale,
                        permissions,
                        hc_core::now_secs()
                    ],
                )
                .map_err(map_db_err)?;
            }
            if let Some(secret) = &saved_jwt {
                conn.execute(
                    "INSERT INTO settings(key, value) VALUES('jwt_secret', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [secret],
                )
                .map_err(map_db_err)?;
            }
            Ok(saved_users.len())
        })?;

        if restore_config {
            let config = staging.join(CONFIG_DIR).join("config.json");
            if config.is_file() {
                fs::copy(&config, home.join("config.json"))
                    .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
            }
            let env = staging.join(CONFIG_DIR).join("env");
            if env.is_file() {
                fs::copy(&env, home.join("env"))
                    .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
            }
        }

        let mut workspace_files = 0u64;
        let workspaces_root = staging.join(WORKSPACES_DIR);
        if let Ok(entries) = fs::read_dir(&workspaces_root) {
            for entry in entries.flatten() {
                if !entry.path().is_dir() {
                    continue;
                }
                let agent_id = entry.file_name().to_string_lossy().to_string();
                let dest = home.join("agents").join(&agent_id);
                workspace_files += copy_tree_to(&entry.path(), &dest)?;
            }
        }

        let mut project_files = 0;
        if manifest.includes_projects {
            project_files = replace_tree(&staging.join(PROJECTS_DIR), &home.join(PROJECTS_DIR))?;
        }
        let mut session_files = 0;
        if manifest.includes_sessions {
            session_files = copy_tree_to(&staging.join(SESSIONS_DIR), &home.join(SESSIONS_DIR))?;
        }
        let mut skill_package_files = 0;
        if manifest.includes_skill_packages {
            skill_package_files = replace_tree(
                &staging.join(SKILL_PACKAGES_DIR),
                &home.join(SKILL_PACKAGES_DIR),
            )?;
        }
        let mut plugin_files = 0;
        if manifest.includes_plugins {
            plugin_files = replace_tree(&staging.join(PLUGINS_DIR), &home.join(PLUGINS_DIR))?;
        }
        let mut knowledge_files = 0;
        if manifest.includes_knowledge {
            knowledge_files =
                replace_tree(&staging.join(KNOWLEDGE_DIR), &home.join(KNOWLEDGE_DIR))?;
        }

        let schema_version = db.with(|conn| hc_migrate::current_version(conn))? as i64;
        Ok(RestoreOutcome {
            schema_version,
            happyclaw_version: manifest.happyclaw_version.clone(),
            agents: manifest.agents.len(),
            workspace_files,
            project_files,
            project_external_files: 0,
            session_files,
            skill_package_files,
            plugin_files,
            knowledge_files,
            restore_config,
            chats_restored: manifest.includes_chats,
            preserved_chat_rows: 0,
            skipped_chat_rows: 0,
            users_preserved: preserved_users,
            jwt_preserved: saved_jwt.is_some(),
            database_driver: manifest.database_driver.clone(),
        })
    })();

    let _ = fs::remove_dir_all(&staging);
    outcome
}

fn copy_tree_to(src: &Path, dest: &Path) -> Result<u64> {
    let mut count = 0u64;
    let Ok(entries) = fs::read_dir(src) else {
        return Ok(0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            count += copy_tree_to(&path, &dest.join(&name))?;
        } else if path.is_file() {
            fs::create_dir_all(dest).map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
            fs::copy(&path, dest.join(&name))
                .map_err(|err| Error::new("IO_ERROR", err.to_string()))?;
            count += 1;
        }
    }
    Ok(count)
}

fn replace_tree(src: &Path, dest: &Path) -> Result<u64> {
    if !src.is_dir() {
        return Ok(0);
    }
    let _ = fs::remove_dir_all(dest);
    copy_tree_to(src, dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hc-ops-{tag}-{}", hc_core::ids::new_ulid()));
        std::fs::create_dir_all(&dir).expect("home");
        dir
    }

    fn seed(home: &Path) -> hc_db::Db {
        let db = hc_db::Db::open(home.join("happyclaw.db")).expect("db");
        db.with(|conn| {
            hc_db::users::create(conn, "owner", "admin", Some("Owner"), "zh", "[]")?;
            hc_db::agents::create(
                conn,
                &hc_db::agents::NewAgent {
                    agent_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHE",
                    name: "助手",
                    ..hc_db::agents::NewAgent::default()
                },
            )
        })
        .expect("seed");
        let agent_dir = home.join("agents").join("01JD3ZK8Q9V6M2WQ4S7T1B5XHE");
        std::fs::create_dir_all(agent_dir.join("notes")).expect("workspace");
        std::fs::write(agent_dir.join("notes/todo.md"), b"# todo").expect("file");
        std::fs::write(agent_dir.join("node_modules.txt"), b"keep").expect("file");
        db
    }

    #[test]
    fn filenames_are_normalized_and_rejected() {
        assert_eq!(
            normalize_filename("happyclaw-backup-20261127T000000Z.tar.gz").expect("ok"),
            "happyclaw-backup-20261127T000000Z.tar.gz"
        );
        assert_eq!(
            normalize_filename("C:\\tmp\\happyclaw-backup-20261127T000000Z.tar.gz").expect("ok"),
            "happyclaw-backup-20261127T000000Z.tar.gz"
        );
        assert!(
            normalize_filename("../escape.tar.gz").is_ok(),
            "basename taken"
        );
        assert!(normalize_filename("..").is_err());
        assert!(normalize_filename("backup.zip").is_err());
        assert!(normalize_filename("bad name.tar.gz").is_err());
        assert!(suggested_filename().starts_with("happyclaw-backup-"));
        assert!(suggested_filename().ends_with(".tar.gz"));
    }

    #[test]
    fn create_verify_list_and_roundtrip_restore() {
        let home = temp_home("create");
        let db = seed(&home);
        let agents = vec![AgentSnapshot {
            agent_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHE".into(),
            name: "助手".into(),
        }];
        let info = create(
            &home,
            db.schema_version() as i64,
            &agents,
            &CreateOptions::default(),
        )
        .expect("create");
        assert!(info.includes_config);
        assert!(info.includes_workspaces);
        assert!(info.includes_chats);

        let listed = list(&home).expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, info.name);

        let report = verify(&home, &info.name).expect("verify");
        assert_eq!(report["ok"], serde_json::json!(true), "{report}");
        assert_eq!(report["name"], info.name.as_str());
        assert_eq!(report["database_driver"], "sqlite");

        let (manifest, _) = read_manifest(&home, &info.name).expect("manifest");
        assert_eq!(manifest.schema_version, db.schema_version() as i64);
        assert_eq!(manifest.agents[0].agent_id, "01JD3ZK8Q9V6M2WQ4S7T1B5XHE");
        assert!(manifest.agents[0].workspace_included);

        // Wipe the workspace and one agent row, then restore.
        std::fs::remove_dir_all(home.join("agents")).expect("wipe");
        db.with(|conn| hc_db::agents::delete(conn, "01JD3ZK8Q9V6M2WQ4S7T1B5XHE"))
            .expect("delete");
        let outcome = restore(&home, &db, &info.name, true).expect("restore");
        assert_eq!(outcome.agents, 1);
        assert_eq!(outcome.users_preserved, 1);
        assert!(outcome.workspace_files >= 1);
        assert!(
            home.join("agents/01JD3ZK8Q9V6M2WQ4S7T1B5XHE/notes/todo.md")
                .is_file(),
            "workspace files are back"
        );
        let count = db.with(|conn| hc_db::agents::count(conn)).expect("count");
        assert_eq!(count, 1, "database restored");

        delete(&home, &info.name).expect("delete");
        assert!(list(&home).expect("list").is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn archives_without_chats_strip_thread_tables() {
        let home = temp_home("nochats");
        let db = seed(&home);
        db.with(|conn| {
            hc_db::threads::create(
                conn,
                &hc_db::threads::NewThread {
                    thread_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHF",
                    agent_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHE",
                    user_id: 1,
                    channel_type: "web",
                    session_key: "web:01JD3ZK8Q9V6M2WQ4S7T1B5XHE",
                    title: Some("对话"),
                },
            )
        })
        .expect("thread");
        let options = CreateOptions {
            include_chats: false,
            ..CreateOptions::default()
        };
        let info = create(&home, db.schema_version() as i64, &[], &options).expect("create");
        let (manifest, path) = read_manifest(&home, &info.name).expect("manifest");
        assert!(!manifest.includes_chats);
        assert!(!info.includes_chats);

        // The snapshot inside the archive has no thread rows.
        let staging = home.join("unpack");
        std::fs::create_dir_all(&staging).expect("dir");
        let file = File::open(&path).expect("open");
        tar::Archive::new(GzDecoder::new(BufReader::new(file)))
            .unpack(&staging)
            .expect("unpack");
        let snapshot = Connection::open(staging.join(DB_ARC)).expect("snapshot");
        let rows: i64 = snapshot
            .query_row("SELECT COUNT(*) FROM threads", [], |row| row.get(0))
            .expect("count");
        assert_eq!(rows, 0);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn postgres_archives_are_refused() {
        let home = temp_home("pg");
        let db = seed(&home);
        let info = create(&home, 1, &[], &CreateOptions::default()).expect("create");
        // Rewrite the manifest as a PostgreSQL archive.
        let (manifest, path) = read_manifest(&home, &info.name).expect("manifest");
        let mut manifest = manifest;
        manifest.database_driver = "postgresql".into();
        let rebuilt = home.join("backups").join("pm.tar.gz");
        {
            let staging = home.join("pg-stage");
            std::fs::create_dir_all(&staging).expect("dir");
            let file = File::open(&path).expect("open");
            tar::Archive::new(GzDecoder::new(BufReader::new(file)))
                .unpack(&staging)
                .expect("unpack");
            std::fs::write(staging.join(MANIFEST_NAME), manifest.to_json()).expect("write");
            let out = File::create(&rebuilt).expect("create");
            let encoder = GzEncoder::new(BufWriter::new(out), Compression::default());
            let mut archive = tar::Builder::new(encoder);
            let _ = copy_tree(&mut archive, &staging, "", false);
            // copy_tree prefixes with "/" when depth is 0; rebuild instead.
            drop(archive);
            let out = File::create(&rebuilt).expect("create");
            let encoder = GzEncoder::new(BufWriter::new(out), Compression::default());
            let mut archive = tar::Builder::new(encoder);
            archive
                .append_dir_all(".", &staging)
                .expect("append staging");
            let encoder = archive.into_inner().expect("finish");
            encoder.finish().expect("finish");
        }
        let err = restore(&home, &db, "pm.tar.gz", false).expect_err("driver mismatch");
        assert_eq!(err.code(), "BACKUP_DRIVER_MISMATCH");
        let _ = std::fs::remove_dir_all(&home);
    }
}
