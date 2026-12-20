# Spec：深度自升级与自迭代

## 1. 目标

让 HappyClaw 具备三层「自我改进」能力，且每一层都可解释、可审计、可回滚：

| 层 | 能力 | 默认状态 | 风险边界 |
| --- | --- | --- | --- |
| A. Agent 自迭代 | 宝在任务后产出对自身 `SOUL.md` / `AGENTS.md` / `MEMORY.md` / 技能文件的改进提案，经确定性门禁与用户确认后生效，保留版本快照可一键回滚 | 开启（写入必须人工确认） | 只允许改专家私有工作区内的白名单文件 |
| B. 应用自升级 | 升级尝试落台账、启动后自动确认、连续启动失败自动建议/执行回滚、后台定时检查与可选自动安装 | 检查开启、自动安装关闭 | 不改变现有 pip/uv 安装链路，只在外面加护栏 |
| C. 代码自迭代 | 在隔离副本里改代码、跑白名单检查、产出 diff 与证据，人工审批后只落补丁文件 | 关闭（需显式开启） | 永不写真实仓库；只允许固定检查命令 |

三层共用一条原则：**机器可以提议，人必须批准；任何生效动作都有快照与回滚路径。**

在此之上，本规格再定义一条**可配置的自治闭环**（自发掘 → 自执行 → 自编译 → 自覆写），由统一的信任级别决定自动化的最深边界。默认只到「内容自动应用」为止，越深的能力需要用户逐级开启，并且前置条件不满足时自动降级：

| 级别 | 允许的自动动作 | 前置条件 |
| --- | --- | --- |
| L0 | 只生成提案与议题，全部人工确认 | 无 |
| L1（默认） | 内容类提案（SOUL/AGENTS/MEMORY/技能）可在通过门禁与评估后自动应用 | 自迭代开关开启、未暂停 |
| L2 | 代码类改动可在沙箱内跑完检查、生成补丁后自动合并到 `evolution/auto` 分支 | `code_lab` 可用 + 仓库干净 |
| L3 | 沙箱构建产物通过金丝雀后自动发布为当前版本 | 构建开关开启 + 金丝雀通过 |
| L4 | 新二进制自动切换为运行版本（自覆写） | 信任根校验通过 + L3 全链路 |

生效级别由 `effective_level()` 计算：策略里写的是「期望级别」，任一前置条件缺失即降级并在 `downgrade_reason` 里写明原因，接口与界面同时展示期望级别与生效级别。

## 2. 现状与复用

- 应用升级已有完整链路：`infra/setup/self_update.py`（多镜像探测、uv/pip、Windows 脚本挪位、装后校验）、`api/routers/update.py`（状态/检查/升级/进度/重启）、`infra/setup/release_manifest.py`（发布清单）。
- Agent 侧已有 `MEMORY.md` / `USER.md` / `SOUL.md` / `AGENTS.md` 与 `skills/<name>/SKILL.md` 的装配链路（`infra/agents/pool.py`、`harness_config.py`），工具合并点在 `harness_config.py` 的 `merged_tools`。
- 单用户模式：`require_permission` 只校验 key 存在，不拦截；新接口复用 `update` 权限键，不新增权限模型。
- 不新增数据库迁移：自迭代数据量小、单用户，全部落在 `~/.happyclaw/evolution/` 的原子 JSON 文件里，避免动 `_schema_version` 与备份契约。

## 3. 文件布局

```
~/.happyclaw/evolution/
  proposals/<proposal_id>.json          # 提案 + 门禁报告 + 版本链
  versions/<proposal_id>/<n>-<sha8>.bak # 应用前的原文快照
  code/<job_id>/job.json                # 代码迭代任务（含 build 产物信息）
  code/<job_id>/work/                   # 仓库隔离副本（唯一可写区）
  code/<job_id>/patch.diff              # 审批后产出的补丁
  code/<job_id>/evidence.md             # 审批后产出的证据
  code/<job_id>/dist/                   # 沙箱构建产物
  upgrades/attempts.json                # 升级尝试台账（上限 50 条）
  issues/<issue_id>.json                # 自发掘议题队列（30 天去重）
  eval/<snapshot_id>.json               # 评估快照（基线 / 候选）
  budget.json                           # 每日执行配额与连续失败熔断
  trust_root.json                       # 信任根校验所需代码文件的哈希清单
  versions/<version>/manifest.json      # 已 staged 的发布版本清单
  versions/launcher.json                # Windows 下的当前版本指针（含 previous）
  versions/pending.json                 # Windows 下等待重启生效的版本请求
  versions/current                      # Linux 下的原子符号链接
```

策略本身不落 JSON，而是存在控制面 `settings` 表的 `evolution.` 前缀键（`trust_level`、`auto_apply`、`eval_on_apply`、`mine_interval_s`、`daily_issue_limit`、`daily_apply_limit`、`task_timeout_s`、`max_consecutive_failures`、`build_enabled`、`canary_timeout_s`、`paused`），复用既有设置读写与备份链路。

所有写入使用「临时文件 + `os.replace`」原子替换；同一进程内用 `threading.Lock` 串行化。

## 4. 层 A：Agent 自迭代

### 4.1 提案模型

```json
{
  "id": "01J...",
  "agent_id": "main",
  "kind": "soul | agents | memory | skill",
  "target_path": "SOUL.md",
  "title": "把失败重试写进工作准则",
  "rationale": "最近 3 次任务在工具失败后直接放弃",
  "evidence": {"signals": ["..."]},
  "content": "完整的新文件内容",
  "base_sha256": "…",
  "status": "draft | ready | applied | reverted | rejected",
  "gate": {"status": "pass | warn | fail", "issues": [{"level","code","message"}]},
  "versions": [{"version": 1, "sha256": "…", "snapshot": "…", "applied_at": 0}],
  "created_at": 0,
  "updated_at": 0
}
```

### 4.2 可改目标（白名单）

| kind | 允许的 `target_path` |
| --- | --- |
| `soul` | `SOUL.md` |
| `agents` | `AGENTS.md` |
| `memory` | `MEMORY.md`、`USER.md` |
| `skill` | `skills/<name>/SKILL.md`、`skills/<name>/references/<file>.md` |

路径必须是相对路径、不含 `..`、解析后仍位于 `~/.happyclaw/agents/<agent_id>/` 内。

### 4.3 确定性门禁（不调用模型）

| 规则 | 级别 |
| --- | --- |
| kind / target_path 不在白名单 | fail |
| 内容为空、超过 64 KiB、含 NUL | fail |
| 内容与当前文件完全一致 | fail |
| 技能文件缺少 YAML front matter 的 `name` / `description` | fail |
| `SOUL.md` / `AGENTS.md` 不含任何 `#` 标题 | fail |
| 新内容不足原文 60%（疑似误删） | warn |
| 命中安全绕过标记（`--dangerously-skip-permissions`、`disable_hitl`、`bypass approval`） | warn |

`apply` 要求门禁为 `pass`；`warn` 需显式 `force=true`；`fail` 一律拒绝。

界面行为：先以 `force=false` 应用；若接口返回 `EVOLUTION_GATE_FAILED` 且 details 里带 `warn` 级问题，弹出「仍要应用？」确认框逐条列出告警，用户确认后才以 `force=true` 重试。**不会默认静默强制。**

### 4.4 改进信号（提案的证据来源）

`infra/evolution/signals.py` 从两个本地来源聚合「真实发生过的问题」，让提案有据可依：

| 来源 | 取数 | 分组键 | 展示 |
| --- | --- | --- | --- |
| `bao_failed` | `bao_tasks` 中该专家 `status=failed` 最近 200 条 | `error_text`（折叠空白后前 60 字） | 「任务失败 N 次：…」 |
| `proposal_rejected` | 该专家被用户拒绝的提案 | `rejected_reason`（缺失时用 target_path） | 「你已拒绝同类提案 N 次：…」 |

输出按 `(count, latest_at)` 倒序，最多 10 条；界面里点「用作改进理由」即把该信号写进提案的 `rationale`。信号只做只读聚合，不写任何文件。

### 4.5 生效与回滚

- `apply`：重新跑门禁 → 快照当前文件到 `versions/<id>/<n>-<sha8>.bak` → 原子写入新内容 → 追加版本记录。
- `revert`：取最后一个版本快照写回，状态置 `reverted`；快照文件保留不删。
- 每次 apply 都递增 `version`，因此同一提案可反复迭代。

### 4.6 Agent 侧入口

在 `harness_config.py` 的 `merged_tools` 合并点新增内置工具 `evolution_propose`（仅非 team-host、开关开启时挂载）：

```
evolution_propose(kind, target_path, title, rationale, content, evidence?)
→ {"status":"ok","proposal_id":"…","gate":{"status":"pass|warn|fail",...}}
```

工具只创建提案并立即跑门禁，**不直接写文件**；生效仍由用户在界面确认。

## 5. 层 B：应用自升级加深

### 5.1 升级尝试台账

`upgrades/attempts.json` 每条：

```json
{
  "id": "…", "from_version": "1.0.3", "to_version": "1.0.4",
  "channel": "stable", "auto": false,
  "status": "pending | confirmed | failed | rolled_back",
  "boots": 0, "started_at": 0, "finished_at": 0, "error": null
}
```

- `POST /api/update/upgrade` 成功后立即 `begin()` 写 `pending`。
- 安装失败 → `failed`。
- 启动自检阶段调用 `confirm_startup()`：
  - 运行版本 == `to_version` → `confirmed`，并记录 `update.last_good_version`；
  - 运行版本仍是 `from_version` → `boots += 1`；连续 2 次未生效 → `failed` 且标记 `rollback_recommended`。
- 回滚成功后 → `rolled_back`。

### 5.2 回滚

`POST /api/update/rollback`：取最近一条 `confirmed` 且 `from_version != 当前版本` 的尝试，调用 `run_upgrade(version=from_version, allow_downgrade=True)`。`self_update.run_upgrade` 新增 `allow_downgrade` 参数，跳过「必须更新版本」校验，其余镜像/校验逻辑完全复用。

### 5.3 自动检查与自动安装

`infra/setup/auto_update.py` 的后台循环（启动后延迟 60s，之后每 6 小时）：

- `update.auto_check`（默认 true）：拉取 PyPI 信息并写入现有状态缓存；
- `update.auto_install`（默认 false）：发现新版本时走 `UpgradeGuard.begin()` + `run_upgrade()`；
- `update.rollback_on_failure`（默认 true）：安装失败时自动回滚到 `from_version`。

策略读写走 `settings_repo`，接口 `GET/PATCH /api/update/policy`。

## 6. 层 C：代码自迭代沙箱

### 6.1 开关

- `HAPPYCLAW_EVOLUTION_CODE=1` 开启；
- `HAPPYCLAW_EVOLUTION_CODE_ROOT=<repo>` 指定可复制的源仓库（未设置则接口返回 `EVOLUTION_CODE_DISABLED`）。

### 6.2 任务流程

1. `POST /api/evolution/code/jobs`：复制源仓库到 `code/<job_id>/work/`，忽略 `.git`、`node_modules`、`target`、`.venv`、`dist`、各类缓存；文件数 > 20000 或体积 > 500 MB 直接拒绝。
2. `GET/PUT /api/evolution/code/jobs/{id}/file`：在副本内读写文本文件（路径校验、单文件 ≤ 256 KiB）。
3. `POST .../checks`：只允许固定命令 `pytest`、`ruff`、`tsc`、`vitest`，超时 600s，输出截断 64 KiB。
4. `GET .../diff`：与源仓库逐文件比对，输出 unified diff（上限 200 KiB）。
5. `POST .../approve`：写 `patch.diff` + `evidence.md`，状态 `approved`；**不触碰源仓库**。
6. `POST .../merge`（L2+）：把 `patch.diff` 应用到源仓库的 `evolution/auto` 分支——前置条件是生效级别 ≥ L2、仓库干净（`git status --porcelain` 为空）、补丁可应用；`git apply` 失败会自动 `git apply -R`，并返回 `EVOLUTION_MERGE_BLOCKED`。合并后 best-effort 提交，提交失败也保留工作区改动。
7. `POST .../discard`：状态 `discarded`，副本保留（不做删除操作）。

界面闭环：任务详情里可「浏览副本文件」→ 点文件读入编辑框 → 「保存到副本」→ 「生成差异」→ 「审批并产出补丁」。复制、检查、差异、审批在路由层均通过 `asyncio.to_thread` 执行，避免阻塞事件循环。

## 7. 自治闭环

这一节描述「自发掘 → 自执行 → 自编译 → 自覆写」的完整链路。每一段都可以单独关闭：关闭后该段只产出建议，不产生自动副作用。

### 7.1 评估闭环（所有自动化的前提）

- **金标准任务集**：`infra/evolution/eval/golden.py` 内置 5 条只读任务（问句 + 必须包含/必须不包含的字符串 + 期望工具 + 延迟上限），默认读取 `~/.happyclaw/evolution/golden/tasks.json`，`HAPPYCLAW_EVOLUTION_GOLDEN` 可指向任意任务集文件；文件缺失或损坏时静默回退到内置任务。
- **执行入口**：`EvalRunner` 复用网关同一条流式入口 `agent_registry.stream(agent_id, request)`，逐 chunk 聚合 `token` / `tool_call_chunk` / `tool_result` / `usage`，单任务超时 `task_timeout_s`。
- **指标**：`pass_rate`、`p50_latency_ms`、`tokens`、`tool_error_rate`（分母取 `max(tool_calls, tool_errors)`，避免无调用时误判）。
- **阈值**（`eval/compare.py`）：

  | 指标 | 允许恶化 |
  | --- | --- |
  | pass_rate | 下降 > 0.02 视为回归 |
  | p50_latency_ms | 上升 > 20% |
  | tokens | 上升 > 30% |
  | tool_error_rate | 上升 > 0.05 |

- **应用前后对比**：`apply_with_eval()` 先跑基线快照 → 应用提案 → 跑候选快照 → `compare()`；任一阈值被突破就调用 `service.revert()` 并把错误码 `EVOLUTION_EVAL_REGRESSED`（409）返回给调用方。评估结果写入 `eval/<snapshot_id>.json`，`GET /api/evolution/eval/{proposal_id}` 可查最近一次。

### 7.2 自发掘

- `SignalMiner` 从五类真实信号里挖议题：`bao_failed`（任务失败）、`proposal_rejected`（用户拒绝过的同类提案）、`eval_low_score`（评估失败的任务快照，以及 Bao 任务 `eval_status ∈ {failed, done_stuck}` 的过期任务）、`hitl_denied`（工具审批被拒，来自 `audit_log` 的 `hitl.denied` 事件）、`user_correction`（Bao 任务 `followup_count > 0`，即用户追加纠正）。综合分 `score = count × recency × risk`，按分倒序。
- HITL 拒绝的落库点在 `HitlPendingStore.mark_resolved("rejected")` 的钩子上：`HitlChannelCoordinator` 把 `hitl.denied` 写入 `audit_log`（`target=agent_id`，payload 含工具名与线程），因此 IM、Dashboard、MCP 三条审批入口都能被挖掘到。
- `IssueQueue` 落 `issues/<id>.json`：30 天内同源同摘要视为重复；相似度 ≥ 0.8 视为同一议题；状态 `open | claimed | dismissed | done`，支持 `claim` / `dismiss` / `complete`。
- `EvolutionLoop` 在服务启动后延迟 60s 首次运行，之后每 `mine_interval_s`（默认 6 小时）一轮；策略 `paused`、环境变量 `HAPPYCLAW_EVOLUTION_PAUSED=1`、或生效级别为 L0 时只记录不产出。

### 7.3 自执行

- `Budget`（`budget.json`）限制每日自动应用数与新建议题数（`daily_apply_limit` / `daily_issue_limit`），并把连续失败计数持久化；达到 `max_consecutive_failures` 后熔断 24 小时，期间只读不写。
- `SelfTaskRunner.run_once(agent_id, policy)`：
  - 内容类议题 → 生成提案并跑门禁；满足全部条件才自动应用：生效级别 ≥ L1、`auto_apply` 打开、门禁非 `fail`、证据来源为内部可信信号（`bao_failed` / `proposal_rejected` / `eval_low_score` / `hitl_denied` / `user_correction`），且应用走 `apply_with_eval` 包装（无评估能力则一律留给人工）。外部内容来源只标记 `manual_only`，即使 L4 也不自动应用。
  - 代码类议题 → 在沙箱里建 `CodeJob` 并跑 `pytest`，编辑仍交由 agent 或人工完成；审批后可由 L2 合并到 `evolution/auto`。
- 被 `skipped`（无生成器、沙箱关闭等）的一轮不计配额、不重置连续失败计数。
- 手动触发：`POST /api/evolution/run-once`（同样受配额与熔断约束）。

### 7.4 自编译

- `code_lab.build(job_id)` 只在隔离副本里构建：先 `pip wheel --no-isolation`，失败再退回 isolated 构建；整体超时 900s；产物落到 `code/<job_id>/dist/`，把 `sha256`、`size`、`version` 写入 `job.build`，并在 `evidence.md` 追加「构建产物」段。构建接口要求策略里 `build_enabled=true`，否则返回 `EVOLUTION_BUILD_DISABLED`。
- `artifact.inspect_artifact()` / `version_from_filename()` 负责产物校验与版本号提取，构建本身不触碰源仓库与运行中的安装。

### 7.5 自覆写

- **金丝雀**：`CanaryRunner.check(artifact, port)` 把产物 `pip install --target` 到临时目录，起一个独立进程并轮询 `/api/health`；超过 `canary_timeout_s` 未通过即判失败，从不接触当前运行版本。
- **双平台提升**（`Promoter`）：
  - Linux：`versions/current` 符号链接 + `os.replace` 原子切换；
  - Windows：写 `versions/launcher.json`（current/previous）与 `versions/pending.json`，由 supervisor 在下次重启时切换——**绝不在进程运行时替换正在执行的二进制**。
- L3 通过金丝雀后自动 `promote` 并标记 `restart_required`；L4 才允许由守护进程完成实际重启。任意版本可 `rollback` 回上一版本或指定版本。发布接口要求生效级别 ≥ L3（即 `build_enabled` 打开且信任根校验通过）。

### 7.6 策略、信任根与审计

- **策略**：`policy.py` 定义上表全部键与默认值，`effective_level()` 输出 `(level, reason)`；前置条件（code_lab / build / canary / 信任根）任一缺失即降级，界面同时展示期望与生效级别。
- **信任根**：`trust_root.py` 对关键控制代码（`gate.py`、`eval/compare.py`、`promote.py`、`merge.py`、`trust_root.py`、`policy.py`、`api/deps.py`、`db/repos/audit.py`）计算哈希。首次启动时 pin，之后每次启动校验；校验失败直接降级到 L0 并在状态接口里标注，避免「护栏被改掉后仍自动应用」。
- **审计**：所有自动动作经 `audit.record(server, action, target=..., payload=...)` 写入既有审计仓库，`actor` 固定为 `evolution`，可与人手动操作区分。

## 8. 接口清单

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| GET | `/api/evolution/status` | 开关、策略、计数、当前版本 |
| GET | `/api/evolution/targets?agent_id=` | 可改目标及当前哈希 |
| GET | `/api/evolution/targets/content?agent_id=&kind=&path=` | 读取目标当前内容 |
| GET | `/api/evolution/signals?agent_id=` | 改进信号（失败任务 / 被拒提案） |
| GET | `/api/evolution/proposals` | 提案列表（可按 agent/status 过滤） |
| POST | `/api/evolution/proposals` | 创建提案并跑门禁 |
| GET | `/api/evolution/proposals/{id}` | 详情（含 diff） |
| POST | `/api/evolution/proposals/{id}/evaluate` | 重跑门禁 |
| POST | `/api/evolution/proposals/{id}/apply` | 应用（`force` 可选） |
| POST | `/api/evolution/proposals/{id}/revert` | 回滚到上一快照 |
| POST | `/api/evolution/proposals/{id}/reject` | 拒绝并记录原因 |
| POST | `/api/evolution/code/jobs` | 创建代码迭代任务 |
| GET | `/api/evolution/code/jobs` | 任务列表 |
| GET | `/api/evolution/code/jobs/{id}` | 任务详情 |
| GET/PUT | `/api/evolution/code/jobs/{id}/file` | 副本内读写 |
| GET | `/api/evolution/code/jobs/{id}/files` | 列出副本目录 |
| POST | `/api/evolution/code/jobs/{id}/checks` | 跑白名单检查 |
| GET | `/api/evolution/code/jobs/{id}/diff` | 差异 |
| POST | `/api/evolution/code/jobs/{id}/approve` | 产出补丁与证据 |
| POST | `/api/evolution/code/jobs/{id}/discard` | 放弃 |
| POST | `/api/evolution/code/jobs/{id}/merge` | L2：合并补丁到 `evolution/auto` |
| POST | `/api/evolution/code/jobs/{id}/build` | 沙箱内构建产物（L3 前置） |
| POST | `/api/evolution/code/jobs/{id}/promote` | 金丝雀 + stage/promote 为新版本 |
| GET | `/api/evolution/versions` | 已 staged 版本与当前版本 |
| POST | `/api/evolution/versions/{version}/rollback` | 回滚到指定版本 |
| GET/PATCH | `/api/evolution/policy` | 读取/修改信任级别与自动化策略（含生效级别与降级原因） |
| GET | `/api/evolution/issues` | 自发掘议题队列 |
| POST | `/api/evolution/issues/{id}/claim` | 认领议题 |
| POST | `/api/evolution/issues/{id}/dismiss` | 忽略议题 |
| POST | `/api/evolution/run-once` | 手动触发一轮自执行 |
| GET | `/api/evolution/eval/{proposal_id}` | 提案最近一次评估快照 |
| GET | `/api/update/attempts` | 升级尝试台账 |
| POST | `/api/update/rollback` | 回滚到上一可用版本 |
| GET/PATCH | `/api/update/policy` | 自动检查/自动安装/失败回滚策略 |

权限：`/api/evolution/*` 全部要求 `update` 权限（与「高级设置 → 自迭代」标签页同一门槛），因为读取目标内容会暴露专家人格文件。`/api/update/rollback` 与 `/api/update/policy` 同样要求 `update`；`/api/update/attempts` 与既有 `/api/update/status` 一致，仅需登录。

## 9. 错误码

新增：`EVOLUTION_DISABLED`、`EVOLUTION_TARGET_INVALID`、`EVOLUTION_GATE_FAILED`、`EVOLUTION_PROPOSAL_NOT_FOUND`、`EVOLUTION_CODE_DISABLED`、`EVOLUTION_JOB_NOT_FOUND`、`EVOLUTION_CHECK_UNSUPPORTED`、`EVOLUTION_ROLLBACK_UNAVAILABLE`、`EVOLUTION_EVAL_REGRESSED`（409，评估回归自动回退后返回）、`EVOLUTION_ISSUE_NOT_FOUND`（404）、`EVOLUTION_BUILD_DISABLED`（409，构建开关关闭）、`EVOLUTION_MERGE_BLOCKED`（409，级别不足/仓库不干净/补丁不可用）。全部映射 4xx（门禁失败与评估回归为 409），并在 `i18n/{zh,en}.json` 与 `dashboard/src/locales/{zh,en}.json` 提供中英文案。

## 10. 失败降级

- 自迭代开关关闭：`/api/evolution/*` 返回 `EVOLUTION_DISABLED`，不导入代码沙箱模块。
- 门禁异常：捕获后按 `fail` 处理并记录原因，不写文件。
- 升级台账损坏：视为空台账并记录告警，不影响升级主链路。
- 自动检查网络失败：只记录日志，不改变已有状态缓存。
- 代码沙箱复制失败/超限：任务置 `failed` 并写明原因，不重试。
- 评估无法执行（流式入口不可用/全部超时）：不阻断人工应用，但不在自动路径上应用。
- 信任根校验失败：强制降级 L0，并保留全部人工入口。
- 连续失败达阈值：熔断 24 小时，`run-once` 与后台循环都只返回熔断原因。
- 金丝雀失败或超时：不 stage、不 promote，当前版本不变。
- Windows 提升：只写指针与重挂起请求，重启交给 supervisor；运行中不替换二进制。

## 11. 验证

- 单测（`tests/unit/evolution/`）：门禁规则、提案 apply/revert 快照、改进信号聚合、代码沙箱路径越界与 diff、评估指标与回归判定、议题去重与排序、执行配额与熔断、sandbox 构建产物校验、金丝雀早退出、双平台 promote/rollback、信任根计算与校验、策略降级链。
- 集成测试（`tests/integration/test_evolution_api.py`，真实 HTTP + 真实服务器）：状态/目标、提案创建→差异→应用→回滚、warn 需 force 确认、拒绝后再应用被拒、代码沙箱默认关闭、信号空态、沙箱全流程（复制→读→跑 pytest→改→diff→审批，且源仓库不变）、沙箱路径越界、升级台账/回滚/策略往返、策略读写往返、议题与 `run-once`、版本列表与评估查询。
- 静态检查：`ruff check`、`mypy src/happyclaw/infra/evolution`。
- 前端：`tsc -b`、`vitest run`（面板渲染、策略页、locale 对齐全绿）、`eslint`。
- 手工：高级设置 → 自迭代标签页，信号→理由→创建提案→门禁→应用（含告警确认）→回滚；升级台账与回滚按钮；代码任务创建→浏览/编辑副本→检查→差异→审批；策略页调信任级别、暂停、认领/忽略议题、手动跑一轮、版本回滚。
