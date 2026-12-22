//! 记忆库：portable 来源、统计曲线、每日小结、强记忆与存储体检
//!
//! 形状照抄 Python 宿主（`api/routers/memory_portable.py`、`memory.py`、
//! `agent_files.py`、`memory_storage.py`）：
//!
//! * `GET /api/memory/portable/sources`、`stats/growth`、`storage/check` 的字段
//!   逐个对照 `http://127.0.0.1:8088` 的线上响应；
//! * 每日小结与强记忆读 agent 工作区里**真实存在**的 markdown 文件
//!   （`daily/YYYY-MM-DD.md`、`MEMORY.md`），没有文件就是空数组 / `exists:false`；
//! * 本宿主没有 `happyclaw-memory` 记忆引擎，也就没有它的 sqlite 库：`stats/counts`
//!   如实报零、`storage/backups` 是空数组、`storage/check` 逐表报 `missing` 且尺寸为
//!   `null`，绝不编造记忆条目或体检结果。
//!
//! `POST /api/agents/{agent_id}/memory/portable/doctor` 依赖 `happyclaw-memory` 的
//! schema 版本表与行数比对，本宿主没有该运行时，因此明确报
//! `HOST_NOT_IMPLEMENTED`，而不是伪造一份「全部通过」的体检报告。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use hc_db::agents::AgentRow;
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
/// `doctor()`：读目标库的 schema 版本、逐表行数、可选与 `.hmpkg` 比对，本宿主没有
/// 该运行时，也没有记忆库文件，无法得出真实结论，因此不返回伪造的 `checks`。
pub async fn portable_doctor(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(ApiError::code_zh(
        "HOST_NOT_IMPLEMENTED",
        "记忆体检（doctor）需要 happyclaw-memory 的 schema 版本表与行数比对，本宿主未内置该运行时，不会伪造体检报告；请在 Python 宿主执行记忆迁移体检",
    ))
}

// ── 统计 ────────────────────────────────────────────────────────────────────

/// `GET /api/agents/{agent_id}/memory/stats/counts`（`memory.py::stats_counts` →
/// `dashboard_data.stats_counts`）。计数来自 agent 的 happyclaw-memory sqlite 库，
/// 本宿主没有该库（记忆引擎未内置），所以每个计数都是真实的零，
/// `last_extract_run` 为 `null`（`get_last_extract_run()` 从未跑过时的值）。
pub async fn stats_counts(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Ok(Json(json!({
        "raw_events": 0,
        "atoms": 0,
        "entities": 0,
        "dirty_pages": 0,
        "episodes": 0,
        "candidates_pending": 0,
        "atoms_delta_7d": 0,
        "entities_delta_7d": 0,
        "episodes_delta_7d": 0,
        "last_extract_run": Value::Null,
    })))
}

/// `YYYY-MM-DD`（UTC），`days_since_epoch` 为 1970-01-01 起的天数。
fn utc_date(days_since_epoch: i64) -> String {
    let stamp = hc_core::time::format_utc(days_since_epoch * 86_400);
    stamp[..10].to_string()
}

/// `GET /api/agents/{agent_id}/memory/stats/growth?days=N`
/// （`memory.py::stats_growth` → `dashboard_data.stats_growth`）。日期桶是真实的
/// UTC 日历（窗口末尾是今天，与 Python 同口径）；桶里的计数来自记忆库，本宿主没有，
/// 因此 `atoms / episodes / entities / turns` 都是零而不是编造的增长曲线。
pub async fn stats_growth(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let days = params
        .get("days")
        .and_then(|raw| raw.trim().parse::<u32>().ok())
        .unwrap_or(GROWTH_DEFAULT_DAYS)
        .clamp(1, GROWTH_MAX_DAYS);
    let today = hc_core::now_secs().div_euclid(86_400);
    let series: Vec<Value> = (0..days)
        .map(|offset| {
            let day = today - i64::from(days - 1 - offset);
            json!({
                "date": utc_date(day),
                "atoms": 0,
                "episodes": 0,
                "entities": 0,
                "turns": 0,
            })
        })
        .collect();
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

/// `memory_storage.py::SqliteCountCheck`——本宿主没有记忆库，每张逻辑表都是
/// `missing`、行数为 `null`（不是 0，0 会被读成「表在、没数据」）。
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

/// `GET /api/agents/{agent_id}/memory/storage/backups`
/// （`memory_storage.py::backups`）。备份是 `memory_slim` 在维护/还原前写的
/// `memory.sqlite` 同名快照，本宿主从不做维护，也没有该目录，所以是空数组。
pub async fn storage_backups(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Ok(Json(json!([])))
}

/// `GET /api/agents/{agent_id}/memory/storage/check`
/// （`memory_storage.py::check_storage` → `memory_slim.inspect_storage`）。Python
/// 报的是一份 sqlite 文件的真体检（11 张记忆表 + 4 张 checkpoint 表的行数、页数、
/// WAL 尺寸、auto_vacuum 等）。本宿主没有记忆库文件，也没有维护器：字段照抄，
/// 但文件尺寸一律 `null`、逐表 `missing`、`maintenance_supported:false` 且
/// `blocked_reason:"incompatible"`（没有可维护的存储）。
pub async fn storage_check(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let started = Instant::now();
    let checked_at = hc_core::now_secs() as f64;
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(Json(json!({
        "backend": "sqlite",
        "scope": "agent",
        "maintenance_supported": false,
        "blocked_reason": "incompatible",
        "checked_at": checked_at,
        "elapsed_ms": elapsed_ms,
        "file_check_ms": elapsed_ms,
        "checkpoints_available": false,
        "memory_counts": missing_counts(&MEMORY_COUNT_TABLES),
        "checkpoint_counts": missing_counts(&CHECKPOINT_COUNT_TABLES),
        "namespace": format!("agent_{agent_id}"),
        "namespace_tables": [],
        "cleanup_preview": Value::Null,
        "file_size": Value::Null,
        "wal_size": Value::Null,
        "reclaimable_bytes": Value::Null,
        "auto_vacuum_enabled": Value::Null,
        "checkpoint_retention_enabled": Value::Null,
        "checkpoint_keep_last": Value::Null,
        "checkpoint_keep_days": Value::Null,
        "checkpoint_backup_before_prune": Value::Null,
        "checkpoint_backup_keep_days": Value::Null,
        "checkpoint_vacuum_recommended": Value::Null,
        "page_size": Value::Null,
        "total_pages": Value::Null,
        "freelist_pages": Value::Null,
        "would_reclaim_pages": Value::Null,
        "tables": [],
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::agents::NewAgent;

    fn state_with_agent(agent_id: &str, config_json: Option<&str>) -> AppState {
        let state = AppState::for_tests();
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

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
        )
    }

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hc-memory-meta-{tag}-{}", std::process::id()));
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
        assert_eq!(checkpoints.len(), CHECKPOINT_COUNT_TABLES.len());
        assert!(body["checked_at"].as_f64().unwrap() > 0.0);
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
