<p align="center">
  <img src="docs/assets/readme-hero.svg" alt="happyclaw-rs — the Rust host and native kernel for HappyClaw" width="100%" />
</p>

<p align="center">
  <a href="https://www.rust-lang.org/"><img alt="Rust 1.85+" src="https://img.shields.io/badge/rust-1.85%2B-orange?logo=rust&logoColor=white" /></a>
  <a href="Cargo.toml"><img alt="13 crates" src="https://img.shields.io/badge/crates-13-blue" /></a>
  <a href="docs/rewrite-plan.md"><img alt="Milestones M1–M8" src="https://img.shields.io/badge/milestones-M1%E2%80%93M8-brightgreen" /></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-green" /></a>
</p>

<p align="center">
  <a href="#1-当前状态矩阵">状态</a> ·
  <a href="#2-目录结构">目录</a> ·
  <a href="#3-如何运行与验证">运行</a> ·
  <a href="#4-与-python-智能核的关系">与 Python 智能核的关系</a> ·
  <a href="#5-已知偏差m1m8-现状">已知偏差</a>
</p>

# happyclaw-rs（Rust 宿主，已并入 HappyClaw 单一仓库）

HappyClaw 的 **Rust 宿主与原生内核（M1–M8）**，现位于主仓库的 `rust-host/`，与 Python 智能核共同组成**单一融合后端**：

- **默认入口**：仓库根 `make dev-backend` / `make run-fused` → `tools/happyclaw-launcher` → `hc run --pipeline sidecar`（`hc` 负责 HTTP/WS 与控制面，`python -m happyclaw.infra.sidecar` 负责 turn 执行）。
- **回滚**：`HAPPYCLAW_HOST=python`——`hc` 以退出码 3 拒绝运行，launcher 自动改用 Python 宿主（同一 home，零数据迁移）。
- **旧独立仓库** `E:\HAPPYclaw\happyclaw-rs` 已于 2026-12-27 归档到 `E:\HAPPYclaw\.archive\2026-12-27-happyclaw-rs\`，不再维护；`rust-host/` 是唯一源码。
- 分阶段重写与合并方案见 [`docs/rewrite-plan.md`](docs/rewrite-plan.md) 与 [`docs/merge-plan.md`](docs/merge-plan.md)。

M0 先把「Rust 宿主 ↔ Python 智能核心」的**边界**用可编译、可测试的代码固定下来：HTTP/WS 契约、SQLite 控制平面、turn 管线 trait、旁路（sidecar）协议；M1–M8 在此基础上把控制面、会话/历史、定时任务、工具、知识库元数据、备份、TLS 服务与原生内核逐项落到可运行状态。

> **TL;DR** — `cargo test`（410 绿，2026-12-21 基线）· `make run-fused` · `curl http://127.0.0.1:8088/api/health`。完整步骤见 [§3](#3-如何运行与验证)。

---

## 1. 当前状态矩阵

13 个 crate：`hc-core` / `hc-db` / `hc-migrate` / `hc-auth` / `hc-gateway` / `hc-sidecar` /
`hc-cron` / `hc-tools` / `hc-knowledge` / `hc-ops` / `hc-native` / `hc-api` / `hc-cli`。threads 与历史逻辑落在
`hc-db` + `hc-api`，不单独设 crate。M1–M8 按 `docs/rewrite-plan.md` 的验收口径实机跑过。

<p align="center">
  <img src="docs/assets/readme-architecture.svg" alt="happyclaw-rs 架构：Dashboard/CLI → axum 宿主 → SQLite 控制面与 TurnPipeline（sidecar 或 native）→ 模型供应商" width="100%" />
</p>

### 已实现（本仓库可验证）

| 里程碑 | 能力 | 位置 |
| --- | --- | --- |
| M1 | 031 全量迁移执行器（含 Python 侧的幂等补列）、单一 owner、token/密码/头像、agents/threads CRUD、settings/runtime/i18n | `hc-migrate`、`hc-auth`、`hc-db`、`hc-api` |
| M2 | 真实 `SidecarProcessor`：进程监管、NDJSON 帧、背压、取消、超时、重启探测；`HAPPYCLAW_PIPELINE=sidecar` | `hc-sidecar`、`hc-gateway/src/sidecar.rs` |
| M3 | 历史分页、SSE、thread 管理（rebind / project_id / as_user 只读语义）、hub 的 `subscribe`/`cancel`/`turn_status`、dashboard 静态托管 | `hc-db`、`hc-api/src/hub.rs`、`routes/{threads,chat_ws}.rs` |
| M4 | cron（schedule/next_after/run history/run_now 真调度）；IM/connector 表结构与 `health.channels` 上报 | `hc-cron`、`hc-api/src/routes/cron.rs` |
| M5 | 工具目录 55 项 + 可用性门控 + `tool-settings` 三路由、`<home>/env`、知识库元数据 CRUD/能力探测、terminal context、HITL 记账闭环 | `hc-tools`、`hc-knowledge`、`hc-api/src/{hitl.rs,routes/{tools,envs,knowledge,terminal,hitl}.rs}` |
| M6 | 备份归档 create/list/verify/restore/import/download/delete（`manifest.json` + `db/happyclaw.db` + config/workspaces/skill-packages/plugins/knowledge）、启动自检 5 项、HTTPS 监听（`<home>/ssl`） | `hc-ops`、`hc-api/src/routes/ops.rs`、`hc-cli` |
| M7 | `HAPPYCLAW_HOST=python` 回滚开关（退出码 3）、PostgreSQL 显式拒绝、`scripts/package-windows.ps1` | `hc-cli`、`scripts/` |
| M8 | Rust 原生 Agent 内核：OpenAI 兼容 / Anthropic 流式、工具调用循环、HITL 审批、历史读取；`--pipeline native` | `hc-native` |

统一约定：错误信封 `{"error":{"code","message","details"}}`；Python 用裸 `HTTPException`
的三处（critical 工具、HITL resume 参数校验）返回 `{"detail": …}`；`API_PROTOCOL = 2`。

实际验证（本机 Rust 1.85，Windows）：

```text
cargo fmt --check   → 通过
cargo build         → 通过（0 warning）
cargo test          → 399 passed / 0 failed（13 个 crate + hc-api 契约测试 + hc-native 端到端）
```

实机冒烟（独立 `HAPPYCLAW_HOME`，`hc run --pipeline echo`）：

```text
GET  /api/health                    200  {"ok":true,"api_protocol":2,…,"users_loaded":1}
GET  /api/agents/{id}/tool-settings 200  55 项，read_file 不可禁用，label=读取文件
PATCH …/tool-settings/read_file     400  {"detail":"tool \"read_file\" cannot be disabled"}
PUT  /api/envs / DELETE /api/envs/X  200  写入/删除往返，shell-owned key → 400 SLASH_BAD_ARGS
GET  /api/knowledge-bases/capability 200  feature_enabled=false、ocr/limits 齐全
POST /api/knowledge-bases           403  KNOWLEDGE_FEATURE_DISABLED（功能未开启）
GET  /api/agents/{id}/terminal/context 200 workspace 建在 <home>/agents/<id>
GET  /api/agents/{id}/chat/hitl/pending 200 {"ok":true,"items":[]}
POST /api/backup/create             201  happyclaw-backup-20261127T175130Z.tar.gz
GET  /api/backup/verify?filename=…  200  ok=true、files=2、driver=sqlite
POST /api/backup/files/{f}/restore  200  users_preserved=1、schema_version=31，恢复后 /api/health 仍 200
DELETE /api/backup/files/{f}        204
HTTPS                               200  <home>/ssl/{cert,key}.pem 生效，明文 HTTP 连接被拒
HAPPYCLAW_HOST=python               exit 3 + 明确提示（回滚到 Python 宿主）
HAPPYCLAW_DATABASE_URL=postgres://… exit 1 + 明确提示（PG 未接线）
```

### 未实现（已登记原因，不静默降级）

| 能力 | 现状 | 原因 |
| --- | --- | --- |
| skills / market / plugin 商店 | 未实现 | 依赖 Python 侧 skill package store 与插件注册表；`/tool-settings` 仍原样持久化 `config.plugins` |
| 知识库文档上传、分块、向量检索、OCR | 未实现 | 依赖 `fastembed`/`onnxruntime`/`pymupdf`/`rapidocr` 与远程 embedding provider；元数据与能力门控已在宿主侧 |
| browser / desktop 执行、tool_guard | 不重写 | 轮子内（`happyclaw_browser`、`happyclaw_harness`），宿主只做控制面 |
| `WS …/terminal/ws`（PTY） | 未实现 | Windows ConPTY / POSIX pty，`terminal_supported=false` 时前端自动降级 |
| 自动备份定时排程 | 部分实现 | `GET/PUT /backup/auto` 与 `POST /backup/auto/run` 已真实读写 `settings.backup.auto` 并立即打归档；宿主内没有 cron 接管排程，响应里 `scheduled` 恒为 `false` |
| Let's Encrypt 签发（`/api/tls/*`） | 未实现 | 需要 ACME 客户端；已签发证书的 HTTPS 监听可用 |
| usage xlsx 导出、providers 预设、voice、self-update | 未实现 | usage 汇总已真实计算；Excel 导出需要 zip/xlsx 依赖，其余属 M6 运维面收尾，接口一律返回 `HOST_NOT_IMPLEMENTED` 或 404，不做假数据 |
| PostgreSQL 双栈 | 拒绝启动 | 显式报错而非静默落 sqlite |

---

## 2. 目录结构

```text
happyclaw-rs/
├─ Cargo.toml                 # workspace 根，统一依赖版本
├─ README.md
├─ data/
│  ├─ migrations/*.sql        # 001–031，与 HappyClaw 逐字节一致
│  └─ i18n/{zh,en}.json       # 错误码/工具/技能文案
├─ docs/
│  ├─ rewrite-plan.md         # 全量重写方案（M0–M8、映射表、旁路协议、风险）
│  └─ implementation-report.md # M1–M8 交付记录与验收证据
├─ scripts/
│  └─ package-windows.ps1     # Windows 打包（hc.exe + data + launcher）
└─ crates/
   ├─ hc-core/                # 配置、路径、错误、ULID、时间戳
   ├─ hc-db/                  # SQLite 控制平面（agents/threads/sessions/cron/knowledge/settings…）
   ├─ hc-migrate/             # 迁移执行器 + Python 侧幂等补列
   ├─ hc-auth/                # 单 owner、token、密码、头像、locale
   ├─ hc-gateway/             # TurnPipeline trait + echo + sidecar 映射
   ├─ hc-sidecar/             # 子进程监管、NDJSON 帧、背压、取消、重启探测
   ├─ hc-cron/                # 5 段表达式、next_after、调度循环、run history
   ├─ hc-tools/               # 55 项工具目录、可用性门控、<home>/env
   ├─ hc-knowledge/           # 知识库元数据 CRUD + 能力门控
   ├─ hc-ops/                 # 备份归档、启动自检、TLS 素材发现
   ├─ hc-native/              # Rust 原生 Agent 内核：provider/SSE/工具循环/HITL
   ├─ hc-api/                 # axum HTTP + WS + 路由 + 契约测试
   └─ hc-cli/                 # 二进制 hc：run / doctor / db-migrate / db-schema-diff
```

依赖：`tokio`、`axum`(ws)、`tower-http`、`serde`/`serde_json`、`clap`、`tracing`/`tracing-subscriber`、
`ulid`、`async-trait`、`futures`、`rusqlite`(bundled + backup)、`axum-server`(rustls)、`reqwest`(rustls-tls，
仅 `hc-native`)、`tar`/`flate2`/`fs2`。
未引入 `chrono`、`thiserror`、`sqlx`、`anyhow`。

---

## 3. 如何运行与验证

以下命令均在仓库根的 `rust-host/` 目录执行（Git Bash 或 PowerShell）。

```powershell
cd rust-host

# 1. 格式检查（若未安装 rustfmt，先 `cargo fmt` 再检查）
cargo fmt --check

# 2. 编译
cargo build

# 3. 测试（hc-core / hc-db / hc-gateway 单测 + hc-api 契约测试）
cargo test

# 4. 诊断：打印 home / config / database / logs / pipeline / agents
cargo run -p hc-cli -- doctor
```

启动宿主并验证健康检查（默认 `127.0.0.1:8088`，可用 `--port` 覆盖）：

```powershell
# 用独立 home，避免碰到已有的 ~/.happyclaw
$env:HAPPYCLAW_HOME = "E:\HAPPYclaw\.tmp-hc-home"
# 默认即 --pipeline sidecar；下面的 echo 只用于无模型的冒烟验证
cargo run -p hc-cli -- run --pipeline echo --port 18088

# 纯 Rust 对话（不经过 Python）：使用控制面里已配置的 provider/model
cargo run -p hc-cli -- run --pipeline native --port 18088
# 也可指定模型引用（优先于 agents.default_model / settings.active_model）
$env:HAPPYCLAW_NATIVE_MODEL = "deepseek/deepseek-chat"

# 另一个终端
curl.exe -s http://127.0.0.1:18088/api/health
curl.exe -s http://127.0.0.1:18088/api/setup/status
curl.exe -s http://127.0.0.1:18088/api/agents
```

预期输出（2026-12-14 实测，全新 home）：

```json
{"ok":true,"api_protocol":2,"started_at":1797250239,"db":true,"users_loaded":1,"agents_running":0,"channels":[],"build":{}}
{"database_bound":true,"database_driver":"sqlite","local_account":true,"setup_required":false,"single_user":true,"wizard_password_exists":false,"wizard_password_required":false}
[]
```

首次启动会在空 home 里创建 `happyclaw.db` 并跑完 001–031 迁移，同时创建本机 owner；**不会自动播种 agent**，因此全新 home 上 `GET /api/agents` 返回空数组，需要先在控制台或通过 `POST /api/agents` 创建专家。

手动验证 WebSocket（下例用回声管线；真实对话把 `--pipeline echo` 去掉，由 Python sidecar 执行）：

```powershell
$ws = [System.Net.WebSockets.ClientWebSocket]::new()
$ws.ConnectAsync([Uri]"ws://127.0.0.1:18088/api/agents/demo/chat/ws", [Threading.CancellationToken]::None).Wait()
$bytes = [Text.Encoding]::UTF8.GetBytes('{"type":"user_turn","text":"hello"}')
$ws.SendAsync([ArraySegment[byte]]$bytes, 'Text', $true, [Threading.CancellationToken]::None).Wait()
$buf = New-Object byte[] 4096
$seg = [ArraySegment[byte]]$buf
$ws.ReceiveAsync($seg, [Threading.CancellationToken]::None).Wait() | Out-Null
[Text.Encoding]::UTF8.GetString($buf, 0, $seg.Count)
# → {"type":"assistant_delta","text":"hello"}
```

预期帧序列：`{"type":"assistant_delta","text":"…"}` … 然后 `{"type":"done"}`。发送 `{"type":"nope"}` 得到 `{"type":"error","message":"unknown message type: nope"}`。

---

## 4. 与 Python 智能核的关系（`../src/happyclaw`）

| 维度 | Python 宿主（`src/happyclaw`） | Rust 宿主（`rust-host/`，M1–M8） |
| --- | --- | --- |
| 进程模型 | 单进程 FastAPI + uvicorn，默认 `127.0.0.1:8088` | 单进程 axum + tokio，默认 `127.0.0.1:8088` |
| 健康检查 | `api/routers/health.py`，`API_PROTOCOL = 2`，字段 `{ok, api_protocol, started_at, db, users_loaded, agents_running, channels, build}` | 同一路径、同一字段集、同一 `api_protocol=2`；`channels=[]`、`build={}` |
| 初始化状态 | `GET /api/setup/status`，单用户恒为无需初始化 | `{"needs_setup":false,"database_bound":true}` |
| 智能体列表 | `GET /api/agents`，数据来自 SQLite `agents` 表 | 同一 `agents` 表结构读取，外层包 `{"agents":[…]}` |
| 聊天 | `WS /api/agents/{agent_id}/chat/ws`，LangGraph harness 逐 token 输出 | 同一路径与帧名；`--pipeline native` 由 Rust 直接调模型，`sidecar` 转交 Python 旁路 |
| 数据 | `<HAPPYCLAW_HOME>/happyclaw.db`，SQLite WAL 或 PostgreSQL，迁移到 031 | 同一文件、同一 WAL 模式、同一 `agents/threads/thread_messages` 列名；迁移执行器待 M1 |
| 智能核心 | 四个 vendored Python 轮子：`happyclaw-harness`、`happyclaw-memory`、`happyclaw-gateway`、`happyclaw-browser` | **不在本仓库**，也不打算用 Rust 直接替换；通过旁路进程调用 |
| 前端 | React dashboard（`dashboard/`，TS/TSX）+ Node/ESM 的 DSH 插件兼容层 | 不重写，原样由 Rust 宿主托管（M3） |

硬性约束：Rust 宿主**不 import Python 模块**，两边唯一的耦合面是「SQLite 文件结构」「HTTP/WS 契约」和 sidecar 的 NDJSON 协议；同一 home 任一时刻只有一个宿主写者（launcher 负责切换与回退）。

<p align="center">
  <img src="docs/assets/readme-pipeline.svg" alt="两种 turn 管线：sidecar 转交 Python 进程，native 由 Rust 直接调用模型，两者发出同一套 WS 帧" width="100%" />
</p>

### Python 生产 sidecar

`hc run` 默认使用 `--pipeline sidecar`，拉起
`python -m happyclaw.infra.sidecar`（可用 `HAPPYCLAW_SIDECAR_CMD` 覆盖）。
该模块位于 `../src/happyclaw/infra/sidecar/`，随 Python wheel 发布：

| 模块 | 职责 |
| --- | --- |
| `protocol.py` | NDJSON v1 帧解析/构造（`request`/`response`/`chunk`/`cancel`） |
| `runtime.py` | 打开控制面、装配 `AgentManager`、按需启动新建 agent |
| `app.py` | 协议状态机：turn 分块映射、HITL 暂停与恢复、取消、背压写入 |

握手先于重型导入发出，`--health` 不加载运行时（`hc doctor` 5 s 探针）。
宿主的 WS 帧与现有 React dashboard 对齐：`token`/`reasoning`/`tool_call_chunk`/
`hitl_required`/`done`/`error`，审批卡片经 `/api/agents/{id}/chat/hitl/resume` 回传。

### Rust 原生内核（native）

`hc run --pipeline native` 完全不经过 Python：直接读取控制面的 `providers` / `agents` /
`settings`，调用模型并把同一套 WS 帧发给 dashboard。

| 维度 | 行为 |
| --- | --- |
| 模型解析 | `HAPPYCLAW_NATIVE_MODEL` → `agents.default_model` → `config.default_model` → `settings.active_model` → 首个可用模型；失效的 pin 自动回落 |
| 协议 | OpenAI 兼容（`/chat/completions`，含 DeepSeek/Ollama/vLLM 等）与 Anthropic（`/v1/messages`），均走 SSE |
| 工具 | 内置 `current_time`、`echo`；`requires_approval()` 的工具先发 `hitl_required`，10 分钟无回答按拒绝处理 |
| 历史 | 读 `thread_messages` 最近 40 条；`chat_ws` 已写入的当前用户消息不会重复追加 |
| 落库 | 仍由 `chat_ws` 写 user/assistant，pipeline 只读 |
| 错误码 | `AGENT_NO_MODEL`、`PROVIDER_AUTH_FAILED`、`PROVIDER_HTTP_ERROR`、`PROVIDER_UNREACHABLE`、`PROVIDER_STREAM_ERROR`、`TOOL_FAILED`、`HITL_EXPIRED` |
| usage 流 | `stream_options.include_usage` 默认关闭（严格兼容端点会 422），`extra_json.stream_usage=true` 可开启 |

范围仅限浏览器对话。IM、知识库检索、插件/技能、浏览器/桌面执行、PTY 与 ACME 仍在 Python 侧；
需要这些能力时继续用 `--pipeline sidecar`（默认值未改，可随时回退）。


---

## 5. 已知偏差（M1–M8 现状）

1. **单 owner**：`HAPPYCLAW_HOST` 之外不再支持多用户/群组管理面；群组可见性只在读取继承的旧库时生效，宿主不写 `resource_group_grant`。知识库 `visibility=groups` 因此等价于 `all`。
2. **知识库**：只做元数据与能力门控。文档上传 / 分块 / 向量检索 / OCR 仍在 Python 侧；`capability` 里 `deps_available` 反映的是宿主可见的磁盘门控（模型权重是否落盘），不代表 `fastembed` 可导入。
3. **HITL**：`approval_reply`（WS）与 `/chat/hitl/resume`（SSE）都会真正写回 sidecar（`id = approval_id`），并落 `settings` 审计行；超时靠 600 s 的轮询式清扫（`/pending`、`/resume`、WS 帧触发），没有后台定时器。返回 `done` 是因为后续 token 仍从原 turn 的 WS 流出，不在 resume 的 SSE 里。
4. **备份**：sqlite 归档格式与 Python 完全一致（`manifest.json` + `db/happyclaw.db` + `config/…` + `workspaces/<agent_id>/…`）。恢复用 sqlite backup API 覆盖主库后立即重跑迁移，并保留本机 `users` 与 `jwt_secret`；不做 `ownership_remap`（单 owner）。PG 归档以 `BACKUP_DRIVER_MISMATCH` 拒绝。
5. **TLS**：只提供"已签发证书的服务能力"（`<home>/ssl/{cert,key}.pem` 或 `fullchain/privkey`，可用 `HAPPYCLAW_TLS_CERT/KEY` 覆盖）。ACME 签发未接。
6. **插件**：工具设置里插件项不出现（Python 的 `plugin_manager` 在轮子里），但 `config.plugins` 会原样持久化，切回 Python 后仍生效。
7. **自动备份 / usage / providers / voice / self-update**：自动备份的设置读写与立即执行、usage 汇总已真实实现；usage 的 Excel 导出、providers 预设、voice、self-update 仍未挂，README 上表已登记；不做假数据。
8. `channels`（IM 通道健康）随连接注册表恒为空数组；`build`（dashboard 构建信息）恒为空对象。
9. **native 内核范围**：只做浏览器对话 + 两个安全内置工具；工具默认不需要审批（审批机制用
   `requires_approval()` 覆盖，已有单测）。历史仅取最近 40 条，未做 token 预算/摘要。
   `Cargo.lock` 固定了 `icu_* 2.0.x` 与 `idna_adapter 1.2.1`，以维持 1.85 MSRV；升级依赖时需重新核对。
10. **dashboard 兼容空态**：`WS /api/notifications/ws`（仅 ping/pong）、`GET /api/connector/pair/pending`、
    `GET /api/bao/tasks`、`GET /api/bridge/connections`、`GET /api/update/status|check` 已挂载，
    返回真实的空状态（配对、Bao 台账、桥接对端、自更新都由 Python 宿主负责），避免首屏因 404
    显示「无法连接本地服务」。
11. **首屏补齐的只读端点**：`GET /api/providers`、`/providers/resolved`、`/providers/active-model`
    （读同一张 `providers` 表，密钥只回掩码）、`GET|PATCH /api/preferences`（`users.locale` 落库，
    其余字段落 `settings` KV `prefs.<user_id>`）、`GET /api/plugins`、`GET /api/slash/commands`、
    `/api/filesystem/defaults`、`/api/voice/active`、`/api/connector-instances`、`/api/phone-access`、
    `/api/cron/settings`、`/api/channels/plugin-kinds`、`/api/browser/record-replay/status`、
    `/api/admin/{tls/status,backup/list|auto|status,observability/langfuse}`、
    `GET|PATCH /api/bao/settings`（KV `bao.settings.<user_id>`）、
    `GET /api/agents/{id}/{skills,subagents,channels,chat/welcome,history-migration/status}`
    （welcome 读 `agents.welcome_message`，其余为真实空目录集）、
    `GET /api/{storage-backends,experts/published}`、`GET /api/connector/{replies,devices}`、
    `GET /api/plugins/agents/{id}` 与 `/tools`、`GET /api/admin/usage/summary`（本宿主未记账，
    如实全零）、`PATCH /api/agents/{id}/session`（写 `sessions.thread_id` 完成会话重绑）。
    已知偏差：`reasoning`/`reasoning_config` 恒 `false`/`null`（Rust 无 reasoning 能力表），
    `preferred_model` 不做可用性校验，插件/marketplace/Bao 派发/ACME 仍属 Python 宿主。

12. **全量聚合（`crates/hc-api/src/routes/extra/`）**：为消除 dashboard 剩余 404，按域拆了 8 个模块，
    共约 150 条路由；每个模块自带 `#[cfg(test)]`，全部并入 `extra::router()` 后由 `lib.rs` 一次挂载：
    | 文件 | 覆盖 |
    | --- | --- |
    | `auth_users.rs` | MFA / passkey / OAuth / OIDC / LDAP 状态与配置、用户角色、邀请、用户组 |
    | `agent_ops.rs` | `/api/agent/*` 旧前缀（health/files/memory/用量/心跳/运行配置）、`agents/{id}` 的
      skill-packages、proactive-care、workspace/tree、files |
    | `memory_meta.rs` | portable sources、memory stats counts/growth、daily/strong 真实读盘、storage check |
    | `content_meta.rs` | experts hub、团队、项目与项目线程、Bao overview（真实 agent+threads 聚合）/chat |
    | `knowledge_models.rs` | embedding/ocr 选项、ONNX 目录与状态、Ollama、语音 provider/preset、搜索与
      决策/captcha/webauthn 设置 |
    | `plugins_connectors.rs` | 插件 market/DSH/UI capabilities、连接器目录与实例、dsh-compat inventory |
    | `admin_misc.rs` | 安全策略与 tool-guard、媒体生成、浏览器/桌面/ACP/device-link、config、
      版本、更新设置、技能包 |
    | `parity.rs` | 收尾缺口：`/admin/providers` 别名、tool-guard raw、weknora detect、desktop geometry、
      MBTI 静态题库（16 型/28 题）、SkillHub 空市场、`agents/{id}/workspace/file` 真实读盘、
      connector auth 400、`/admin/backup/*` 别名 |
    **空态原则**：本宿主没有的子系统（插件宿主、DSH、ONNX/Ollama、媒体生成、浏览器 harness、桌面桥、
    ACP、SkillHub 市场、技能包仓、MFA/SSO）一律返回真实的禁用/空结构，字段集合对齐 Python 实测响应；
    真实数据（providers、agents、threads、projects、记忆文件、备份归档、设备链路配置、MBTI 题库）
    照实读取。仍需 Python 的能力：`bao/route|dispatch`、插件装载、TLS 签发、自更新、passkey 登录流程。

13. **写面聚合（`extra/{agents,knowledge,market,admin}_writes.rs`）**：把 dashboard 会发起的
    POST/PUT/PATCH/DELETE 也补齐，共 143 条；分类原则是「能真写就真写，不能真写就明说」：

    | 文件 | 真实现 | 501 `HOST_NOT_IMPLEMENTED` |
    | --- | --- | --- |
    | `agents_writes.rs` | 记忆 strong/user 落盘、proactive-care 落表、技能包绑定/复制、cron run-now、发布专家 | 记忆维护/还原、内置专家安装、IM 通道二维码/机器人 |
    | `knowledge_writes.rs` | 文档 CRUD/重命名/移动/重建、文件夹、头像、feature/captcha/decision/webauthn/voice/ollama/onnx 配置、MBTI 应用与提交 | ONNX/Ollama 下载与试跑、OCR 远端、decision 试跑、laya 启停、携带密钥的 captcha/decision 写入 |
    | `market_writes.rs` | projects/teams/skill-packages 全 CRUD、技能文件增删改、连接器设备吊销 | 插件安装/重载、DSH 源与装载、SkillHub 安装、专家市场安装 |
    | `admin_writes.rs` | 备份自动策略与执行、安全策略、langfuse/媒体配置、语音 provider CRUD、update 设置、phone-access、ACP runner、user-groups CRUD | TLS 签发、tool-guard 规则写入/重置、连通性测试、自更新重启/升级、bridge 全部 15 条 |

    501 一律带具体原因，绝不 404、绝不假装成功；写入与读取共用同一把 `settings` 键，
    写完立即能从对应 GET 读回（`backup.auto`、`media_generation_config_v2`、`acp_runners:user:<id>`、
    `phone_access`、`proactive_care_config` 已对齐）。

14. **平台与 agent 配置写面（`extra/{platform,agent_config}_writes.rs`）**：覆盖页面级（非
    `api/modules`）调用的最后 62 条：
    | 文件 | 真实现 | 501 |
    | --- | --- | --- |
    | `platform_writes.rs` | admin providers CRUD（掩码不覆盖密钥）、storage-backends CRUD、
      filesystem roots/dirs/probe/mkdir/rename、audit-log、技能包单文件读取 | provider 连通性测试与
      模型发现、codex OAuth 设备流、storage 挂载树/探测、docker/bwrap 安装、`providers/presets` |
    | `agent_config_writes.rs` | agent channels CRUD（`agents.config_json.channels`）、agent skills
      CRUD（`<workspace>/skills/<name>/SKILL.md`）、workspace mention-index 扫描、workspace 文件写入 | 通道
      probe/test、cloud 全部 10 条 |

    `GET /api/agents/{id}/{skills,channels}` 已从占位空数组改为读真实数据（路由仍在 `lib.rs` 单点注册）。

15. **Python 路由表收尾（`extra/{agents,platform,content}_rest.rs`）**：把 Python `create_app()` 导出的
    565 条路由里 dashboard 未调用、但 Python 仍提供的最后 155 条补齐——本仓库**不再有「Python 有、Rust 404」的路径**：
    | 文件 | 条数 | 真实现 | 501 |
    | --- | --- | --- | --- |
    | `agents_rest.rs` | 65 | ACP 绑定、cron 单条、heartbeat、记忆 user/daily/extract-config、技能复制与启停、workspace upload/mkdir/move/download/glob/grep | 记忆引擎的 atoms/candidates/entities/episodes/journal/terminal 共 29 条、ZIP 归档与导出、文档转换、媒体预览、SkillHub 网络 |
    | `platform_rest.rs` | 40 | `/backup/*` 别名与真实 tar.gz 导出、admin overview/metrics、codex-oauth 清除、`auth/invite` 真 CRUD、device-link 截图与 today 配置写盘 | usage xlsx 导出、storage 下载、device-link 配对/命令/SSE、mcp agents、laya 安装、downloads |
    | `content_rest.rs` | 48 | 插件 ui/data 静态文件、专家模板与已发布头像、知识库文档 CRUD/上传/原件流、技能包头像/tree/download、MBTI 预览渲染、connector 配对查询 | 插件上传/市场安装、DSH 数据路由、专家安装、技能包 ZIP 导出、Bridge 详情、cloud、voice stt/tts |

    带参数后缀的 Python 路由（`.../atoms/{id}:deprecate`）在 axum 里改由同一段 `{atom_id}` + POST 解析后缀，
    URL 匹配与 Python 一致（实测 501，而非 404）。`/api/auth/invite/{code}` 的 POST 属 Python 已下线的
    多用户 catch-all，故不补。

---

<p align="center"><sub>happyclaw-rs · MIT · <a href="#1-当前状态矩阵">回到顶部 ↑</a> · <a href="../README_CN.md">HappyClaw</a></sub></p>






