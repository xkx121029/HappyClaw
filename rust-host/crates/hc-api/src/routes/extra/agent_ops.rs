//! Agent 运行时面板：health / files / memory / 用量 / 心跳与运行配置
//!
//! 形状照抄 Python 宿主（`http://127.0.0.1:8088`）：
//!
//! * `/api/agents/{id}/proactive-care`、`/skill-packages`、`/workspace/tree` 是
//!   Python 现在仍在服务的路径，字段逐个对照；
//! * `/api/agent/*` 是单 agent 时代的旧路径（当前 Python 宿主对这些路径全部返回
//!   404），本宿主只实现前端 `dashboard/src/api/modules/agent.ts` 仍声明的那几条，
//!   并映射到同一个真实数据源：`agents` 表 + agent 自己的 `config_json` + 磁盘上的
//!   真实工作区。
//!
//! 不编数字：本宿主没有 `usage_log` 台账，用量一律是真实的零（与
//! `routes::compat::usage_summary` 同口径），只有窗口边界是按请求算出来的真时间；
//! 没有 `proactive_care_config` 表，推送配置就是 `ProactiveCareConfigRepo.get` 在
//! 无行时返回的那组默认值。
//!
//! Python 宿主同样 404 且本文件未实现的路径（前端声明的死接口，调用方为零）：
//! `GET /api/agent/process`（前端只 POST 它做对话派发，本宿主走
//! `WS /api/agents/{id}/chat/ws`）、`GET /api/agent/proactive-config`（Python 侧已无
//! 该配置的任何读写点）、`GET /api/agent/admin/status`（无字段集可依）、
//! `GET /api/agents/{agent_id}/memory`（真实面在 `/memory/stats/*` 与 `/memory/daily`）。

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use hc_db::agents::AgentRow;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::routes::agent_extras::agent_row;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/agent/health", get(agent_health))
        .route("/api/agent/files", get(workspace_files))
        .route("/api/agent/memory", get(daily_memory))
        .route("/api/agent/background-usage", get(background_usage))
        .route(
            "/api/agent/usage/summary",
            get(usage_summary).post(usage_summary_post),
        )
        .route("/api/agent/heartbeat-config", get(heartbeat_config))
        .route("/api/agent/running-config", get(running_config))
        .route("/api/agents/{agent_id}/files", get(agent_files))
        .route("/api/agents/{agent_id}/proactive-care", get(proactive_care))
        .route(
            "/api/agents/{agent_id}/skill-packages",
            get(skill_packages_for),
        )
        .route("/api/agents/{agent_id}/workspace/tree", get(workspace_tree))
}

// ── 单 agent 时代的路径 ──────────────────────────────────────────────────────

/// `/api/agent/*` 没有 `agent_id` 段：落到 owner 的第一个 agent
/// （`agents::list_owned` 按创建时间升序），安装里没有 agent 时返回 `None`。
fn primary_agent(state: &AppState) -> Result<Option<AgentRow>, ApiError> {
    let owner_id = state.owner.id;
    let rows = state
        .db
        .with(|conn| hc_db::agents::list_owned(conn, Some(owner_id)))?;
    Ok(rows.into_iter().next())
}

fn primary_config(state: &AppState) -> Result<Map<String, Value>, ApiError> {
    Ok(match primary_agent(state)? {
        Some(row) => hc_tools::agent_config(&row),
        None => Map::new(),
    })
}

/// `GET /api/agent/health`。旧路径的存活探针，负载就是 `GET /api/health` 的真实
/// 内容（`health.py::health`：8 个字段、同一 `api_protocol`），只是换了前缀。
pub async fn agent_health(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let body = crate::routes::health::health(State(state)).await.0;
    let value = serde_json::to_value(body)
        .map_err(|err| ApiError::code_zh("INTERNAL_ERROR", err.to_string()))?;
    Ok(Json(value))
}

/// `GET /api/agent/files`（`workspace.ts::listFiles`）——工作区根目录下的
/// markdown 清单，真实读盘；没有 agent 或目录不存在时是空数组。
pub async fn workspace_files(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let Some(row) = primary_agent(&state)? else {
        return Ok(Json(json!([])));
    };
    Ok(Json(Value::Array(markdown_files(&workspace_dir(
        &state, &row,
    )))))
}

/// `GET /api/agent/memory`（`workspace.ts::listMemoryFiles`）——日记记忆目录
/// `{workspace}/daily/*.md`，与 `agent_files.py::list_daily_memory` 读同一个目录。
pub async fn daily_memory(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let Some(row) = primary_agent(&state)? else {
        return Ok(Json(json!([])));
    };
    let dir = workspace_dir(&state, &row).join("daily");
    Ok(Json(Value::Array(markdown_files(&dir))))
}

/// `GET /api/agent/background-usage`（`agent.ts::BackgroundUsageResponse`）。
/// 后台调用台账住在 Python 的 `usage_log`，本宿主一行都没有，因此 buckets 为空、
/// 合计为零，而不是编造分桶。
pub async fn background_usage() -> Json<Value> {
    Json(json!({
        "buckets": {},
        "total_input_tokens": 0,
        "total_output_tokens": 0,
        "total_tokens": 0,
        "total_calls": 0,
    }))
}

/// `agent_files.py::_HEARTBEAT_DEFAULT`——按 key 展开在已存配置之下。
fn heartbeat_defaults() -> Map<String, Value> {
    json!({
        "enabled": false,
        "every": "30m",
        "target": "main",
        "active_hours_enabled": false,
        "active_hours_start": "08:00",
        "active_hours_end": "22:00",
    })
    .as_object()
    .cloned()
    .expect("object literal")
}

/// `GET /api/agent/heartbeat-config`（`agent.ts::HeartbeatConfig`）。心跳配置本身在
/// `agents.config_json["heartbeat"]`；Python 的读法是「默认值打底、已存 key 覆盖」
/// （`agent_files.py::get_heartbeat_config`），这里报同一个合并结果。
pub async fn heartbeat_config(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let stored = primary_config(&state)?
        .get("heartbeat")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut payload = heartbeat_defaults();
    for (key, value) in stored {
        payload.insert(key, value);
    }
    Ok(Json(Value::Object(payload)))
}

/// `GET /api/agent/running-config`（`agent.ts::AgentsRunningConfig`）。两个值就是
/// agent 运行时旋钮（`settings/runtime_limits.py::AGENT_RUNTIME_CONFIG_KEYS`）在
/// `config_json` 里的真实取值；用户没设置就是 `null`，不替他编一个迭代上限。
pub async fn running_config(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let cfg = primary_config(&state)?;
    Ok(Json(json!({
        "max_iters": cfg.get("max_iters").cloned().unwrap_or(Value::Null),
        "max_input_length": cfg.get("max_input_length").cloned().unwrap_or(Value::Null),
    })))
}

// ── 用量 ────────────────────────────────────────────────────────────────────

/// `usage.py` 文档化的 window 语义（`today | yesterday | last_7d | last_30d | all`），
/// 另外接受前端 `agent.ts` / `UsagePage.tsx` 送来的 `7d` / `30d` / `12h` 形式。
/// 未识别的写法回落到 `last_30d`，与 `usage.py` 的默认值一致。
fn window_start(window: &str, now: i64) -> i64 {
    const DAY: i64 = 86_400;
    let raw = window.trim();
    if raw == "all" {
        return 0;
    }
    if raw == "today" {
        return now - now.rem_euclid(DAY);
    }
    if raw == "yesterday" {
        return now - now.rem_euclid(DAY) - DAY;
    }
    let body = raw.strip_prefix("last_").unwrap_or(raw);
    let span = |suffix: char, unit: i64| -> Option<i64> {
        body.strip_suffix(suffix)?
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|value| *value > 0)
            .map(|value| value * unit)
    };
    if let Some(delta) = span('d', DAY) {
        return now - delta;
    }
    if let Some(delta) = span('h', 3_600) {
        return now - delta;
    }
    if let Some(delta) = span('w', 7 * DAY) {
        return now - delta;
    }
    now - 30 * DAY
}

/// 本宿主不写 `usage_log`，所以每个计数都是真零、`buckets` 为空，
/// 只有窗口边界是按请求算出来的真实时间。
fn usage_payload(params: &HashMap<String, String>) -> Value {
    let now = hc_core::now_secs();
    let window = params
        .get("time_window")
        .or_else(|| params.get("window"))
        .map(String::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("last_30d");
    let granularity = params
        .get("granularity")
        .map(String::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("by_day");
    json!({
        "time_window": window,
        "granularity": granularity,
        "range_start": window_start(window, now),
        "range_end": now,
        "input_tokens": 0,
        "output_tokens": 0,
        "total_tokens": 0,
        "turns": 0,
        "avg_per_turn": 0,
        "buckets": [],
    })
}

/// `GET /api/agent/usage/summary`（`agent.ts::getUsageSummary` 的响应字段集）。
pub async fn usage_summary(Query(params): Query<HashMap<String, String>>) -> Json<Value> {
    Json(usage_payload(&params))
}

/// 移动端用量页走 POST（`mobile/pages/UsagePage.tsx` 把
/// `{time_window, granularity, top_n}` 放在 body 里），body 覆盖查询串。
pub async fn usage_summary_post(
    Query(mut params): Query<HashMap<String, String>>,
    body: Option<Json<Value>>,
) -> Json<Value> {
    if let Some(Json(Value::Object(body))) = body {
        for key in ["time_window", "granularity"] {
            if let Some(value) = body.get(key).and_then(Value::as_str) {
                params.insert(key.to_string(), value.to_string());
            }
        }
    }
    Json(usage_payload(&params))
}

// ── 工作区 ──────────────────────────────────────────────────────────────────

/// `infra/agents/workspace/dir.py::workspace_dir_from_config` 的可读子集：
/// `config_json.workspace_dir` 优先，否则 `{HAPPYCLAW_HOME}/agents/<agent_id>`。
/// 与 `terminal.py::terminal_context` 报的 `workspace_dir` 是同一个值。
fn workspace_dir(state: &AppState, row: &AgentRow) -> PathBuf {
    let configured = hc_tools::agent_config(row)
        .get("workspace_dir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(PathBuf::from);
    configured.unwrap_or_else(|| {
        state
            .config
            .layout
            .root()
            .join("agents")
            .join(&row.agent_id)
    })
}

/// 工作区相对路径 → 绝对路径。`/` 与 `"."` 都指向工作区根，`..` 一律拒绝
/// （`workspace.py` 对越界路径同样报 `FORBIDDEN`）。
fn scoped_path(root: &FsPath, requested: &str) -> Result<PathBuf, ApiError> {
    let mut out = root.to_path_buf();
    for part in requested.trim().split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(ApiError::code_zh("FORBIDDEN", "path escapes workspace")),
            other => out.push(other),
        }
    }
    Ok(out)
}

fn epoch_secs(time: Option<std::time::SystemTime>) -> i64 {
    time.and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0)
}

/// `workspace.py::list_tree` 的单层实现：真实 `read_dir`，条目的 `path` 相对父目录，
/// 目录的 `size` 记 0（与 Python 宿主对目录的回报一致）。
fn list_dir(dir: &FsPath) -> Result<Vec<Value>, ApiError> {
    let entries = std::fs::read_dir(dir)
        .map_err(|_| ApiError::code_zh("NOT_FOUND", format!("cannot list {}", dir.display())))?;
    let mut rows: Vec<Value> = Vec::new();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        rows.push(json!({
            "path": entry.file_name().to_string_lossy(),
            "is_dir": is_dir,
            "size": if is_dir { 0 } else { meta.len() },
            "modified_at": hc_core::time::format_utc(epoch_secs(meta.modified().ok())),
        }));
    }
    rows.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(rows)
}

/// `workspace.ts::MdFileInfo`——`{filename, path, size, created_time, modified_time}`。
/// 只列该目录下真实存在的 `*.md`，不递归、不补条目。
fn markdown_files(dir: &FsPath) -> Vec<Value> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut rows: Vec<Value> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.to_ascii_lowercase().ends_with(".md") {
                return None;
            }
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let modified = epoch_secs(meta.modified().ok());
            let created = epoch_secs(meta.created().ok());
            Some(json!({
                "filename": name,
                "path": name,
                "size": meta.len(),
                "created_time": hc_core::time::format_utc(if created > 0 { created } else { modified }),
                "modified_time": hc_core::time::format_utc(modified),
            }))
        })
        .collect();
    rows.sort_by(|a, b| a["filename"].as_str().cmp(&b["filename"].as_str()));
    rows
}

/// `GET /api/agents/{agent_id}/workspace/tree`（`workspace.py::list_tree`）。
/// 只列一层，`path` 默认 `/`（工作区根）。Python 要求 agent 处于运行态；本宿主没有
/// agent 运行时，直接读 `<workspace>` 真实目录。`from_workspace` 在本宿主里不改变
/// 语义（两种解释都落在同一个工作区根上），`thread_id` 忽略：本宿主没有按会话切分
/// 的运行中工作区。
pub async fn workspace_tree(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let root = workspace_dir(&state, &row);
    let requested = params.get("path").map(String::as_str).unwrap_or("/");
    let dir = scoped_path(&root, requested)?;
    Ok(Json(Value::Array(list_dir(&dir)?)))
}

// ── 按 agent 定址的面板 ─────────────────────────────────────────────────────

/// `GET /api/agents/{agent_id}/files`——与 `/api/agent/files` 同一份真实清单，
/// 只是按 agent 定向（Python 宿主没有这条路径，`workspace.ts` 仍声明 `MdFileInfo[]`）。
pub async fn agent_files(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(Value::Array(markdown_files(&workspace_dir(
        &state, &row,
    )))))
}

/// `GET /api/agents/{agent_id}/proactive-care`（`proactive_care.py`）。本宿主没有
/// `proactive_care_config` 表，`ProactiveCareConfigRepo.get` 在无行时返回的就是下面
/// 这组默认值（线上 Python 宿主当前报的也是同一组），这里如实报同一份。
pub async fn proactive_care(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    // 与 `agents_writes::put_proactive_care` 同表：有行就用行里的值，没有行才是默认。
    let stored = state.db.with(|conn| {
        let mut stmt = conn
            .prepare(
                "SELECT enabled, active_hours_start, active_hours_end,
                        min_interval_hours, max_interval_hours
                   FROM proactive_care_config WHERE agent_id = ?1",
            )
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        let mut rows = stmt
            .query(rusqlite::params![agent_id])
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        let next = rows
            .next()
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        match next {
            Some(row) => Ok(Some((
                row.get::<_, Option<i64>>(0)
                    .map_err(|err| hc_core::Error::db(err.to_string()))?
                    .unwrap_or(1)
                    != 0,
                row.get::<_, Option<String>>(1)
                    .map_err(|err| hc_core::Error::db(err.to_string()))?,
                row.get::<_, Option<String>>(2)
                    .map_err(|err| hc_core::Error::db(err.to_string()))?,
                row.get::<_, Option<i64>>(3)
                    .map_err(|err| hc_core::Error::db(err.to_string()))?,
                row.get::<_, Option<i64>>(4)
                    .map_err(|err| hc_core::Error::db(err.to_string()))?,
            ))),
            None => Ok(None),
        }
    })?;
    let Some((enabled, start, end, min_hours, max_hours)) = stored else {
        return Ok(Json(json!({
            "enabled": true,
            "active_hours_start": "09:00",
            "active_hours_end": "22:00",
            "min_interval_hours": 5,
            "max_interval_hours": 24,
        })));
    };
    Ok(Json(json!({
        "enabled": enabled,
        "active_hours_start": start.unwrap_or_else(|| "09:00".to_string()),
        "active_hours_end": end.unwrap_or_else(|| "22:00".to_string()),
        "min_interval_hours": min_hours.unwrap_or(5),
        "max_interval_hours": max_hours.unwrap_or(24),
    })))
}

/// 挂载 ID 读 `agents.skill_package_ids`（没有该列值时退回
/// `config_json.skill_package_ids`，与 `hc_db::agents::to_json` 同序）。
fn mounted_package_ids(row: &AgentRow) -> Value {
    Value::Array(
        hc_tools::agent_config(row)
            .get("skill_package_ids")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    )
}

/// `GET /api/agents/{agent_id}/skill-packages`（`skills/read.py`）。包内容由 Python
/// 的技能包仓库与技能目录提供，本宿主两者都没有，因此 `packages` 是空数组而不是
/// 编造的条目；`package_ids` 是 agent 行里真实的挂载列表。
pub async fn skill_packages_for(
    State(state): State<AppState>,
    AxumPath(agent_id): AxumPath<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    Ok(Json(json!({
        "package_ids": mounted_package_ids(&row),
        "packages": [],
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::agents::NewAgent;

    fn state_with_agent(agent_id: &str, config_json: Option<&str>) -> AppState {
        let state = AppState::for_tests();
        // `user_id` 必须落在 owner 名下：单 agent 旧路径按 `list_owned` 取第一个。
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id,
                        user_id: Some(owner_id),
                        name: "面板测试",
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

    #[tokio::test]
    async fn health_alias_reports_the_real_probe_payload() {
        let state = AppState::for_tests();
        let payload = agent_health(State(state.clone())).await.expect("health").0;
        assert_eq!(payload["ok"], true);
        assert_eq!(payload["api_protocol"], crate::API_PROTOCOL);
        assert_eq!(payload["started_at"], state.started_at);
        assert_eq!(payload["channels"], json!([]));
        assert!(payload["db"].is_boolean());
    }

    #[tokio::test]
    async fn usage_summary_is_zero_with_a_real_window() {
        let body = usage_summary(query(&[])).await.0;
        assert_eq!(body["time_window"], "last_30d");
        assert_eq!(body["granularity"], "by_day");
        assert_eq!(body["total_tokens"], 0);
        assert_eq!(body["turns"], 0);
        assert_eq!(body["avg_per_turn"], 0);
        assert_eq!(body["buckets"], json!([]));
        let start = body["range_start"].as_i64().expect("start");
        let end = body["range_end"].as_i64().expect("end");
        assert_eq!(end - start, 30 * 86_400);

        let week = usage_summary(query(&[("time_window", "7d"), ("granularity", "day")]))
            .await
            .0;
        assert_eq!(week["time_window"], "7d");
        assert_eq!(week["granularity"], "day");
        assert_eq!(
            week["range_end"].as_i64().unwrap() - week["range_start"].as_i64().unwrap(),
            7 * 86_400
        );

        // POST：body 覆盖查询串，仍是全零。
        let posted = usage_summary_post(
            query(&[]),
            Some(Json(
                json!({"time_window": "30d", "granularity": "day", "top_n": 10}),
            )),
        )
        .await
        .0;
        assert_eq!(posted["time_window"], "30d");
        assert_eq!(posted["granularity"], "day");
        assert_eq!(posted["input_tokens"], 0);
        assert_eq!(posted["output_tokens"], 0);
    }

    #[tokio::test]
    async fn background_usage_has_no_buckets() {
        let body = background_usage().await.0;
        assert_eq!(body["buckets"], json!({}));
        assert_eq!(body["total_calls"], 0);
        assert_eq!(body["total_tokens"], 0);
    }

    #[tokio::test]
    async fn config_reads_use_the_agent_row() {
        let empty = AppState::for_tests();
        // 安装里一个 agent 都没有：心跳就是 Python 的默认行，运行旋钮是 null。
        let hb = heartbeat_config(State(empty.clone())).await.expect("hb").0;
        assert_eq!(hb["enabled"], false);
        assert_eq!(hb["every"], "30m");
        assert_eq!(hb["target"], "main");
        assert_eq!(hb["active_hours_start"], "08:00");
        assert_eq!(hb["active_hours_end"], "22:00");
        assert_eq!(hb["active_hours_enabled"], false);
        let running = running_config(State(empty)).await.expect("running").0;
        assert_eq!(running["max_iters"], Value::Null);
        assert_eq!(running["max_input_length"], Value::Null);

        let stored = state_with_agent(
            "panel",
            Some(
                r#"{"heartbeat":{"enabled":true,"every":"15m"},"max_iters":42,"max_input_length":64000}"#,
            ),
        );
        let hb = heartbeat_config(State(stored.clone())).await.expect("hb").0;
        // 已存 key 覆盖默认，缺的 key 仍由默认值补齐。
        assert_eq!(hb["enabled"], true);
        assert_eq!(hb["every"], "15m");
        assert_eq!(hb["target"], "main");
        assert_eq!(hb["active_hours_end"], "22:00");
        let running = running_config(State(stored)).await.expect("running").0;
        assert_eq!(running["max_iters"], 42);
        assert_eq!(running["max_input_length"], 64000);
    }

    #[tokio::test]
    async fn package_mounts_come_from_the_agent_row() {
        let state = state_with_agent("panel", Some(r#"{"skill_package_ids":["pkg_a"]}"#));
        let body = skill_packages_for(State(state), AxumPath("panel".to_string()))
            .await
            .expect("packages")
            .0;
        assert_eq!(body["package_ids"], json!(["pkg_a"]));
        assert_eq!(body["packages"], json!([]));

        let empty = state_with_agent("plain", None);
        let body = skill_packages_for(State(empty), AxumPath("plain".to_string()))
            .await
            .expect("packages")
            .0;
        assert_eq!(body["package_ids"], json!([]));
        assert_eq!(body["packages"], json!([]));
    }

    #[tokio::test]
    async fn proactive_care_reports_the_python_default_row() {
        let state = state_with_agent("panel", None);
        let body = proactive_care(State(state), AxumPath("panel".to_string()))
            .await
            .expect("proactive care")
            .0;
        assert_eq!(body["enabled"], true);
        assert_eq!(body["active_hours_start"], "09:00");
        assert_eq!(body["active_hours_end"], "22:00");
        assert_eq!(body["min_interval_hours"], 5);
        assert_eq!(body["max_interval_hours"], 24);
    }

    #[tokio::test]
    async fn unknown_agent_is_a_404_on_every_agent_scoped_handler() {
        let state = AppState::for_tests();
        for err in [
            workspace_tree(
                State(state.clone()),
                AxumPath("missing".to_string()),
                query(&[]),
            )
            .await
            .expect_err("tree"),
            agent_files(State(state.clone()), AxumPath("missing".to_string()))
                .await
                .expect_err("files"),
            proactive_care(State(state.clone()), AxumPath("missing".to_string()))
                .await
                .expect_err("proactive care"),
            skill_packages_for(State(state), AxumPath("missing".to_string()))
                .await
                .expect_err("packages"),
        ] {
            assert_eq!(err.code, "AGENT_NOT_FOUND");
            assert_eq!(err.status, axum::http::StatusCode::NOT_FOUND);
        }
    }

    #[tokio::test]
    async fn workspace_tree_and_files_read_the_real_disk() {
        let dir = std::env::temp_dir().join(format!("hc-agent-ops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("daily")).expect("workspace dir");
        std::fs::write(dir.join("SOUL.md"), "soul").expect("SOUL.md");
        std::fs::write(dir.join("notes.txt"), "ignored").expect("notes.txt");
        std::fs::write(dir.join("daily").join("2026-11-28.md"), "day").expect("daily md");
        let config = serde_json::json!({ "workspace_dir": dir.to_string_lossy() }).to_string();
        let state = state_with_agent("panel", Some(&config));

        let tree = workspace_tree(
            State(state.clone()),
            AxumPath("panel".to_string()),
            query(&[]),
        )
        .await
        .expect("tree")
        .0;
        let rows = tree.as_array().expect("array");
        let names: Vec<&str> = rows.iter().filter_map(|row| row["path"].as_str()).collect();
        assert_eq!(names, vec!["SOUL.md", "daily", "notes.txt"]);
        let daily = rows.iter().find(|row| row["path"] == "daily").unwrap();
        assert_eq!(daily["is_dir"], true);
        assert_eq!(daily["size"], 0);
        assert!(daily["modified_at"].as_str().unwrap().ends_with('Z'));

        let nested = workspace_tree(
            State(state.clone()),
            AxumPath("panel".to_string()),
            query(&[("path", "/daily")]),
        )
        .await
        .expect("nested")
        .0;
        assert_eq!(nested[0]["path"], "2026-11-28.md");
        assert_eq!(nested[0]["is_dir"], false);

        let escaped = workspace_tree(
            State(state.clone()),
            AxumPath("panel".to_string()),
            query(&[("path", "../..")]),
        )
        .await
        .expect_err("escape");
        assert_eq!(escaped.code, "FORBIDDEN");

        let files = agent_files(State(state.clone()), AxumPath("panel".to_string()))
            .await
            .expect("files")
            .0;
        assert_eq!(files.as_array().unwrap().len(), 1);
        assert_eq!(files[0]["filename"], "SOUL.md");
        assert_eq!(files[0]["path"], "SOUL.md");
        assert_eq!(files[0]["size"], 4);
        assert!(files[0]["modified_time"].as_str().unwrap().ends_with('Z'));

        // 单 agent 旧路径落到同一个工作区。
        let legacy = workspace_files(State(state.clone()))
            .await
            .expect("files")
            .0;
        assert_eq!(legacy[0]["filename"], "SOUL.md");
        let memory = daily_memory(State(state)).await.expect("memory").0;
        assert_eq!(memory.as_array().unwrap().len(), 1);
        assert_eq!(memory[0]["filename"], "2026-11-28.md");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn no_agent_means_empty_file_lists() {
        let state = AppState::for_tests();
        assert_eq!(
            workspace_files(State(state.clone()))
                .await
                .expect("files")
                .0,
            json!([])
        );
        assert_eq!(
            daily_memory(State(state)).await.expect("memory").0,
            json!([])
        );
    }
}
