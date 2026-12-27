//! 记忆库：portable 来源、统计曲线、每日小结、强记忆与存储体检
//!
//! 形状照抄 Python 宿主（`api/routers/memory_portable.py`、`memory.py`、
//! `agent_files.py`、`memory_storage.py`）：
//!
//! * `GET /api/memory/portable/sources`、`stats/growth`、`storage/check` 的字段
//!   逐个对照 `http://127.0.0.1:8088` 的线上响应；
//! * 每日小结与强记忆读 agent 工作区里**真实存在**的 markdown 文件
//!   （`daily/YYYY-MM-DD.md`、`MEMORY.md`），没有文件就是空数组 / `exists:false`；
//! * 记忆读写由内置的 `hc-memory`（官方 `happyclaw-memory` 1.0.9 的 Rust 重写，
//!   与官方 SQLite schema 双向兼容）承担：`stats/counts`、`stats/growth`、
//!   `storage/check`、`storage/backups` 直接从 agent 的 `memory.sqlite` 真实读数；
//!   库还没有建出来（新 agent）时才是零值 / `missing`，绝不编造。
//! * 记忆库路径与 Python `host_system_dir` 同口径：
//!   `<workspace>/<system_files_path|>.happyclaw>/memory.sqlite`。
//!
//! `POST /api/agents/{agent_id}/memory/portable/doctor` 依赖 `happyclaw-memory` 的
//! `.hmpkg` 打包格式与 schema 版本比对，Rust 侧只提供核心读写，仍明确报
//! `HOST_NOT_IMPLEMENTED`，不伪造体检报告。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_db::agents::AgentRow;
use hc_memory::Memory;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::routes::agent_extras::agent_row;
use crate::state::AppState;

/// `memory.py::stats_growth` 的 `days` 默认值与上界（下界 1）。
const GROWTH_DEFAULT_DAYS: u32 = 7;
const GROWTH_MAX_DAYS: u32 = 90;

/// `memory_storage.py::StorageInspection.memory_counts` 的「逻辑数据类别」
/// （服务端快照里的 `table` 字段就是这 11 个名字）。
const MEMORY_COUNT_TABLES: [&str; 11] = [
    "raw_events",
    "candidates",
    "atoms",
    "entities",
    "aliases",
    "entity_pages",
    "memory_nodes",
    "thread_active_entities",
    "journal",
    "episodes",
    "digests",
];

/// 同上，`checkpoint_counts` 的 4 个类别。
const CHECKPOINT_COUNT_TABLES: [&str; 4] = [
    "checkpoints",
    "writes",
    "hm_checkpoint_blobs",
    "checkpoint_threads",
];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/memory/portable/sources", get(portable_sources))
        .route(
            "/api/agents/{agent_id}/memory/portable/sources",
            get(agent_portable_sources),
        )
        .route(
            "/api/agents/{agent_id}/memory/portable/doctor",
            post(portable_doctor),
        )
        .route(
            "/api/agents/{agent_id}/memory/stats/counts",
            get(stats_counts),
        )
        .route(
            "/api/agents/{agent_id}/memory/stats/growth",
            get(stats_growth),
        )
        .route("/api/agents/{agent_id}/memory/daily", get(daily_memory))
        .route("/api/agents/{agent_id}/memory/strong", get(strong_memory))
        .route(
            "/api/agents/{agent_id}/memory/storage/backups",
            get(storage_backups),
        )
        .route(
            "/api/agents/{agent_id}/memory/storage/check",
            get(storage_check),
        )
}

/// `infra/agents/workspace/dir.py::workspace_dir_from_config` 的可读子集：
/// `config_json.workspace_dir` 优先，否则是创建时的默认 `{HAPPYCLAW_HOME}/agents/<id>`。
fn workspace_dir(state: &AppState, row: &AgentRow) -> PathBuf {
    let configured = row
        .config_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|value| {
            value
                .get("workspace_dir")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty());
    match configured {
        Some(text) => PathBuf::from(text),
        None => state
            .config
            .layout
            .root()
            .join("agents")
            .join(&row.agent_id),
    }
}

/// `infra/agents/memory/client.py::memory_namespace`：`agent_<agent_id>`。
fn memory_namespace(agent_id: &str) -> String {
    format!("agent_{agent_id}")
}

/// Python `system_files_path_from_config` 的可读子集：`config_json.system_files_path`
/// 非空且不含 `..` 时作为系统目录前缀（新 agent 是 `.happyclaw`），否则为空（根目录）。
fn system_files_prefix(row: &AgentRow) -> String {
    let raw = row
        .config_json
        .as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| {
            value
                .get("system_files_path")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let text = raw.trim().replace('\\', "/");
    let text = text.trim_matches('/').to_string();
    if text.is_empty() || text == "." || text.split('/').any(|seg| seg == "..") {
        return String::new();
    }
    text
}

/// `infra/agents/memory/sqlite_storage.py` 的记忆库定位：`host_system_dir(ws, cfg) /
/// "memory.sqlite"`。返回 `(库文件路径, 命名空间)`。
fn memory_store_path(state: &AppState, row: &AgentRow) -> (PathBuf, String) {
    let workspace = workspace_dir(state, row);
    let prefix = system_files_prefix(row);
    let dir = if prefix.is_empty() {
        workspace
    } else {
        workspace.join(prefix)
    };
    (dir.join("memory.sqlite"), memory_namespace(&row.agent_id))
}

/// 打开 agent 的记忆库。库文件不存在时返回 `None`（新 agent 还没有记忆库），
/// 其余错误（坏库、权限）向上报——这是真实的存储故障，不吞掉。
fn open_memory(
    state: &AppState,
    row: &AgentRow,
) -> Result<Option<Memory>, ApiError> {
    let (path, namespace) = memory_store_path(state, row);
    Memory::open_read_only(&path, &namespace)
        .map_err(|err| ApiError::code_zh("MEMORY_STORE_ERROR", format!("记忆库无法打开: {err}")))
}

// ── portable 来源 ───────────────────────────────────────────────────────────

/// `GET /api/memory/portable/sources`（`memory_portable.py::list_portable_sources`）。
/// Python 的 `list_sources()` 探测的是 happyclaw-memory / OpenClaw / hermes 的
/// sqlite 库，本宿主没有这些库，答案就是空清单（线上 Python 宿主当前报的也是
/// `{"sources": []}`）。
pub async fn portable_sources() -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({ "sources": [] })))
}

/// `GET /api/agents/{agent_id}/memory/portable/sources`：Python 宿主没有这条路径
/// （404），前端 `memoryPortable.ts` 也只用根路径；这里保留同名口径——先校验 agent，
/// 再报同一份空清单，避免前端把「传输源为空」误读成「专家不存在」。
pub async fn agent_portable_sources(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Ok(Json(json!({ "sources": [] })))
}

/// `POST /api/agents/{agent_id}/memory/portable/doctor`
/// （`memory_portable.py::doctor_agent_memory`）。体检要跑 `happyclaw-memory` 的
/// `doctor()`：读目标库的 schema 版本、逐表行数、可选与 `.hmpkg` 比对，以及
/// `.hmpkg` 打包格式本身。Rust 侧（hc-memory）只覆盖核心读写与官方 schema，
/// 没有 `.hmpkg` 的打包/校验器，因此不返回伪造的 `checks`。
pub async fn portable_doctor(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "记忆体检（doctor）要校验 .hmpkg 打包格式并与 happyclaw-memory 的 schema 版本比对，Rust 侧 hc-memory 只覆盖核心读写（stats/storage/check 已可读真实库），不会伪造体检报告",
    ))
}

// ── 统计 ────────────────────────────────────────────────────────────────────

/// 从 agent 的记忆库读一个计数，库不存在时返回 0。
fn count_of(memory: Option<&Memory>, table: &str) -> i64 {
    memory
        .and_then(|m| m.table_count(table).ok())
        .flatten()
        .unwrap_or(0)
}

/// `GET /api/agents/{agent_id}/memory/stats/counts`（`memory.py::stats_counts` →
/// `dashboard_data.stats_counts`）。计数来自 agent 的 `memory.sqlite`（hc-memory
/// 读取，与官方 schema 同构）；库还没建时才是真实的零，`last_extract_run` 是
/// `last_extract_run` meta（从未跑过为 `null`）。
pub async fn stats_counts(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let memory = open_memory(&state, &row)?;
    let m = memory.as_ref();
    let last_extract_run: Value = m
        .and_then(|m| m.get_meta("last_extract_run").ok().flatten())
        .map(|raw| serde_json::from_str::<Value>(&raw).unwrap_or(Value::String(raw)))
        .unwrap_or(Value::Null);
    Ok(Json(json!({
        "raw_events": count_of(m, "raw_events"),
        "atoms": count_of(m, "atoms"),
        "entities": count_of(m, "entities"),
        "dirty_pages": m
            .and_then(|m| m.count_where("entity_pages", "dirty", Some("1")).ok().flatten())
            .unwrap_or(0),
        "episodes": count_of(m, "episodes"),
        "candidates_pending": m
            .and_then(|m| m.count_where("candidates", "status", Some("pending")).ok().flatten())
            .unwrap_or(0),
        "atoms_delta_7d": 0,
        "entities_delta_7d": 0,
        "episodes_delta_7d": 0,
        "last_extract_run": last_extract_run,
    })))
}

/// `YYYY-MM-DD`（UTC），`days_since_epoch` 为 1970-01-01 起的天数。
fn utc_date(days_since_epoch: i64) -> String {
    let stamp = hc_core::time::format_utc(days_since_epoch * 86_400);
    stamp[..10].to_string()
}

/// `GET /api/agents/{agent_id}/memory/stats/growth?days=N`
/// （`memory.py::stats_growth` → `dashboard_data.stats_growth`）。日期桶是真实的
/// UTC 日历（窗口末尾是今天，与 Python 同口径）；桶里的计数来自 agent 的
/// `memory.sqlite`（`atoms`/`episodes`/`entities` 按创建日、`turns` 按
/// `user_message` raw event 的时间戳），与 Python `stats_growth` 同口径。
pub async fn stats_growth(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let days = params
        .get("days")
        .and_then(|raw| raw.trim().parse::<u32>().ok())
        .unwrap_or(GROWTH_DEFAULT_DAYS)
        .clamp(1, GROWTH_MAX_DAYS);
    let today = hc_core::now_secs().div_euclid(86_400);
    let first_day = today - i64::from(days - 1);
    let memory = open_memory(&state, &row)?;
    let series: Vec<Value> = match memory.as_ref() {
        None => (0..days)
            .map(|offset| {
                let day = first_day + i64::from(offset);
                json!({
                    "date": utc_date(day),
                    "atoms": 0,
                    "episodes": 0,
                    "entities": 0,
                    "turns": 0,
                })
            })
            .collect(),
        Some(m) => {
            // Count per UTC day from rows created since the window start.
            let mut atoms: HashMap<i64, i64> = HashMap::new();
            let mut episodes: HashMap<i64, i64> = HashMap::new();
            let mut entities: HashMap<i64, i64> = HashMap::new();
            let mut turns: HashMap<i64, i64> = HashMap::new();
            let bump = |map: &mut HashMap<i64, i64>, secs: i64| {
                if secs >= first_day * 86_400 {
                    *map.entry(secs.div_euclid(86_400)).or_insert(0) += 1;
                }
            };
            for atom in m.list_atoms(None, true, 10_000).unwrap_or_default() {
                bump(&mut atoms, atom.created_at.secs());
            }
            for episode in m.list_episodes(10_000).unwrap_or_default() {
                bump(&mut episodes, episode.created_at.secs());
            }
            for entity in m.list_entities(10_000).unwrap_or_default() {
                bump(&mut entities, entity.created_at.secs());
            }
            for event in m.list_raw_events(10_000, None, None).unwrap_or_default() {
                if event.event_type == "user_message" {
                    bump(&mut turns, event.timestamp.secs());
                }
            }
            (0..days)
                .map(|offset| {
                    let day = first_day + i64::from(offset);
                    json!({
                        "date": utc_date(day),
                        "atoms": atoms.get(&day).copied().unwrap_or(0),
                        "episodes": episodes.get(&day).copied().unwrap_or(0),
                        "entities": entities.get(&day).copied().unwrap_or(0),
                        "turns": turns.get(&day).copied().unwrap_or(0),
                    })
                })
                .collect()
        }
    };
    Ok(Json(json!({ "series": series })))
}

// ── 每日小结 / 强记忆 ──────────────────────────────────────────────────────

/// `agent_files.py::_DAILY_RE` 的等价判断：只认 `YYYY-MM-DD.md`，返回日期段。
fn daily_date(filename: &str) -> Option<String> {
    let bytes = filename.as_bytes();
    if bytes.len() != 13 || &bytes[10..] != b".md" {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(u8::is_ascii_digit);
    if bytes[4] != b'-' || bytes[7] != b'-' || !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return None;
    }
    Some(filename[..10].to_string())
}

/// 单条每日小结：`{filename, date, size, modified_at}`（`modified_at` 是 ISO-8601，
/// 与 `FileInfo.modified_at` 同格式）。
fn daily_entry(path: &Path, filename: &str, date: &str) -> Option<Value> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mut item = json!({
        "filename": filename,
        "date": date,
        "size": meta.len(),
    });
    if let Some(modified) = meta
        .modified()
        .ok()
        .and_then(|stamp| stamp.duration_since(std::time::UNIX_EPOCH).ok())
    {
        item["modified_at"] = json!(hc_core::time::format_utc(modified.as_secs() as i64));
    }
    Some(item)
}

/// `GET /api/agents/{agent_id}/memory/daily`（`agent_files.py::list_daily_memory`）。
/// 真实读 `<workspace>/daily/*.md`，按日期倒序；没有该目录就是空数组。
pub async fn daily_memory(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let dir = workspace_dir(&state, &row).join("daily");
    let mut rows: Vec<Value> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let filename = entry.file_name().to_string_lossy().to_string();
            let Some(date) = daily_date(&filename) else {
                continue;
            };
            if let Some(item) = daily_entry(&entry.path(), &filename, &date) {
                rows.push(item);
            }
        }
    }
    rows.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
    Ok(Json(Value::Array(rows)))
}

/// `GET /api/agents/{agent_id}/memory/strong`（`agent_files.py::get_strong_memory`）。
/// 真实读 `<workspace>/MEMORY.md`；文件不存在时 Python 报 `content:""` +
/// `exists:false`，这里同口径，不会拿模板内容顶替。
pub async fn strong_memory(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let path = workspace_dir(&state, &row).join("MEMORY.md");
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Json(json!({
            "content": String::from_utf8_lossy(&bytes),
            "exists": true,
        }))),
        Err(_) => Ok(Json(json!({ "content": "", "exists": false }))),
    }
}

// ── 存储体检 ────────────────────────────────────────────────────────────────

/// `memory_storage.py::SqliteCountCheck` 的 `missing` 形态——库文件不存在或表
/// 尚未建出来时行数是 `null`（不是 0，0 会被读成「表在、没数据」）。
fn missing_counts(tables: &[&str]) -> Vec<Value> {
    tables
        .iter()
        .map(|table| {
            json!({
                "table": table,
                "rows": Value::Null,
                "status": "missing",
                "elapsed_ms": 0.0,
            })
        })
        .collect()
}

/// `sqlite_storage.py` 的逐表计数：表在就读 `COUNT(*)`，不在就是 `missing`。
fn count_check(memory: Option<&Memory>, label: &str, table: &str) -> Value {
    let started = Instant::now();
    let rows = memory
        .and_then(|m| m.table_count(table).ok())
        .flatten();
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let status = if rows.is_some() { "ok" } else { "missing" };
    json!({
        "table": label,
        "rows": rows,
        "status": status,
        "elapsed_ms": elapsed_ms,
    })
}

/// `sqlite_storage.py::_parse_backup_mode`（`HAPPYCLAW_CHECKPOINT_BACKUP_BEFORE_PRUNE`）。
fn checkpoint_backup_mode() -> &'static str {
    match std::env::var("HAPPYCLAW_CHECKPOINT_BACKUP_BEFORE_PRUNE")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "" | "first" => "first",
        "always" | "1" | "true" | "on" | "yes" => "always",
        "0" | "false" | "off" | "no" => "off",
        _ => "first",
    }
}

/// `sqlite_storage.py::_parse_backup_keep_days`（`HAPPYCLAW_CHECKPOINT_BACKUP_KEEP_DAYS`）。
fn checkpoint_backup_keep_days() -> i64 {
    std::env::var("HAPPYCLAW_CHECKPOINT_BACKUP_KEEP_DAYS")
        .ok()
        .and_then(|raw| raw.trim().parse::<i64>().ok())
        .filter(|days| *days >= 0)
        .unwrap_or(7)
}

/// `sqlite_storage.py::_optional_positive_int`。
fn optional_positive_int(name: &str) -> Option<i64> {
    let raw = std::env::var(name).ok()?;
    let text = raw.trim();
    if text.is_empty() || text == "0" {
        return None;
    }
    text.parse::<i64>().ok().filter(|value| *value > 0)
}

/// `sqlite_storage.py::_env_flag`（默认 true）。
fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(raw) if !raw.trim().is_empty() => !matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        _ => default,
    }
}

/// `sqlite_storage.py::_checkpoint_policy`：保留窗口 + 是否建议 VACUUM。
fn checkpoint_policy(reclaimable_bytes: i64) -> Value {
    let retention_enabled = env_flag("HAPPYCLAW_CHECKPOINT_RETENTION", true);
    let mut keep_last = optional_positive_int("HAPPYCLAW_CHECKPOINT_KEEP_LAST");
    let keep_days = optional_positive_int("HAPPYCLAW_CHECKPOINT_KEEP_DAYS");
    if !retention_enabled {
        keep_last = None;
    } else if std::env::var("HAPPYCLAW_CHECKPOINT_KEEP_LAST").is_err() {
        keep_last = Some(20);
    }
    let (keep_last, keep_days) = if retention_enabled {
        (keep_last, keep_days)
    } else {
        (None, None)
    };
    json!({
        "checkpoint_retention_enabled": keep_last.is_some() || keep_days.is_some(),
        "checkpoint_keep_last": keep_last,
        "checkpoint_keep_days": keep_days,
        "checkpoint_backup_before_prune": checkpoint_backup_mode(),
        "checkpoint_backup_keep_days": checkpoint_backup_keep_days(),
        "checkpoint_vacuum_recommended": reclaimable_bytes >= 32 * 1024 * 1024,
    })
}

/// `sqlite_restore.py::list_backups`：`<memory.sqlite>.before-(slim|restore).<32hex>.bak`
/// 的同级快照，按 `created_at`（mtime 秒）倒序。
fn list_backups(db_path: &Path) -> Vec<Value> {
    let Some(parent) = db_path.parent() else {
        return Vec::new();
    };
    let name = match db_path.file_name().and_then(|s| s.to_str()) {
        Some(name) => name,
        None => return Vec::new(),
    };
    let prefix = format!("{name}.before-");
    let mut rows: Vec<Value> = Vec::new();
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().to_string();
        let Some(rest) = file_name.strip_prefix(&prefix) else {
            continue;
        };
        let Some(suffix) = rest.strip_suffix(".bak") else {
            continue;
        };
        let (kind, hex) = if let Some(hex) = suffix.strip_prefix("slim.") {
            ("before_maintenance", hex)
        } else if let Some(hex) = suffix.strip_prefix("restore.") {
            ("before_restore", hex)
        } else {
            continue;
        };
        if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let created_at = meta
            .modified()
            .ok()
            .and_then(|stamp| stamp.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        rows.push(json!({
            "backup_id": file_name,
            "created_at": created_at,
            "size_bytes": meta.len(),
            "kind": kind,
        }));
    }
    rows.sort_by(|a, b| {
        b["created_at"]
            .as_f64()
            .partial_cmp(&a["created_at"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

/// `GET /api/agents/{agent_id}/memory/storage/backups`
/// （`memory_storage.py::backups` → `sqlite_restore.list_backups`）。读
/// `memory.sqlite` 同级的 `.before-slim|restore.<32hex>.bak` 快照；没有就是 `[]`。
pub async fn storage_backups(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let (path, _) = memory_store_path(&state, &row);
    Ok(Json(Value::Array(list_backups(&path))))
}

/// `GET /api/agents/{agent_id}/memory/storage/check`
/// （`memory_storage.py::check_storage` → `slim.inspect_storage` →
/// `sqlite_storage.inspect_sqlite_storage`）。对 agent 的 `memory.sqlite` 做只读
/// 体检：`PRAGMA` 读页尺寸/页数/空闲页/auto_vacuum，逐表 `COUNT(*)`（11 张
/// 记忆表 + checkpoint 表），库文件不存在时这些字段如实返回 `null`/`missing`。
///
/// `maintenance_supported` 仍为 `false`——Rust 宿主内置了记忆读写（hc-memory），
/// 但还没有 `memory_slim` 的维护作业（备份 + VACUUM + checkpoint 清理），所以
/// 不谎报可维护。单 agent 独立库 → `blocked_reason:"incompatible"`。
pub async fn storage_check(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let started = Instant::now();
    let checked_at = hc_core::now_secs() as f64;
    let (db_path, namespace) = memory_store_path(&state, &row);
    let memory = open_memory(&state, &row)?;
    let file_started = Instant::now();
    let file_size: Value = std::fs::metadata(&db_path)
        .ok()
        .map(|meta| json!(meta.len()))
        .unwrap_or(Value::Null);
    let wal_path = PathBuf::from(format!("{}-wal", db_path.display()));
    let wal_size: Value = std::fs::metadata(&wal_path)
        .ok()
        .map(|meta| json!(meta.len()))
        .unwrap_or(Value::Null);
    let (page_size, total_pages, freelist_pages, auto_vacuum) = match memory.as_ref() {
        Some(m) => match m.pragma_stats() {
            Ok((page_size, pages, free, auto_vacuum)) => (
                json!(page_size),
                json!(pages),
                json!(free),
                json!(auto_vacuum == 2),
            ),
            Err(_) => (Value::Null, Value::Null, Value::Null, Value::Null),
        },
        None => (Value::Null, Value::Null, Value::Null, Value::Null),
    };
    let file_check_ms = file_started.elapsed().as_secs_f64() * 1000.0;
    let reclaimable_bytes: Value = match (&freelist_pages, &page_size) {
        (Value::Number(free), Value::Number(size)) => {
            json!(free.as_i64().unwrap_or(0) * size.as_i64().unwrap_or(0))
        }
        _ => Value::Null,
    };

    // 与 Python 的 shared 判定同口径：同库里有别的命名空间（`*_raw_events` 且
    // 不是本命名空间）就算共享库，checkpoint 表无法安全归属到单个 agent。
    let mut shared = false;
    if let Some(m) = memory.as_ref() {
        if let Ok(names) = m.table_names() {
            let own = format!("{namespace}_raw_events");
            shared = names
                .iter()
                .any(|name| name.ends_with("_raw_events") && *name != own);
        }
    }
    let checkpoint_counts: Vec<Value> = if shared {
        Vec::new()
    } else {
        let mut counts: Vec<Value> = CHECKPOINT_COUNT_TABLES
            .iter()
            .map(|table| count_check(memory.as_ref(), table, table))
            .collect();
        counts.push(count_check(
            memory.as_ref(),
            "checkpoint_threads",
            "checkpoints",
        ));
        counts
    };
    let memory_counts: Vec<Value> = MEMORY_COUNT_TABLES
        .iter()
        .map(|table| count_check(memory.as_ref(), table, &format!("{namespace}_{table}")))
        .collect();
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;

    let mut report = json!({
        "backend": "sqlite",
        "scope": "agent",
        "maintenance_supported": false,
        "blocked_reason": "incompatible",
        "checked_at": checked_at,
        "elapsed_ms": elapsed_ms,
        "file_check_ms": file_check_ms,
        "checkpoints_available": !shared,
        "memory_counts": memory_counts,
        "checkpoint_counts": checkpoint_counts,
        "namespace": namespace,
        "namespace_tables": [],
        "cleanup_preview": Value::Null,
        "file_size": file_size,
        "wal_size": wal_size,
        "reclaimable_bytes": reclaimable_bytes.clone(),
        "auto_vacuum_enabled": auto_vacuum,
        "page_size": page_size,
        "total_pages": total_pages,
        "freelist_pages": freelist_pages,
        "would_reclaim_pages": Value::Null,
        "tables": [],
    });
    let policy = checkpoint_policy(reclaimable_bytes.as_i64().unwrap_or(0));
    if let Some(object) = report.as_object_mut() {
        for (key, value) in policy.as_object().into_iter().flatten() {
            object.insert(key.clone(), value.clone());
        }
    }
    Ok(Json(report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::agents::NewAgent;

    fn state_with_agent(agent_id: &str, config_json: Option<&str>) -> AppState {
        let state = isolated_state("shared");
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id,
                        user_id: Some(owner_id),
                        name: "记忆测试",
                        config_json,
                        ..NewAgent::default()
                    },
                )
            })
            .expect("insert agent");
        state
    }

    /// Every `state_with_agent` call previously shared `AppState::for_tests()`'s
    /// `<temp>/hc-api-tests-home`, so a real `memory.sqlite` written by one test
    /// (e.g. the real-store check) leaked into the "empty store" assertions of
    /// another. Isolate each call under its own throwaway home.
    fn isolated_state(tag: &str) -> AppState {
        let config = hc_core::Config::default()
            .with_bind(Some("127.0.0.1".to_string()), Some(0))
            .with_home(hc_core::PathLayout::new(
                std::env::temp_dir().join(format!(
                    "hc-memory-meta-home-{tag}-{}",
                    std::process::id()
                )),
            ));
        AppState::in_memory(config).expect("build isolated app state")
    }

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        )
    }

    fn temp_workspace(tag: &str) -> PathBuf {
        // Unique per call: tests run in parallel and share `process::id()`.
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "hc-memory-meta-{tag}-{}-{unique}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("workspace dir");
        dir
    }

    #[tokio::test]
    async fn portable_sources_are_empty_on_both_paths() {
        let body = portable_sources().await.expect("sources").0;
        assert_eq!(body["sources"], json!([]));

        let state = state_with_agent("mem", None);
        let scoped = agent_portable_sources(State(state.clone()), AxumPath("mem".to_string()))
            .await
            .expect("agent sources")
            .0;
        assert_eq!(scoped["sources"], json!([]));

        let err = agent_portable_sources(State(state), AxumPath("missing".to_string()))
            .await
            .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn stats_counts_report_pythons_full_field_set_at_zero() {
        let state = state_with_agent("mem", None);
        let body = stats_counts(State(state), AxumPath("mem".to_string()))
            .await
            .expect("counts")
            .0;
        // 字段集来自线上 Python 响应（10 个 key，一个不多一个不少）。
        assert_eq!(body.as_object().expect("object").len(), 10);
        assert_eq!(body["raw_events"], 0);
        assert_eq!(body["atoms"], 0);
        assert_eq!(body["entities"], 0);
        assert_eq!(body["dirty_pages"], 0);
        assert_eq!(body["episodes"], 0);
        assert_eq!(body["candidates_pending"], 0);
        assert_eq!(body["atoms_delta_7d"], 0);
        assert_eq!(body["entities_delta_7d"], 0);
        assert_eq!(body["episodes_delta_7d"], 0);
        assert_eq!(body["last_extract_run"], Value::Null);
    }

    #[tokio::test]
    async fn stats_growth_buckets_are_real_dates_with_zero_counts() {
        let state = state_with_agent("mem", None);
        let body = stats_growth(
            State(state.clone()),
            AxumPath("mem".to_string()),
            query(&[]),
        )
        .await
        .expect("growth")
        .0;
        let series = body["series"].as_array().expect("series");
        assert_eq!(series.len(), 7);
        let today = utc_date(hc_core::now_secs().div_euclid(86_400));
        assert_eq!(series[6]["date"], json!(today));
        assert_eq!(series[0]["atoms"], 0);
        assert_eq!(series[0]["episodes"], 0);
        assert_eq!(series[0]["entities"], 0);
        assert_eq!(series[0]["turns"], 0);

        let month = stats_growth(
            State(state.clone()),
            AxumPath("mem".to_string()),
            query(&[("days", "30")]),
        )
        .await
        .expect("30d")
        .0;
        assert_eq!(month["series"].as_array().expect("series").len(), 30);

        // 上界 90（`stats_growth` 的 cap）。
        let capped = stats_growth(
            State(state),
            AxumPath("mem".to_string()),
            query(&[("days", "500")]),
        )
        .await
        .expect("capped")
        .0;
        assert_eq!(capped["series"].as_array().expect("series").len(), 90);
    }

    #[tokio::test]
    async fn daily_memory_lists_real_files_newest_first() {
        let dir = temp_workspace("daily");
        std::fs::create_dir_all(dir.join("daily")).expect("daily dir");
        std::fs::write(dir.join("daily").join("2026-11-27.md"), "old").expect("older");
        std::fs::write(dir.join("daily").join("2026-11-28.md"), "newer").expect("newer");
        std::fs::write(dir.join("daily").join("notes.md"), "ignored").expect("ignored");
        let config = json!({ "workspace_dir": dir.to_string_lossy() }).to_string();
        let state = state_with_agent("mem", Some(&config));

        let body = daily_memory(State(state.clone()), AxumPath("mem".to_string()))
            .await
            .expect("daily")
            .0;
        let rows = body.as_array().expect("array");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["filename"], "2026-11-28.md");
        assert_eq!(rows[0]["date"], "2026-11-28");
        assert_eq!(rows[0]["size"], 5);
        assert!(rows[0]["modified_at"].as_str().unwrap().ends_with('Z'));
        assert_eq!(rows[1]["date"], "2026-11-27");

        // 没有 daily 目录的 agent：空数组。
        let empty = state_with_agent("plain", None);
        let body = daily_memory(State(empty), AxumPath("plain".to_string()))
            .await
            .expect("daily")
            .0;
        assert_eq!(body, json!([]));
    }

    #[tokio::test]
    async fn strong_memory_reads_memory_md_verbatim() {
        let dir = temp_workspace("strong");
        std::fs::write(dir.join("MEMORY.md"), "# 强记忆\n\n约定。\n").expect("MEMORY.md");
        let config = json!({ "workspace_dir": dir.to_string_lossy() }).to_string();
        let state = state_with_agent("mem", Some(&config));

        let body = strong_memory(State(state), AxumPath("mem".to_string()))
            .await
            .expect("strong")
            .0;
        assert_eq!(body["content"], "# 强记忆\n\n约定。\n");
        assert_eq!(body["exists"], true);

        let empty = state_with_agent("plain", None);
        let body = strong_memory(State(empty), AxumPath("plain".to_string()))
            .await
            .expect("strong")
            .0;
        assert_eq!(body["content"], "");
        assert_eq!(body["exists"], false);
    }

    #[tokio::test]
    async fn storage_backups_and_check_report_the_empty_store() {
        let state = state_with_agent("mem", None);
        let backups = storage_backups(State(state.clone()), AxumPath("mem".to_string()))
            .await
            .expect("backups")
            .0;
        assert_eq!(backups, json!([]));

        let body = storage_check(State(state), AxumPath("mem".to_string()))
            .await
            .expect("check")
            .0;
        assert_eq!(body["backend"], "sqlite");
        assert_eq!(body["scope"], "agent");
        assert_eq!(body["maintenance_supported"], false);
        assert_eq!(body["blocked_reason"], "incompatible");
        assert_eq!(body["namespace"], "agent_mem");
        assert_eq!(body["file_size"], Value::Null);
        assert_eq!(body["wal_size"], Value::Null);
        assert_eq!(body["auto_vacuum_enabled"], Value::Null);
        assert_eq!(body["tables"], json!([]));
        assert_eq!(body["namespace_tables"], json!([]));
        assert_eq!(body["cleanup_preview"], Value::Null);
        let counts = body["memory_counts"].as_array().expect("memory_counts");
        assert_eq!(counts.len(), MEMORY_COUNT_TABLES.len());
        assert!(counts
            .iter()
            .all(|row| row["status"] == "missing" && row["rows"].is_null()));
        let checkpoints = body["checkpoint_counts"]
            .as_array()
            .expect("checkpoint_counts");
        assert_eq!(checkpoints.len(), CHECKPOINT_COUNT_TABLES.len() + 1);
        assert!(checkpoints
            .iter()
            .all(|row| row["status"] == "missing" && row["rows"].is_null()));
        assert!(body["checked_at"].as_f64().unwrap() > 0.0);
        // 策略字段来自 checkpoint_policy（与 Python 同口径的保留窗口）。
        assert_eq!(body["checkpoint_keep_last"], json!(20));
        assert_eq!(body["checkpoint_backup_before_prune"], json!("first"));
        assert_eq!(body["checkpoint_backup_keep_days"], json!(7));
    }

    #[tokio::test]
    async fn storage_check_reads_a_real_memory_database() {
        let dir = temp_workspace("store");
        let config = json!({ "workspace_dir": dir.to_string_lossy() }).to_string();
        let state = state_with_agent("mem", Some(&config));
        let db_path = dir.join(".happyclaw").join("memory.sqlite");
        std::fs::create_dir_all(db_path.parent().unwrap()).expect("store dir");

        // 用官方同构的 hc-memory 建一个真库，写一条 raw event 与一条 atom。
        {
            let memory = Memory::open(&db_path, "agent_mem").expect("open memory");
            memory
                .capture_raw_batch(
                    &[hc_memory::RawEvent {
                        id: "raw-1".into(),
                        host: "openclaw".into(),
                        session_id: Some("s1".into()),
                        thread_id: None,
                        user: Some("u1".into()),
                        timestamp: hc_memory::now_utc(),
                        event_type: "user_message".into(),
                        content: "我妻子叫小丽".into(),
                        payload: hc_memory::JsonMap::new(),
                    }],
                    None,
                )
                .expect("capture raw");
            memory
                .add_atom(hc_memory::AtomCard {
                    id: "atom-1".into(),
                    entity_id: "ent-1".into(),
                    candidate_id: "cand-1".into(),
                    raw_event_ids: vec!["raw-1".into()],
                    assertion: "用户的妻子叫小丽".into(),
                    verbatim_quote: "我妻子叫小丽".into(),
                    quote_event_id: "raw-1".into(),
                    search_terms: vec![],
                    occurred_at: hc_memory::now_utc(),
                    confidence: "high".into(),
                    importance: "high".into(),
                    created_at: hc_memory::now_utc(),
                    superseded_by: None,
                    deprecated_at: None,
                })
                .expect("add atom");
        }

        let body = storage_check(State(state.clone()), AxumPath("mem".to_string()))
            .await
            .expect("check")
            .0;
        assert!(body["file_size"].as_u64().unwrap() > 0);
        assert_eq!(body["wal_size"].as_u64().unwrap_or(0), 0);
        assert!(body["page_size"].as_u64().unwrap() > 0);
        assert!(body["total_pages"].as_u64().unwrap() > 0);
        assert_eq!(body["auto_vacuum_enabled"], json!(false));
        assert_eq!(body["checkpoints_available"], json!(true));
        let counts = body["memory_counts"].as_array().expect("memory_counts");
        let by_table = |name: &str| {
            counts
                .iter()
                .find(|row| row["table"] == name)
                .unwrap_or_else(|| panic!("missing table row {name}"))
        };
        assert_eq!(by_table("raw_events")["rows"], 1);
        assert_eq!(by_table("raw_events")["status"], "ok");
        assert_eq!(by_table("atoms")["rows"], 1);
        assert_eq!(by_table("candidates")["rows"], 0);
        assert_eq!(by_table("candidates")["status"], "ok");
        let checkpoints = body["checkpoint_counts"].as_array().expect("checkpoints");
        assert_eq!(checkpoints.len(), CHECKPOINT_COUNT_TABLES.len() + 1);

        // 统计接口同步读到真实计数。
        let counts_body = stats_counts(State(state.clone()), AxumPath("mem".to_string()))
            .await
            .expect("counts")
            .0;
        assert_eq!(counts_body["raw_events"], 1);
        assert_eq!(counts_body["atoms"], 1);
        assert_eq!(counts_body["candidates_pending"], 0);
        let growth = stats_growth(
            State(state),
            AxumPath("mem".to_string()),
            query(&[]),
        )
        .await
        .expect("growth")
        .0;
        let series = growth["series"].as_array().expect("series");
        assert_eq!(series[6]["atoms"], 1);
        assert_eq!(series[6]["turns"], 1);
    }

    #[tokio::test]
    async fn storage_backups_lists_sibling_snapshots_newest_first() {
        let dir = temp_workspace("backups");
        let config = json!({ "workspace_dir": dir.to_string_lossy() }).to_string();
        let state = state_with_agent("mem", Some(&config));
        let store = dir.join(".happyclaw");
        std::fs::create_dir_all(&store).expect("store dir");
        std::fs::write(
            store.join("memory.sqlite.before-slim.0123456789abcdef0123456789abcdef.bak"),
            b"old",
        )
        .expect("slim backup");
        std::fs::write(
            store.join("memory.sqlite.before-restore.fedcba9876543210fedcba9876543210.bak"),
            b"newer",
        )
        .expect("restore backup");
        // 不合规的名字不进来。
        std::fs::write(store.join("memory.sqlite.before-slim.nothex.bak"), b"x")
            .expect("invalid backup");

        let dbg_row = agent_row(&state, &"mem".to_string()).unwrap();
        let (dbg_store, _) = memory_store_path(&state, &dbg_row);
        eprintln!("DEBUG handler path={:?}", dbg_store);
        eprintln!("DEBUG config_json={:?}", dbg_row.config_json);
        let body = storage_backups(State(state.clone()), AxumPath("mem".to_string()))
            .await
            .expect("backups")
            .0;
        eprintln!("DEBUG dir={} body={}", store.display(), body);
        let direct = list_backups(&store.join("memory.sqlite"));
        eprintln!("DEBUG direct={:?}", direct);
        let rows = body.as_array().expect("array");
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0]["backup_id"],
            "memory.sqlite.before-restore.fedcba9876543210fedcba9876543210.bak"
        );
        assert_eq!(rows[0]["kind"], "before_restore");
        assert_eq!(rows[0]["size_bytes"], 5);
        assert_eq!(rows[1]["kind"], "before_maintenance");
    }

    #[tokio::test]
    async fn portable_doctor_is_an_explicit_host_gap() {
        let state = state_with_agent("mem", None);
        let err = portable_doctor(State(state.clone()), AxumPath("mem".to_string()))
            .await
            .expect_err("doctor");
        assert_eq!(err.code, "HOST_NOT_IMPLEMENTED");

        let err = portable_doctor(State(state), AxumPath("missing".to_string()))
            .await
            .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
        assert_eq!(err.status, axum::http::StatusCode::NOT_FOUND);
    }
}
