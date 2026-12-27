# HappyClaw 全量 Rust 重写方案

> 适用仓库：`E:\HAPPYclaw\happyclaw-rs`（Rust 宿主，新仓库）
> 对照仓库：`E:\HAPPYclaw\HappyClaw`（Python 生产仓库，只读；包名 `happyclaw`）
> 本文只描述**阶段、工作项与验收标准**，不含任何工期估算。

---

## 0. 事实基线

方案中的所有判断基于以下已核实的事实（不引入推测数字）：

| 项目 | 事实 |
| --- | --- |
| 后端规模 | `src/happyclaw` 约 177,051 行 Python |
| 前端规模 | 前端 TS/TSX 约 242,948 行（React dashboard + DSH 相关） |
| 测试规模 | 658 个 `test_*.py` |
| 路由规模 | `api/routers` 下 64 个路由模块（62 个顶层模块 + `bao`/`browser`/`chat`/`connectors`/`desktop`/`mobile` 六个子包；`mobile` 子包已随 ADB 链路下线，仅剩 `__init__.py`） |
| 进程模型 | 单进程 FastAPI + uvicorn，默认端口 8088，默认绑定 `127.0.0.1` |
| 数据库 | SQLite（WAL）或 PostgreSQL；迁移成对（`NNN_*.sql` / `NNN_*.pg.sql`）到 031；版本水位表 `_schema_version(version INTEGER NOT NULL)`，单行 `UPDATE` |
| WebSocket | `/api/agents/{agent_id}/chat/ws` |
| 健康检查 | `api/routers/health.py`：`{ok, api_protocol, started_at, db, users_loaded, agents_running, channels, build}`，`API_PROTOCOL = 2` |
| home 目录 | `HAPPYCLAW_HOME`，默认 `~/.happyclaw` |
| 智能核心 | 四个 vendored Python 轮子：`happyclaw-harness`（LangGraph/LangChain）、`happyclaw-memory`、`happyclaw-gateway`（IM 协议）、`happyclaw-browser`（Chrome CDP）。**不在本仓库** |
| 插件兼容层 | Node/ESM 的 DSH 插件兼容层 |

---

## 1. 结论与边界

### 1.1 结论

**只做「Rust 宿主 + Python 智能核心旁路」的分阶段迁移，不做一次性等价重写。**

原因不是工作量，而是**能力可迁移性**：

1. **智能核心不在本仓库**。`happyclaw-harness`（LangGraph/LangChain 编排、middleware、tool 循环）、`happyclaw-memory`（记忆抽取与检索）、`happyclaw-gateway`（IM 协议）、`happyclaw-browser`（Chrome CDP）是 vendored 轮子，源码不在 `HappyClaw` 内。Rust 侧无法「对齐实现」，只能「调用」。任何声称「Rust 直接替换 LangGraph」的阶段计划都会在第一轮工具调用/HITL/中断恢复处失真。
2. **生态依赖不可平移**。provider SDK、文档解析（docx/pdf）、向量检索、IM 各平台 SDK、Playwright/CDP 补丁，Python/Node 生态成熟度远高于 Rust；重写等于重做上游。
3. **前端 24 万行不重写**。dashboard 与手机端只认 HTTP/WS 契约与 `API_PROTOCOL = 2`，因此 Rust 化必须先把**契约**固定住——这正是 M0 骨架的作用。
4. **可以真正收益的部分在宿主层**：进程/端口生命周期、认证与权限、SQLite/PG 访问与迁移、静态资源与上传、cron 调度壳、日志指标、Windows 安装与自更新、内存与冷启动。这些在 Python 里是「每台机器都要调优的运维成本」，在 Rust 里是可静态约束的工程成本。

因此策略是：**边界先 Rust 化，智能核保留 Python 旁路；每阶段都以「契约对等性测试」为唯一放行标准，且任一阶段可回滚到 Python 单进程。**

### 1.2 能力归属

| 能力 | 归属 | 理由 |
| --- | --- | --- |
| LangGraph 状态图、tool 循环、middleware、中断/HITL 恢复 | **永久 Python**（`happyclaw-harness`） | 状态机的语义与上游库版本强耦合；重写即分叉 |
| 记忆抽取 / 向量检索 / 记忆维护 | **永久 Python**（`happyclaw-memory`） | 与模型侧 embedding 强耦合 |
| IM 通道协议适配（各平台 SDK、媒体上传、回调验签） | **永久 Python**（`happyclaw-gateway`） | SDK 只存在于 Python/Node 生态 |
| Chrome CDP 控制、桌面/移动端自动化 | **永久 Python**（`happyclaw-browser`） | 依赖 CDP 与浏览器补丁，替换无收益 |
| DSH 插件兼容层（ESM 加载、npm 依赖解析） | **永久 Node** | 插件作者写的是 JS/TS |
| dashboard / 手机端 UI | **不重写** | 只消费契约 |
| HTTP/WS 边界、认证授权、CORS/TLS 终止 | **必须 Rust 化** | 安全面与并发面 |
| SQLite/PostgreSQL 访问、迁移执行、连接池 | **必须 Rust 化** | 单写者、事务边界、崩溃一致性 |
| 配置、路径布局、home 目录治理 | **必须 Rust 化** | 决定两边能打开同一个库 |
| 进程/端口/单实例锁、sidecar 监管、健康探测 | **必须 Rust 化** | 这是 Rust 取代 uvicorn 的核心收益 |
| cron 调度壳（触发、去重、投递） | **必须 Rust 化**（任务体仍回调 Python） | 调度可靠性 |
| 静态资源、上传落盘、SPA 兜底 | **必须 Rust 化** | 转发层无收益 |
| 备份归档、日志、指标、自更新、安装器 | **必须 Rust 化** | 分发包形态 |

### 1.3 硬边界

- **单一写者**：`happyclaw.db` 在任一时刻只能有一个进程写入。Rust 宿主是唯一写者；Python 侧若保留写能力，必须只以「被 sidecar 调用」的形式写，且写前从宿主取租约。
- **契约不可分叉**：路由路径、帧名、错误码、字段名以 Python 侧 `openapi.json` 与 WS 帧为准；Rust 侧不允许「顺手改名」。
- **schema 不可分叉**：Rust 侧不复刻 schema，不额外建表；迁移文件按字节复用上游 SQL（见 §5）。
- **无缝回滚**：任一阶段结束时，删除 Rust 二进制、改回 Python 启动命令即可继续工作，数据零迁移成本。

---

## 2. 目标架构

### 2.1 进程拓扑

```mermaid
flowchart LR
    subgraph Client
        UI[React dashboard]
        Phone[手机端 / 桌面壳]
        IMUser[IM 用户]
    end

    subgraph Host["hc (Rust 宿主)"]
        API["hc-api<br/>axum HTTP + WS"]
        AUTH["认证 / 权限 / CORS"]
        DBLAYER["hc-db<br/>SQLite · PostgreSQL"]
        SCHED["hc-cron<br/>调度壳"]
        SUP["sidecar 监管<br/>健康/重启/背压"]
        STATIC["静态资源<br/>dashboard 产物"]
    end

    subgraph Py["Python 旁路进程"]
        SC["sidecar 入口<br/>NDJSON over stdio"]
        HARNESS["happyclaw-harness<br/>LangGraph"]
        MEM["happyclaw-memory"]
        GW["happyclaw-gateway<br/>IM 协议"]
        BR["happyclaw-browser<br/>CDP"]
    end

    subgraph Node["Node 侧"]
        DSH["DSH 插件兼容层"]
    end

    SQLITE[("happyclaw.db<br/>SQLite WAL / PG")]
    HOME[("HAPPYCLAW_HOME<br/>logs · uploads · agents · skills")]

    UI --> API
    Phone --> API
    IMUser --> GW
    API --> AUTH --> DBLAYER --> SQLITE
    API --> SUP
    SUP <-->|"NDJSON"| SC
    SC --> HARNESS
    HARNESS --> MEM
    HARNESS --> BR
    GW --> HARNESS
    API --> STATIC
    API --> DSH
    SCHED --> DBLAYER
    SCHED --> SUP
    DBLAYER --> HOME
```

要点：

- 客户端**只与 Rust 宿主对话**；IM 回调用 Python 通道进程接收后，通过 sidecar 协议把 turn 交给宿主（M4 后逐步改为宿主接收）。
- 宿主是唯一 DB 写者；sidecar 需要持久化时通过协议帧请求宿主写。
- 同一 home 目录被三个进程读，只有一个写。

### 2.2 Turn 时序（M2 之后）

```mermaid
sequenceDiagram
    participant C as 客户端
    participant H as hc-api
    participant P as TurnPipeline
    participant S as Python sidecar

    C->>H: WS {"type":"user_turn","text":"..."}
    H->>P: start_turn(UserTurn)
    P->>S: {"type":"request", id, agent_id, thread_id, text, ...}
    S-->>P: {"type":"response", id, ok:true, phase:"started"}
    loop 每个产出单元
        S-->>P: {"type":"chunk", id, seq, kind:"text", delta:"..."}
        P-->>H: Chunk::Delta
        H-->>C: {"type":"assistant_delta","text":"..."}
    end
    opt 需要人工确认
        S-->>P: chunk kind:"approval_request"
        P-->>H: Chunk::Approval
        H-->>C: {"type":"approval_request", ...}
        C->>H: {"type":"approval_reply", ...}
        H->>S: {"type":"request", id: approval_id, text: 选项}
    end
    S-->>P: {"type":"response", id, ok:true, phase:"finished"}
    H-->>C: {"type":"done"}
```

### 2.3 crate 职责表

**已存在（M0）**

| crate | 职责 | 不做什么 |
| --- | --- | --- |
| `hc-core` | `Config`（`HAPPYCLAW_HOME`/端口/绑定/日志级别，`config.json` + env 覆盖）、`PathLayout`（home/db/logs/config）、统一 `Error`（稳定 error code）、ULID、epoch 秒 | 不碰 HTTP、不碰 SQL |
| `hc-db` | 打开/创建 `<home>/happyclaw.db`、WAL、内嵌最小 schema、`list_agents` 等读取；后续承接迁移执行器与 PostgreSQL | 不生成 SQL 字符串给路由层、不知道业务语义 |
| `hc-gateway` | `TurnPipeline` trait、`Chunk`/`UserTurn`/`PipelineError`、`EchoProcessor`、`SidecarProcessor` 与 NDJSON 帧类型 | 不认识 axum，不知道 WS 帧名 |
| `hc-api` | axum 路由、WS 帧编解码、请求日志、`AppState` | 不含业务规则（业务在管线或仓储） |
| `hc-cli` | 二进制 `hc`：`run`、`doctor` | 不实现业务 |

**规划中（逐里程碑引入，避免一次性铺 20 个空 crate）**

| crate | 职责 | 引入里程碑 |
| --- | --- | --- |
| `hc-auth` | 访问令牌、设备凭据、登录限流、权限位判定 | M1 |
| `hc-migrate` | 迁移执行器：成对 SQL 文件、`_schema_version`、PG 方言 | M1 |
| `hc-sidecar` | 旁路进程监管（spawn/健康/重启/背压/帧解析），从 `hc-gateway` 拆出 | M2 |
| `hc-chat` | thread/message 仓储、历史分页、SSE、trajectory | M3 |
| `hc-files` | 上传、附件、头像、SPA 静态托管与下载 | M3 |
| `hc-channels` | IM 通道注册表、健康上报、connectors/MCP、bridge、bao | M4 |
| `hc-cron` | 调度壳：cron 表达式、去重、投递、失败重试 | M4 |
| `hc-tools` | 工具面网关：browser/desktop/terminal/filesystem 的调用代理与权限校验 | M5 |
| `hc-knowledge` | 知识库/搜索的元数据与索引表（文件内容仍由 Python 读取向量库） | M5 |
| `hc-skills` | 技能包/市场/插件清单（含 DSH 清单透传） | M5 |
| `hc-ops` | 备份归档、TLS/ACME、自更新、指标与用量 | M6 |

---

## 3. Python 模块 → Rust crate 映射表

### 3.1 基础设施

| Python（`src/happyclaw/...`） | 关键内容 | Rust 目标 | 里程碑 |
| --- | --- | --- | --- |
| `config.py` | `HappyClawConfig`、`DatabaseConfig`、`TlsConfig`、`BackupConfig`、env 覆盖、`env_bind_overrides()` | `hc-core::config`（M0 已覆盖 bind/port/log/db 路径；`tls`/`backup`/`capabilities` 段后续补齐） | M0 → M1 |
| `infra/utils/paths.py` | `PathLayout`：`root`/`db`/`logs`/`config`/`users`/`agents`/`projects`/`sessions`/`market`/`ssl`/`backups`… | `hc-core::paths`（M0 只做 root/db/logs/config，其余随功能补齐） | M0 → M3 |
| `infra/errors.py` | `ErrorCode` 枚举、`HappyClawError` | `hc-core::error` + `hc-api::ApiError`（code 字符串对等） | M0 → M1 |
| `infra/db/factory.py`、`pool.py`、`lease.py`、`probe.py`、`rebind.py`、`file_store.py` | 连接池、方言选择、单实例租约、连通性探测、运行期换库、文件存储 | `hc-db`（M0：SQLite + Mutex 连接；M1：连接池 + 租约 + probe；M7：PG） | M0 → M7 |
| `infra/db/migrate/*`（`runner.py`/`steps.py`/`legacy.py`/`threads.py`/`single_user.py`） | 顺序应用 `NNN_*.sql`，随版本执行 Python 侧的「幂等修补」，写 `_schema_version` | `hc-migrate`：SQL 文件字节复用；Python 修补步骤以「宿主调用 sidecar 迁移入口」实现，保证只有一套语义 | M1 |
| `infra/db/migrations/001…031`（62 个 SQL 文件，成对） | schema 真源 | **只读复用**，不复制修改；见 §5 | M1 |
| `infra/server.py` | `HappyClawServer` 生命周期、`_started_at`、服务装配 | `hc-cli::run` + `hc-api::build_router` + `AppState` | M0 部分 / M1 完整 |
| `infra/selfcheck.py`、`metrics.py` | 启动自检、指标 | `hc doctor` + `hc-ops` | M0 部分 / M6 |
| `infra/utils/build_info.py` | dashboard 构建信息（commit / 构建时间 / index.html sha256） | `hc-ops`（`build` 字段填充，M0 为空对象） | M3 |
| `launch.py`、`__main__.py` | 启动入口与参数 | `hc run`（`--host/--port`），保留 Python 入口不动 | M0 |

### 3.2 `api/routers`（64 个模块，按资源分组）

| 资源组 | Python 模块 | 主要路径（前缀） | Rust 目标 crate | 里程碑 |
| --- | --- | --- | --- | --- |
| 健康与运行时 | `health`、`runtime`、`observability` | `/api/health`、`/api/health/selfcheck`、`/api/runtime` | `hc-api`（health 已实现）、`hc-ops` | M0 / M6 |
| 初始化与设置 | `setup`、`settings`、`preferences`、`i18n` | `/api/setup/*`、`/api/settings`、`/api/preferences`、`/api/i18n` | `hc-api` + `hc-core` | M0（status）/ M1 |
| 认证与安全 | `auth`、`auth_device`、`security`、`phone_access`、`device_link`、`tls` | `/api/auth/*`、`/api/security/*`、`/api/phone-access`、`/api/device-link/*`、`/api/tls/*` | `hc-auth`（tls 归 `hc-ops`） | M1 / M6 |
| 用户与权限 | `users`、`user_groups`、`user_avatars`、`admin` | `/api/users/{id}/avatar`（其余多用户面已退役，返回 404）、`/api/admin/*` | `hc-auth` + `hc-files` | M1 |
| 智能体 | `agents`、`agent_files`、`agent_tools`、`agent_mcp`、`experts`、`subagents`、`teams`、`mbti`、`acp`、`internal_mcp` | `/api/agents/*`、`/api/agent-mcp/*`、`/api/experts/*`、`/api/teams/*`、`/api/acp/*` | `hc-agents`（agents 读已在 M0）、`hc-tools`（工具/MCP 清单） | M1 → M5 |
| 会话 | `chat`（`routes.py`/`ws.py`/`history.py`/`sse.py`/`turn.py`/`serialize.py`/`models.py`/`notify_ws.py`/`trajectory.py`）、`slash`、`decision`、`text_assist` | `/api/agents/{id}/chat/ws`、`/api/agents/{id}/chat/*`、`/api/slash/*`、`/api/decision/*` | `hc-chat`（WS 帧编解码留在 `hc-api`） | M0（WS 骨架）/ M3 |
| 通道与桥 | `channels`、`connector`、`connectors`（`catalog`/`instances`/`oauth`/`custom_mcp`/`cli_auth`）、`bridge`、`bao`（`routes_chat`/`routes_dispatch`/`routes_overview`/`routes_routing`/`routes_tasks`/`snapshot`）、`proactive_care` | `/api/channels/*`、`/api/connectors/*`、`/api/bridge/*`、`/api/bao/*`、`/api/proactive-care/*` | `hc-channels`（协议适配留在 Python） | M4 |
| 调度与运维 | `cron`、`backup`、`update`、`update_store`、`cloud`、`storage_backends` | `/api/cron/*`、`/api/backup/*`、`/api/update/*`、`/api/cloud/*`、`/api/storage-backends/*` | `hc-cron` / `hc-ops` | M4 / M6 |
| 模型与媒体 | `providers`、`ollama_models`、`ollama_download_store`、`onnx_models`、`voice`、`media_generation` | `/api/providers/*`、`/api/ollama/*`、`/api/onnx/*`、`/api/voice/*`、`/api/media/*` | `hc-models`（provider 预设与探测；推理仍走 Python） | M6 |
| 记忆与知识 | `memory`、`memory_portable`、`memory_storage`、`knowledge_bases`、`search` | `/api/memory/*`、`/api/knowledge-bases/*`、`/api/search` | `hc-knowledge`（元数据与检索编排；向量库由 Python 持有） | M5 |
| 技能与市场 | `skills`、`skill_packages`、`plugins`、`dsh_compat` | `/api/skills/*`、`/api/skill-packages/*`、`/api/plugins/*`、`/api/dsh/*` | `hc-skills` | M5 |
| 工具面 | `browser`（`stream`/`env`/`harness`/`record_replay`/`uninstall`）、`desktop`（`install`/`settings`/`status`/`stream`/`uninstall`）、`mobile`（已下线）、`terminal` | `/api/browser/*`、`/api/desktop/*`、`/api/terminal/*` | `hc-tools`（流事件转发 + 权限闸门） | M5 |
| 文件与工作区 | `uploads`、`filesystem`、`workspace`、`envs`、`projects` | `/api/uploads/*`、`/api/filesystem/*`、`/api/workspace/*`、`/api/envs/*`、`/api/projects/*` | `hc-files` | M3 |
| 用量 | `usage` | `/api/usage/*` | `hc-ops` | M6 |

### 3.3 其他

| Python / Node | 说明 | Rust 目标 | 里程碑 |
| --- | --- | --- | --- |
| `infra/agents/manager.py`、`pool.py`、`crud.py`、`lifecycle.py`、`reload.py`、`session_scope.py`、`store_reclaim.py`、`workspace_config.py`、`access.py`、`reads.py` | agent 生命周期与运行池（每个 harness 实例 ~150–250MB RSS） | `hc-agents`：注册表与**进程**生命周期（sidecar 子进程池）在 Rust；harness 实例本体在 Python | M1 / M2 |
| `infra/gateway/process` | 通道进程管理（spawn/重启/健康） | `hc-channels` + `hc-sidecar` 监管逻辑复用 | M4 |
| `infra/gateway/channels`、`hitl`、`steer`、`slash`、`media`、`ws`、`threads.py`、`history_backfill.py`、`plugin_channels.py` | IM 协议层、HITL、流式转发 | **永久 Python**；宿主只收发帧 | M4（边界） |
| `infra/cron/*`（`manager.py`、`trigger.py`、`delivery.py`、`job.py`、`task_type.py`、`tools.py`） | 定时任务 | `hc-cron` 调度壳；任务体回调 sidecar | M4 |
| `infra/connectors/*`、`infra/agent_mcp/*` | 连接器与 MCP | `hc-channels`（实例与凭据元数据）+ Python 客户端 | M4 |
| `infra/bridge/*`、`api/bridge_peer.py` | 桥接对端 | `hc-channels`（对端握手与鉴权） | M4 |
| `infra/market/*`、`infra/skills/*` | 市场与技能包 | `hc-skills` | M5 |
| `infra/knowledge/*`、`infra/search/*`、`infra/memory/*` | 知识库/检索/记忆 | `hc-knowledge`（元数据）+ Python（内容与向量） | M5 |
| `infra/dsh/*` | DSH 工具与插件 | **永久 Node**；宿主只做清单与静态目录 | M5 |
| `infra/i18n/*` + `i18n/*.json` | 文案 | `hc-core::i18n`（M1 只读加载 JSON，返回与 Python 一致的 `Accept-Language` 行为） | M1 |
| `infra/control`、`infra/desktop.py`、`infra/backend` | 桌面控制、后端沙箱 | `hc-tools` | M5 |
| `infra/users/*`、`infra/auth/*`、`infra/crypto/*` | 用户、认证、加密 | `hc-auth` | M1 |
| `infra/migration/*`、`infra/backup/*`、`infra/usage/*`、`infra/voice/*`、`infra/projects/*`、`infra/history/*` | 数据迁移、备份、用量、语音、项目、历史 | `hc-ops` / `hc-chat` / `hc-files` | M3–M6 |
| `cli/main.py`、`cli/registry.py`、`cli/commands/*`、`cli/repl/*` | 命令行 | `hc`（`run`/`doctor`，M0）→ 逐步并入子命令；Python CLI 保留一个过渡期 | M0 → M7 |
| `dashboard/`（TS/TSX）、`desktop/`、`site/` | 前端与桌面壳 | **不重写**；Rust 托管静态产物（M3） | M3 |

---

## 4. 旁路协议规范

协议的第一份可执行定义在 `crates/hc-gateway/src/sidecar.rs`（`SidecarFrame` 及模块注释），本节是规范正文。**NDJSON over stdio**：一行一个 UTF-8 JSON 对象，`stdout` 只放协议帧，`stderr` 只放人类日志（宿主永不解析）。

### 4.1 帧类型

| 帧 | 方向 | 语义 |
| --- | --- | --- |
| `request` | 宿主 → sidecar；HITL 时 sidecar → 宿主 | 开始一个 turn；或回答一次审批 |
| `response` | sidecar → 宿主；HITL 时宿主 → sidecar | `phase:"started"` 受理，`phase:"finished"` 终止（`ok:false` 附 `error`） |
| `chunk` | sidecar → 宿主 | 一个有序输出单元，`seq` 在单个 `id` 内单调递增 |
| `cancel` | 宿主 → sidecar | 尽力中止某个 `id` |

### 4.2 字段

`request`
| 字段 | 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `type` | `"request"` | 是 | 帧类型 |
| `id` | string(ULID) | 是 | 单次 turn 的关联 id；HITL 回复时等于 `approval_id` |
| `agent_id` | string | 是 | 智能体 id |
| `thread_id` | string \| null | 否 | 会话 id；空表示新建 |
| `text` | string | 是 | 用户文本（HITL 回复时为所选选项） |
| `conversation` | `[{role, content}]` | 否 | 宿主已落库的上下文（宿主是历史真源） |
| `tools` | string[] | 否 | 本 turn 可用工具清单 |
| `model` | string \| null | 否 | 覆盖默认模型 |
| `deadline_ms` | number \| null | 否 | 两个相邻帧之间的最长静默 |

`response`
| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 关联 id |
| `ok` | bool | 受理/成功为 true |
| `phase` | `"started"` \| `"finished"` | 生命周期点 |
| `error` | `{code, message}` \| 省略 | `ok:false` 时必填 |

`chunk`
| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 关联 id |
| `seq` | number | 从 0 起，单调递增，缺口即协议错误 |
| `kind` | `text` \| `thinking` \| `tool_call` \| `approval_request` | 输出类别 |
| `delta` | string \| 省略 | `text`/`thinking`/`tool_call` 的负载（`tool_call` 为人类可读摘要） |
| `approval` | `{approval_id, question, options[], default_option}` \| 省略 | `kind="approval_request"` 时必填 |

`cancel`
| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `id` | string | 要取消的 turn |
| `reason` | string \| 省略 | `user` / `shutdown` / `timeout` |

### 4.3 背压

- 宿主按行读取 `stdout`，写入容量 N 的有界通道后交给 WS writer。
- 通道满时宿主**停止读取** `stdout`；sidecar 的 `write()` 阻塞，从而反向限速。因此 sidecar 的实现约束是：不得在写 `stdout` 的线程上同步等待宿主输入，不得无界缓冲。
- `seq` 缺口、行超长（> 8 MiB）、非法 JSON 一律按 `SIDECAR_PROTOCOL_ERROR` 终止该 turn 并杀掉进程（协议不可恢复）。

### 4.4 取消

- 宿主在 WS 断开、用户显式 `cancel`、或超过 `deadline_ms` 时发 `cancel`。
- 宿主**不等待**确认：立即释放读取端并把该 turn 标记为 `CANCELLED`。
- sidecar 收到 `cancel` 后应在有限步内停止产出，并以 `response{phase:"finished", ok:false, error:{code:"CANCELLED"}}` 收尾（该帧可被丢弃）。

### 4.5 HITL 审批

1. sidecar → 宿主：`chunk{kind:"approval_request", approval:{approval_id, question, options, default_option}}`。
2. 宿主 → 客户端：WS `{"type":"approval_request", …}`，并把 turn 状态置为 `waiting_approval`。
3. 客户端 → 宿主：`{"type":"approval_reply","approval_id":…,"choice":…}`。
4. 宿主 → sidecar：`request{id: approval_id, text: 选项, agent_id, thread_id}`。
5. sidecar → 宿主：`response{id: approval_id, ok:true, phase:"finished"}`，原 turn 继续产出 `chunk`。
6. 超时（默认 10 分钟，可配置）：宿主按 `default_option` 自动回复并在 UI 标注「已按默认值处理」；无 `default_option` 时以 `CANCELLED` 结束。

### 4.6 错误码

| code | 触发方 | 含义 | 宿主行为 |
| --- | --- | --- | --- |
| `SIDECAR_NOT_IMPLEMENTED` | 宿主 | 本次构建未接入旁路（**M0 的实际状态**） | 回 `error` 帧 + `done`，连接保持 |
| `SIDECAR_UNAVAILABLE` | 宿主 | 进程缺失/崩溃/未完成握手 | 重试预算内重启；超出则对所有 turn 快速失败 |
| `SIDECAR_PROTOCOL_ERROR` | 宿主 | 非法 JSON、未知 `type`、`seq` 乱序、行超长 | 杀掉进程并重启，当前 turn 失败 |
| `SIDECAR_TIMEOUT` | 宿主 | 超过 `deadline_ms` 无帧 | 发 `cancel`，turn 失败 |
| `CANCELLED` | 任一方 | 用户/宿主中止 | 静默收尾 |
| `PROVIDER_*` | sidecar | 上游模型错误，原样透传 | 透传给客户端 `error_code` |

客户端可见的 `error` 帧形如 `{"type":"error","message":"…","error_code":"SIDECAR_NOT_IMPLEMENTED"}`。

### 4.7 超时

| 阶段 | 默认 | 行为 |
| --- | --- | --- |
| 进程启动握手 | 30 s | 未收到 `__ready__` 的 `started` 帧即杀掉重试 |
| 单 turn 首帧 | `deadline_ms`（建议 120 s） | 超时即 `SIDECAR_TIMEOUT` |
| 帧间静默 | `deadline_ms` | 同上 |
| HITL 等待 | 600 s | 按 `default_option` 自动回复 |
| 关闭 | 5 s | `SIGTERM`/`CTRL_BREAK` 后强杀，避免残留进程 |

### 4.8 重启与健康探测

- **一宿主一进程**：sidecar 常驻（非每 turn 一个），进程数与 agent 运行池上限解耦。
- **崩溃恢复**：指数退避重启 1 s → 2 s → 4 s → … → 30 s 封顶，最多 5 次；启动成功后计数清零。期间新 turn 立刻得到 `SIDECAR_UNAVAILABLE`，不排队。
- **健康探测**：`hc doctor` 用 `--health` 参数拉起 sidecar，要求 5 s 内以退出码 0 结束并打印一行 `{"ok":true}`；失败时 `doctor` 打印退出码与 `stderr` 尾部。
- **协议版本**：握手帧带 `"protocol":1`；宿主只接受 `1.x`，不匹配时以 `SIDECAR_PROTOCOL_ERROR` 拒绝并提示升级。
- **优雅停机**：宿主先停止接受新 turn，向在途 turn 发 `cancel{reason:"shutdown"}`，等待 5 s 或全部收尾，然后关闭 stdin 并回收进程。

---

## 5. 数据兼容

### 5.1 原则

1. **schema 真源在 `HappyClaw/src/happyclaw/infra/db/migrations`**。Rust 侧不写自己的建表语句树，不 fork schema。
2. **单一写者**：宿主独占写连接；sidecar 通过协议请求写入。
3. **可回滚**：任一时刻把 Rust 二进制删掉、用 Python 启动，数据库必须仍能打开并工作。

### 5.2 现状（M0）

`crates/hc-db/src/schema.rs` 只建 3 张表：`agents`、`threads`、`thread_messages`，列名/类型/索引名与 `001_initial.sql`、`010_thread_message_projection.sql` 一致，**裁掉了列**，并去掉了指向未创建表 `users` 的外键。这是「最小可运行」而不是「新 schema」：缺的列与约束由上游迁移补齐，不产生分叉。

### 5.3 迁移执行策略（M1）

1. **文件字节复用**：`hc-migrate` 在构建期把 `migrations/NNN_*.sql` 与 `NNN_*.pg.sql` 逐字节复制到 `happyclaw-rs/data/migrations/`，同时记录每个文件的 sha256。CI 任务比对复制物与 `HappyClaw` 源文件的 sha256，不一致即失败——保证「不是分叉，是镜像」。
2. **版本水位**：读写同一张 `_schema_version(version INTEGER NOT NULL)` 单行表，`UPDATE _schema_version SET version = ?`。禁止使用 `PRAGMA user_version` 或另建 `schema_migrations`。
3. **执行顺序**：按版本号升序；SQLite 先跑 `NNN_*.sql`，PostgreSQL 先跑 `NNN_*.pg.sql`，随后执行与 Python 完全一致的**幂等修补步骤**（`_ensure_column` 等）——修补步骤只有一份实现：宿主调用 sidecar 的迁移入口，Python 仍是唯一语义来源。
4. **事务与失败**：每个版本一个事务；DDL 失败即回滚并不推进水位。SQLite 使用 WAL + `busy_timeout`（M0 已设 5 s）；迁移期间禁止其它写入连接（宿主持有迁移锁）。
5. **启动顺序**：`hc run` → 打开库 → 读水位 → 若落后则先起 sidecar 迁移 → 迁移成功后**才**监听端口，避免旧 schema 对外服务。
6. **只升不降**：检测到水位高于本二进制支持的最高版本时拒绝启动，并给出与 `BACKUP_SCHEMA_INCOMPATIBLE` 语义一致的错误，而不是「尽力打开」。
7. **备份/恢复**：归档包含库文件与水位；跨引擎（SQLite ↔ PostgreSQL）不互恢，与 Python 现有行为一致。

### 5.4 兼容性校验（每个里程碑必跑）

- `hc db-schema-diff`（M1 新增子命令）：在 Python 迁移后的库副本上比对 `sqlite_master`（表、列、索引、触发器）与 Rust 迁移结果，输出差异为空。
- 用 Python 生成的 home 目录直接启动 `hc run`：health `db:true`、`agents` 与 Python 一致、写入后 Python 仍能读。
- 反向：用 Rust 生成的库启动 Python 服务，`GET /api/health` 正常且迁移可继续推进。

### 5.5 PostgreSQL（M7）

- 同一套成对文件中的 `.pg.sql`；连接串沿用 `HAPPYCLAW_DATABASE_*` 与 `HAPPYCLAW_DATABASE_URL`（含 `postgresql://` scheme 校验）。
- 访问层以 trait 抽象（`ControlPlane`），SQLite 与 PG 各一实现；M0 的 `Db` 即 SQLite 实现。
- PG 上不承诺 SQLite 的 `PRAGMA` 语义；WAL 等价物为默认 MVCC，`busy_timeout` 等价物为语句超时。

---

## 6. 里程碑

每个里程碑的放行条件是三件事同时成立：**范围清单关闭**、**验收标准可复现**、**对等性测试通过**。

### M0 — 骨架与边界固化（本仓库，已完成）

**范围**
- Cargo workspace：`hc-core`、`hc-db`、`hc-gateway`、`hc-api`、`hc-cli`。
- 配置/路径/错误/ULID/时间戳；SQLite 打开 + WAL + 最小 schema + `list_agents`。
- `TurnPipeline` trait、`EchoProcessor`、`SidecarProcessor` 占位（`SIDECAR_NOT_IMPLEMENTED`）与旁路帧类型。
- `GET /api/health`、`GET /api/setup/status`、`GET /api/agents`、`WS /api/agents/{agent_id}/chat/ws`。
- `hc run --host/--port`、`hc doctor`；tracing 启动与请求日志。

**验收标准**
- `cargo fmt --check`、`cargo build`、`cargo test` 全绿。
- `hc run --port 18088` 后 `GET /api/health` 返回 `ok:true`、`api_protocol:2`、`channels:[]`、`build:{}`。
- `GET /api/setup/status` 返回 `{"needs_setup":false,"database_bound":true}`。
- WS 发 `{"type":"user_turn","text":"…"}` 收到 `assistant_delta` 序列与 `done`；未知类型收到 `error`。
- `hc doctor` 打印 home/db/版本，且不修改 `HappyClaw`。

**对等性测试**
- health 字段集（8 个键）与 `api/routers/health.py` 逐键比对（已由 `crates/hc-api/tests/health_contract.rs` 覆盖）。
- setup/status 两个键与任务口径一致；agents 列表字段名与 `agents` 表列名一致。

### M1 — 控制平面

**范围**
- `hc-migrate`：031 对文件镜像 + `_schema_version` 水位 + 迁移锁 + `db-schema-diff`。
- `hc-db` 完整 schema（`users`/`providers`/`connectors`/… 交给迁移），连接池与租约。
- `hc-auth`：访问令牌、设备凭据、登录限流（`login_max_attempts`/`login_lockout_seconds`）、权限位；`require_setup_password` 语义。
- 路由组：初始化与设置（`setup`/`settings`/`preferences`/`i18n`）、用户与权限（含退役面的 404 语义）、`agents` 读写与 `agent_files`、`runtime`、`health/selfcheck`。
- i18n：加载 `i18n/*.json`，`Accept-Language` 协商结果与 Python 一致。

**验收标准**
- 用 Python 生成的 home 直接启动，`db-schema-diff` 为空。
- 未授权请求的 401/403 行为与 Python 逐条一致（含 `error_code`）。
- `GET /api/agents` 返回数组形态（与 Python 对齐），旧字段 `state`/`setup_hint`/`is_owner` 保留。
- 迁移失败时端口未监听，进程退出码非 0。

**对等性测试**
- 以 Python `openapi.json` 为基准的契约测试：M1 覆盖的每个路径，方法/参数/响应 schema 差异为空（`tests/contract/*.rs` 读取 `openapi` 快照）。
- 权限矩阵表驱动测试（角色 × 权限 × 路径），两侧同表同结果。

### M2 — 旁路协议落地

**范围**
- `hc-sidecar`：spawn、握手、NDJSON 读写、背压、`seq` 校验、取消、超时、退避重启、优雅停机、僵尸回收。
- `SidecarProcessor` 真实实现：`Chunk::Delta/Thinking/ToolCall/Approval` 映射到 WS 帧。
- 进程池：按 `project_runtime_max_instances` / `project_runtime_per_agent` / `project_runtime_queue_timeout_s` 约束并发。
- `hc doctor` 增加 sidecar 健康探测。

**验收标准**
- 同一输入在两套宿主上产生**逐帧相同**的 WS 输出（除时间戳/ID）。
- 杀掉 sidecar 子进程：在途 turn 得到 `SIDECAR_UNAVAILABLE`，重启后新 turn 正常，宿主不退出。
- 慢客户端（故意不读）导致内存不增长（背压生效，进程 RSS 有上界）。
- `cancel` 后 5 s 内无新帧产出。

**对等性测试**
- 录制/回放：对 Python 侧 20 条代表性会话（纯文本、多工具、HITL、错误、超长输出）录 WS 帧序列，Rust 宿主回放比对。
- 帧名集合比对：`user_turn`/`assistant_delta`/`done`/`error`/`pong`/`turn_status`/`turn.busy`/`steer.discarded`/`subscribe`/`cancel`。
- 崩溃注入测试：`SIGKILL` 子进程、写非法行、`seq` 跳号、行超长。

### M3 — 会话面

**范围**
- `hc-chat`：thread CRUD、`thread_messages` 投影读写、历史分页、trajectory、SSE `chat/*` 路由组。
- WS 补齐 `subscribe`/`cancel`/`turn_status`/`turn.busy`/`steer.discarded`。
- `hc-files`：上传（`max_upload_mb` 边界）、附件、头像、project/session 工作区、SPA 静态托管与 history 兜底。
- `build` 字段：dashboard commit/构建时间/`index.html` sha256。

**验收标准**
- dashboard 在 Rust 宿主下完成：登录 → 列表 → 发消息 → 流式 → 刷新历史。
- 历史分页（`limit`/`before`）返回的行与 Python 逐字段一致。
- 上传超限返回与 Python 相同的错误码与状态码。
- 静态资源 404 兜底到 SPA，`/api/*` 未命中返回 JSON 404 而非 HTML。

**对等性测试**
- 历史/序列化 golden 文件对比（同一库、同一 thread，两侧 JSON 深度相等）。
- 上行帧穷举：`subscribe`/`cancel`/`ping`/裸文本/非法 JSON 的行为矩阵。

### M4 — 通道与调度

**范围**
- `hc-channels`：通道注册表与健康（填充 health 的 `channels` 数组）、`connectors`/MCP 实例与凭据元数据、`bridge` 对端握手、`bao` 路由组。
- `hc-cron`：cron 解析、去重、投递、失败重试；任务体回调 sidecar。
- `gateway/process` 的进程监管复用 `hc-sidecar`。

**验收标准**
- `channels` 非空且字段与 Python 一致（含 `last_error`/`connected` 语义）。
- cron 任务在同一时间点只触发一次（多进程/重启后测试）。
- IM 消息经 Python 通道进入后，产生的 thread/message 行与 Python 单进程完全一致。

**对等性测试**
- 影子模式：同一套 IM 回调流量同时投给 Python 与 Rust 宿主，比对库内新增行与 WS 帧。
- cron 表达式边界用例表（`@daily`、`*/5 * * * *`、时区 `Asia/Shanghai`）。

### M5 — 工具面

**范围**
- `hc-tools`：browser/desktop/terminal/filesystem/envs 的调用代理、流事件转发、工具白名单与安全策略（`security/tool_guard` 规则文件读取）。
- `hc-skills`：技能包、市场、插件清单、`dsh_compat` 清单透传。
- `hc-knowledge`：知识库与搜索的元数据、检索编排。
- HITL 审批在工具面上的完整闭环（危险命令、浏览器外发、文件删除）。

**验收标准**
- 工具清单（`agent_tools`）与 Python 返回一致（名称、schema、权限要求）。
- 危险命令触发审批，未审批不执行；审批超时按默认值处理且留痕。
- 技能包安装/卸载后目录布局与 `PathLayout` 约定一致。

**对等性测试**
- 工具调用录放：同一提示词下工具调用序列一致（名称 + 参数顺序无关比较）。
- 权限矩阵扩展：工具 × 角色 × 结果。
- 目录布局测试：安装/卸载后 `~/.happyclaw` 快照树对比。

### M6 — 运维面

**范围**
- `hc-ops`：备份归档（`backup.include_*` 语义、保留份数、调度）、TLS/ACME、自更新、`usage`、`observability`、`providers` 预设与探测、`voice`/`media_generation`。
- `health/selfcheck` 中文摘要与 Python 对齐。

**验收标准**
- 备份归档在两侧可互换恢复；跨引擎恢复被拒绝且错误码一致。
- TLS 开启后 HTTPS 可用，证书目录为 `~/.happyclaw/ssl`。
- `selfcheck` 返回结构（数据库/目录/凭据打码/磁盘）与 Python 一致。

**对等性测试**
- 备份→恢复→两侧启动的端到端测试。
- 错误码全表比对（`ErrorCode` 枚举 × i18n 文案）。

### M7 — 收敛与切流

**范围**
- PostgreSQL 双栈；`ControlPlane` trait 双实现。
- 默认宿主切换：打包形态里 `hc` 成为默认入口，Python 仅以 sidecar 形态存在（harness/memory/gateway/browser）。
- 打包与体积治理：Windows 安装器、二进制裁剪、sidecar 依赖（Python 运行时）声明与校验。
- 658 个 pytest 的映射收敛（见 §8），遗留项显式登记。
- 回滚开关：`HAPPYCLAW_HOST=python|rust`。

**验收标准**
- SQLite 与 PostgreSQL 两条链路各自跑通全部 e2e。
- 全新机器：安装 → 首次启动 → 发消息 → 重启，全程无需手工步骤。
- 切回 Python 宿主后数据无需迁移。
- 安装包体积有明确预算并被 CI 断言。

**对等性测试**
- 全量契约测试（`openapi.json` 零差异）。
- e2e 双宿主对照跑（`e2e-runtime` 场景集）。
- 长稳：连续 turn、并发 turn、sidecar 反复重启下无泄漏、无孤儿进程。

---

## 7. 非目标与风险清单

### 7.1 非目标

- 不重写 React dashboard、桌面壳、手机端 UI。
- 不重写 DSH 插件兼容层（Node/ESM 保留）。
- 不重写四个 vendored Python 轮子的内部实现。
- 不追求「一个二进制零依赖」：Python 运行时仍是硬依赖，只把宿主从 Python 里拿出来。
- 不做数据库格式革新：不新增自有表、不改 `_schema_version` 语义、不引入 ORM 迁移 DSL。
- 不做多租户/云托管形态的架构改造（现有单用户模型不变）。

### 7.2 风险清单

| 风险 | 触发点 | 影响 | 缓解 |
| --- | --- | --- | --- |
| **LangGraph 状态兼容** | M2 | 中断后恢复、checkpoint 在两侧不一致导致会话「失忆」或重复执行工具 | checkpoint 由 Python 独占持有；宿主不解析、不缓存、不改写；恢复入口只在 sidecar；对等测试用长会话（>50 turn + 中断）验证 |
| **流式帧对齐** | M2、M3 | 客户端渲染错乱（重复 token、缺 `done`、`turn.busy` 语义丢失） | 帧名与顺序以 Python 录制为准；`seq` 严格单调；对等测试做逐帧 diff；未知帧默认透传而非丢弃 |
| **DSH Node 兼容** | M5、M7 | 插件加载失败、`node_modules` 解析差异 | Node 侧保持原实现；宿主只做清单与静态目录；插件目录布局纳入快照测试 |
| **打包体积** | M7 | 安装包过大、下载/安装失败率上升 | 明确体积预算并在 CI 断言；sidecar 依赖最小化（复用系统 Python 或内置精简运行时二选一并评估）；二进制 `strip`/`lto` |
| **Windows 路径** | 全程 | `\\?\` 前缀、大小写不敏感、长路径、`~` 展开、盘符与 UNC、中文路径 | `PathLayout` 统一 `PathBuf` 处理，禁止字符串拼接路径；测试覆盖中文/空格/长路径/UNC；`expanduser` 行为与 Python 对齐；CI 必须在 Windows 上跑 |
| **PostgreSQL 双栈** | M7 | 方言漂移（`AUTOINCREMENT` vs `IDENTITY`、`?` vs `$n`、布尔与时间类型） | `ControlPlane` trait 隔离方言；每个仓储两条集成测试链路；迁移文件成对校验；CI 起 PG 容器 |
| 双写竞争 | M1–M3 | 两侧同时写库导致 `database is locked` 或数据错乱 | 单写者原则 + 租约（`infra/db/lease.py` 语义）；sidecar 写请求统一走宿主 |
| sidecar 崩溃 | M2 | 会话中断、进程残留 | 退避重启 + 快速失败 + 5 s 关停强杀；孤儿进程用进程组回收 |
| 权限矩阵漂移 | M1–M5 | 越权或误拒 | 表驱动测试，两侧同一张 CSV 生成断言 |
| i18n 文案漂移 | M1 | 提示语不一致、按钮文案缺失 | 直接复用 `i18n/*.json`，只读加载；新增 key 需要同步两侧的检查任务 |
| 受限环境无 Python | M7 | 无法启动智能核心 | 安装器显式声明依赖并给出可诊断错误；`hc doctor` 报告 sidecar 可用性 |
| 回滚成本 | 全程 | 出问题切不回 Python | 单一写者 + 同一 schema + 同一 home；每个阶段结束都跑一次「删 Rust 二进制、Python 启动」验证 |

---

## 8. 测试策略

目标：让 658 个 `test_*.py` 成为**迁移的对等性尺子**，而不是要一件件翻译的负担。

### 8.1 分层映射

| 现有 pytest 类别（按断言对象识别） | Rust 侧承接方式 | 优先级 |
| --- | --- | --- |
| 契约类（`TestClient` 打接口、断言 JSON/shape） | **优先重写为契约测试**：读取 Python 的 `openapi.json` 快照，对 Rust 路由做 schema/状态码/错误码断言 | 最高 |
| 仓储/迁移类（建库、跑迁移、断言表结构或行） | golden 文件 + `db-schema-diff`；同一 SQLite 夹具两侧共用（`HAPPYCLAW_HOME` 指向同一目录） | 最高 |
| WebSocket/流式类 | 录制/回放帧序列 diff | 高 |
| 权限/安全类 | 表驱动矩阵测试（角色 × 权限 × 路径 × 期望） | 高 |
| 路径/配置类 | 纯函数单测（`Config::load_with`、`PathLayout`） | 高 |
| 工具/技能/市场类 | 目录快照 + 工具清单 diff | 中 |
| 打包/安装/更新类 | 端到端 smoke（安装→启动→一次 turn） | 中 |
| UI/前端类（Playwright/截图） | **不重写**：原样对 Rust 宿主运行，作为验收 | 中（M3 起） |

### 8.2 约定

1. **契约优先，实现其次**：任何一侧的接口先有 openapi/帧快照，再写实现。Rust 侧新增依赖外部行为前，先补契约测试。
2. **一套夹具两个宿主**：`HAPPYCLAW_HOME` 指向同一临时目录，先跑 Python 生成库，再跑 Rust；禁止各造各的库。
3. **对等性测试独立于单测**：放在 `crates/*/tests/parity/` 或顶层 `tests/parity/`，明确标记「需要 Python 环境」，在无 Python 的 CI 上跳过但必须定期全量跑。
4. **UI 不动**：dashboard 的 e2e 是最终验收，不因重写而修改测试脚本；若必须改，视为契约破坏并升级 `API_PROTOCOL`。
5. **失败即回滚**：某里程碑对等性测试出现未登记差异，不允许进入下一里程碑。
6. **差异登记表**：`docs/` 下维护「已知差异」清单（如 M0 的 `{"agents":[…]}` 包裹），每条差异必须绑定关停里程碑。

### 8.3 现状

M0 已落地的 14 个测试：hc-core 6（配置解析 3 例含非法端口回落、路径布局、ULID 2 例）、hc-db 2（内存库播种与列举、文件库 + WAL）、hc-gateway 4（回声管线两例、旁路占位错误码、NDJSON 帧往返）、hc-api 2（health 八字段与键集合、setup/status）。M1 起按 §8.1 的优先级逐层补齐。
