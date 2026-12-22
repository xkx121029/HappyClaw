//! 插件与连接器：market / DSH / 连接器目录与实例、dsh-compat
//!
//! 本宿主不挂载插件、不配对连接器、也不运行 DSH 运行时代理，所以除静态契约
//! 文档外，所有读取都返回 Python 宿主在"空态"下的字段集合：既不伪造插件行，
//! 也不声称拥有不存在的运行时。字段名与顺序取自 Python 宿主同一路径的响应
//! （`api/routers/plugins.py`、`api/routers/connectors/*`、`api/routers/dsh_compat.py`）。

use std::collections::HashMap;
use std::path::PathBuf;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/plugins/market", get(plugin_market))
        .route("/api/plugins/market/dsh", get(dsh_market))
        .route("/api/plugins/dsh/status", get(dsh_status))
        .route("/api/plugins/dsh/progress", get(dsh_progress))
        .route("/api/plugins/dsh-installed", get(dsh_installed))
        .route("/api/plugins/ui/capabilities", get(ui_capabilities))
        .route("/api/connectors/catalog", get(connector_catalog))
        .route("/api/connectors/custom-mcp", get(custom_mcp_servers))
        .route("/api/connectors/{connector_id}", get(connector_detail))
        .route("/api/connector/messages", get(connector_messages))
        .route("/api/connector/pair/{request_id}", get(pair_request))
        .route(
            "/api/connector-instances/{instance_id}",
            get(connector_instance),
        )
        .route("/api/dsh-compat/inventory", get(dsh_compat_inventory))
        .route("/api/dsh-compat/refresh", post(dsh_compat_refresh))
        .route("/api/dsh-compat/report", post(dsh_compat_report))
}

/// `PLUGIN_UI_SLOTS` / `HOST_SLOTS`:两处共用同一份槽位表。
const UI_SLOTS: [&str; 10] = [
    "home.sidebar",
    "chat.messages.top",
    "conversation.view",
    "conversation.input.left",
    "conversation.input.overlay",
    "settings.section",
    "settings.plugins.tab",
    "plugins.detail.section",
    "main",
    "main.conversation",
];

/// `plugins.py::_PLUGIN_UI_SLOT_TITLES`;未列出的槽位标题就是槽位 id。
fn slot_title(slot: &'static str) -> &'static str {
    match slot {
        "home.sidebar" => "首页右侧栏",
        "chat.messages.top" => "聊天页消息列表上方",
        "conversation.view" => "逐条消息下方",
        "conversation.input.left" => "输入框左侧",
        "conversation.input.overlay" => "输入区浮层",
        "settings.section" => "设置页区块",
        other => other,
    }
}

/// `market.default_market_root()`:`HAPPYCLAW_DSH_MARKET_ROOT`,否则 `$HOME/market`。
fn market_root(state: &AppState) -> PathBuf {
    match std::env::var("HAPPYCLAW_DSH_MARKET_ROOT") {
        Ok(raw) if !raw.trim().is_empty() => PathBuf::from(raw.trim()),
        _ => state.config.layout.root().join("market"),
    }
}

fn param_usize(params: &HashMap<String, String>, key: &str) -> Option<usize> {
    params
        .get(key)
        .and_then(|raw| raw.trim().parse::<usize>().ok())
}

// ── 插件市场(空:本宿主不挂载任何插件) ───────────────────────────────────────

/// `GET /api/plugins/market` (`plugins.py::list_market_plugins`)。目录里的每一行
/// 都要求插件真的存在或可下载,所以空宿主只能是空数组。
pub async fn plugin_market() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/plugins/market/dsh` (`plugins.py::list_dsh_market_plugins`)。
///
/// 分页参数照 Python 的边界回显(`page>=1`、`page_size` 1..=200,默认 50),但本
/// 宿主不抓取任何 DSH 索引,所以没有源、没有条目,`fetched_at` 为 null。
pub async fn dsh_market(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let page = param_usize(&params, "page").unwrap_or(1).max(1);
    let page_size = param_usize(&params, "page_size")
        .unwrap_or(50)
        .clamp(1, 200);
    let query = params
        .get("q")
        .map(|raw| raw.trim().to_string())
        .unwrap_or_default();
    Json(json!({
        "market_root": market_root(&state).to_string_lossy(),
        "sources": [],
        "entries": [],
        "total": 0,
        "page": page,
        "page_size": page_size,
        "total_pages": 0,
        "query": query,
        "fetched_at": Value::Null,
        "cached": true,
    }))
}

/// `GET /api/plugins/dsh/status` (`plugins.py::dsh_status`,schema_version 1)。
///
/// 六个阶段开关在本宿主里没有实现,因此全部 `configured=false` 且不生效;总开关
/// 关闭的原因码沿用 Python 的 `DSH_RUNTIME_DISABLED`。
pub async fn dsh_status() -> Json<Value> {
    let stages: Vec<Value> = [
        ("tools", "HAPPYCLAW_DSH_TOOLS", true),
        ("hitl", "HAPPYCLAW_DSH_HITL", true),
        ("exec", "HAPPYCLAW_DSH_EXEC", true),
        ("shadow", "HAPPYCLAW_DSH_SHADOW", true),
        ("llm", "HAPPYCLAW_DSH_LLM", true),
        ("skills_prompts", "HAPPYCLAW_DSH_SKILLS_PROMPTS", false),
    ]
    .into_iter()
    .map(|(name, env, gated_by_master)| {
        json!({
            "name": name,
            "env": env,
            "configured": false,
            "effective": false,
            "gated_by_master": gated_by_master,
        })
    })
    .collect();
    Json(json!({
        "schema_version": 1,
        "generated_at": hc_core::time::format_utc(hc_core::now_secs()),
        "runtime": {
            "enabled": false,
            "ready": false,
            "reason_code": "DSH_RUNTIME_DISABLED",
            "reason": "未开启 HAPPYCLAW_DSH_RUNTIME，DSH 运行时整体关闭",
            "node": { "required": false, "available": null, "version": null },
        },
        "stages": stages,
        "sources": { "checked_at": null, "probed": false, "items": [] },
        "installed": [],
        "installed_error": null,
        "tools": { "stage_enabled": false, "report": null, "error": null },
        "llm": { "stage_enabled": false, "installation": null, "error": null },
        "last_failure": null,
        "recent_failures": [],
    }))
}

/// `GET /api/plugins/dsh/progress?plugin_id=` (`plugins.py::dsh_install_progress`)。
///
/// 装载进度是本进程内的记录；本宿主不做 DSH 装载，所以任何 id 都没有进度——
/// Python 对未知 id 同样回 200 + `progress: null`，这里保持一致而不是 404。
pub async fn dsh_progress(Query(params): Query<HashMap<String, String>>) -> Json<Value> {
    let plugin_id = params
        .get("plugin_id")
        .map(|raw| raw.trim().to_string())
        .unwrap_or_default();
    Json(json!({ "plugin_id": plugin_id, "progress": null }))
}

/// `GET /api/plugins/dsh-installed` (`plugins.py::list_dsh_installed`)。
pub async fn dsh_installed(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "market_root": market_root(&state).to_string_lossy(),
        "plugins": [],
    }))
}

/// `GET /api/plugins/ui/capabilities` (`plugins.py::plugin_ui_capabilities`)。
///
/// 这是插件与宿主之间的契约文档,与是否装有插件无关,所以照 Python 原样返回。
pub async fn ui_capabilities() -> Json<Value> {
    let slots: Vec<Value> = UI_SLOTS
        .iter()
        .map(|slot| json!({ "id": slot, "title": slot_title(*slot) }))
        .collect();
    Json(json!({
        "api_version": 1,
        "trust": {
            "model": "same-origin-esm",
            "sandboxed": false,
            "warning": "插件界面与 Dashboard 同源执行，拥有页面权限，不是沙箱；只安装可信来源。",
        },
        "slots": slots,
        "data": [
            { "domain": "runtime.activity", "description": "运行中的 Agent/工具计数", "refresh_seconds": 3 },
            { "domain": "sessions.running", "description": "运行中或等待用户的会话列表", "refresh_seconds": 3 },
            { "domain": "plugins.installed", "description": "已安装插件摘要", "refresh_seconds": 10 },
            { "domain": "host.context", "description": "语言、主题与当前时间", "refresh_seconds": null },
        ],
        "events": [
            { "name": "session.started", "description": "会话进入运行集合" },
            { "name": "session.updated", "description": "运行中会话字段变化" },
            { "name": "session.ended", "description": "会话离开运行集合" },
        ],
        "data_domains": ["runtime.activity", "sessions.running", "plugins.installed", "host.context"],
        "event_names": ["session.started", "session.updated", "session.ended"],
        "host_services": [
            {
                "id": "jobs",
                "supported": true,
                "reason_code": "HOST_JOBS_CRON_UNSUPPORTED",
                "reason": "宿主侧常驻调度器：支持 everyMs 与 */N 分钟 cron，其他表达式返回原因码",
            },
            {
                "id": "agentDefaultModel",
                "supported": true,
                "reason_code": "HOST_AGENT_DEFAULT_MODEL_READONLY",
                "reason": "只读：默认模型由宿主设置页管理",
            },
            {
                "id": "attachments",
                "supported": true,
                "reason_code": "HOST_ATTACHMENT_NOT_FOUND",
                "reason": "写入插件数据目录（~/.happyclaw/plugin-data），经 /api/dsh-compat/plugin-data 只读回读",
            },
            {
                "id": "webServer.tapIndex",
                "supported": false,
                "reason_code": "HOST_SERVER_HOOK_UNSUPPORTED",
                "reason": "服务端 index.html 为预构建 SPA；DSH 浏览器半边以客户端等价注入覆盖可见效果",
            },
        ],
        "pages": {
            "api_version": 1,
            "max_pages": 12,
            "route": "/plugins/{plugin_id}/{page_id}",
            "description": "插件可在 ui.pages 声明整页，并在 ui.nav 声明侧栏分区；页面只能调用 ui.invoke.tools 白名单内的工具。",
        },
        "invoke": {
            "endpoint": "/api/plugins/{plugin_id}/tools/{tool_name}",
            "content_types": ["application/json", "multipart/form-data"],
            "max_timeout_seconds": 900.0,
            "file_fields": "multipart 文件字段以 <field>_path 传给工具（宿主持有临时文件）",
            "data_endpoint": "/api/plugins/{plugin_id}/data/{path}",
        },
    }))
}

// ── 连接器目录与实例(空:本宿主不存连接器、不配对手机) ─────────────────────

/// `GET /api/connectors/catalog` (`connectors/catalog.py::get_catalog`)。
///
/// 目录项描述的是可安装的连接器种类;本宿主不提供任何连接器实现,因此为空。
pub async fn connector_catalog() -> Json<Value> {
    Json(json!([]))
}

/// `GET /api/connectors/custom-mcp` (`connectors/custom_mcp.py::get_custom_mcp`)。
pub async fn custom_mcp_servers() -> Json<Value> {
    Json(json!({ "servers": {} }))
}

/// `GET /api/connectors/{connector_id}`。Python 只在 `/connectors/{kind}/cli-status`
/// 这类两段路径上使用 kind,单段的连接器 id 在此宿主里没有对应记录。
pub async fn connector_detail(Path(connector_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "NOT_FOUND",
        format!("connector {connector_id:?} not found"),
    ))
}

/// `GET /api/connector/messages`。同一路径的 `POST` 负责向已配对手机推送,
/// 返回 `{ok, delivered, online}`;没有配对设备时投递数与在线数都是 0。
pub async fn connector_messages() -> Json<Value> {
    Json(json!({ "ok": true, "delivered": 0, "online": 0 }))
}

/// `GET /api/connector/pair/{request_id}`:配对请求由 Python 侧的 connector store
/// 持有,本宿主不创建任何请求,所以每个 id 都是未知 id。
pub async fn pair_request(Path(request_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "NOT_FOUND",
        format!("配对请求 {request_id:?} 不存在或已清理，请重新发起"),
    ))
}

/// `GET /api/connector-instances/{instance_id}` (`connectors/instances.py::get_instance`)。
pub async fn connector_instance(Path(instance_id): Path<String>) -> Result<Json<Value>, ApiError> {
    Err(ApiError::code_zh(
        "NOT_FOUND",
        format!("instance {instance_id:?} not found"),
    ))
}

// ── dsh-compat ──────────────────────────────────────────────────────────────

/// `GET /api/dsh-compat/inventory` (`dsh_compat.py::inventory` →
/// `compat/probe.py::run_inventory`)。扫描的目录里没有包,所以各项计数为 0。
pub async fn dsh_compat_inventory(State(_state): State<AppState>) -> Json<Value> {
    Json(json!({
        "generated_at": hc_core::time::format_utc(hc_core::now_secs()),
        "node": Value::Null,
        "host_slots": UI_SLOTS,
        "summary": {
            "total": 0,
            "by_host_class": {},
            "by_category": {},
            "runnable": 0,
            "with_client": 0,
            "slot_unsupported": 0,
        },
        "plugins": [],
    }))
}

/// `POST /api/dsh-compat/refresh`。Python 在适配器关闭时返回 503;本宿主的
/// `/status` 本身就是关闭态,刷新后状态不变,所以直接回同一个 payload。
pub async fn dsh_compat_refresh() -> Result<Json<Value>, ApiError> {
    Ok(crate::routes::compat::dsh_compat_status().await)
}

/// `POST /api/dsh-compat/report` (`dsh_compat.py::report`)。插件界面回报自身
/// 状态;没有插件在跑,登记是空操作,回执仍然是 `{ok: true}`。
pub async fn dsh_compat_report() -> Result<Json<Value>, ApiError> {
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    fn query(pairs: &[(&str, &str)]) -> Query<HashMap<String, String>> {
        Query(
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
        )
    }

    #[tokio::test]
    async fn market_lists_are_empty_because_no_plugin_is_mounted() {
        assert_eq!(plugin_market().await.0, json!([]));
        assert_eq!(connector_catalog().await.0, json!([]));
        assert_eq!(custom_mcp_servers().await.0, json!({ "servers": {} }));
    }

    #[tokio::test]
    async fn dsh_market_echoes_paging_and_reports_no_entries() {
        let state = AppState::for_tests();
        let page = dsh_market(State(state.clone()), query(&[])).await.0;
        assert_eq!(page["entries"], json!([]));
        assert_eq!(page["sources"], json!([]));
        assert_eq!(page["total"], 0);
        assert_eq!(page["page"], 1);
        assert_eq!(page["page_size"], 50);
        assert_eq!(page["total_pages"], 0);
        assert_eq!(page["query"], "");
        assert_eq!(page["cached"], true);
        assert_eq!(page["fetched_at"], Value::Null);
        assert!(page["market_root"].as_str().unwrap().ends_with("market"));

        let filtered = dsh_market(
            State(state),
            query(&[("q", "  reader "), ("page", "3"), ("page_size", "500")]),
        )
        .await
        .0;
        assert_eq!(filtered["query"], "reader");
        assert_eq!(filtered["page"], 3);
        // Python 的上界是 200,超出即被夹住。
        assert_eq!(filtered["page_size"], 200);
    }

    #[tokio::test]
    async fn dsh_status_reports_the_runtime_as_disabled() {
        let status = dsh_status().await.0;
        assert_eq!(status["schema_version"], 1);
        assert_eq!(status["runtime"]["enabled"], false);
        assert_eq!(status["runtime"]["ready"], false);
        assert_eq!(status["runtime"]["reason_code"], "DSH_RUNTIME_DISABLED");
        assert_eq!(status["runtime"]["node"]["available"], Value::Null);
        assert_eq!(status["stages"].as_array().unwrap().len(), 6);
        assert_eq!(status["stages"][0]["name"], "tools");
        assert_eq!(status["stages"][5]["gated_by_master"], false);
        assert_eq!(status["sources"]["probed"], false);
        assert_eq!(status["sources"]["items"], json!([]));
        assert_eq!(status["installed"], json!([]));
        assert_eq!(status["tools"]["stage_enabled"], false);
        assert_eq!(status["llm"]["installation"], Value::Null);
        assert_eq!(status["last_failure"], Value::Null);
        assert_eq!(status["recent_failures"], json!([]));
        assert!(status["generated_at"].as_str().unwrap().ends_with('Z'));
    }

    #[tokio::test]
    async fn dsh_install_state_is_empty_and_unknown_ids_are_404() {
        let state = AppState::for_tests();
        let installed = dsh_installed(State(state)).await.0;
        assert_eq!(installed["plugins"], json!([]));
        assert!(installed["market_root"]
            .as_str()
            .unwrap()
            .ends_with("market"));

        // 与 Python 一致：未知 id 仍是 200 + `progress: null`，不是 404。
        let progress = dsh_progress(query(&[("plugin_id", "dsh:demo")])).await.0;
        assert_eq!(progress["plugin_id"], "dsh:demo");
        assert_eq!(progress["progress"], Value::Null);
    }

    #[tokio::test]
    async fn ui_capabilities_is_the_static_contract_document() {
        let caps = ui_capabilities().await.0;
        assert_eq!(caps["api_version"], 1);
        assert_eq!(caps["trust"]["model"], "same-origin-esm");
        assert_eq!(caps["trust"]["sandboxed"], false);
        assert_eq!(caps["slots"].as_array().unwrap().len(), 10);
        assert_eq!(caps["slots"][0]["id"], "home.sidebar");
        assert_eq!(caps["slots"][0]["title"], "首页右侧栏");
        // 没有专门标题的槽位,标题就是槽位 id。
        assert_eq!(caps["slots"][6]["title"], "settings.plugins.tab");
        assert_eq!(caps["data"].as_array().unwrap().len(), 4);
        assert_eq!(caps["data"][3]["refresh_seconds"], Value::Null);
        assert_eq!(caps["events"].as_array().unwrap().len(), 3);
        assert_eq!(caps["data_domains"].as_array().unwrap().len(), 4);
        assert_eq!(caps["event_names"].as_array().unwrap().len(), 3);
        assert_eq!(caps["host_services"].as_array().unwrap().len(), 4);
        assert_eq!(caps["host_services"][3]["supported"], false);
        assert_eq!(caps["pages"]["max_pages"], 12);
        assert_eq!(caps["invoke"]["max_timeout_seconds"], 900.0);
    }

    #[tokio::test]
    async fn connector_surfaces_are_empty_and_unknown_ids_are_404() {
        let messages = connector_messages().await.0;
        assert_eq!(messages["ok"], true);
        assert_eq!(messages["delivered"], 0);
        assert_eq!(messages["online"], 0);

        let err = connector_detail(Path("feishu-cli".to_string()))
            .await
            .expect_err("no connector");
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        let err = connector_instance(Path("01J0".to_string()))
            .await
            .expect_err("no instance");
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.status, StatusCode::NOT_FOUND);

        let err = pair_request(Path("pair-1".to_string()))
            .await
            .expect_err("no pairing request");
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn dsh_compat_refresh_matches_the_status_payload() {
        let state = AppState::for_tests();
        let inventory = dsh_compat_inventory(State(state)).await.0;
        assert_eq!(inventory["plugins"], json!([]));
        assert_eq!(inventory["node"], Value::Null);
        assert_eq!(inventory["host_slots"].as_array().unwrap().len(), 10);
        assert_eq!(inventory["summary"]["total"], 0);
        assert_eq!(inventory["summary"]["by_host_class"], json!({}));
        assert_eq!(inventory["summary"]["slot_unsupported"], 0);
        assert!(inventory["generated_at"].as_str().unwrap().ends_with('Z'));

        let refreshed = dsh_compat_refresh().await.expect("refresh").0;
        let status = crate::routes::compat::dsh_compat_status().await.0;
        assert_eq!(refreshed, status);
        assert_eq!(refreshed["enabled"], false);

        assert_eq!(
            dsh_compat_report().await.expect("report").0,
            json!({ "ok": true })
        );
    }
}
