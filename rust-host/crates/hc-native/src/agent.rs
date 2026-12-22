//! `NativeProcessor` — the turn loop behind `--pipeline native`.
//!
//! One turn is: resolve a model from the shared control plane, load the last 40
//! `thread_messages` rows, stream the model, execute tool calls (with optional
//! human approval) and stream again until the model answers without tools.
//!
//! The processor never writes `thread_messages`; `chat_ws` already persists the
//! user turn before calling us and the assistant answer afterwards, so history
//! stays consistent no matter which pipeline served the turn.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use hc_db::agents::{self, AgentRow};
use hc_db::{providers, settings, threads, Db};
use hc_gateway::{ApprovalRequest, Chunk, ChunkStream, PipelineError, TurnPipeline, UserTurn};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};
use tracing::debug;

use crate::llm::{self, ChatMessage, LlmEvent, LlmRequest, Role, ToolCall};
use crate::provider::{self, ResolvedProvider};
use crate::tools::{self, NativeTool, ToolRegistry, ERROR_TOOL_FAILED};

const HISTORY_LIMIT: u32 = 40;
const DEFAULT_MAX_ITERS: u32 = 8;
const MAX_ITERS_CEILING: u32 = 16;
const APPROVAL_TIMEOUT_SECS: u64 = 600;
const CHANNEL_CAPACITY: usize = 64;

pub const ERROR_HITL_EXPIRED: &str = "HITL_EXPIRED";
pub const ERROR_MAX_ITERS: &str = "AGENT_MAX_ITERS";
const ERROR_DB: &str = "DB_ERROR";

struct PendingApproval {
    agent_id: String,
    answer: oneshot::Sender<String>,
}

pub struct NativeProcessor {
    db: Arc<Db>,
    client: reqwest::Client,
    tools: Arc<ToolRegistry>,
    pending: Arc<Mutex<HashMap<String, PendingApproval>>>,
}

impl NativeProcessor {
    pub fn new(db: Arc<Db>) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        NativeProcessor {
            db,
            client,
            tools: Arc::new(ToolRegistry::builtin()),
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Replace the tool catalogue (tests, or a host that registers more tools).
    pub fn with_tools(mut self, tools: ToolRegistry) -> Self {
        self.tools = Arc::new(tools);
        self
    }

    pub fn tool_registry(&self) -> Arc<ToolRegistry> {
        self.tools.clone()
    }
}

impl std::fmt::Debug for NativeProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeProcessor")
            .field("tools", &self.tools.specs().len())
            .finish()
    }
}

#[derive(Debug)]
struct PreparedTurn {
    provider: ResolvedProvider,
    system: String,
    messages: Vec<ChatMessage>,
    max_iters: u32,
}

#[async_trait]
impl TurnPipeline for NativeProcessor {
    fn name(&self) -> &'static str {
        "native"
    }

    async fn start_turn(&self, turn: UserTurn) -> Result<ChunkStream, PipelineError> {
        let prepared = self.prepare(&turn)?;
        let (tx, mut rx) = mpsc::channel::<Result<Chunk, PipelineError>>(CHANNEL_CAPACITY);

        let client = self.client.clone();
        let tools = self.tools.clone();
        let pending = self.pending.clone();
        let agent_id = turn.agent_id.clone();
        tokio::spawn(async move {
            run_turn(client, tools, pending, agent_id, prepared, tx).await;
        });

        let stream = futures::stream::poll_fn(move |context| rx.poll_recv(context));
        Ok(Box::pin(stream))
    }

    async fn reply_approval(
        &self,
        agent_id: &str,
        approval_id: &str,
        choice: &str,
    ) -> Result<(), PipelineError> {
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| PipelineError::new(ERROR_HITL_EXPIRED, "审批表已损坏，请重试"))?;
        let Some(entry) = pending.get(approval_id) else {
            return Err(PipelineError::new(
                ERROR_HITL_EXPIRED,
                "approval is unknown or already closed",
            ));
        };
        if entry.agent_id != agent_id {
            return Err(PipelineError::new(
                "NOT_FOUND",
                "approval belongs to another agent",
            ));
        }
        let entry = pending
            .remove(approval_id)
            .expect("entry was just observed");
        entry
            .answer
            .send(choice.to_string())
            .map_err(|_| PipelineError::new(ERROR_HITL_EXPIRED, "approval is already closed"))
    }
}

impl NativeProcessor {
    fn prepare(&self, turn: &UserTurn) -> Result<PreparedTurn, PipelineError> {
        let (agent, provider_rows, active_model) = self
            .db
            .with(|conn| {
                Ok((
                    agents::get(conn, &turn.agent_id)?,
                    providers::list(conn)?,
                    settings::get(conn, "active_model")?,
                ))
            })
            .map_err(|err| PipelineError::new(ERROR_DB, err.to_string()))?;

        let Some(agent) = agent else {
            return Err(PipelineError::new("AGENT_NOT_FOUND", "agent not found"));
        };
        if !agent.enabled {
            return Err(PipelineError::new(
                "AGENT_DISABLED",
                "this agent is disabled",
            ));
        }

        let config = parse_config(agent.config_json.as_deref());
        let env_model = std::env::var("HAPPYCLAW_NATIVE_MODEL").ok();
        let resolved = provider::resolve(
            &provider_rows,
            agent.default_model.as_deref(),
            &config,
            active_model.as_deref(),
            env_model.as_deref(),
        )?;

        let mut messages = match turn.thread_id.as_deref() {
            Some(thread_id) => load_history(&self.db, thread_id)?,
            None => Vec::new(),
        };
        let already_persisted = messages
            .last()
            .map(|message| message.role == Role::User && message.content == turn.text)
            .unwrap_or(false);
        if !already_persisted {
            messages.push(ChatMessage::user(turn.text.clone()));
        }

        Ok(PreparedTurn {
            provider: resolved,
            system: system_prompt(&agent),
            messages,
            max_iters: max_iters(&config),
        })
    }
}

fn parse_config(raw: Option<&str>) -> Map<String, Value> {
    raw.and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn max_iters(config: &Map<String, Value>) -> u32 {
    config
        .get("max_iters")
        .and_then(|value| match value {
            Value::Number(number) => number.as_u64(),
            Value::String(text) => text.trim().parse::<u64>().ok(),
            _ => None,
        })
        .map(|value| value as u32)
        .unwrap_or(DEFAULT_MAX_ITERS)
        .clamp(1, MAX_ITERS_CEILING)
}

fn system_prompt(agent: &AgentRow) -> String {
    if let Some(prompt) = agent
        .system_prompt
        .as_deref()
        .map(str::trim)
        .filter(|prompt| !prompt.is_empty())
    {
        return prompt.to_string();
    }
    format!(
        "You are {}, a helpful AI assistant running inside HappyClaw on this machine. \
         Answer in the user's language. Current UTC time: {}.",
        agent.name,
        tools::format_utc(hc_core::now_secs())
    )
}

fn load_history(db: &Db, thread_id: &str) -> Result<Vec<ChatMessage>, PipelineError> {
    let rows = db
        .with(|conn| threads::list_messages(conn, thread_id, HISTORY_LIMIT, None))
        .map_err(|err| PipelineError::new(ERROR_DB, err.to_string()))?;
    let messages = rows
        .iter()
        .rev()
        .filter_map(|row| {
            let value: Value = serde_json::from_str(&row.message_json).ok()?;
            let text = value
                .get("text")
                .and_then(Value::as_str)
                .or_else(|| value.get("content").and_then(Value::as_str))?
                .trim();
            if text.is_empty() {
                return None;
            }
            match row.role.as_str() {
                "user" => Some(ChatMessage::user(text)),
                "assistant" => Some(ChatMessage::assistant(text)),
                _ => None,
            }
        })
        .collect();
    Ok(messages)
}

/// Map a human answer onto allow/deny. Anything unrecognised counts as a denial.
pub fn approval_choice(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "允许"
            | "批准"
            | "同意"
            | "approve"
            | "approved"
            | "allow"
            | "allowed"
            | "yes"
            | "y"
            | "true"
            | "1"
            | "ok"
    )
}

#[derive(Default)]
struct PendingToolCall {
    id: String,
    name: String,
    arguments: String,
}

async fn run_turn(
    client: reqwest::Client,
    tools: Arc<ToolRegistry>,
    pending: Arc<Mutex<HashMap<String, PendingApproval>>>,
    agent_id: String,
    prepared: PreparedTurn,
    tx: mpsc::Sender<Result<Chunk, PipelineError>>,
) {
    let PreparedTurn {
        provider,
        system,
        mut messages,
        max_iters,
    } = prepared;
    let specs = tools.specs();

    for iteration in 1..=max_iters {
        let request = LlmRequest {
            model: provider.model.clone(),
            system: Some(system.clone()),
            messages: messages.clone(),
            tools: specs.clone(),
            temperature: provider.temperature,
            max_tokens: provider.max_tokens,
        };
        let mut stream = match llm::stream(&client, &provider, request).await {
            Ok(stream) => stream,
            Err(err) => {
                let _ = tx.send(Err(err)).await;
                return;
            }
        };

        let mut text = String::new();
        let mut calls: BTreeMap<usize, PendingToolCall> = BTreeMap::new();
        while let Some(item) = stream.next().await {
            match item {
                Ok(LlmEvent::Text(delta)) => {
                    text.push_str(&delta);
                    if tx.send(Ok(Chunk::Delta(delta))).await.is_err() {
                        return;
                    }
                }
                Ok(LlmEvent::Thinking(note)) => {
                    if tx.send(Ok(Chunk::Thinking(note))).await.is_err() {
                        return;
                    }
                }
                Ok(LlmEvent::ToolCall {
                    index,
                    id,
                    name,
                    arguments,
                }) => {
                    let slot = calls.entry(index).or_default();
                    if let Some(id) = id.filter(|value| !value.is_empty()) {
                        slot.id = id;
                    }
                    if let Some(name) = name.filter(|value| !value.is_empty()) {
                        slot.name = name;
                    }
                    slot.arguments.push_str(&arguments);
                }
                Ok(LlmEvent::Finish { .. }) => {}
                Err(err) => {
                    let _ = tx.send(Err(err)).await;
                    return;
                }
            }
        }

        if calls.is_empty() {
            let _ = tx.send(Ok(Chunk::Done)).await;
            return;
        }

        let tool_calls: Vec<ToolCall> = calls
            .into_values()
            .filter(|call| !call.name.is_empty())
            .map(|call| ToolCall {
                id: if call.id.is_empty() {
                    hc_core::ids::new_ulid()
                } else {
                    call.id
                },
                name: call.name,
                arguments: call.arguments,
            })
            .collect();
        if tool_calls.is_empty() {
            let _ = tx.send(Ok(Chunk::Done)).await;
            return;
        }
        messages.push(ChatMessage::assistant_tool_calls(text, tool_calls.clone()));

        if iteration == max_iters {
            let _ = tx
                .send(Err(PipelineError::new(
                    ERROR_MAX_ITERS,
                    "工具调用轮次超过上限，本轮已停止",
                )))
                .await;
            return;
        }

        for call in tool_calls {
            let result = execute_tool(&tools, &pending, &agent_id, &call, &tx).await;
            let content = match result {
                Ok(content) => {
                    if tx
                        .send(Ok(Chunk::ToolCall(call.name.clone())))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    content
                }
                Err(err) => {
                    debug!(tool = %call.name, code = %err.code, "tool failed");
                    format!("工具执行失败：{}", err.message)
                }
            };
            messages.push(ChatMessage::tool_result(call.id.clone(), content));
        }
    }
}

async fn execute_tool(
    tools: &ToolRegistry,
    pending: &Mutex<HashMap<String, PendingApproval>>,
    agent_id: &str,
    call: &ToolCall,
    tx: &mpsc::Sender<Result<Chunk, PipelineError>>,
) -> Result<String, PipelineError> {
    let Some(tool) = tools.get(&call.name) else {
        return Err(PipelineError::new(
            ERROR_TOOL_FAILED,
            format!("未知工具：{}", call.name),
        ));
    };
    let args: Value =
        serde_json::from_str(&call.arguments).unwrap_or_else(|_| Value::Object(Default::default()));

    if tool.requires_approval() {
        request_approval(pending, agent_id, tool, &args, tx).await?;
    }
    tool.run(&args)
}

async fn request_approval(
    pending: &Mutex<HashMap<String, PendingApproval>>,
    agent_id: &str,
    tool: &dyn NativeTool,
    args: &Value,
    tx: &mpsc::Sender<Result<Chunk, PipelineError>>,
) -> Result<(), PipelineError> {
    let approval_id = hc_core::ids::new_ulid();
    let (answer, answered) = oneshot::channel();
    pending
        .lock()
        .map_err(|_| PipelineError::new(ERROR_HITL_EXPIRED, "审批表已损坏，请重试"))?
        .insert(
            approval_id.clone(),
            PendingApproval {
                agent_id: agent_id.to_string(),
                answer,
            },
        );

    let request = json!({
        "pending_id": approval_id,
        "action_requests": [{
            "name": tool.name(),
            "args": args,
            "description": tool.description(),
        }],
    });
    let chunk = Chunk::Approval(ApprovalRequest {
        approval_id: approval_id.clone(),
        question: format!("允许执行工具 {} 吗？", tool.name()),
        options: vec!["允许".into(), "拒绝".into()],
        default_option: Some("拒绝".into()),
        request: Some(request),
    });
    if tx.send(Ok(chunk)).await.is_err() {
        if let Ok(mut table) = pending.lock() {
            table.remove(&approval_id);
        }
        return Err(PipelineError::new(ERROR_HITL_EXPIRED, "本轮已被取消"));
    }

    match tokio::time::timeout(Duration::from_secs(APPROVAL_TIMEOUT_SECS), answered).await {
        Ok(Ok(choice)) if approval_choice(&choice) => Ok(()),
        Ok(Ok(_)) => Err(PipelineError::new("HITL_REJECTED", "用户拒绝了该工具调用")),
        _ => {
            if let Ok(mut table) = pending.lock() {
                table.remove(&approval_id);
            }
            Err(PipelineError::new(ERROR_HITL_EXPIRED, "审批超时"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn seed(db: &Db) {
        db.with(|conn| {
            agents::create(
                conn,
                &agents::NewAgent {
                    agent_id: "agent-1",
                    name: "小助手",
                    default_model: Some("mock/m1"),
                    ..agents::NewAgent::default()
                },
            )?;
            conn.execute(
                "INSERT INTO providers (name, kind, base_url, api_key, extra_json, models_json,
                                        note, enabled, created_at, updated_at)
                 VALUES ('mock', 'openai', 'https://api.example.test/v1', 'sk-test', NULL,
                         '[{\"id\":\"m1\"}]', NULL, 1, 0, 0)",
                [],
            )
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
            Ok(())
        })
        .expect("seed");
    }

    fn seed_thread(db: &Db, thread_id: &str) {
        db.with(|conn| {
            let user_id = hc_db::users::create(conn, "local-owner", "admin", None, "zh", "[]")?;
            threads::create(
                conn,
                &threads::NewThread {
                    thread_id,
                    agent_id: "agent-1",
                    user_id,
                    channel_type: "dashboard",
                    session_key: "dashboard:local",
                    title: None,
                },
            )?;
            Ok(())
        })
        .expect("seed thread");
    }

    #[test]
    fn approval_choice_accepts_the_common_spellings() {
        for yes in ["允许", "批准", "approve", "YES", " true ", "1"] {
            assert!(approval_choice(yes), "{yes}");
        }
        for no in ["拒绝", "deny", "no", "", "0", "later"] {
            assert!(!approval_choice(no), "{no}");
        }
    }

    #[test]
    fn max_iters_is_clamped() {
        assert_eq!(max_iters(&Map::new()), DEFAULT_MAX_ITERS);
        assert_eq!(
            max_iters(&json!({"max_iters": 0}).as_object().cloned().unwrap()),
            1
        );
        assert_eq!(
            max_iters(&json!({"max_iters": 99}).as_object().cloned().unwrap()),
            MAX_ITERS_CEILING
        );
        assert_eq!(
            max_iters(&json!({"max_iters": "3"}).as_object().cloned().unwrap()),
            3
        );
    }

    #[test]
    fn history_is_loaded_in_order_without_read_only_roles() {
        let db = Db::open_in_memory().expect("open");
        seed(&db);
        seed_thread(&db, "thread-1");
        db.with(|conn| {
            for (role, text) in [
                ("user", "第一句"),
                ("assistant", "回答"),
                ("system", "忽略"),
            ] {
                threads::append_message(
                    conn,
                    "thread-1",
                    role,
                    &json!({"role": role, "text": text}).to_string(),
                    None,
                )?;
            }
            Ok(())
        })
        .expect("messages");
        let history = load_history(&db, "thread-1").expect("history");
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].role, Role::User);
        assert_eq!(history[0].content, "第一句");
        assert_eq!(history[1].role, Role::Assistant);
    }

    #[test]
    fn prepare_dedupes_the_user_turn_already_written_by_chat_ws() {
        let db = Db::open_in_memory().expect("open");
        seed(&db);
        seed_thread(&db, "thread-1");
        db.with(|conn| {
            threads::append_message(
                conn,
                "thread-1",
                "user",
                &json!({"role": "user", "text": "你好"}).to_string(),
                None,
            )?;
            Ok(())
        })
        .expect("message");
        let processor = NativeProcessor::new(Arc::new(db));
        let prepared = processor
            .prepare(&UserTurn {
                agent_id: "agent-1".into(),
                thread_id: Some("thread-1".into()),
                text: "你好".into(),
            })
            .expect("prepare");
        assert_eq!(prepared.messages.len(), 1);
        assert_eq!(prepared.messages[0].role, Role::User);
        assert!(prepared.system.contains("小助手"));
        assert_eq!(prepared.provider.model, "m1");
        assert_eq!(prepared.max_iters, DEFAULT_MAX_ITERS);
    }

    #[test]
    fn prepare_reports_agent_no_model_when_no_provider_is_usable() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            agents::create(
                conn,
                &agents::NewAgent {
                    agent_id: "agent-1",
                    name: "A",
                    ..agents::NewAgent::default()
                },
            )?;
            Ok(())
        })
        .expect("agent");
        let processor = NativeProcessor::new(Arc::new(db));
        let err = processor
            .prepare(&UserTurn {
                agent_id: "agent-1".into(),
                thread_id: None,
                text: "hi".into(),
            })
            .expect_err("no model");
        assert_eq!(err.code, provider::ERROR_NO_MODEL);
    }
}
