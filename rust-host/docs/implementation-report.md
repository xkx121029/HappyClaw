# happyclaw-rs 交付记录（M1–M7）

对照 `docs/rewrite-plan.md` 的里程碑口径，逐项记录"改了什么 / 如何验证 / 还剩什么"。
所有结论都来自本机实跑：`cargo fmt --check`、`cargo build`、`cargo test`（137 个测试）、
以及独立 `HAPPYCLAW_HOME` 下的 curl 冒烟。

## 总览

| 里程碑 | 状态 | 关键产物 |
| --- | --- | --- |
| M1 控制平面 | 完成 | 031 全量迁移、单 owner、认证骨架、agents/threads/settings CRUD |
| M2 旁路管线 | 完成 | `hc-sidecar`（监管/帧/背压/取消/超时/重启探测） |
| M3 会话面 | 完成 | 历史分页、SSE、thread rebind/project、hub 帧、dashboard 托管 |
| M4 通道与调度 | 基本完成 | cron 全链路；connector/IM 仅有表结构与 health 上报 |
| M5 工具面 | 基本完成 | 工具目录/门控/env/知识库元数据/terminal context/HITL 记账 |
| M6 运维面 | 基本完成 | 备份归档往返、自检 5 项、HTTPS 监听 |
| M7 收敛 | 基本完成 | 回滚开关、PG 显式拒绝、Windows 打包脚本 |

## M1 控制平面

改了什么

- `hc-migrate`：按版本号执行 `data/migrations/001…031`，并在迁移后补齐 Python 侧
  `_ensure_*_schema` 的幂等加列（`agents.knowledge_base_ids`/`mcp_servers`、`bao_tasks.*`、
  `knowledge_bases.max_documents`、`threads.project_id/workspace_kind/workspace_dir`）。
- `hc-auth`：单一 owner 解析（`local-owner`）、token 门禁、密码登录骨架、头像上传/删除、
  `Accept-Language` → locale。
- `hc-api`：health/setup/auth/i18n/settings/runtime/agents 路由；错误信封与裸 `detail` 双形。

如何验证

- `cargo test`：hc-migrate 校验 schema 版本与幂等；hc-api 的 `agents_contract`、
  `settings_contract` 覆盖 CRUD 与 404/409 码。
- 冒烟：`GET /api/health` 8 字段、`GET /api/setup/status` 7 键、`POST /api/agents` 201。

还剩：多用户/群组管理面（刻意退役）。

## M2 旁路管线

改了什么

- `hc-sidecar`：`Supervisor` 监管 Python 子进程（冷启动探测、warm 复用、重启计数），
  NDJSON 逐行编解码，`request`/`chunk`/`cancel`/`response` 帧，容量受限的通道形成背压。
- `hc-gateway::SidecarProcessor`：`UserTurn` → 帧，`chunk` → `Chunk` 映射，
  `approval_request` → `Chunk::Approval`，错误码透传。
- `hc-cli`：`HAPPYCLAW_PIPELINE=sidecar|echo` 选择管线。

如何验证：`hc-sidecar` 单测覆盖帧编解码、路由隔离、取消与超时；`cargo run -- --pipeline sidecar`
在缺少 Python 入口时报 `SIDECAR_UNAVAILABLE` 而不是挂死。

还剩：真实轮子的端到端联调需要在装有 `happyclaw_harness` 的环境跑。

## M3 会话面

改了什么

- 历史分页、`PATCH/DELETE threads`、`read` 标记、`cancel`、SSE 历史流。
- `POST /agents/{id}/threads` 按 Python 契约改为 201 + 只读 query（`rebind`/`project_id`/`as_user`），
  不解析 body；`?rebind=false` 不切活动会话；未知 `project_id` → 404 `NOT_FOUND`。
- `hub`：`subscribe`/`cancel`/`turn_status` 帧、`turn.busy`、断线重连补发。
- dashboard 静态托管：`<home>/dashboard/index.html` 存在时以其为 SPA 回退。

如何验证：`threads_contract` 4 个测试（含 201、rebind、project 404、resume 参数校验）；
实机 `WS` 收发 `user_turn`→`assistant_delta`→`done`。

还剩：dashboard 产物需自行拷入 `<home>/dashboard`。

## M4 通道与调度

改了什么

- `hc-cron`：5 段 cron 解析、`next_after`、时区处理、调度循环、`run_now`、run history。
- `hc-api`：cron 5 路由；调度循环真的触发 turn 并记录 `succeeded`。
- connectors/MCP/bridge：迁移表已就位，无 CRUD 路由，`health.channels` 恒空。

如何验证：`hc-cron` 单测（含 2026-11-27 的固定时间点）+ `cron_contract` 2 个测试；
实机 `run_now` 后 DB 出现一条 `succeeded` run。

还剩：connectors/MCP/IM 通道注册表与 OAuth 流程。

## M5 工具面

改了什么

- `hc-tools::catalog`：55 项内置工具目录（与 Python 逐项一致）、`CRITICAL_TOOLS`、
  `HOST_TOOLS_ALLOWED`、`normalize_tools_disabled`、`builtin_available`（device-link/adb/
  memory/media/search/acp 六类门控）、`merge_plugin_tool_settings`。
- `hc-tools::settings`：`config_json` 读写（剥离 profile 键）、denylist/plugins 持久化。
- `hc-tools::envfile`：`<home>/env` 解析/格式化（`export` 前缀、跨行引号、`\\` 与 `\"` 反转义）、
  shell-owned key 判定、写入后同步进进程环境。
- `hc-tools::probe`：device-link 凭据、`adb` 可执行文件、`search.source` 生效值。
- `hc-knowledge`：`knowledge_bases` 元数据 CRUD、可见性投影（owner/all/groups + `group_ids`）、
  能力门控（feature/model/backend/prerequisites，磁盘权重探测）、OCR 配置投影。
- `hc-api`：`tool-settings` GET/PUT/PATCH、`/api/envs` GET/PUT/DELETE、
  `/knowledge-bases`（列表/创建/详情/更新/删除/`default-open`/`capability`）、`terminal/context`。
- HITL：`hitl::PendingStore` 记账（pending/resolved/expired）、WS `approval_reply` 写回 sidecar
  并落审计行、`POST /chat/hitl/resume` 支持 `decisions` 与 600 s 默认值兜底。

如何验证

- 单测：hc-tools 5 + hc-knowledge 7 + hc-api `hitl` 5；`m5_surface_contract` 4 个端到端测试。
- 冒烟：55 项目录、critical 工具 400 `detail`、env 写入/删除、知识库能力 403/404 路径、
  terminal workspace 落盘、`hitl/pending` 空列表。

还剩：skills/market/plugin 商店、知识库文档与向量检索、browser/desktop 执行、PTY 终端。

## M6 运维面

改了什么

- `hc-ops::archive`：`manifest.json`（`manifest_version`/`schema_version`/`database_driver`/
  `agents[]`/`includes_*`）+ `db/happyclaw.db` + `config/{config.json,env}` +
  `workspaces/<agent_id>` + `skill-packages`/`plugins`/`knowledge`/`projects`/`sessions`；
  `VACUUM INTO` 快照、`include_chats=false` 清空 thread/message 表、文件名白名单、
  `verify`、`restore`（driver/版本校验 → sqlite backup 覆盖 → 重跑迁移 → 保留 users 与 jwt）。
- `hc-ops::selfcheck`：数据库/主目录/备份目录/模型配置/磁盘空间 5 项 + summary。
- `hc-ops::tls` + `hc-cli`：`<home>/ssl` 证书对存在时用 rustls 启动 HTTPS（只监听 TLS）。
- 路由：backup list/status/create/verify/import/download/delete/restore、`/api/health/selfcheck`。

如何验证

- 单测：hc-ops 9（含"无对话归档不含 threads"、"PG 归档被拒"、恢复后数据回来）。
- 冒烟（HTTPS 实例）：create 201 → verify `ok=true` → restore 200 `users_preserved=1`
  `schema_version=31` → 恢复后 `GET /api/health` 与 `/api/agents` 仍 200；DELETE 204；
  明文 HTTP 连接被拒；selfcheck 如实报出"备份目录 / 模型配置"异常。

还剩：自动备份调度、ACME 签发、usage/providers/voice/self-update。

## M7 收敛

改了什么

- `HAPPYCLAW_HOST=python` → 日志明确提示并 **exit 3**（launcher 据此回落到 Python 宿主）；
  其它值 → exit 1。
- `HAPPYCLAW_DATABASE_DRIVER!=sqlite` 或 `HAPPYCLAW_DATABASE_URL=postgres://…` → 启动失败并说明原因，
  绝不静默改用 sqlite。
- `scripts/package-windows.ps1`：产出 `dist/happyclaw-rs-<version>-win64.zip`（`hc.exe` + `data/` +
  `docs/` + `start-happyclaw.ps1`）。

如何验证：两条开关都实跑确认退出码与日志；打包脚本按 `cargo build --release` + `Compress-Archive` 组织。

还剩：PostgreSQL 栈实现（当前只有拒绝路径）。

## 回归命令

```powershell
cd E:\HAPPYclaw\happyclaw-rs
cargo fmt --check
cargo build
cargo test

$env:HAPPYCLAW_HOME = "$env:TEMP\hc-smoke"
cargo run -p hc-cli -- run --port 18099 --pipeline echo
# 另开终端
curl.exe http://127.0.0.1:18099/api/health
curl.exe http://127.0.0.1:18099/api/health/selfcheck
curl.exe -X POST -H "Content-Type: application/json" -d "{}" http://127.0.0.1:18099/api/backup/create
```
