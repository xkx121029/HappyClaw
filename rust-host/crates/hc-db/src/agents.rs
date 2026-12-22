//! `agents` repository and the dashboard JSON projection.
//!
//! The JSON keys are copied from `api/routers/agents.py::_row_dict` so the
//! existing React dashboard renders a Rust-hosted agent list unchanged. Fields
//! that require the Python runtime (live MCP presence, team membership) are
//! reported as empty rather than invented.

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::map_db_err;

/// Runtime config keys promoted to first-class fields
/// (`infra/agents/settings/runtime_limits.py::AGENT_RUNTIME_CONFIG_KEYS`).
pub const RUNTIME_CONFIG_KEYS: &[&str] = &[
    "max_iters",
    "max_input_length",
    "temperature",
    "top_p",
    "max_tokens",
];

/// Profile keys removed from the public `config` object before it is serialized.
const PROFILE_CONFIG_KEYS: &[&str] = &[
    "color",
    "icon",
    "icon_name",
    "icon_url",
    "welcome_message",
    "skill_package_ids",
    "knowledge_base_ids",
    "mcp_servers",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRow {
    pub id: i64,
    pub agent_id: String,
    pub user_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub persona_mbti: Option<String>,
    pub default_model: Option<String>,
    pub system_prompt: Option<String>,
    pub enabled: bool,
    pub config_json: Option<String>,
    pub last_state: Option<String>,
    pub last_error: Option<String>,
    pub icon: Option<String>,
    pub template_name: Option<String>,
    pub icon_name: Option<String>,
    pub icon_url: Option<String>,
    pub color: Option<String>,
    pub skill_package_ids: Option<String>,
    pub knowledge_base_ids: Option<String>,
    pub mcp_servers: Option<String>,
    pub published_expert_id: Option<String>,
    pub welcome_message: Option<String>,
    pub is_shared: bool,
    pub kind: String,
    pub capabilities_json: Option<String>,
    pub visibility: Option<String>,
    pub origin: Option<String>,
    pub bao_scope: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLUMNS: &str = "id, agent_id, user_id, name, description, persona_mbti, default_model, \
                       system_prompt, enabled, config_json, last_state, last_error, icon, \
                       template_name, icon_name, icon_url, color, skill_package_ids, \
                       knowledge_base_ids, mcp_servers, published_expert_id, welcome_message, \
                       is_shared, kind, created_at, updated_at, capabilities_json, visibility, \
                       origin, bao_scope";

fn row_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentRow> {
    Ok(AgentRow {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        user_id: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        persona_mbti: row.get(5)?,
        default_model: row.get(6)?,
        system_prompt: row.get(7)?,
        enabled: row.get::<_, Option<i64>>(8)?.unwrap_or(1) != 0,
        config_json: row.get(9)?,
        last_state: row.get(10)?,
        last_error: row.get(11)?,
        icon: row.get(12)?,
        template_name: row.get(13)?,
        icon_name: row.get(14)?,
        icon_url: row.get(15)?,
        color: row.get(16)?,
        skill_package_ids: row.get(17)?,
        knowledge_base_ids: row.get(18)?,
        mcp_servers: row.get(19)?,
        published_expert_id: row.get(20)?,
        welcome_message: row.get(21)?,
        is_shared: row.get::<_, Option<i64>>(22)?.unwrap_or(0) != 0,
        kind: row
            .get::<_, Option<String>>(23)?
            .unwrap_or_else(|| "expert".to_string()),
        created_at: row.get(24)?,
        updated_at: row.get(25)?,
        capabilities_json: row.get(26)?,
        visibility: row.get(27)?,
        origin: row.get(28)?,
        bao_scope: row.get(29)?,
    })
}

pub fn count(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM agents", [], |row| row.get(0))
        .map_err(map_db_err)
}

pub fn list(conn: &Connection) -> Result<Vec<AgentRow>> {
    list_owned(conn, None)
}

/// Agents owned by `user_id` (all agents when `None`), oldest first.
pub fn list_owned(conn: &Connection, user_id: Option<i64>) -> Result<Vec<AgentRow>> {
    let sql = match user_id {
        Some(_) => format!(
            "SELECT {COLUMNS} FROM agents WHERE user_id = ?1 \
             ORDER BY created_at ASC, agent_id ASC"
        ),
        None => format!("SELECT {COLUMNS} FROM agents ORDER BY created_at ASC, agent_id ASC"),
    };
    let mut stmt = conn.prepare(&sql).map_err(map_db_err)?;
    let rows = match user_id {
        Some(id) => stmt
            .query_map([id], |row| row_from(row))
            .map_err(map_db_err)?
            .collect::<std::result::Result<Vec<_>, _>>(),
        None => stmt
            .query_map([], |row| row_from(row))
            .map_err(map_db_err)?
            .collect::<std::result::Result<Vec<_>, _>>(),
    }
    .map_err(map_db_err)?;
    Ok(rows)
}

pub fn get(conn: &Connection, agent_id: &str) -> Result<Option<AgentRow>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM agents WHERE agent_id = ?1"),
        [agent_id],
        |row| row_from(row),
    )
    .optional()
    .map_err(map_db_err)
}

pub fn name_taken(
    conn: &Connection,
    user_id: Option<i64>,
    name: &str,
    except: Option<&str>,
) -> Result<bool> {
    let existing: Option<String> = match (user_id, except) {
        (Some(uid), Some(agent_id)) => conn
            .query_row(
                "SELECT agent_id FROM agents WHERE user_id = ?1 AND name = ?2 AND agent_id <> ?3",
                rusqlite::params![uid, name, agent_id],
                |row| row.get(0),
            )
            .optional(),
        (Some(uid), None) => conn
            .query_row(
                "SELECT agent_id FROM agents WHERE user_id = ?1 AND name = ?2",
                rusqlite::params![uid, name],
                |row| row.get(0),
            )
            .optional(),
        (None, Some(agent_id)) => conn
            .query_row(
                "SELECT agent_id FROM agents WHERE name = ?1 AND agent_id <> ?2",
                rusqlite::params![name, agent_id],
                |row| row.get(0),
            )
            .optional(),
        (None, None) => conn
            .query_row(
                "SELECT agent_id FROM agents WHERE name = ?1",
                [name],
                |row| row.get(0),
            )
            .optional(),
    }
    .map_err(map_db_err)?;
    Ok(existing.is_some())
}

/// Convenience insert used by tests and `hc doctor` seed paths.
pub fn insert(
    conn: &Connection,
    agent_id: &str,
    name: &str,
    description: Option<&str>,
    default_model: Option<&str>,
) -> Result<()> {
    create(
        conn,
        &NewAgent {
            agent_id,
            user_id: None,
            name,
            description,
            default_model,
            ..NewAgent::default()
        },
    )
}

#[derive(Default)]
pub struct NewAgent<'a> {
    pub agent_id: &'a str,
    pub user_id: Option<i64>,
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub default_model: Option<&'a str>,
    pub system_prompt: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub config_json: Option<&'a str>,
    pub kind: Option<&'a str>,
}

pub fn create(conn: &Connection, new: &NewAgent<'_>) -> Result<()> {
    let now = hc_core::now_secs();
    conn.execute(
        "INSERT INTO agents (agent_id, user_id, name, description, default_model, system_prompt,
                             enabled, config_json, icon, kind, last_state, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, 'created', ?10, ?10)",
        rusqlite::params![
            new.agent_id,
            new.user_id,
            new.name,
            new.description,
            new.default_model,
            new.system_prompt,
            new.config_json.unwrap_or("{}"),
            new.icon,
            new.kind.unwrap_or("expert"),
            now
        ],
    )
    .map_err(map_db_err)?;
    Ok(())
}

/// Partial update. The outer `Option` means "field provided"; the inner one
/// means "value present" — `Some(None)` clears a nullable column.
#[derive(Default)]
pub struct AgentPatch {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub default_model: Option<Option<String>>,
    pub system_prompt: Option<Option<String>>,
    pub icon: Option<Option<String>>,
    pub enabled: Option<bool>,
    pub config_json: Option<String>,
    pub capabilities_json: Option<String>,
    pub visibility: Option<String>,
    pub origin: Option<String>,
}

pub fn update(conn: &Connection, agent_id: &str, patch: &AgentPatch) -> Result<()> {
    let mut sets: Vec<&str> = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    macro_rules! set {
        ($field:expr, $column:literal) => {
            if let Some(value) = &$field {
                sets.push(concat!($column, " = ?"));
                values.push(Box::new(value.clone()));
            }
        };
    }
    if let Some(name) = &patch.name {
        sets.push("name = ?");
        values.push(Box::new(name.clone()));
    }
    set!(patch.description, "description");
    set!(patch.default_model, "default_model");
    set!(patch.system_prompt, "system_prompt");
    set!(patch.icon, "icon");
    if let Some(enabled) = patch.enabled {
        sets.push("enabled = ?");
        values.push(Box::new(i64::from(enabled)));
    }
    if let Some(config) = &patch.config_json {
        sets.push("config_json = ?");
        values.push(Box::new(config.clone()));
    }
    if let Some(caps) = &patch.capabilities_json {
        sets.push("capabilities_json = ?");
        values.push(Box::new(caps.clone()));
    }
    if let Some(visibility) = &patch.visibility {
        sets.push("visibility = ?");
        values.push(Box::new(visibility.clone()));
    }
    if let Some(origin) = &patch.origin {
        sets.push("origin = ?");
        values.push(Box::new(origin.clone()));
    }
    if sets.is_empty() {
        return Ok(());
    }
    sets.push("updated_at = ?");
    values.push(Box::new(hc_core::now_secs()));
    values.push(Box::new(agent_id.to_string()));
    let sql = format!("UPDATE agents SET {} WHERE agent_id = ?", sets.join(", "));
    let params: Vec<&dyn rusqlite::ToSql> = values.iter().map(|value| value.as_ref()).collect();
    conn.execute(&sql, params.as_slice()).map_err(map_db_err)?;
    Ok(())
}

pub fn delete(conn: &Connection, agent_id: &str) -> Result<bool> {
    let removed = conn
        .execute("DELETE FROM agents WHERE agent_id = ?1", [agent_id])
        .map_err(map_db_err)?;
    Ok(removed > 0)
}

pub fn set_state(conn: &Connection, agent_id: &str, state: &str) -> Result<()> {
    conn.execute(
        "UPDATE agents SET last_state = ?1, updated_at = ?2 WHERE agent_id = ?3",
        rusqlite::params![state, hc_core::now_secs(), agent_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

fn parse_json(raw: Option<&str>) -> Map<String, Value> {
    raw.and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn id_list(raw: Option<&str>) -> Vec<Value> {
    parse_id_list(raw).unwrap_or_default()
}

fn parse_id_list(raw: Option<&str>) -> Option<Vec<Value>> {
    let value: Value = serde_json::from_str(raw?).ok()?;
    let array = value.as_array()?;
    Some(
        array
            .iter()
            .map(|item| match item {
                Value::String(text) => Value::String(text.clone()),
                other => other.clone(),
            })
            .collect(),
    )
}

/// `infra/agents/capabilities.py::DOMAIN_KEYWORDS` — domain tags inferred from
/// the profile when an expert has no explicit capability manifest.
const DOMAIN_KEYWORDS: &[(&str, &[&str])] = &[
    (
        "coding",
        &[
            "代码",
            "编程",
            "开发",
            "实现",
            "重构",
            "修复",
            "bug",
            "code",
            "coding",
            "develop",
            "refactor",
            "implement",
            "debug",
        ],
    ),
    (
        "testing",
        &["测试", "用例", "回归", "test", "qa", "regression"],
    ),
    (
        "ops",
        &[
            "运维",
            "部署",
            "服务器",
            "容器",
            "docker",
            "日志",
            "监控",
            "备份",
            "ops",
            "deploy",
            "server",
            "monitor",
            "backup",
        ],
    ),
    (
        "research",
        &[
            "调研", "研究", "检索", "竞品", "论文", "资料", "research", "search", "survey", "paper",
        ],
    ),
    (
        "writing",
        &[
            "写作",
            "写",
            "文案",
            "报告",
            "周报",
            "文档",
            "翻译",
            "润色",
            "write",
            "writing",
            "report",
            "doc",
            "translate",
            "copy",
        ],
    ),
    (
        "data",
        &[
            "数据",
            "表格",
            "sql",
            "统计",
            "分析",
            "可视化",
            "清洗",
            "data",
            "excel",
            "analysis",
            "chart",
        ],
    ),
    (
        "design",
        &[
            "设计",
            "ui",
            "ux",
            "原型",
            "图标",
            "design",
            "prototype",
            "icon",
        ],
    ),
    (
        "docs",
        &["文档", "手册", "说明", "docs", "manual", "readme"],
    ),
    (
        "meeting",
        &["会议", "纪要", "日程", "meeting", "minutes", "calendar"],
    ),
    (
        "security",
        &[
            "安全",
            "审计",
            "漏洞",
            "合规",
            "security",
            "audit",
            "vulnerability",
        ],
    ),
    (
        "product",
        &["产品", "需求", "规划", "product", "roadmap", "requirement"],
    ),
    (
        "finance",
        &["财务", "预算", "invoice", "finance", "budget", "报表"],
    ),
    ("legal", &["法务", "合同", "legal", "contract"]),
    ("browser", &["浏览器", "网页", "browser", "web", "scrape"]),
    ("desktop", &["桌面", "desktop", "remote desktop"]),
    ("mobile", &["手机", "移动端", "mobile", "android", "ios"]),
];

fn string_list(value: Option<&Value>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let items: Vec<&Value> = match value {
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return out;
            }
            return vec![trimmed.to_string()];
        }
        Some(Value::Array(items)) => items.iter().collect(),
        _ => return out,
    };
    for item in items {
        let text = match item {
            Value::String(text) => text.trim().to_string(),
            Value::Null => continue,
            other => other.to_string(),
        };
        if !text.is_empty() && !out.contains(&text) {
            out.push(text);
        }
    }
    out
}

/// `infra/agents/capabilities.py::normalize_capabilities`.
pub fn normalize_capabilities(raw: Option<&str>) -> Value {
    let parsed: Value = raw
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .unwrap_or(Value::Null);
    let data = parsed.as_object();
    let tier = data
        .and_then(|map| map.get("model_tier"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|tier| matches!(*tier, "cheap" | "standard" | "strong"))
        .unwrap_or("standard");
    let io = data
        .and_then(|map| map.get("io"))
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    json!({
        "domains": string_list(data.and_then(|map| map.get("domains"))),
        "tools": string_list(data.and_then(|map| map.get("tools"))),
        "skills": string_list(data.and_then(|map| map.get("skills"))),
        "model_tier": tier,
        "io": io,
    })
}

/// `infra/agents/capabilities.py::infer_domains`.
pub fn infer_domains(text: &str) -> Vec<String> {
    let lowered = text.to_lowercase();
    if lowered.trim().is_empty() {
        return Vec::new();
    }
    DOMAIN_KEYWORDS
        .iter()
        .filter(|(_, keywords)| {
            keywords
                .iter()
                .any(|keyword| lowered.contains(&keyword.to_lowercase()))
        })
        .map(|(domain, _)| (*domain).to_string())
        .collect()
}

/// `infra/agents/capabilities.py::capabilities_for_row`.
pub fn capabilities_for_row(row: &AgentRow) -> Value {
    let mut caps = normalize_capabilities(row.capabilities_json.as_deref());
    let empty = caps
        .get("domains")
        .and_then(Value::as_array)
        .is_none_or(|items| items.is_empty());
    if empty {
        let profile = format!(
            "{} {} {}",
            row.name,
            row.description.as_deref().unwrap_or(""),
            row.template_name.as_deref().unwrap_or("")
        );
        let domains = infer_domains(&profile);
        if let Some(map) = caps.as_object_mut() {
            map.insert("domains".into(), json!(domains));
        }
    }
    caps
}

/// `infra/agents/capabilities.py::capability_summary`.
pub fn capability_summary(caps: &Value) -> String {
    let domains: Vec<String> = caps
        .get("domains")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let joined = if domains.is_empty() {
        "通用".to_string()
    } else {
        domains.join("、")
    };
    let skills = caps
        .get("skills")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    if skills > 0 {
        format!("{joined} · {skills} 项技能")
    } else {
        joined
    }
}

/// `agents.py::_row_dict` projection for one agent.
pub fn to_json(row: &AgentRow, viewer_user_id: Option<i64>, owner_username: Option<&str>) -> Value {
    let cfg = parse_json(row.config_json.as_deref());
    let mut public_cfg = cfg.clone();
    for key in PROFILE_CONFIG_KEYS {
        public_cfg.remove(*key);
    }
    for key in RUNTIME_CONFIG_KEYS {
        public_cfg.remove(*key);
    }

    let packages = parse_id_list(row.skill_package_ids.as_deref()).unwrap_or_else(|| {
        cfg.get("skill_package_ids")
            .and_then(|value| value.as_array())
            .map(|items| items.clone())
            .unwrap_or_default()
    });

    let state = row
        .last_state
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_string());

    let mut payload = Map::new();
    payload.insert("id".into(), json!(row.id));
    payload.insert("agent_id".into(), json!(row.agent_id));
    payload.insert("name".into(), json!(row.name));
    payload.insert("description".into(), json!(row.description));
    payload.insert("persona_mbti".into(), json!(row.persona_mbti));
    payload.insert("default_model".into(), json!(row.default_model));
    payload.insert("system_prompt".into(), json!(row.system_prompt));
    payload.insert("state".into(), json!(state));
    payload.insert("last_error".into(), json!(row.last_error));
    payload.insert("config".into(), Value::Object(public_cfg));
    payload.insert("icon".into(), json!(row.icon));
    payload.insert("template_name".into(), json!(row.template_name));
    payload.insert(
        "icon_name".into(),
        match &row.icon_name {
            Some(value) => json!(value),
            None => json!(cfg.get("icon_name")),
        },
    );
    payload.insert("icon_url".into(), json!(row.icon_url));
    payload.insert(
        "color".into(),
        match &row.color {
            Some(value) => json!(value),
            None => json!(cfg.get("color")),
        },
    );
    payload.insert("skill_package_ids".into(), Value::Array(packages));
    payload.insert(
        "knowledge_base_ids".into(),
        Value::Array(id_list(row.knowledge_base_ids.as_deref())),
    );
    payload.insert(
        "mcp_servers".into(),
        Value::Array(id_list(row.mcp_servers.as_deref())),
    );
    payload.insert("published_expert_id".into(), json!(row.published_expert_id));
    payload.insert("welcome_message".into(), json!(row.welcome_message));
    payload.insert("is_shared".into(), json!(row.is_shared));
    payload.insert(
        "is_owner".into(),
        json!(match (row.user_id, viewer_user_id) {
            (Some(owner), Some(viewer)) => owner == viewer,
            _ => false,
        }),
    );
    payload.insert("owner_username".into(), json!(owner_username));
    payload.insert("kind".into(), json!(row.kind));
    let caps = capabilities_for_row(row);
    payload.insert(
        "capability_summary".into(),
        json!(capability_summary(&caps)),
    );
    payload.insert("capabilities".into(), caps);
    payload.insert(
        "origin".into(),
        json!(row
            .origin
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("manual")),
    );
    payload.insert("bao_scope".into(), json!(row.bao_scope));
    payload.insert(
        "scope_visibility".into(),
        json!(row
            .visibility
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("library")),
    );
    for key in RUNTIME_CONFIG_KEYS {
        payload.insert(
            (*key).to_string(),
            cfg.get(*key).cloned().unwrap_or(Value::Null),
        );
    }
    if state == "created" && row.default_model.as_deref().unwrap_or("").trim().is_empty() {
        payload.insert(
            "setup_hint".into(),
            json!("尚未配置可用模型，请先在「模型」中添加并启用一个模型。"),
        );
    }
    Value::Object(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn create_read_update_delete_roundtrip() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            create(
                conn,
                &NewAgent {
                    agent_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHC",
                    user_id: None,
                    name: "研究助手",
                    description: Some("d"),
                    default_model: Some("gpt-4o"),
                    ..NewAgent::default()
                },
            )?;
            assert_eq!(count(conn)?, 1);
            let row = get(conn, "01JD3ZK8Q9V6M2WQ4S7T1B5XHC")?.expect("row");
            assert_eq!(row.name, "研究助手");
            assert_eq!(row.kind, "expert");
            assert!(name_taken(conn, None, "研究助手", None)?);
            assert!(!name_taken(conn, None, "别的名字", None)?);

            update(
                conn,
                "01JD3ZK8Q9V6M2WQ4S7T1B5XHC",
                &AgentPatch {
                    name: Some("改名".into()),
                    description: Some(None),
                    enabled: Some(false),
                    ..AgentPatch::default()
                },
            )?;
            let row = get(conn, "01JD3ZK8Q9V6M2WQ4S7T1B5XHC")?.expect("row");
            assert_eq!(row.name, "改名");
            assert_eq!(row.description, None);
            assert!(!row.enabled);

            assert!(delete(conn, "01JD3ZK8Q9V6M2WQ4S7T1B5XHC")?);
            assert_eq!(count(conn)?, 0);
            Ok(())
        })
        .expect("crud");
    }

    #[test]
    fn json_projection_matches_the_dashboard_keys() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            create(
                conn,
                &NewAgent {
                    agent_id: "01JD3ZK8Q9V6M2WQ4S7T1B5XHD",
                    user_id: None,
                    name: "A",
                    description: None,
                    default_model: None,
                    config_json: Some(r#"{"temperature":0.3,"color":"red","max_iters":9}"#),
                    ..NewAgent::default()
                },
            )?;
            let row = get(conn, "01JD3ZK8Q9V6M2WQ4S7T1B5XHD")?.expect("row");
            let value = to_json(&row, None, None);
            assert_eq!(value["agent_id"], "01JD3ZK8Q9V6M2WQ4S7T1B5XHD");
            assert_eq!(value["state"], "created");
            assert_eq!(value["kind"], "expert");
            assert_eq!(value["temperature"], 0.3);
            assert_eq!(value["max_iters"], 9);
            assert!(value["config"].get("temperature").is_none());
            assert!(value["config"].get("color").is_none());
            assert!(value["setup_hint"].is_string());
            assert_eq!(value["skill_package_ids"], json!([]));
            Ok(())
        })
        .expect("json");
    }
}
