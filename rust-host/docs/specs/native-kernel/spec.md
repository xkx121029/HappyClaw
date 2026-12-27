# Spec：Rust 原生 Agent 内核（hc-native）

## 1. 目标与范围

在 `happyclaw-rs` 新增 Rust 原生 turn 执行器，让浏览器聊天 `WS /api/agents/{id}/chat/ws`
的完整链路（历史读取 → LLM 流式输出 → 工具调用循环 → HITL 审批 → 落库）**不再经过 Python**。

* 双轨并存：`--pipeline native` 新增；`sidecar`、`echo` 保留且行为不变。
* 允许新增必要依赖：`reqwest`（rustls-tls，不走 OpenSSL）、`async-trait`、`futures`。
* 本轮不重写：IM 通道、知识库检索、插件/技能、浏览器/桌面执行、PTY、ACME。
  这些仍由 Python sidecar 提供；native 只负责纯对话 + 本地内置工具。

默认 pipeline 保持 `sidecar`（现有用户零回归），native 通过 CLI 显式开启；
`HAPPYCLAW_PIPELINE=native` 作为环境变量入口留给后续里程碑切换默认值。

## 2. 关键决策

| 决策   | 选择                                                                                                 | 理由                                                       |
| ---- | -------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| 模型来源 | 复用控制面 `providers` / `agents` / `settings` 表                                                        | 与 Python 同一份配置，切换 pipeline 无需重新配置                        |
| 模型引用 | `provider/model`；`agent.default_model` → `config.default_model` → `settings.active_model` → 首个可用模型 | 对齐 `ProviderStore.resolve_explicit_default_model` + 自动路由 |
| 协议   | OpenAI 兼容（含 DeepSeek/Ollama/vLLM/Azure/Gemini 网关）+ Anthropic                                       | 覆盖 `KIND_TO_PROTOCOL` 全部 kind                            |
| 流式   | SSE（`stream:true`），逐 token 转 `Chunk::Delta`                                                        | 与现有 dashboard 帧契约一致                                      |
| 推理内容 | OpenAI `delta.reasoning_content`/`delta.reasoning`、Anthropic `thinking_delta` → `Chunk::Thinking`  | 前端 `reasoning` 帧已有渲染                                     |
| 工具   | `ToolRegistry` + 2 个安全内置工具（`current_time`、`echo`）；OpenAI function calling / Anthropic tool\_use    | 工具循环必须有可运行样例；危险工具留给后续                                    |
| HITL | 工具 `requires_approval()` 为真时暂停，`reply_approval` 通过 oneshot 恢复；10 分钟超时按拒绝处理                         | 复用现有 `Chunk::Approval` + HITL 台账                         |
| 历史   | 读 `thread_messages` 最近 40 条；若末条与本次用户输入相同则不重复追加                                                     | `chat_ws` 启动 turn 前已写入用户消息                               |
| 落库   | 仍由 `chat_ws` 写 user/assistant                                                                      | 避免 pipeline 与路由双写                                        |
| 取消   | 丢弃 chunk 流 → mpsc 关闭 → 任务退出、HTTP 流随之 drop                                                          | 与现有 hub 取消语义一致                                           |
| 超时   | 连接 10 s；HITL 600 s；不设整轮总超时                                                                         | 长回答不应被固定时限截断                                             |

## 3. 新增/修改文件清单

### 3.1 新增 crate `crates/hc-native`

```
crates/hc-native/
├─ Cargo.toml
├─ src/lib.rs        # 导出与错误码常量
├─ src/provider.rs   # providers/agents/settings → ResolvedProvider
├─ src/sse.rs        # SSE 行解析（纯函数，可单测）
├─ src/llm.rs        # OpenAI / Anthropic 请求构造 + 流事件解析
├─ src/tools.rs      # ToolRegistry + current_time/echo + JSON schema
├─ src/agent.rs      # NativeProcessor（TurnPipeline 实现）
└─ tests/native_turn.rs # 本地 mock OpenAI SSE 服务端到端测试
```

`Cargo.toml` 依赖：`hc-core`、`hc-db`、`hc-gateway`、`async-trait`、`futures`、`serde`、
`serde_json`、`tokio`、`tracing`、`reqwest = { version = "0.12", default-features = false, features = ["json","stream","rustls-tls"] }`。
dev-dependencies：`axum`、`rusqlite`（mock 服务与库内播种）。

### 3.2 `crates/hc-db/src/providers.rs`（新增）

只读仓库，供 native 使用（写入仍走 Python API）：

```rust
pub struct ProviderRow {
    pub id: i64, pub name: String, pub kind: String,
    pub base_url: Option<String>, pub api_key: Option<String>,
    pub extra_json: Option<String>, pub models_json: Option<String>,
    pub enabled: bool,
}
impl ProviderRow {
    pub fn models(&self) -> Vec<serde_json::Value>;   // 解析 models_json 数组
    pub fn extra(&self) -> serde_json::Map<String, Value>; // 解析 extra_json 对象
}
pub fn list(conn: &Connection) -> Result<Vec<ProviderRow>>;
pub fn get_by_name(conn: &Connection, name: &str) -> Result<Option<ProviderRow>>;
```

`lib.rs` 增加 `pub mod providers;`。

### 3.3 `crates/hc-native/src/provider.rs`

```rust
pub enum Protocol { OpenAi, Anthropic }
pub struct ResolvedProvider {
    pub name: String, pub protocol: Protocol,
    pub base_url: String, pub api_key: String,
    pub headers: BTreeMap<String, String>,
    pub model: String,
    pub temperature: Option<f64>, pub max_tokens: Option<u32>,
    pub stream_usage: bool,
}
pub fn protocol_for_kind(kind: &str) -> Protocol;      // anthropic→Anthropic；其余→OpenAi
pub fn split_ref(raw: &str) -> Option<(String, String)>; // "p/model"
pub fn chat_eligible(provider: &ProviderRow, model: &Value) -> bool;
pub fn resolve(
    providers: &[ProviderRow],
    agent_default_model: Option<&str>,
    agent_config: &Map<String, Value>,
    active_model: Option<&str>,
    env_model: Option<&str>,
) -> Result<ResolvedProvider, PipelineError>;
```

规则：

* `env_model`（`HAPPYCLAW_NATIVE_MODEL`）优先级最高，仅当 `provider/model` 可用时生效。
* 候选顺序如上；不可用的显式引用回落自动路由，而不是报错。
* provider 可用：`enabled`、非 `extra.purpose=embedding`、`api_key` 非空（`kind=ollama` 豁免），
  且至少一个 chat-eligible 模型。
* 模型可用：`enabled != false`、`embedding != true`、`task != "embedding"`。
* base\_url 缺省：openai `https://api.openai.com/v1`、anthropic `https://api.anthropic.com`、
  ollama `http://127.0.0.1:11434/v1`。
* 温度/上限：`agent.config_json.temperature`、`max_tokens`，否则取模型条目
  `max_output_tokens`/`max_tokens`；不超出硬上限（temperature 0–2，max\_tokens ≤ 128000）。
* `stream_usage` 默认关闭，`extra_json.stream_usage=true` 才发送
  `stream_options.include_usage`（严格兼容端点会拒绝该字段）。
* 全部不可用 → `PipelineError{code:"AGENT_NO_MODEL", message: 中文可操作提示}`。

### 3.4 `crates/hc-native/src/sse.rs`

```rust
pub struct SseEvent { pub event: Option<String>, pub data: String }
pub struct SseParser { .. }
impl SseParser {
    pub fn new() -> Self;
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent>; // 跨 chunk 缓冲，处理 CRLF
}
```

支持：`data:` 多行拼接、`event:`、注释行忽略、空行分发、UTF-8 边界安全。
`[DONE]` 由上层识别，不在此层。

### 3.5 `crates/hc-native/src/llm.rs`

```rust
pub enum Role { System, User, Assistant, Tool }
pub struct ToolCall { pub id: String, pub name: String, pub arguments: String }
pub struct ChatMessage {
    pub role: Role, pub content: String,
    pub tool_calls: Vec<ToolCall>, pub tool_call_id: Option<String>,
}
pub struct ToolSpec { pub name: String, pub description: String, pub parameters: Value }
pub struct LlmRequest {
    pub model: String, pub system: Option<String>, pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolSpec>, pub temperature: Option<f64>, pub max_tokens: Option<u32>,
}
pub enum LlmEvent {
    Text(String), Thinking(String),
    ToolCall { index: usize, id: Option<String>, name: Option<String>, arguments: String },
    Finish { reason: Option<String> },
}
pub fn openai_body(p: &ResolvedProvider, r: &LlmRequest) -> Value;
pub fn anthropic_body(p: &ResolvedProvider, r: &LlmRequest) -> Value;
pub fn openai_events(data: &str) -> Vec<LlmEvent>;
pub fn anthropic_events(event: Option<&str>, data: &str) -> Vec<LlmEvent>;
pub async fn stream(
    client: &reqwest::Client, p: &ResolvedProvider, r: LlmRequest,
) -> Result<BoxStream<'static, Result<LlmEvent, PipelineError>>, PipelineError>;
```

* OpenAI：`POST {base}/chat/completions`，`Authorization: Bearer`；
  body 含 `stream:true`、`stream_options.include_usage = stream_usage`。
  解析 `choices[0].delta.content|reasoning_content|reasoning|tool_calls[]`、`finish_reason`。
* Anthropic：`POST {base}[/v1]/messages`，`x-api-key` + `anthropic-version: 2023-06-01`；
  `system` 独立字段，`tools[].input_schema`，`max_tokens` 必填（缺省 4096）。
  解析 `content_block_start|content_block_delta|message_delta|error`。
* 错误码：`PROVIDER_AUTH_FAILED`（401/403）、`PROVIDER_HTTP_ERROR`（其他非 2xx，
  消息含状态码与最多 500 字符响应体）、`PROVIDER_UNREACHABLE`（连接失败/超时）、
  `PROVIDER_STREAM_ERROR`（SSE 解码/协议错误）。

### 3.6 `crates/hc-native/src/tools.rs`

```rust
pub trait NativeTool: Send + Sync {
    fn spec(&self) -> ToolSpec;
    fn requires_approval(&self) -> bool { false }
    fn run(&self, args: &Value) -> Result<String, PipelineError>;
}
pub struct ToolRegistry { .. }
impl ToolRegistry {
    pub fn builtin() -> Self;               // current_time, echo
    pub fn specs(&self) -> Vec<ToolSpec>;
    pub fn get(&self, name: &str) -> Option<&dyn NativeTool>;
}
```

* `current_time`：无参，返回 `{"unix":…,"utc":"YYYY-MM-DDTHH:MM:SSZ"}`（自实现 civil-from-days，
  不引入 `chrono`）。
* `echo`：`{"text": string}` 原样返回，用于契约测试与连通性验证。
* 两者均 `requires_approval() == false`；审批机制用测试内假工具覆盖。

### 3.7 `crates/hc-native/src/agent.rs`

```rust
pub struct NativeProcessor { .. }
impl NativeProcessor {
    pub fn new(db: Arc<Db>) -> Self;
    pub fn name(&self) -> &'static str; // "native"
}
#[async_trait] impl TurnPipeline for NativeProcessor {
    async fn start_turn(&self, turn: UserTurn) -> Result<ChunkStream, PipelineError>;
    async fn reply_approval(&self, agent_id, approval_id, choice) -> Result<(), PipelineError>;
}
```

`start_turn` 流程：

1. 创建 `mpsc::channel(64)`，`tokio::spawn` 执行 `run_turn`，返回 `ReceiverStream`。
2. `run_turn`：一次 `db.with` 内读完 agent、providers、active\_model、历史（全部为 owned 数据，
   不跨 await 持有连接锁）。
3. 历史转 `ChatMessage`（`message_json.text` → content；空内容跳过；最近 40 条）。
   若末条 user 内容与 `turn.text` 相同则不再追加，否则追加。
4. 系统提示：`agent.system_prompt` 非空则用之；否则
   `"You are {name}, a helpful assistant running inside HappyClaw on this machine. Answer in the user's language. Current UTC time: {iso}."`
5. 循环（`max_iters` 取自 `config_json`，默认 8，clamp 1–16）：
   * `llm::stream` → 逐个映射：`Text`→`Chunk::Delta`、`Thinking`→`Chunk::Thinking`、
     `ToolCall` 按 index 聚合（id/name/arguments 拼接）。
   * 无工具调用 → 结束；有则逐条执行：
     * 需要审批：生成 `approval_id`，注册 oneshot，发 `Chunk::Approval`（含 dashboard 需要的
       `request.pending_id` / `action_requests`），等待选择（600 s）；拒绝或超时把
       `"用户拒绝了该工具调用"` 作为工具结果。
     * 执行后发 `Chunk::ToolCall(name)` 摘要，并把 assistant(tool\_calls) + tool 结果写回
       本轮消息列表（OpenAI 用 `role:"tool"`，Anthropic 用 `tool_result` 内容块）。
6. 正常结束发 `Chunk::Done`；错误发 `Err(PipelineError)` 后终止（不再发 Done）。

`reply_approval`：按 `approval_id` 取 oneshot，校验 `agent_id`，`choice` 归一化
（`允许/批准/同意/approve/allow/yes/true/1` → 允许），过期/未知 → `HITL_EXPIRED`。

### 3.8 接入改动

* `Cargo.toml`（workspace）：members 增加 `crates/hc-native`；`[workspace.dependencies]` 增加
  `hc-native = { path = "crates/hc-native" }` 与 `reqwest`（仅 hc-native 使用）。
* `crates/hc-api/src/state.rs`：`new/bootstrap/in_memory` 的 `db: Db` 改为 `db: Arc<Db>`
  （字段本来就是 `Arc<Db>`，避免 CLI 侧无法共享连接）。
  调用点：`state.rs` 内部 3 处、`crates/hc-cli/src/main.rs:169`。
* `crates/hc-cli`：Cargo.toml 增加 `hc-native.workspace = true`；
  `run()` 中 `let db = Arc::new(opened.db);`，pipeline 分支增加
  `"native" => NativeProcessor::new(db.clone())`；`--pipeline` 帮助文案与未知值提示更新为
  `echo|sidecar|native`。
* `README.md`：状态矩阵增加 native 行；新增 native 使用说明与「与 sidecar 的能力差异」；
  依赖列表增加 `reqwest(rustls)`；已知偏差补充「native 工具仅内置两项、无 IM/知识库/插件」。

## 4. 契约与兼容性

* WS 帧不变：`token` / `reasoning` / `tool_call_chunk` / `hitl_required` / `done` / `error`。
* 错误码新增：`AGENT_NO_MODEL`（沿用 Python 语义）、`PROVIDER_AUTH_FAILED`、
  `PROVIDER_HTTP_ERROR`、`PROVIDER_UNREACHABLE`、`PROVIDER_STREAM_ERROR`、
  `TOOL_FAILED`、`HITL_EXPIRED`、`HITL_REJECTED`。
* 数据库零迁移：只读 `providers` / `agents` / `settings` / `thread_messages`。
* native 不写 `thread_messages`；历史一致性由 `chat_ws` 保证。

## 5. 验证

1. `cargo fmt --check` → 0 diff。
2. `cargo build` → 0 warning、0 error。
3. `cargo test`：
   * 既有 137 项全部通过（state 签名改动不得破坏契约测试）。
   * 新增：SSE 分片/CRLF/多行、模型解析与回落、OpenAI/Anthropic 请求体、
     流事件解析、历史去重、工具注册表与时间格式、审批选择归一化。
   * 集成：`tests/native_turn.rs` 用本地 axum mock OpenAI SSE（两条 delta + `[DONE]`），
     断言 `collect_text == "你好"`、请求体含 system/history/model、Authorization 头正确。
4. 实机：`hc run --pipeline native --port 18088` + `WS user_turn`；
   若本机有 Ollama（`http://127.0.0.1:11434/v1`）则走真实模型，否则用 mock 服务端到端。
5. 回归：`hc run --pipeline sidecar` 的 WS 仍返回 `sidecar` 路径结果（无模型时 `AGENT_NO_MODEL`）。

## 6. 风险与回滚

| 风险                        | 处理                                               |
| ------------------------- | ------------------------------------------------ |
| 兼容端点对 `stream_options` 敏感 | 默认不发，`extra_json.stream_usage=true` 才开启 |
| 上下文超模型窗口                  | 历史限 40 条；后续里程碑加 token 预算与摘要                      |
| 工具调用参数为非法 JSON            | 记录 `TOOL_FAILED` 并把错误文本回填给模型，不中断整轮               |
| 审批卡回答后原流已结束               | 与 sidecar 一致：resume 只回 `done`，后续 token 走原 WS     |
| 灰度失败                      | `--pipeline sidecar` 立即回退；默认值未改，无需数据迁移           |

## 7. 明确不做

* 不在 native 内实现浏览器/桌面/终端执行、IM、知识库检索、技能/插件、语音。
* 不引入 `chrono`、`sqlx`、`anyhow`、`thiserror`。
* 不改 Python `HappyClaw` 仓库任何文件。
