# Agent 体系收敛：宝唯一编排

> 目标：把「宝 / 专家 / 团队 / 项目」四套概念收敛为 **宝（编排者）/ 专家（执行单元）/ 项目（资源边界）** 三个实体，团队变成「宝 + 成员」的运行时组合。用户只面对宝，输入需求即可自动选人、一键组团、统一追踪。

## 1. 概念模型

| 概念 | 是什么 | 不再是 |
| --- | --- | --- |
| 宝 | 编排者角色，`kind=bao`，有 global / project / team 三种实例 | 不是页面，不是路由函数 |
| 专家 | 执行单元，`kind=expert`，带能力清单 | 不是容器，不负责派活 |
| 项目 | 资源与工作区边界 | 不是 agent，不参与编排 |
| 团队 | 宝实例 + 成员，默认临时 | 不是顶层实体，不再用 `kind=team` |

## 2. 数据模型（schema v32）

| 表 / 字段 | 作用 |
| --- | --- |
| `agents.capabilities_json` | 领域、工具、技能、模型档位、输入输出契约 |
| `agents.visibility` | `library` / `run`；生成型专家默认只在当前 Run 可见 |
| `agents.origin` | `manual` / `generated` / `promoted` |
| `agents.bao_scope` | `global` / `project` / `team` |
| `teams` | `team_id`、`leader_agent_id`、`status`（ephemeral / saved / archived）、`origin_run_id` |
| `team_members` | 团队花名册，`left_at` 软删除 |
| `runs` | 需求、模式、计划、团队、状态、结果、已读 |
| `bao_tasks.run_id` | 派发账本与 Run 的关联 |

旧 `agents.kind=team` 原地转换为 `kind=bao` + `bao_scope=team`，保留 id、工作区、会话与 checkpoint；`bao_tasks` 幂等复制进 `runs`。

## 3. 选人与规划

`infra/bao/planner.py` 是确定性优先的规划器：

1. 过滤：排除团队主持人、团队成员、`visibility=run` 的临时专家；项目范围按工作区匹配。
2. 打分：领域覆盖 0.45、模型就绪 0.20、空闲 0.15、点名 0.12、同项目 0.08。
3. 决策：
   - 需求覆盖多个领域或出现「团队 / 一起 / 同时」→ 团队计划，最多 3 人，优先覆盖不同领域；
   - 单领域 → 单专家计划；
   - 没有任何领域匹配 → 返回 `generated` 规格，由执行端创建 `visibility=run` 的临时专家；
   - 置信度 < 0.5 → `needs_target`，让用户确认。
4. 每个成员都带 `reason` 与 `score`，计划可解释。

## 4. 一键组团

```text
需求 → POST /api/bao/plan
     → 计划（角色 + 人选 + 理由 + 置信度）
     → POST /api/bao/teams/from-plan
     → 创建宝实例（kind=bao, bao_scope=team）+ teams/team_members
     → 创建 Run
     → 派发需求给宝团长
     → 宝异步派发给成员
     → 汇总 → Run 完成 → 团队归档（可保存）
```

团队默认 `ephemeral`，任务结束归档；用户可改为 `saved` 复用。

## 5. 统一 Run

- `POST /api/bao/runs`：单专家执行，支持 `generated` 临时专家。
- `GET /api/bao/runs`：统一账本，`ack=false` 保留未读。
- `POST /api/bao/runs/ack`：显式已读。
- `BaoTaskRepo.complete_running` 在同一事务内把状态、结果、错误镜像到 `runs`，只更新非终态 Run，避免覆盖历史。
- 主页收件箱继续读 `bao_tasks`（单专家与团队团长都会落一条），Run 账本作为宝页与后续统一入口。

## 6. API

| 接口 | 作用 |
| --- | --- |
| `POST /api/bao/plan` | 只读规划，返回单专家 / 团队 / 生成型计划 |
| `POST /api/bao/runs` | 执行单专家计划 |
| `POST /api/bao/teams/from-plan` | 按计划建团队并派发 |
| `GET /api/bao/runs` / `GET /api/bao/runs/{id}` | Run 列表与详情 |
| `POST /api/bao/runs/ack` | Run 已读 |
| `GET/PATCH /api/agents/{id}/capabilities` | 能力清单读写 |

旧 `/api/bao/route`、`/dispatch`、`/tasks` 保留兼容。

## 7. 前端

- 宝页新增「先出计划」：展示成员、角色、理由、置信度；「执行」按单专家或团队走对应接口。
- 宝页概览返回 `runs` 与 `unread_runs`，供后续 Run 列表使用。
- 专家卡片返回 `capabilities` 与 `capability_summary`。
- 专家页展示能力摘要、临时/已转正标记，并支持「全部 / 常驻 / 临时」筛选。
- 主页收件箱沿用 `bao_tasks`，无需改数据源。

## 8. 迁移与回滚

- 迁移前备份数据库。
- v32 幂等：列、表、团队转换、任务复制都可重复执行。
- 旧团队原地转换，不重建会话。
- 过渡期 manifest 与 `team_members` 双读，新表优先。
- 旧接口保留，可随时回滚到旧路径。

## 9. 验收

1. 输入需求 → 宝返回可解释计划。
2. 单专家计划可执行并生成 Run。
3. 多领域需求可一键组团，团长是宝实例。
4. 旧团队迁移后可打开、可继续对话。
5. 生成型专家默认只在当前 Run 可见。
6. 现有 Bao / 团队 / 迁移测试全绿。
