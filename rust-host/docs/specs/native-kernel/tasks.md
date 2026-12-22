# Tasks：Rust 原生 Agent 内核（hc-native）

> 依据 `docs/specs/native-kernel/spec.md`。每步完成即执行对应验证，不跳过。
> 验证命令统一在 `E:\HAPPYclaw\happyclaw-rs` 下执行，cargo 全路径 `C:\Users\linch\.cargo\bin\cargo.exe`。

## T1. 数据层：providers 只读仓库
- [x] 新建 `crates/hc-db/src/providers.rs`：`ProviderRow`、`models()`、`extra()`、`list()`、`get_by_name()`。
- [x] `crates/hc-db/src/lib.rs` 注册 `pub mod providers;`。
- [x] 单测：解析 `models_json`/`extra_json`、非法 JSON 返回空、按名称查询。
- 验证：`cargo test -p hc-db providers`。

## T2. 新 crate 骨架
- [x] 新建 `crates/hc-native/Cargo.toml`（依赖见 spec §3.1）。
- [x] workspace `Cargo.toml` 增加 member 与 `hc-native`/`reqwest` 依赖条目。
- [x] `src/lib.rs`：模块声明 + 错误码常量 + `pub use NativeProcessor`。
- 验证：`cargo build -p hc-native`（此时允许空实现占位，但不得有 warning）。

## T3. SSE 解析
- [x] `src/sse.rs`：`SseParser::push` 跨 chunk 缓冲、CRLF、多行 `data:`、注释、空行分发。
- [x] 单测：逐字节投递、一条事件跨两次推送、`data:` 多行拼接为 `\n`、忽略注释。
- 验证：`cargo test -p hc-native sse`。

## T4. Provider 解析
- [x] `src/provider.rs`：`Protocol`、`ResolvedProvider`、`protocol_for_kind`、`split_ref`、
      `chat_eligible`、`resolve`（优先级与回落规则见 spec §3.3）。
- [x] 单测：`provider/model` 解析；embedding/禁用模型被过滤；`active_model` 命中；
      `HAPPYCLAW_NATIVE_MODEL` 覆盖；显式引用不可用 → 自动路由；全空 → `AGENT_NO_MODEL`。
- 验证：`cargo test -p hc-native provider`。

## T5. LLM 客户端（OpenAI / Anthropic）
- [x] `src/llm.rs`：`Role`/`ChatMessage`/`ToolCall`/`ToolSpec`/`LlmRequest`/`LlmEvent`。
- [x] `openai_body` / `anthropic_body`：system、历史、工具、流式开关、鉴权头、URL 拼接。
- [x] `openai_events` / `anthropic_events`：文本、推理、工具增量、结束原因、error 事件。
- [x] `stream()`：状态码映射错误码；`[DONE]` 终止；SSE 解码失败 → `PROVIDER_STREAM_ERROR`。
- [x] 单测：两种协议的请求体 JSON、增量解析、工具参数分片拼接、错误体截断不含密钥。
- 验证：`cargo test -p hc-native llm`。

## T6. 内置工具
- [x] `src/tools.rs`：`NativeTool` trait、`ToolRegistry::builtin()`、`current_time`、`echo`。
- [x] `current_time` 用 civil-from-days 自实现 UTC 格式化；单测固定时间戳断言结果。
- [x] 单测：`specs()` 两项、未知工具返回 `None`、`echo` 回显、非法参数 → `TOOL_FAILED`。
- 验证：`cargo test -p hc-native tools`。

## T7. NativeProcessor 与 turn 循环
- [x] `src/agent.rs`：`NativeProcessor::new(Arc<Db>)`、`start_turn`、`reply_approval`。
- [x] 历史读取 + 当前用户消息去重；system prompt 缺省模板。
- [x] 工具循环（`max_iters` clamp 1–16）、OpenAI/Anthropic 工具结果回填差异。
- [x] 审批：oneshot 注册、600 s 超时、拒绝文本回填、`HITL_EXPIRED` 处理。
- [x] 单测：历史映射与去重、`max_iters` clamp、审批选择归一化、未知 approval id。
- 验证：`cargo test -p hc-native agent`。

## T8. 宿主接入
- [x] `crates/hc-api/src/state.rs`：`new/bootstrap/in_memory` 接收 `Arc<Db>`。
- [x] `crates/hc-cli/Cargo.toml` 增加 `hc-native`；`main.rs` 构造 `Arc<Db>` 并支持
      `--pipeline native`；帮助与错误提示改为 `echo|sidecar|native`。
- [x] 检查所有 `AppState::bootstrap/in_memory` 调用点（`main.rs`、`state.rs` 内部）。
- 验证：`cargo build` 全 workspace 0 warning；`cargo test` 既有 137 项全绿。

## T9. 集成测试（无外网）
- [x] `crates/hc-native/tests/native_turn.rs`：axum 起 mock OpenAI SSE 服务。
- [x] 播种内存库：user/agent/provider(models_json)/thread；mock 返回两条 delta + `[DONE]`。
- [x] 断言：`collect_text` == 期望文本；mock 收到 `model`、`messages[0].role=="system"`、
      历史包含用户消息、`Authorization` 正确；`tool_call` 分支用假工具验证一次循环。
- 验证：`cargo test -p hc-native --test native_turn`。

## T10. 文档与全量验证
- [x] `README.md`：状态矩阵 native 行、启动示例、能力差异、依赖说明、已知偏差。
- [x] `cargo fmt --check` / `cargo build` / `cargo test` 全绿。
- [x] 实机冒烟：`hc run --pipeline native --port 18088`，WS 发 `user_turn`，
      记录帧序列与 error_code（无模型时应为 `AGENT_NO_MODEL`）。
- [x] 回归冒烟：`--pipeline sidecar` 仍可启动并返回 sidecar 结果；`--pipeline echo` 不变。

## T11. 交付说明
- [x] 汇总改动文件、验证输出、遗留项（IM/知识库/插件仍走 Python）。
- [x] 不提交 git（除非用户明确要求）。
