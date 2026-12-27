# Spec — Dashboard 兼容端点聚合（Rust 宿主）

状态：待批准
范围仓库：`E:\HAPPYclaw\happyclaw-rs`（只读参照 `E:\HAPPYclaw\HappyClaw`，不改动后者）

## 1. 目标

5173 dashboard 以 `VITE_API_PORT=18088` 代理到 Rust 宿主 `hc run`。页面首次加载仍有一批接口 404，
导致首屏面板空转/报错。本 Spec 把这些接口补齐：**能读真实数据的读真实数据，不能的返回真实的空态/默认值，
不伪造业务数据**。

证据来源（实测，非猜测）：

1. Rust 宿主访问日志（`/api/plugins`、`/api/preferences`、`/api/bao/settings`、`/api/cron/settings`、
   `/api/agents/main/chat/welcome`、`/api/agents/main/skills`、`/api/agents/main/channels`、
   `/api/channels/plugin-kinds` 均为 404，其余同批请求 200）。
2. Python 宿主 `http://127.0.0.1:8088` 的同名接口 200 响应体 —— 作为 JSON 形状的**唯一基准**。
3. 前端类型：`dashboard/src/api/modules/*.ts`、`dashboard/src/api/types/*.ts`。

## 2. 端点清单与形状（全部取自 Python 实测响应）

### 2.1 新建 `crates/hc-api/src/routes/preferences.rs`

| 方法 | 路径 | 数据源 | 响应 |
| --- | --- | --- | --- |
| GET | `/api/preferences` | `users.locale` + `settings` KV `prefs.<user_id>` | `{locale, remote_browser_bookmarks: [], preferred_model: null, model_reasoning: {}, timezone: null, sidebar_nav: null}` 默认态；有 KV 时覆盖对应字段 |
| PATCH | `/api/preferences` | 写 `users.locale`（复用 `hc_db::users::set_locale`）；其余字段写 KV `prefs.<user_id>` JSON | 同 GET（返回合并后的完整对象） |

- 至少一个字段才接受；空 body → 400 `SLASH_BAD_ARGS`。
- `preferred_model` 不做可用性校验（Python 会校验；此处按"少即是多"先存储，Spec §6 记为偏差）。
- KV 键格式：`prefs.{owner_id}`，值为 `{"remote_browser_bookmarks":[],"preferred_model":null,"model_reasoning":{},"timezone":null,"sidebar_nav":null}` 的子集合并。

### 2.2 新建 `crates/hc-api/src/routes/providers.rs`

| 方法 | 路径 | 数据源 | 响应 |
| --- | --- | --- | --- |
| GET | `/api/providers` | `providers` 表（`hc_db::providers::list`） | 数组，元素形状见 §2.2.1 |
| GET | `/api/providers/resolved` | 同上，按 `chat_eligible` 过滤 | 数组，元素形状见 §2.2.2（实测 1 条 `spark-x2.6`） |
| GET | `/api/providers/active-model` | `settings` KV `active_model` = `provider/model` | `{"provider_name":"","model":""}`（未设置时为空串） |
| PUT | `/api/providers/active-model` | 写 `settings` KV `active_model` | 回显 `{provider_name, model}` |

`§2.2.1`（Python `_row_to_dict`）：

```json
{"id":1,"name":"中转站","kind":"openai","base_url":"...","api_key":"****5e80","api_key_set":true,
 "models":[{"id":"spark-x2.6","name":"spark-x2.6","enabled":true,"input":["text","image"],
            "thinking":null,"context_window":128000}],
 "note":null,"enabled":true,"model":null,"stream_usage":false,"purpose":"chat"}
```

- `api_key` 掩码规则同 `mask_api_key`：`None`→`null`；长度≤4→`****`；否则 `****` + 末 4 位。
- `models` 直接回放 `models_json`（数组原样，保留 `thinking` 等未知键）。
- `purpose` 取 `extra_json.purpose`，缺省 `"chat"`；`stream_usage` 取 `extra_json.stream_usage`，缺省 `false`；`model` 取 `extra_json.model`，缺省 `null`。

`§2.2.2`（Python `infra/agents/providers/resolved.py`）：

```json
{"provider_id":1,"provider_name":"中转站","provider_kind":"openai","model":"spark-x2.6",
 "name":"spark-x2.6","input":["text","image"],"reasoning":false,"reasoning_config":null,
 "context_window":128000,"max_tokens":null,"max_output_tokens":null,"max_input_tokens":128000}
```

- 过滤：`enabled && api_key 非空 && purpose != embedding`，再逐条 `chat_eligible`（复用 `hc_native::provider::chat_eligible` —— 需给 `hc-api` 增加 `hc-native` 依赖）。
- `window = context_window || max_input_tokens`；`max_input = max_input_tokens || window`；
  `max_output = max_output_tokens || max_tokens`；`reasoning` = `reasoning_config != null`（Rust 暂无 reasoning 能力表，恒 `false`/`null`，Spec §6 记为偏差）。

### 2.3 新建 `crates/hc-api/src/routes/plugins.rs`

| 方法 | 路径 | 响应 |
| --- | --- | --- |
| GET | `/api/plugins` | `[]`（插件宿主与 marketplace 属 Python 能力，Rust 未实现，如实空数组） |

### 2.4 新建 `crates/hc-api/src/routes/agent_extras.rs`

| 方法 | 路径 | 数据源 | 响应 |
| --- | --- | --- | --- |
| GET | `/api/agents/{agent_id}/skills` | 无 | `[]` |
| GET | `/api/agents/{agent_id}/subagents` | 无 | `[]`（Python 返回内置子代理目录；Rust 无该目录，如实空数组） |
| GET | `/api/agents/{agent_id}/channels` | 无 | `[]` |
| GET | `/api/agents/{agent_id}/chat/welcome` | `agents.welcome_message` | `{"welcome_message":{"zh":<db>,"en":<db>},"quick_prompts":[],"task_examples":null}`；`welcome_message` 为空时该键为 `null` |
| GET | `/api/agents/{agent_id}/history-migration/status` | 无 | `{"remaining":0,"pending":0,"queued":0,"running":0,"failed":0,"processing":false,"agent_busy":false,"can_start":false}` |

- 未知 agent → 404 `RESOURCE_NOT_FOUND`（与现有 `routes::agents::get_agent` 一致）。

### 2.5 扩展 `crates/hc-api/src/routes/compat.rs`

| 方法 | 路径 | 响应（实测） |
| --- | --- | --- |
| GET | `/api/cron/settings` | `{"timezone":"Asia/Shanghai"}`（取 `state.config.default_timezone`） |
| GET | `/api/channels/plugin-kinds` | `[]` |
| GET | `/api/connector-instances` | `[]` |
| GET | `/api/voice/active` | `{"stt":"browser","tts":"browser","stt_realtime":false}`（与 `settings` KV `active_stt_provider` 缺省一致） |
| GET | `/api/filesystem/defaults` | `{"default_root_dir":"C:/","tree_root":"C:/","browse_roots":["C:/","D:/","E:/"],"default_workspace_dir":"<home>/agents","jail_enforced":false,"in_container":false}` |
| GET | `/api/slash/commands` | `{"origin":"ui","commands":[]}` |
| GET | `/api/phone-access` | `{"enabled":false,"bind_host":"<bind>","running_bind_host":"<bind>","port":<port>,"token":"","urls":["http://<bind>:<port>"],"restart_required":false,"managed_by_env":false,"config_path":"<home>/config.json"}` |
| GET | `/api/browser/record-replay/status` | `{"ok":false,"error":"Record daemon is not available in the Rust host","active":null,"latestRecordingId":null}` |
| GET | `/api/admin/tls/status` | `{"tls":{"enabled":false,"mode":"","domains":[],"issued_at":"","expires_at":"","acme_staging":false,"http_port":80,"https_port":null,"dual_listeners":false,"cert_present":false},"task":{"state":"idle","domain":"","error":"","steps":[],"staging":false},"eligible":false,"issue_mode":null,"renewal":false}` |
| GET | `/api/admin/backup/list` | `{"dir":"<home>/backups","items":[]}`（真实扫描目录，空则 `[]`） |
| GET | `/api/admin/backup/auto` | `{"auto_enabled":false,"schedule":"cron:0 4 * * *","retention_count":7,"include_config":true,"include_workspaces":true,"include_skill_packages":true,"include_plugins":true,"include_knowledge":true,"include_chats":false,"scheduled":false}` |
| GET | `/api/admin/backup/status` | `{"busy":false,"operation":null}` |
| GET | `/api/admin/observability/langfuse` | `{"enabled":false,"public_key":"","host":"","secret_key_set":false,"configured":false}`（`enabled/host/public_key` 读 `settings` KV `langfuse.*`，缺省见左） |
| GET | `/api/bao/settings` | 默认 `{"proactive_muted":false,"name":"宝","identity_set":false,"onboarding_done":false,"shape":"egg","color":"cyan","body_color":null,"eye_color":null,"follow_theme":false}`，KV `bao.settings.<owner_id>` 覆盖 |
| PATCH | `/api/bao/settings` | 局部合并后写 KV，返回完整对象 |

- `filesystem/` 的盘符探测：Windows 下枚举 `C:`–`Z:` 中存在的驱动器（`std::path::Path::exists`），非 Windows 返回 `["/"]`。
- 日期/`updated_at` 一律用 `hc_core::now_secs()`。

## 3. 明确不做（本轮）

阶段一（已全部完成）之外，阶段二把 dashboard 的其余 GET 面全部补齐，见 `routes/extra/` 八个模块
（README 第 12 条）。仍然留给 Python 宿主的只有真正依赖其运行时的部分：

- `POST /api/bao/route|dispatch`：需要 Python harness 的派发能力，返回 `HOST_NOT_IMPLEMENTED`。
- 插件装载 / DSH 运行时 / SkillHub 市场内容：空态（不搬运、不伪造）。
- TLS 签发、自更新升级、passkey/SSO 登录流程、媒体生成、浏览器 harness、桌面桥、ACP、ONNX/Ollama 推理。
- `POST /api/agents/{id}/quick-chats`：Python 宿主同样 404，属前端侧调用。

`/api/channels`、`/api/agents/{id}/session` 的 GET：Python 侧本身 404（只提供 PATCH），保持一致。


## 4. 变更文件

1. `crates/hc-api/Cargo.toml` —— 增加 `hc-native.workspace = true`。
2. `crates/hc-api/src/routes/mod.rs` —— 注册 `preferences`、`providers`、`plugins`、`agent_extras`。
3. `crates/hc-api/src/lib.rs` —— 挂载 §2 全部路由（GET/PATCH/PUT）。
4. 新增 `routes/preferences.rs`、`routes/providers.rs`、`routes/plugins.rs`、`routes/agent_extras.rs`。
5. `routes/compat.rs` —— 追加 §2.5 handler + 单测。
6. `README.md` —— 「未实现/兼容空态」段补一行说明新增兼容端点。

## 5. 验证

1. 每个新 handler 至少 1 个 `#[cfg(test)]` 断言（形状与默认值）；`preferences`、`providers`、`bao.settings` 用内存 DB 往返验证读写。
2. `cargo fmt --check`、`cargo build --offline`、`cargo test --offline` 全绿。
3. 运行时：停宿主（当前后台 id `xwbjdjsnbq`）→ 重建 → 以相同 `HAPPYCLAW_HOME`/端口 18088 重启 →
   逐一 `Invoke-WebRequest` 校验 §2 全部路径 200 且 JSON 形状与 Python 一致；
   5173 刷新后日志不再出现这些路径的 404。
4. 对照 Python 8088 同名接口的字段集合做差异检查（只允许 §6 列出的偏差）。

## 6. 已知偏差（如实记录，不伪装）

- `reasoning` / `reasoning_config` 恒 `false` / `null`：Rust 侧没有 reasoning 能力表。
- `preferred_model` 不做"必须是可用模型"的校验。
- `/api/admin/backup/*` 只读空态；备份创建/恢复仍走 `/api/backup/*`（hc-ops 已有）。
- 无 `preferences_json` 列：preferences 的扩展字段落在 `settings` KV（`prefs.<id>`），与 Python 的 users 表列不同源。

## 7. 需要批准

批准后按 `tasks.md` 顺序执行；未批准前不修改代码。
