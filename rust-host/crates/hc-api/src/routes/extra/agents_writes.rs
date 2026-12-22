//! Agent 写面：memory 手工文档、主动关怀配置、技能包挂载/拷贝、cron 立即执行、
//! 发布专家、subagent 安装与 IM 通道扫码
//!
//! 形状照抄 Python 宿主（`api/routers/agent_files.py`、`proactive_care.py`、
//! `skills/read.py`、`cron.py`、`experts.py`、`subagents.py`、`channels.py`），
//! 逐条对照 `http://127.0.0.1:8088` 的同路径响应：
//!
//! * 能用 `std::fs` + SQLite 完成的写面一律真写：`MEMORY.md` / `USER.md` 落在 agent
//!   工作区，主动关怀配置写 `proactive_care_config` 表，技能包挂载写
//!   `agents.skill_package_ids`，技能包与工作区之间的技能拷贝是真实的文件树复制，
//!   `publish-expert` 把工作区快照写进 `control_files` + `published_experts`
//!   （与 Python 的 `snapshot_store` 同一套存储），`run-now` 落一条
//!   `trigger_kind='manual'` 的运行记录并把任务置为立即到期；
//! * 需要 Python 网关运行时（各 IM 通道的二维码设备流、飞书/元宝机器人创建器
//!   子进程）、记忆引擎（`memory_slim` 的备份/维护/还原）或随 Python 包分发的
//!   内置数据（专家目录、子智能体目录）的写面，一律报
//!   `HOST_NOT_IMPLEMENTED`，不返回 404，也不伪造成功；
//! * `GET /agents/{id}/memory/manual-review` 是只读状态位：语义比对由
//!   happyclaw-memory 完成，本宿主没有该引擎，因此如实报枚举里的 `unavailable`
//!   （「语义检查不可用」），不编造冲突/重复数字。

use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use hc_db::agents::AgentRow;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::error::ApiError;
use crate::routes::agent_extras::agent_row;
use crate::state::AppState;

/// `infra/utils/paths.py::skill_packages_dir`：`<home>/skill_packages`。
const SKILL_PACKAGES_DIR: &str = "skill_packages";
/// `control_files.namespace`（`ControlFileRepo.PUBLISHED_EXPERT`）。
const PUBLISHED_EXPERT_NAMESPACE: &str = "published_expert";
/// `infra/agents/experts/catalog.py::MANIFEST_FILENAME`。
const MANIFEST_FILENAME: &str = "manifest.json";

pub fn router() -> Router<AppState> {
    Router::new()
        // ── 手工记忆文档（agent_files.py）──────────────────────────────────
        .route(
            "/api/agents/{agent_id}/memory/manual-review",
            get(manual_review),
        )
        .route(
            "/api/agents/{agent_id}/memory/strong",
            put(put_strong_memory),
        )
        .route("/api/agents/{agent_id}/memory/user", put(put_user_profile))
        // ── 记忆库存储（memory_storage.py）：绑定 happyclaw-memory ──────────
        .route(
            "/api/agents/{agent_id}/memory/storage/backups",
            delete(delete_storage_backup),
        )
        .route(
            "/api/agents/{agent_id}/memory/storage/maintenance",
            post(start_storage_maintenance),
        )
        .route(
            "/api/agents/{agent_id}/memory/storage/restore",
            post(restore_storage),
        )
        // ── 主动关怀（proactive_care.py）───────────────────────────────────
        .route(
            "/api/agents/{agent_id}/proactive-care",
            put(put_proactive_care),
        )
        // ── 技能包挂载与技能转运（skills/read.py）──────────────────────────
        .route(
            "/api/agents/{agent_id}/skill-packages",
            put(replace_skill_package_mounts),
        )
        .route(
            "/api/agents/{agent_id}/skill-packages/{package_id}/copy",
            post(copy_package_skills),
        )
        .route(
            "/api/agents/{agent_id}/skills/{name}/push-to-package",
            post(push_skill_to_package),
        )
        // ── 子智能体（subagents.py）────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/subagents/install",
            post(install_subagent),
        )
        // ── cron（cron.py）─────────────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/cron/{cron_id}/run-now",
            post(run_cron_now),
        )
        // ── 专家模板（experts.py）──────────────────────────────────────────
        .route(
            "/api/agents/{agent_id}/publish-expert",
            post(publish_expert),
        )
        .route(
            "/api/agents/from-expert/{expert_id}",
            post(create_from_expert),
        )
        // ── IM 通道扫码（channels.py）：全部绑定 Python 网关 ────────────────
        .route(
            "/api/agents/{agent_id}/channels/dingtalk/qrcode/generate",
            post(dingtalk_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/dingtalk/qrcode/poll",
            post(dingtalk_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/qq/qrcode/generate",
            post(qq_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/qq/qrcode/poll",
            post(qq_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/wecom/qrcode/generate",
            post(wecom_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/wecom/qrcode/poll",
            post(wecom_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/weixin/qrcode/generate",
            post(weixin_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/weixin/qrcode/poll",
            post(weixin_qrcode),
        )
        .route(
            "/api/agents/{agent_id}/channels/feishu/bot-creator/start",
            post(feishu_bot_creator),
        )
        .route(
            "/api/agents/{agent_id}/channels/feishu/bot-creator/stop",
            post(feishu_bot_creator),
        )
        .route(
            "/api/agents/{agent_id}/channels/yuanbao/bot-creator/start",
            post(yuanbao_bot_creator),
        )
        .route(
            "/api/agents/{agent_id}/channels/yuanbao/bot-creator/stop",
            post(yuanbao_bot_creator),
        )
}

// ── 通用小工具 ──────────────────────────────────────────────────────────────

fn unavailable(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::NOT_IMPLEMENTED, "HOST_NOT_IMPLEMENTED", message)
}

fn not_found(message: impl Into<String>) -> ApiError {
    ApiError::code_zh("NOT_FOUND", message)
}

fn validation(message: impl Into<String>) -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "VALIDATION_ERROR",
        message,
    )
}

fn conflict(code: &str, message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, code, message)
}

fn io_err(err: std::io::Error) -> ApiError {
    ApiError::code_zh("IO_ERROR", err.to_string())
}

fn db_err(err: rusqlite::Error) -> hc_core::Error {
    hc_core::Error::db(err.to_string())
}

/// `infra/agents/workspace/dir.py::workspace_dir_from_config` 的可读子集：
/// `config_json.workspace_dir` 优先，否则 `{HAPPYCLAW_HOME}/agents/<id>`
/// （与 `routes::extra::agent_ops` / `memory_meta` 报的是同一个目录）。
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

fn packages_root(state: &AppState) -> PathBuf {
    state.config.layout.root().join(SKILL_PACKAGES_DIR)
}

/// `skill_package_store.py::SkillPackageStore.skills_dir`：`<root>/<pack>/skills`。
fn package_skills_dir(state: &AppState, package_id: &str) -> PathBuf {
    packages_root(state).join(package_id).join("skills")
}

fn read_text(path: &FsPath) -> Option<String> {
    std::fs::read(path)
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
}

/// 递归复制目录（不存在 / 非目录时返回错误，不静默跳过）。
fn copy_tree(src: &FsPath, dst: &FsPath) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// `skill_packages.py::validate_skill_slug`：拒绝空、`.` 开头、含分隔符或 NUL。
fn skill_slug(raw: &str) -> Result<String, ApiError> {
    let slug = raw.trim();
    if slug.is_empty()
        || slug.starts_with('.')
        || slug.contains('/')
        || slug.contains('\\')
        || slug.contains('\0')
    {
        return Err(ApiError::code_zh("SLASH_BAD_ARGS", "invalid skill name"));
    }
    Ok(slug.to_string())
}

fn dedupe_slugs(raw: &[String]) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let slug = skill_slug(item)?;
        if !out.contains(&slug) {
            out.push(slug);
        }
    }
    Ok(out)
}

fn package_exists(state: &AppState, package_id: &str) -> Result<bool, ApiError> {
    let found = state.db.with(|conn| {
        let mut stmt = conn
            .prepare("SELECT 1 FROM skill_packages WHERE skill_package_id = ?1")
            .map_err(db_err)?;
        stmt.exists([package_id]).map_err(db_err)
    })?;
    Ok(found)
}

fn require_package(state: &AppState, package_id: &str) -> Result<(), ApiError> {
    if package_exists(state, package_id)? {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "SKILL_PACKAGE_NOT_FOUND",
            format!("skill package {package_id} not found"),
        ))
    }
}

// ── 手工记忆文档（agent_files.py）───────────────────────────────────────────

/// `GET /agents/{agent_id}/memory/manual-review`（`agent_files.py::
/// get_manual_memory_review`）。Python 把 `USER.md` + `MEMORY.md` 交给
/// happyclaw-memory 的 `manual_document_review_status` 做语义比对；本宿主没有该
/// 引擎，因此两份文档都不存在时报 `not_checked`（从未比对），存在时报
/// `unavailable`（语义检查不可用）——都是枚举里的真实状态，计数如实为零、
/// `candidate_ids` 为空数组，不编造冲突或重复数量。
pub async fn manual_review(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let dir = workspace_dir(&state, &row);
    let has_documents =
        read_text(&dir.join("MEMORY.md")).is_some() || read_text(&dir.join("USER.md")).is_some();
    let status = if has_documents {
        "unavailable"
    } else {
        "not_checked"
    };
    Ok(Json(json!({
        "status": status,
        "conflicts": 0,
        "duplicates": 0,
        "checked": 0,
        "remaining": 0,
        "candidate_ids": [],
    })))
}

#[derive(Debug, Deserialize)]
pub struct MemoryDocBody {
    pub content: String,
}

/// 把整份文档写进工作区，回 `{content, exists:true}`（`StrongMemoryFile` /
/// `UserProfileFile` 的字段集；Python 写完同样回 `exists: true`）。
fn write_manual_doc(
    state: &AppState,
    agent_id: &str,
    filename: &str,
    content: &str,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(state, agent_id)?;
    let dir = workspace_dir(state, &row);
    std::fs::create_dir_all(&dir).map_err(io_err)?;
    std::fs::write(dir.join(filename), content.as_bytes()).map_err(io_err)?;
    Ok(Json(json!({ "content": content, "exists": true })))
}

/// `PUT /agents/{agent_id}/memory/strong`——整份替换工作区里的 `MEMORY.md`。
pub async fn put_strong_memory(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<MemoryDocBody>,
) -> Result<Json<Value>, ApiError> {
    write_manual_doc(&state, &agent_id, "MEMORY.md", &body.content)
}

/// `PUT /agents/{agent_id}/memory/user`——整份替换工作区里的 `USER.md`。
pub async fn put_user_profile(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<MemoryDocBody>,
) -> Result<Json<Value>, ApiError> {
    write_manual_doc(&state, &agent_id, "USER.md", &body.content)
}

// ── 记忆库存储（memory_storage.py）：全部绑定 memory_slim ───────────────────

/// `DELETE /agents/{agent_id}/memory/storage/backups`。要按 `backup_id` 定位
/// `memory_slim` 写下的同名快照并校验归属；本宿主没有记忆库，也就没有备份目录，
/// 无法确认「这份备份属于该专家」，因此不返回 204 伪装删除成功。
pub async fn delete_storage_backup(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "记忆库备份由 happyclaw-memory 的 memory_slim 生成与校验，本宿主未内置该运行时（也没有记忆库文件），无法定位或删除备份；请在 Python 宿主执行备份管理",
    ))
}

/// `POST /agents/{agent_id}/memory/storage/maintenance`。维护要备份并重建
/// 记忆库（页回收 + checkpoint 裁剪），属于 memory_slim 的职责。
pub async fn start_storage_maintenance(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "记忆库维护（备份 + 页回收 + checkpoint 裁剪）由 happyclaw-memory 的 memory_slim 执行，本宿主未内置该运行时，不会返回伪造的维护任务状态",
    ))
}

/// `POST /agents/{agent_id}/memory/storage/restore`。还原要校验备份、暂停本专家
/// 的运行态并重建记忆库，同样属于 memory_slim 的职责。
pub async fn restore_storage(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "记忆库还原需要 memory_slim 校验备份并重建 SQLite 记忆库与 checkpoint，本宿主未内置该运行时，不会伪造还原任务",
    ))
}

// ── 主动关怀（proactive_care.py）───────────────────────────────────────────

#[derive(Debug, Default, Deserialize)]
pub struct ProactiveCareBody {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub active_hours_start: Option<String>,
    #[serde(default)]
    pub active_hours_end: Option<String>,
    #[serde(default)]
    pub min_interval_hours: Option<i64>,
    #[serde(default)]
    pub max_interval_hours: Option<i64>,
}

fn parse_hhmm(value: &str) -> Option<i64> {
    let (hours, minutes) = value.split_once(':')?;
    let hours: i64 = hours.trim().parse().ok()?;
    let minutes: i64 = minutes.trim().parse().ok()?;
    if !(0..=23).contains(&hours) || !(0..=59).contains(&minutes) {
        return None;
    }
    Some(hours * 60 + minutes)
}

/// `PUT /agents/{agent_id}/proactive-care`（`proactive_care.py::
/// put_proactive_care_config`）。校验规则与 Python 的 pydantic 模型一致
/// （HH:MM、起止不同、`min >= 1`、`min <= max`），通过后真写
/// `proactive_care_config` 表并回报同一份配置。
pub async fn put_proactive_care(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<ProactiveCareBody>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let enabled = body.enabled.unwrap_or(true);
    let start = body
        .active_hours_start
        .clone()
        .unwrap_or_else(|| "09:00".to_string());
    let end = body
        .active_hours_end
        .clone()
        .unwrap_or_else(|| "22:00".to_string());
    let min_interval = body.min_interval_hours.unwrap_or(5);
    let max_interval = body.max_interval_hours.unwrap_or(24);

    let Some(start_minutes) = parse_hhmm(&start) else {
        return Err(validation(format!(
            "active_hours_start: 时间格式必须为 HH:MM，收到: {start:?}"
        )));
    };
    let Some(end_minutes) = parse_hhmm(&end) else {
        return Err(validation(format!(
            "active_hours_end: 时间格式必须为 HH:MM，收到: {end:?}"
        )));
    };
    if start_minutes == end_minutes {
        return Err(validation(format!(
            "active_hours_start ({start}) 与 active_hours_end ({end}) 不能相同"
        )));
    }
    if min_interval < 1 {
        return Err(validation(
            "min_interval_hours 不能小于 1 小时（防止频繁打扰）",
        ));
    }
    if min_interval > max_interval {
        return Err(validation(format!(
            "min_interval_hours ({min_interval}) 不能大于 max_interval_hours ({max_interval})"
        )));
    }

    state.db.with(|conn| {
        conn.execute(
            "INSERT INTO proactive_care_config(agent_id, enabled, active_hours_start,
                                               active_hours_end, min_interval_hours,
                                               max_interval_hours, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(agent_id) DO UPDATE SET
                 enabled = excluded.enabled,
                 active_hours_start = excluded.active_hours_start,
                 active_hours_end = excluded.active_hours_end,
                 min_interval_hours = excluded.min_interval_hours,
                 max_interval_hours = excluded.max_interval_hours,
                 updated_at = excluded.updated_at",
            rusqlite::params![
                agent_id,
                i64::from(enabled),
                start,
                end,
                min_interval,
                max_interval,
                hc_core::now_secs(),
            ],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    Ok(Json(json!({
        "enabled": enabled,
        "active_hours_start": start,
        "active_hours_end": end,
        "min_interval_hours": min_interval,
        "max_interval_hours": max_interval,
    })))
}

// ── 技能包挂载（skills/read.py）────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct PackageIdsBody {
    #[serde(default)]
    pub package_ids: Vec<String>,
}

/// `PUT /agents/{agent_id}/skill-packages`
/// （`skills/read.py::replace_skill_package_mounts`）。逐个校验包存在
/// （不存在回 `SKILL_PACKAGE_NOT_FOUND`），然后整份替换
/// `agents.skill_package_ids`——与 `GET` 侧读的是同一列。
pub async fn replace_skill_package_mounts(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<PackageIdsBody>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    let mut package_ids: Vec<String> = Vec::new();
    for raw in &body.package_ids {
        let package_id = raw.trim().to_string();
        if package_id.is_empty() || package_ids.contains(&package_id) {
            continue;
        }
        require_package(&state, &package_id)?;
        package_ids.push(package_id);
    }
    let encoded = serde_json::to_string(&package_ids)
        .map_err(|err| ApiError::code_zh("INTERNAL_ERROR", err.to_string()))?;
    state.db.with(|conn| {
        conn.execute(
            "UPDATE agents SET skill_package_ids = ?1, updated_at = ?2 WHERE agent_id = ?3",
            rusqlite::params![encoded, hc_core::now_secs(), agent_id],
        )
        .map_err(db_err)?;
        Ok(())
    })?;
    Ok(Json(json!({ "package_ids": package_ids })))
}

#[derive(Debug, Deserialize)]
pub struct CopyPackageSkillsBody {
    #[serde(default)]
    pub skill_slugs: Vec<String>,
    #[serde(default)]
    pub overwrite: bool,
}

/// `POST /agents/{agent_id}/skill-packages/{package_id}/copy`
/// （`skills/read.py::copy_skill_package_to_workspace`）。把包里的技能目录真复制到
/// `<workspace>/skills/<slug>`；目标已存在且未要求覆盖时按 Python 的冲突码回
/// `SKILL_ALREADY_EXISTS`（409）。
pub async fn copy_package_skills(
    State(state): State<AppState>,
    Path((agent_id, package_id)): Path<(String, String)>,
    Json(body): Json<CopyPackageSkillsBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    require_package(&state, &package_id)?;
    let slugs = dedupe_slugs(&body.skill_slugs)?;
    let source_root = package_skills_dir(&state, &package_id);
    let target_root = workspace_dir(&state, &row).join("skills");
    let mut copied: Vec<String> = Vec::new();
    for slug in slugs {
        let source = source_root.join(&slug);
        if !source.join("SKILL.md").is_file() {
            return Err(not_found(format!(
                "skill {slug:?} not found in package {package_id}"
            )));
        }
        let target = target_root.join(&slug);
        if target.exists() {
            if !body.overwrite {
                return Err(conflict(
                    "SKILL_ALREADY_EXISTS",
                    format!("skill {slug:?} already exists in this workspace"),
                ));
            }
            std::fs::remove_dir_all(&target).map_err(io_err)?;
        }
        copy_tree(&source, &target).map_err(io_err)?;
        copied.push(slug);
    }
    Ok(Json(json!({ "copied": copied })))
}

#[derive(Debug, Deserialize)]
pub struct PushSkillBody {
    pub package_id: String,
    #[serde(default)]
    pub overwrite: bool,
}

/// `POST /agents/{agent_id}/skills/{name}/push-to-package`
/// （`skills/read.py::push_workspace_skill_to_package`）。把 `<workspace>/skills/<name>`
/// 真复制进包的 `skills/<slug>`，回 `{package_id, slug}`。
pub async fn push_skill_to_package(
    State(state): State<AppState>,
    Path((agent_id, name)): Path<(String, String)>,
    Json(body): Json<PushSkillBody>,
) -> Result<Json<Value>, ApiError> {
    let row = agent_row(&state, &agent_id)?;
    let package_id = body.package_id.trim().to_string();
    require_package(&state, &package_id)?;
    let slug = skill_slug(&name)?;
    let source = workspace_dir(&state, &row).join("skills").join(&slug);
    if !source.join("SKILL.md").is_file() {
        return Err(not_found(format!(
            "skill {slug:?} not found in this workspace"
        )));
    }
    let target = package_skills_dir(&state, &package_id).join(&slug);
    if target.exists() {
        if !body.overwrite {
            return Err(conflict(
                "SKILL_ALREADY_EXISTS",
                format!("skill {slug:?} already exists in package {package_id}"),
            ));
        }
        std::fs::remove_dir_all(&target).map_err(io_err)?;
    }
    copy_tree(&source, &target).map_err(io_err)?;
    Ok(Json(json!({ "package_id": package_id, "slug": slug })))
}

// ── 子智能体（subagents.py）────────────────────────────────────────────────

/// `POST /agents/{agent_id}/subagents/install`。安装动作是把内置目录
/// （`infra/agents/subagents/catalog`）里的定义写进 `<workspace>/agents/<slug>.md`；
/// 该目录随 Python 包分发，本宿主没有条目，因此没有可写入的内容。
pub async fn install_subagent(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "子智能体目录（infra/agents/subagents/catalog）随 Python 包分发，本宿主没有该目录条目，无法安装；GET /api/agents/{id}/subagents 同样是空清单",
    ))
}

// ── cron（cron.py）─────────────────────────────────────────────────────────

/// `POST /agents/{agent_id}/cron/{cron_id}/run-now`
/// （`cron.py::run_now`，202 + `{"run_id": …}`）。本宿主还没有 cron 执行器
/// （`hc-cron::scheduler::tick` 尚未有循环调用），所以这里做的是「立即到期 +
/// 落一条 `trigger_kind='manual'` 的运行记录」：任务被置为已到期，调度器下一次
/// tick 认领即执行，`run_id` 指向真实存在的 `cron_runs` 行（`GET
/// /cron/{id}/runs` 可查），不会凭空编一个 id。
pub async fn run_cron_now(
    State(state): State<AppState>,
    Path((agent_id, cron_id)): Path<(String, String)>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    agent_row(&state, &agent_id)?;
    let job = state
        .db
        .with(|conn| hc_cron::repo::get(conn, &cron_id))?
        .ok_or_else(|| not_found("cron job not found"))?;
    if job.agent_id != agent_id {
        return Err(not_found("cron job not found"));
    }
    let run_id = hc_core::ids::new_ulid();
    let now = hc_core::now_secs();
    state.db.with(|conn| {
        conn.execute(
            "INSERT INTO cron_runs(run_id, cron_id, trigger_kind, scheduled_for, status,
                                   attempt, started_at, created_at)
             VALUES (?1, ?2, 'manual', NULL, 'queued', 1, ?3, ?3)",
            rusqlite::params![run_id, cron_id, now],
        )
        .map_err(db_err)?;
        hc_cron::repo::set_next_run(conn, &cron_id, Some(now))?;
        Ok(())
    })?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "run_id": run_id }))))
}

// ── 专家模板（experts.py）─────────────────────────────────────────────────

/// `publish.py::_EXPORT_ROOT_MD`——快照包含的工作区根 markdown。
const EXPORT_ROOT_MD: [&str; 7] = [
    "SOUL.md",
    "IDENTITY.md",
    "USER.md",
    "AGENTS.md",
    "TOOLS.md",
    "HEARTBEAT.md",
    "PROACTIVE.md",
];

/// `publish.py::_EXCLUDED_PARTS`——运行时/会话数据永不进入模板。
const EXCLUDED_PARTS: [&str; 9] = [
    ".git",
    "__pycache__",
    ".harness-materialize",
    "inbound",
    "daily",
    "uploads",
    "sessions",
    "media",
    "logs",
];

#[derive(Debug, Deserialize)]
pub struct PublishExpertBody {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub welcome_message: Option<Value>,
    #[serde(default)]
    pub quick_prompts: Option<Vec<Value>>,
}

/// `publish.py::_is_seedable_path`：根 markdown / `skills/**` / `agents/*.md`。
fn seedable(relative: &str) -> bool {
    let parts: Vec<&str> = relative
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let Some(basename) = parts.last().copied() else {
        return false;
    };
    if parts
        .iter()
        .any(|part| part.starts_with('.') || EXCLUDED_PARTS.contains(part))
    {
        return false;
    }
    if basename == ".env" || basename == "credentials.json" || basename.starts_with("memory.sqlite")
    {
        return false;
    }
    if parts.len() == 1 {
        return EXPORT_ROOT_MD.contains(&basename);
    }
    match parts[0] {
        "skills" => true,
        "agents" => basename.ends_with(".md"),
        _ => false,
    }
}

/// 递归收集工作区里可进入模板的文件（相对路径统一用 `/`，与快照存储一致）。
fn collect_snapshot_files(dir: &FsPath, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if file_type.is_dir() {
            collect_snapshot_files(&entry.path(), &relative, out);
        } else if file_type.is_file() && seedable(&relative) {
            if let Ok(bytes) = std::fs::read(entry.path()) {
                out.push((relative, bytes));
            }
        }
    }
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// `publish.py::resolve_published_expert_slug`：显式 slug 撞车报 409，派生 slug
/// 撞车则加 `-2`、`-3` 后缀。
fn resolve_slug(state: &AppState, name: &str, requested: Option<&str>) -> Result<String, ApiError> {
    let explicit = requested.map(str::trim).filter(|text| !text.is_empty());
    let base = explicit
        .map(str::to_string)
        .unwrap_or_else(|| slugify(name))
        .trim()
        .to_string();
    let base = if base.is_empty() {
        "expert".to_string()
    } else {
        base
    };
    let taken: Vec<String> = state.db.with(|conn| {
        let mut stmt = conn
            .prepare("SELECT slug FROM published_experts")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(db_err)?;
        Ok(rows)
    })?;
    if explicit.is_some() {
        if taken.iter().any(|slug| slug == &base) {
            return Err(conflict(
                "PUBLISHED_EXPERT_SLUG_TAKEN",
                format!("published expert slug already taken: {base}"),
            ));
        }
        return Ok(base);
    }
    if !taken.iter().any(|slug| slug == &base) {
        return Ok(base);
    }
    let mut suffix = 2;
    loop {
        let candidate = format!("{base}-{suffix}");
        if !taken.iter().any(|slug| slug == &candidate) {
            return Ok(candidate);
        }
        suffix += 1;
    }
}

/// `LocalizedTextResponse`（`{zh, en}`）取一种语言；纯字符串照用。
fn localized_text(payload: Option<&Value>, lang: &str) -> String {
    match payload {
        Some(Value::String(text)) => text.clone(),
        Some(other) => other
            .get(lang)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        None => String::new(),
    }
}

/// `POST /agents/{agent_id}/publish-expert`
/// （`experts.py::publish_agent_expert`，201）。快照按 Python 的存储模型写进
/// `control_files`（`namespace='published_expert'`，含 `manifest.json`），元数据写
/// `published_experts`，并把 `agents.published_expert_id` 指向新模板。
pub async fn publish_expert(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Json(body): Json<PublishExpertBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(validation("name: String should have at least 1 character"));
    }
    let row = agent_row(&state, &agent_id)?;
    if let Some(existing_id) = &row.published_expert_id {
        let existing = state.db.with(|conn| {
            let mut stmt = conn
                .prepare("SELECT name, slug FROM published_experts WHERE published_expert_id = ?1")
                .map_err(db_err)?;
            let found = stmt
                .query_row([existing_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .ok();
            Ok(found)
        })?;
        let (existing_name, existing_slug) = match existing {
            Some(pair) => pair,
            None => (name.clone(), String::new()),
        };
        return Err(conflict(
            "PUBLISHED_EXPERT_ALREADY_EXISTS",
            format!("agent already published as expert {existing_name} ({existing_slug})"),
        ));
    }

    let slug = resolve_slug(&state, &name, body.slug.as_deref())?;
    let description = body
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .or_else(|| row.description.clone())
        .unwrap_or_default();
    let welcome_zh = {
        let explicit = localized_text(body.welcome_message.as_ref(), "zh");
        if explicit.is_empty() {
            row.welcome_message.clone().unwrap_or_default()
        } else {
            explicit
        }
    };
    let welcome_en = {
        let explicit = localized_text(body.welcome_message.as_ref(), "en");
        if explicit.is_empty() {
            welcome_zh.clone()
        } else {
            explicit
        }
    };

    let workspace = workspace_dir(&state, &row);
    if !workspace.is_dir() {
        return Err(not_found(format!(
            "workspace for agent {agent_id} does not exist"
        )));
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    collect_snapshot_files(&workspace, "", &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let skill_count = files
        .iter()
        .filter(|(path, _)| {
            let mut parts = path.split('/');
            parts.next() == Some("skills") && path.ends_with("/SKILL.md")
        })
        .count() as i64;
    let prompt_files: Vec<String> = files
        .iter()
        .map(|(path, _)| path.clone())
        .filter(|path| !path.contains('/') && path.ends_with(".md"))
        .collect();

    let mut manifest = Map::new();
    manifest.insert("id".into(), json!(slug));
    manifest.insert("label".into(), json!({ "zh": name, "en": name }));
    manifest.insert(
        "description".into(),
        json!({ "zh": description, "en": description }),
    );
    manifest.insert(
        "welcome_message".into(),
        json!({ "zh": welcome_zh, "en": welcome_en }),
    );
    if !prompt_files.is_empty() {
        manifest.insert("prompt_files".into(), json!(prompt_files));
    }
    if let Some(icon_name) = row.icon_name.clone().filter(|text| !text.is_empty()) {
        manifest.insert("icon_name".into(), json!(icon_name));
    }
    if let Some(icon_url) = row.icon_url.clone().filter(|text| !text.is_empty()) {
        manifest.insert("icon_url".into(), json!(icon_url));
    }
    if let Some(color) = row.color.clone().filter(|text| !text.is_empty()) {
        manifest.insert("color".into(), json!(color));
    }
    if let Some(quick_prompts) = body.quick_prompts.as_ref().filter(|list| !list.is_empty()) {
        manifest.insert("quick_prompts".into(), json!(quick_prompts));
    }
    let manifest_bytes = serde_json::to_vec(&Value::Object(manifest))
        .map_err(|err| ApiError::code_zh("INTERNAL_ERROR", err.to_string()))?;
    files.push((MANIFEST_FILENAME.to_string(), manifest_bytes));

    let expert_id = hc_core::ids::new_ulid();
    let now = hc_core::now_secs();
    let created_by = state.owner.id.to_string();
    state.db.transaction(|conn| {
        conn.execute(
            "DELETE FROM control_files WHERE namespace = ?1 AND owner_id = ?2",
            rusqlite::params![PUBLISHED_EXPERT_NAMESPACE, &expert_id],
        )
        .map_err(db_err)?;
        for (path, content) in &files {
            conn.execute(
                "INSERT INTO control_files(namespace, owner_id, path, content)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![PUBLISHED_EXPERT_NAMESPACE, &expert_id, path, content],
            )
            .map_err(db_err)?;
        }
        conn.execute(
            "INSERT INTO published_experts(published_expert_id, slug, name, description,
                                            created_by, source_agent_id, icon_name, color,
                                            created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            rusqlite::params![
                &expert_id,
                &slug,
                &name,
                &description,
                &created_by,
                &agent_id,
                row.icon_name.clone().unwrap_or_default(),
                row.color.clone().unwrap_or_default(),
                now,
            ],
        )
        .map_err(db_err)?;
        conn.execute(
            "UPDATE agents SET published_expert_id = ?1, updated_at = ?2 WHERE agent_id = ?3",
            rusqlite::params![&expert_id, now, &agent_id],
        )
        .map_err(db_err)?;
        Ok(())
    })?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": expert_id,
            "slug": slug,
            "name": name,
            "description": description,
            "created_by": created_by,
            "creator_username": Value::Null,
            "source_agent_id": agent_id,
            "icon_name": row.icon_name,
            "icon_url": row.icon_url,
            "color": row.color,
            "skill_count": skill_count,
            "created_at": now,
            "updated_at": now,
        })),
    ))
}

/// `POST /agents/from-expert/{expert_id}`。模板正文来自随包分发的
/// `infra/agents/experts/`，本宿主没有该目录（`GET /api/experts` 同样是空清单），
/// 没有可写进工作区的内容，因此不创建空壳 agent。
pub async fn create_from_expert(
    Path(_expert_id): Path<String>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    Err(unavailable(
        "内置专家目录（infra/agents/experts）随 Python 包分发，本宿主没有模板正文，无法按专家创建 agent；请先用 POST /api/agents 手工创建",
    ))
}

// ── IM 通道扫码（channels.py）：全部绑定 Python 网关 ────────────────────────

pub async fn dingtalk_qrcode(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "钉钉扫码绑定走 DingTalk Device Flow（服务端保存 device_code 并轮询），由 Python 网关的 dingtalk_registration 执行，本宿主没有该运行时",
    ))
}

pub async fn qq_qrcode(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "QQ 机器人扫码绑定依赖 Python 网关的内存态绑定会话（qrcode_token 与轮询任务），本宿主没有该运行时",
    ))
}

pub async fn wecom_qrcode(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "企业微信扫码绑定由 Python 网关的 qr_bind 生成 scode 并回查扫码结果，本宿主没有该运行时",
    ))
}

pub async fn weixin_qrcode(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "微信 iLink Bot 扫码登录由 Python 网关的 weixin_qr_login 执行（含 ~40s 长轮询），本宿主没有该运行时",
    ))
}

pub async fn feishu_bot_creator(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "飞书机器人创建器是 Python 网关拉起的子进程（读 stdout 轮询创建进度），本宿主没有该运行时",
    ))
}

pub async fn yuanbao_bot_creator(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    agent_row(&state, &agent_id)?;
    Err(unavailable(
        "元宝机器人创建器是 Python 网关拉起的子进程（读 stdout 轮询创建进度），本宿主没有该运行时",
    ))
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
                        name: "写面测试",
                        config_json,
                        ..NewAgent::default()
                    },
                )
            })
            .expect("insert agent");
        state
    }

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hc-agents-writes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("workspace dir");
        dir
    }

    fn workspace_config(dir: &FsPath) -> String {
        json!({ "workspace_dir": dir.to_string_lossy() }).to_string()
    }

    fn insert_package(state: &AppState, package_id: &str) {
        let stamp = hc_core::time::format_utc(hc_core::now_secs());
        state
            .db
            .with(|conn| {
                conn.execute(
                    "INSERT INTO skill_packages(skill_package_id, name, description, created_by,
                                                skill_count, icon_name, icon_url,
                                                created_at, updated_at)
                     VALUES (?1, ?2, '', '1', 0, '', '', ?3, ?3)",
                    rusqlite::params![package_id, package_id, stamp],
                )
                .map_err(db_err)?;
                Ok(())
            })
            .expect("insert package");
    }

    fn seed_job(state: &AppState, agent_id: &str, cron_id: &str) {
        let user_id = state.owner.id;
        let session_key = hc_db::sessions::dashboard_key(agent_id, user_id);
        let next = hc_cron::next_run_at("*/5 * * * *", "UTC", hc_core::now_secs()).expect("parse");
        state
            .db
            .with(|conn| {
                hc_cron::repo::create(
                    conn,
                    &hc_cron::repo::NewCronJob {
                        cron_id,
                        agent_id,
                        user_id,
                        name: "巡检",
                        schedule_spec: "*/5 * * * *",
                        prompt: "看看日志",
                        session_key: &session_key,
                        model: None,
                        timezone: "UTC",
                        next_run_at: next,
                        fresh_thread: false,
                        task_type: "agent",
                    },
                )
            })
            .expect("insert job");
    }

    /// 单值查询，测试里省掉满屏的 `map_err`。
    fn query_one<T>(
        state: &AppState,
        sql: &str,
        params: &[&dyn rusqlite::ToSql],
        read: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    ) -> T {
        state
            .db
            .with(|conn| conn.query_row(sql, params, read).map_err(db_err))
            .expect("query row")
    }

    #[tokio::test]
    async fn manual_review_reports_a_real_status_without_the_memory_engine() {
        let dir = temp_workspace("review");
        let state = state_with_agent("writer", Some(&workspace_config(&dir)));

        // 两份手工文档都不存在：从未比对过。
        let body = manual_review(State(state.clone()), Path("writer".to_string()))
            .await
            .expect("review")
            .0;
        assert_eq!(body["status"], "not_checked");
        assert_eq!(body["conflicts"], 0);
        assert_eq!(body["duplicates"], 0);
        assert_eq!(body["checked"], 0);
        assert_eq!(body["remaining"], 0);
        assert_eq!(body["candidate_ids"], json!([]));

        // 有文档但语义引擎不在：如实报 unavailable。
        std::fs::write(dir.join("MEMORY.md"), "# 强记忆\n").expect("write");
        let body = manual_review(State(state.clone()), Path("writer".to_string()))
            .await
            .expect("review")
            .0;
        assert_eq!(body["status"], "unavailable");

        let err = manual_review(State(state), Path("missing".to_string()))
            .await
            .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn memory_documents_are_written_into_the_workspace() {
        let dir = temp_workspace("docs");
        let state = state_with_agent("writer", Some(&workspace_config(&dir)));

        let strong = put_strong_memory(
            State(state.clone()),
            Path("writer".to_string()),
            Json(MemoryDocBody {
                content: "# 强记忆\n\n约定。\n".to_string(),
            }),
        )
        .await
        .expect("strong")
        .0;
        assert_eq!(strong["content"], "# 强记忆\n\n约定。\n");
        assert_eq!(strong["exists"], true);
        assert_eq!(
            std::fs::read_to_string(dir.join("MEMORY.md")).expect("read"),
            "# 强记忆\n\n约定。\n"
        );

        let profile = put_user_profile(
            State(state.clone()),
            Path("writer".to_string()),
            Json(MemoryDocBody {
                content: "用户档案".to_string(),
            }),
        )
        .await
        .expect("user profile")
        .0;
        assert_eq!(profile["exists"], true);
        assert_eq!(
            std::fs::read_to_string(dir.join("USER.md")).expect("read"),
            "用户档案"
        );

        // 空串即清空（Python 的 docstring 同义）。
        let cleared = put_strong_memory(
            State(state.clone()),
            Path("writer".to_string()),
            Json(MemoryDocBody {
                content: String::new(),
            }),
        )
        .await
        .expect("clear")
        .0;
        assert_eq!(cleared["content"], "");
        assert_eq!(
            std::fs::read_to_string(dir.join("MEMORY.md")).expect("read"),
            ""
        );

        let err = put_user_profile(
            State(state),
            Path("missing".to_string()),
            Json(MemoryDocBody {
                content: "x".to_string(),
            }),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn proactive_care_put_upserts_one_row() {
        let state = state_with_agent("care", None);
        let body = ProactiveCareBody {
            enabled: Some(false),
            active_hours_start: Some("08:30".to_string()),
            active_hours_end: Some("23:15".to_string()),
            min_interval_hours: Some(2),
            max_interval_hours: Some(6),
        };
        let out = put_proactive_care(State(state.clone()), Path("care".to_string()), Json(body))
            .await
            .expect("upsert")
            .0;
        assert_eq!(out["enabled"], false);
        assert_eq!(out["active_hours_start"], "08:30");
        assert_eq!(out["active_hours_end"], "23:15");
        assert_eq!(out["min_interval_hours"], 2);
        assert_eq!(out["max_interval_hours"], 6);

        let (enabled, start, end, min, max) = query_one(
            &state,
            "SELECT enabled, active_hours_start, active_hours_end, min_interval_hours,
                    max_interval_hours
             FROM proactive_care_config WHERE agent_id = 'care'",
            &[],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            },
        );
        assert_eq!(
            (enabled, start.as_str(), end.as_str(), min, max),
            (0, "08:30", "23:15", 2, 6)
        );

        // 再写一次是 upsert（同一行），不是第二条。
        let out = put_proactive_care(
            State(state.clone()),
            Path("care".to_string()),
            Json(ProactiveCareBody::default()),
        )
        .await
        .expect("defaults")
        .0;
        assert_eq!(out["enabled"], true);
        assert_eq!(out["active_hours_start"], "09:00");
        assert_eq!(out["min_interval_hours"], 5);
        let rows: i64 = query_one(
            &state,
            "SELECT COUNT(*) FROM proactive_care_config WHERE agent_id = 'care'",
            &[],
            |row| row.get(0),
        );
        assert_eq!(rows, 1);
        let enabled: i64 = query_one(
            &state,
            "SELECT enabled FROM proactive_care_config WHERE agent_id = 'care'",
            &[],
            |row| row.get(0),
        );
        assert_eq!(enabled, 1);

        // 校验与 Python 的 pydantic 模型一致。
        for bad in [
            ProactiveCareBody {
                active_hours_start: Some("09:00".to_string()),
                active_hours_end: Some("09:00".to_string()),
                ..ProactiveCareBody::default()
            },
            ProactiveCareBody {
                active_hours_start: Some("9点".to_string()),
                ..ProactiveCareBody::default()
            },
            ProactiveCareBody {
                min_interval_hours: Some(0),
                ..ProactiveCareBody::default()
            },
            ProactiveCareBody {
                min_interval_hours: Some(10),
                max_interval_hours: Some(4),
                ..ProactiveCareBody::default()
            },
        ] {
            let err = put_proactive_care(State(state.clone()), Path("care".to_string()), Json(bad))
                .await
                .expect_err("invalid body");
            assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(err.code, "VALIDATION_ERROR");
        }

        let err = put_proactive_care(
            State(state),
            Path("missing".to_string()),
            Json(ProactiveCareBody::default()),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn skill_package_mounts_are_replaced_and_validated() {
        let state = state_with_agent("mount", None);
        let pkg_a = format!("pkg-mount-a-{}", std::process::id());
        let pkg_b = format!("pkg-mount-b-{}", std::process::id());
        insert_package(&state, &pkg_a);
        insert_package(&state, &pkg_b);

        let out = replace_skill_package_mounts(
            State(state.clone()),
            Path("mount".to_string()),
            Json(PackageIdsBody {
                package_ids: vec![pkg_a.clone(), pkg_a.clone(), pkg_b.clone()],
            }),
        )
        .await
        .expect("mounts")
        .0;
        assert_eq!(out["package_ids"], json!([pkg_a.clone(), pkg_b.clone()]));
        let stored = state
            .db
            .with(|conn| hc_db::agents::get(conn, "mount"))
            .expect("row")
            .expect("agent")
            .skill_package_ids
            .expect("column");
        assert_eq!(
            serde_json::from_str::<Value>(&stored).expect("json"),
            json!([pkg_a, pkg_b])
        );

        // 空列表就是清空挂载。
        let out = replace_skill_package_mounts(
            State(state.clone()),
            Path("mount".to_string()),
            Json(PackageIdsBody {
                package_ids: Vec::new(),
            }),
        )
        .await
        .expect("clear")
        .0;
        assert_eq!(out["package_ids"], json!([]));

        let err = replace_skill_package_mounts(
            State(state.clone()),
            Path("mount".to_string()),
            Json(PackageIdsBody {
                package_ids: vec!["pkg-ghost".to_string()],
            }),
        )
        .await
        .expect_err("unknown package");
        assert_eq!(err.code, "SKILL_PACKAGE_NOT_FOUND");
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        let err = replace_skill_package_mounts(
            State(state),
            Path("missing".to_string()),
            Json(PackageIdsBody {
                package_ids: Vec::new(),
            }),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn cron_run_now_records_a_manual_queued_run() {
        let state = state_with_agent("cron", None);
        seed_job(&state, "cron", "job-1");

        let (status, body) = run_cron_now(
            State(state.clone()),
            Path(("cron".to_string(), "job-1".to_string())),
        )
        .await
        .expect("run now");
        assert_eq!(status, StatusCode::ACCEPTED);
        let run_id = body.0["run_id"].as_str().expect("run id").to_string();
        assert!(!run_id.is_empty());

        let (trigger, run_status) = query_one(
            &state,
            "SELECT trigger_kind, status FROM cron_runs WHERE run_id = ?1",
            &[&run_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        );
        assert_eq!(trigger, "manual");
        assert_eq!(run_status, "queued");

        let job = state
            .db
            .with(|conn| hc_cron::repo::get(conn, "job-1"))
            .expect("job")
            .expect("row");
        assert!(job.next_run_at.expect("next") <= hc_core::now_secs());

        let err = run_cron_now(
            State(state.clone()),
            Path(("cron".to_string(), "ghost".to_string())),
        )
        .await
        .expect_err("unknown job");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
        assert_eq!(err.code, "NOT_FOUND");

        let err = run_cron_now(
            State(state),
            Path(("missing".to_string(), "job-1".to_string())),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn publish_expert_writes_a_real_snapshot() {
        let dir = temp_workspace("publish");
        std::fs::write(dir.join("SOUL.md"), "soul").expect("SOUL.md");
        std::fs::write(dir.join("notes.txt"), "ignored").expect("notes.txt");
        std::fs::create_dir_all(dir.join("skills").join("demo")).expect("skills dir");
        std::fs::write(dir.join("skills").join("demo").join("SKILL.md"), "# demo")
            .expect("manifest");
        std::fs::create_dir_all(dir.join("daily")).expect("daily");
        std::fs::write(dir.join("daily").join("2026-11-28.md"), "day").expect("daily md");
        let state = state_with_agent("publisher", Some(&workspace_config(&dir)));

        let (status, body) = publish_expert(
            State(state.clone()),
            Path("publisher".to_string()),
            Json(PublishExpertBody {
                name: "客服专家".to_string(),
                description: Some("  把常见问题处理掉  ".to_string()),
                slug: None,
                welcome_message: Some(json!({ "zh": "你好，我来处理工单", "en": "Hi" })),
                quick_prompts: Some(vec![json!({ "title": "查订单" })]),
            }),
        )
        .await
        .expect("publish");
        assert_eq!(status, StatusCode::CREATED);
        let payload = body.0;
        let expert_id = payload["id"].as_str().expect("id").to_string();
        assert_eq!(payload["name"], "客服专家");
        assert_eq!(payload["description"], "把常见问题处理掉");
        assert_eq!(payload["source_agent_id"], "publisher");
        assert_eq!(payload["skill_count"], 1);
        assert_eq!(payload["created_by"], state.owner.id.to_string());
        // 中文名 slugify 后为空，回落到 "expert"。
        assert_eq!(payload["slug"], "expert");

        let paths: Vec<String> = state
            .db
            .with(|conn| {
                let mut stmt = conn
                    .prepare(
                        "SELECT path FROM control_files
                         WHERE namespace = 'published_expert' AND owner_id = ?1
                         ORDER BY path",
                    )
                    .map_err(db_err)?;
                let rows = stmt
                    .query_map([&expert_id], |row| row.get::<_, String>(0))
                    .map_err(db_err)?
                    .collect::<std::result::Result<Vec<_>, _>>()
                    .map_err(db_err)?;
                Ok(rows)
            })
            .expect("snapshot files");
        assert_eq!(
            paths,
            vec![
                "SOUL.md".to_string(),
                "manifest.json".to_string(),
                "skills/demo/SKILL.md".to_string()
            ]
        );

        let manifest: Value = state
            .db
            .with(|conn| {
                let bytes: Vec<u8> = conn
                    .query_row(
                        "SELECT content FROM control_files
                         WHERE namespace = 'published_expert' AND owner_id = ?1
                           AND path = 'manifest.json'",
                        [&expert_id],
                        |row| row.get(0),
                    )
                    .map_err(db_err)?;
                Ok(bytes)
            })
            .map(|bytes| serde_json::from_slice::<Value>(&bytes).expect("manifest json"))
            .expect("manifest");
        assert_eq!(manifest["label"]["zh"], "客服专家");
        assert_eq!(manifest["description"]["zh"], "把常见问题处理掉");
        assert_eq!(manifest["welcome_message"]["zh"], "你好，我来处理工单");
        assert_eq!(manifest["welcome_message"]["en"], "Hi");
        assert_eq!(manifest["prompt_files"], json!(["SOUL.md"]));
        assert_eq!(manifest["quick_prompts"], json!([{ "title": "查订单" }]));

        let (slug, source) = query_one(
            &state,
            "SELECT slug, source_agent_id FROM published_experts WHERE published_expert_id = ?1",
            &[&expert_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        );
        assert_eq!(slug, "expert");
        assert_eq!(source, "publisher");
        let linked = state
            .db
            .with(|conn| hc_db::agents::get(conn, "publisher"))
            .expect("agent")
            .expect("row")
            .published_expert_id;
        assert_eq!(linked.as_deref(), Some(expert_id.as_str()));

        // 同一专家只能发布一次。
        let err = publish_expert(
            State(state.clone()),
            Path("publisher".to_string()),
            Json(PublishExpertBody {
                name: "客服专家".to_string(),
                description: None,
                slug: None,
                welcome_message: None,
                quick_prompts: None,
            }),
        )
        .await
        .expect_err("already published");
        assert_eq!(err.code, "PUBLISHED_EXPERT_ALREADY_EXISTS");
        assert_eq!(err.status, StatusCode::CONFLICT);

        // 显式 slug 撞车 → 409；同一工作区换个 agent 再发一次可拿到 -2 后缀。
        let config = workspace_config(&dir);
        let owner_id = state.owner.id;
        state
            .db
            .with(|conn| {
                hc_db::agents::create(
                    conn,
                    &NewAgent {
                        agent_id: "publisher2",
                        user_id: Some(owner_id),
                        name: "写面测试二",
                        config_json: Some(&config),
                        ..NewAgent::default()
                    },
                )
            })
            .expect("second agent");
        let err = publish_expert(
            State(state.clone()),
            Path("publisher2".to_string()),
            Json(PublishExpertBody {
                name: "客服专家".to_string(),
                description: None,
                slug: Some("expert".to_string()),
                welcome_message: None,
                quick_prompts: None,
            }),
        )
        .await
        .expect_err("slug taken");
        assert_eq!(err.code, "PUBLISHED_EXPERT_SLUG_TAKEN");
        let (_, derived) = publish_expert(
            State(state.clone()),
            Path("publisher2".to_string()),
            Json(PublishExpertBody {
                name: "客服专家".to_string(),
                description: None,
                slug: None,
                welcome_message: None,
                quick_prompts: None,
            }),
        )
        .await
        .expect("derived slug");
        assert_eq!(derived.0["slug"], "expert-2");

        // 名字为空 / 工作区不存在。
        let err = publish_expert(
            State(state.clone()),
            Path("publisher2".to_string()),
            Json(PublishExpertBody {
                name: "   ".to_string(),
                description: None,
                slug: None,
                welcome_message: None,
                quick_prompts: None,
            }),
        )
        .await
        .expect_err("empty name");
        assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);

        let bare = state_with_agent("bare", None);
        let err = publish_expert(
            State(bare),
            Path("bare".to_string()),
            Json(PublishExpertBody {
                name: "无工作区".to_string(),
                description: None,
                slug: None,
                welcome_message: None,
                quick_prompts: None,
            }),
        )
        .await
        .expect_err("missing workspace");
        assert_eq!(err.code, "NOT_FOUND");

        let err = publish_expert(
            State(state),
            Path("missing".to_string()),
            Json(PublishExpertBody {
                name: "x".to_string(),
                description: None,
                slug: None,
                welcome_message: None,
                quick_prompts: None,
            }),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn package_skills_copy_into_the_workspace() {
        let dir = temp_workspace("copy");
        let state = state_with_agent("copier", Some(&workspace_config(&dir)));
        let package_id = format!("pkg-copy-{}", std::process::id());
        insert_package(&state, &package_id);
        let source = package_skills_dir(&state, &package_id).join("demo");
        std::fs::create_dir_all(&source).expect("package skill dir");
        std::fs::write(source.join("SKILL.md"), "# demo").expect("SKILL.md");
        std::fs::write(source.join("extra.md"), "extra").expect("extra.md");

        let out = copy_package_skills(
            State(state.clone()),
            Path(("copier".to_string(), package_id.clone())),
            Json(CopyPackageSkillsBody {
                skill_slugs: vec!["demo".to_string(), "demo".to_string()],
                overwrite: false,
            }),
        )
        .await
        .expect("copy")
        .0;
        assert_eq!(out["copied"], json!(["demo"]));
        let target = dir.join("skills").join("demo");
        assert_eq!(
            std::fs::read_to_string(target.join("SKILL.md")).expect("read"),
            "# demo"
        );
        assert_eq!(
            std::fs::read_to_string(target.join("extra.md")).expect("read"),
            "extra"
        );

        // 已存在且未要求覆盖 → 409（Python 的 SKILL_ALREADY_EXISTS）。
        let err = copy_package_skills(
            State(state.clone()),
            Path(("copier".to_string(), package_id.clone())),
            Json(CopyPackageSkillsBody {
                skill_slugs: vec!["demo".to_string()],
                overwrite: false,
            }),
        )
        .await
        .expect_err("conflict");
        assert_eq!(err.code, "SKILL_ALREADY_EXISTS");
        assert_eq!(err.status, StatusCode::CONFLICT);

        // 覆盖成功。
        std::fs::write(source.join("SKILL.md"), "# demo v2").expect("rewrite");
        let overwritten = copy_package_skills(
            State(state.clone()),
            Path(("copier".to_string(), package_id.clone())),
            Json(CopyPackageSkillsBody {
                skill_slugs: vec!["demo".to_string()],
                overwrite: true,
            }),
        )
        .await
        .expect("overwrite")
        .0;
        assert_eq!(overwritten["copied"], json!(["demo"]));
        assert_eq!(
            std::fs::read_to_string(target.join("SKILL.md")).expect("read"),
            "# demo v2"
        );

        // 包里没有这个技能。
        let err = copy_package_skills(
            State(state.clone()),
            Path(("copier".to_string(), package_id)),
            Json(CopyPackageSkillsBody {
                skill_slugs: vec!["ghost".to_string()],
                overwrite: true,
            }),
        )
        .await
        .expect_err("missing skill");
        assert_eq!(err.code, "NOT_FOUND");

        // 未知技能包 / 非法 slug / 未知 agent。
        let err = copy_package_skills(
            State(state.clone()),
            Path(("copier".to_string(), "pkg-ghost".to_string())),
            Json(CopyPackageSkillsBody {
                skill_slugs: vec!["demo".to_string()],
                overwrite: true,
            }),
        )
        .await
        .expect_err("unknown package");
        assert_eq!(err.code, "SKILL_PACKAGE_NOT_FOUND");

        let err = copy_package_skills(
            State(state.clone()),
            Path((
                "copier".to_string(),
                format!("pkg-copy-{}", std::process::id()),
            )),
            Json(CopyPackageSkillsBody {
                skill_slugs: vec!["../escape".to_string()],
                overwrite: true,
            }),
        )
        .await
        .expect_err("bad slug");
        assert_eq!(err.code, "SLASH_BAD_ARGS");

        let err = copy_package_skills(
            State(state),
            Path(("missing".to_string(), "pkg-ghost".to_string())),
            Json(CopyPackageSkillsBody {
                skill_slugs: Vec::new(),
                overwrite: true,
            }),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn workspace_skill_pushes_into_a_package() {
        let dir = temp_workspace("push");
        let state = state_with_agent("pusher", Some(&workspace_config(&dir)));
        let package_id = format!("pkg-push-{}", std::process::id());
        insert_package(&state, &package_id);
        let skill = dir.join("skills").join("writer");
        std::fs::create_dir_all(&skill).expect("workspace skill");
        std::fs::write(skill.join("SKILL.md"), "# writer").expect("SKILL.md");

        let out = push_skill_to_package(
            State(state.clone()),
            Path(("pusher".to_string(), "writer".to_string())),
            Json(PushSkillBody {
                package_id: package_id.clone(),
                overwrite: false,
            }),
        )
        .await
        .expect("push")
        .0;
        assert_eq!(out["package_id"], package_id);
        assert_eq!(out["slug"], "writer");
        assert_eq!(
            std::fs::read_to_string(
                package_skills_dir(&state, &package_id)
                    .join("writer")
                    .join("SKILL.md")
            )
            .expect("read"),
            "# writer"
        );

        // 包里已有同名技能 → 409，要求覆盖后成功。
        let err = push_skill_to_package(
            State(state.clone()),
            Path(("pusher".to_string(), "writer".to_string())),
            Json(PushSkillBody {
                package_id: package_id.clone(),
                overwrite: false,
            }),
        )
        .await
        .expect_err("conflict");
        assert_eq!(err.code, "SKILL_ALREADY_EXISTS");
        std::fs::write(skill.join("SKILL.md"), "# writer v2").expect("rewrite");
        let pushed = push_skill_to_package(
            State(state.clone()),
            Path(("pusher".to_string(), "writer".to_string())),
            Json(PushSkillBody {
                package_id: package_id.clone(),
                overwrite: true,
            }),
        )
        .await
        .expect("overwrite")
        .0;
        assert_eq!(pushed["slug"], "writer");
        assert_eq!(
            std::fs::read_to_string(
                package_skills_dir(&state, &package_id)
                    .join("writer")
                    .join("SKILL.md")
            )
            .expect("read"),
            "# writer v2"
        );

        // 工作区没有该技能 → 404。
        let err = push_skill_to_package(
            State(state.clone()),
            Path(("pusher".to_string(), "ghost".to_string())),
            Json(PushSkillBody {
                package_id: package_id.clone(),
                overwrite: true,
            }),
        )
        .await
        .expect_err("missing skill");
        assert_eq!(err.code, "NOT_FOUND");

        // 未知技能包 → 404 SKILL_PACKAGE_NOT_FOUND。
        let err = push_skill_to_package(
            State(state.clone()),
            Path(("pusher".to_string(), "writer".to_string())),
            Json(PushSkillBody {
                package_id: "pkg-ghost".to_string(),
                overwrite: true,
            }),
        )
        .await
        .expect_err("unknown package");
        assert_eq!(err.code, "SKILL_PACKAGE_NOT_FOUND");

        let err = push_skill_to_package(
            State(state),
            Path(("missing".to_string(), "writer".to_string())),
            Json(PushSkillBody {
                package_id,
                overwrite: true,
            }),
        )
        .await
        .expect_err("unknown agent");
        assert_eq!(err.code, "AGENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn runtime_bound_writes_report_host_not_implemented() {
        let state = state_with_agent("gap", None);
        let agent = || Path("gap".to_string());
        let errors = vec![
            delete_storage_backup(State(state.clone()), agent())
                .await
                .expect_err("backup delete"),
            start_storage_maintenance(State(state.clone()), agent())
                .await
                .expect_err("maintenance"),
            restore_storage(State(state.clone()), agent())
                .await
                .expect_err("restore"),
            install_subagent(State(state.clone()), agent())
                .await
                .expect_err("subagent install"),
            dingtalk_qrcode(State(state.clone()), agent())
                .await
                .expect_err("dingtalk"),
            qq_qrcode(State(state.clone()), agent())
                .await
                .expect_err("qq"),
            wecom_qrcode(State(state.clone()), agent())
                .await
                .expect_err("wecom"),
            weixin_qrcode(State(state.clone()), agent())
                .await
                .expect_err("weixin"),
            feishu_bot_creator(State(state.clone()), agent())
                .await
                .expect_err("feishu"),
            yuanbao_bot_creator(State(state.clone()), agent())
                .await
                .expect_err("yuanbao"),
            create_from_expert(Path("general-assistant".to_string()))
                .await
                .expect_err("from-expert"),
        ];
        for err in errors {
            assert_eq!(err.code, "HOST_NOT_IMPLEMENTED", "{}", err.message);
            assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
            assert!(!err.message.is_empty());
        }

        // 未知 agent 仍然先报 404，而不是把「专家不存在」伪装成未实现。
        for err in [
            delete_storage_backup(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("backup delete"),
            start_storage_maintenance(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("maintenance"),
            restore_storage(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("restore"),
            install_subagent(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("subagent"),
            dingtalk_qrcode(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("dingtalk"),
            qq_qrcode(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("qq"),
            wecom_qrcode(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("wecom"),
            weixin_qrcode(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("weixin"),
            feishu_bot_creator(State(state.clone()), Path("missing".to_string()))
                .await
                .expect_err("feishu"),
            yuanbao_bot_creator(State(state), Path("missing".to_string()))
                .await
                .expect_err("yuanbao"),
        ] {
            assert_eq!(err.code, "AGENT_NOT_FOUND");
            assert_eq!(err.status, StatusCode::NOT_FOUND);
        }
    }
}
