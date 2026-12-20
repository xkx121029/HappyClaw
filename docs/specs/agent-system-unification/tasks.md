# Agent 体系收敛任务清单

## T1 Schema v32

- [x] `agents.capabilities_json` / `visibility` / `origin` / `bao_scope`。
- [x] `teams` / `team_members` / `runs` 表与索引。
- [x] `bao_tasks.run_id` / `step_role` / `step_no`。
- [x] 旧 `kind=team` 原地转 `kind=bao` + `bao_scope=team`。
- [x] `bao_tasks` 幂等复制进 `runs`。
- [x] 迁移幂等，可重复执行。

## T2 仓储

- [x] `AgentRow` / `AgentRepo` 新字段。
- [x] `TeamRepo`：团队元数据、花名册、状态。
- [x] `RunRepo`：创建、列表、状态、已读、中断收敛。
- [x] `BaoTaskRepo`：`run_id` 关联，完成时镜像 Run。

## T3 身份统一

- [x] `is_team_agent` 同时识别 `kind=team` 与 `kind=bao, bao_scope=team`。
- [x] 团队创建改为宝实例，`teams` 行与花名册落库。
- [x] 团队列表返回 `leader_agent_id` / `status`。
- [x] 宝实例免专家配额、不可分享、不挂 MCP。

## T4 能力清单

- [x] `capabilities.py`：规范化、领域推断、摘要。
- [x] 专家 manifest / `AgentCreateSpec` 支持 `capabilities`。
- [x] `GET/PATCH /api/agents/{id}/capabilities`。
- [x] 概览返回能力摘要。

## T5 规划器

- [x] 硬过滤：团队主持人、团队成员、`visibility=run`、项目范围。
- [x] 打分：领域 / 模型 / 空闲 / 点名 / 同项目。
- [x] 单专家、团队、生成型三种计划。
- [x] 置信度门限与 `needs_target`。
- [x] 每个成员带理由与分数。

## T6 API

- [x] `POST /api/bao/plan`。
- [x] `POST /api/bao/runs`（含生成型专家）。
- [x] `POST /api/bao/teams/from-plan`。
- [x] `GET /api/bao/runs` / `GET /api/bao/runs/{id}`。
- [x] `POST /api/bao/runs/ack`。
- [x] 旧 `/route`、`/dispatch`、`/tasks` 保留。

## T7 Run 生命周期

- [x] 派发时写入 `run_id`。
- [x] 完成时镜像状态、结果、错误到 `runs`。
- [x] 只更新非终态 Run，避免覆盖历史。
- [x] 进程重启后中断 Run 收敛为失败。

## T8 前端

- [x] 宝页「先出计划」与计划卡片。
- [x] 单专家 / 团队执行按钮。
- [x] 概览返回 `runs` / `unread_runs`。
- [x] 宝页「最近任务」Run 列表。
- [x] 中英文案。
- [x] 专家页能力标签、临时/已转正标记与「全部 / 常驻 / 临时」筛选。

## T9 测试

- [x] 迁移 v32：表、列、团队转换、任务复制、完成镜像。
- [x] 规划器：单专家、团队、生成型、排除成员、无信号。
- [x] 集成：plan、run、teams/from-plan。
- [x] 现有 Bao API 测试回归。
- [x] 前端计划卡片组件测试（`BaoPlanCard.test.tsx`）。

## T10 自动沉淀

- [x] 生成型专家使用次数与成功率统计。
- [x] 30 天 ≥3 次且成功率 ≥80% 自动转正。
- [x] 90 天未使用降级归档。
- [x] 用户手动转正 / 撤销入口。
- [x] 打开宝页 / Run 账本时惰性扫描。

## T11 文档

- [x] `docs/specs/agent-system-unification/spec.md`。
- [x] `docs/specs/agent-system-unification/tasks.md`。
- [x] `docs/expert-teams.md` 改写为「宝任团长」。
