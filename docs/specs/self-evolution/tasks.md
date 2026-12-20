# Tasks：深度自升级与自迭代

## T1 规格

- [x] `docs/specs/self-evolution/spec.md`：三层能力、文件布局、门禁规则、接口与错误码、失败降级、验证方式。

## T2 Agent 自迭代后端

- [x] `infra/evolution/flags.py`：`HAPPYCLAW_EVOLUTION`（默认开）、`HAPPYCLAW_EVOLUTION_CODE`（默认关）、`HAPPYCLAW_EVOLUTION_CODE_ROOT`。
- [x] `infra/evolution/storage.py`：原子 JSON 读写、目录列举、进程内锁。
- [x] `infra/evolution/models.py`：`Proposal`、`GateIssue`、`GateReport`、`CodeJob`、`UpgradeAttempt` 数据类与序列化。
- [x] `infra/evolution/targets.py`：专家工作区解析、白名单路径校验、sha256、原子写、快照。
- [x] `infra/evolution/gate.py`：确定性门禁（白名单、体积、front matter、标题、缩水告警、安全绕过告警）。
- [x] `infra/evolution/service.py`：提案创建/列表/详情/评估/应用/回滚/拒绝，版本链。
- [x] `infra/evolution/signals.py`：从失败任务与被拒提案聚合「改进信号」，作为提案证据。
- [x] `infra/evolution/tool.py`：内置工具 `evolution_propose`，只建提案不写文件。
- [x] `infra/agents/harness_config.py`：在 `merged_tools` 合并点按开关挂载工具。

## T3 应用自升级加深

- [x] `infra/setup/upgrade_guard.py`：升级尝试台账、`begin/finish/confirm_startup/rollback_target`。
- [x] `infra/setup/self_update.py`：`run_upgrade(..., allow_downgrade=True)` 支持回滚安装。
- [x] `infra/setup/auto_update.py`：后台定时检查 + 可选自动安装 + 失败自动回滚，策略存 `settings_repo`。
- [x] `infra/server_boot.py`：启动自检阶段确认升级结果；启动/停止自动检查循环。
- [x] `api/routers/update.py`：升级时写台账、`GET /attempts`、`POST /rollback`、`GET/PATCH /policy`。

## T4 代码自迭代沙箱

- [x] `infra/evolution/code_lab.py`：仓库复制（忽略/限额）、副本内读写、白名单检查、unified diff、审批产出补丁与证据。
- [x] 副本与源仓库严格隔离，审批不写源仓库，放弃不删除副本。

## T5 接口与错误码

- [x] `api/routers/evolution.py`：状态/目标/信号/提案/代码任务全部接口，统一 `require_permission("update")`。
- [x] 复制、检查、差异、审批改走 `asyncio.to_thread`，不在事件循环里跑子进程。
- [x] `api/app.py`：挂载 `/api/evolution`。
- [x] `infra/errors.py`：8 个新错误码与状态映射。
- [x] `i18n/zh.json`、`i18n/en.json`：`errors.EVOLUTION_*` 中英文案。

## T6 前端

- [x] `dashboard/src/api/modules/evolution.ts`：类型与请求封装。
- [x] `pages/Settings/AdvancedSettings/EvolutionPanel.tsx` + `.module.less`：提案 / 升级护栏 / 代码迭代 / 自治策略四个分区。
- [x] 提案区接入改进信号（一键填入理由）；应用告警时弹确认框后才带 `force`。
- [x] 代码区支持浏览隔离副本、读文件、编辑保存、生成差异、审批。
- [x] 策略区支持信任级别切换、生效级别与降级原因展示、暂停/评估开关、手动跑一轮、议题认领/忽略、版本回滚。
- [x] `AdvancedSettings/index.tsx`：新增「自迭代」标签页与权限映射。
- [x] `locales/zh.json`、`locales/en.json`：`advancedSettings.evolution.*` 与 `nav.evolution` 对齐。

## T7 验证

- [x] `tests/unit/evolution/`：门禁、信号聚合、提案应用/回滚、代码沙箱越界与 diff、路由注册。
- [x] `tests/unit/infra/test_upgrade_guard.py`、`test_auto_update.py`：台账确认、回滚建议、策略循环。
- [x] `tests/integration/test_evolution_api.py`：真实 HTTP 全链路 13 例（含沙箱跑 pytest 与源仓库不变、策略往返、议题与 run-once、版本与评估查询）。
- [x] `pytest` 相关用例、`ruff check` 新增文件。
- [x] `npx tsc -b`、`npx vitest run` 相关用例、`npx eslint` 新增文件。

## T8 评估闭环（P0）

- [x] `infra/evolution/eval/golden.py`：内置金标准任务集、`HAPPYCLAW_EVOLUTION_GOLDEN` 覆盖与 `load_suite`。
- [x] `infra/evolution/eval/metrics.py`：`TaskResult`、`EvalSnapshot.build`、`EvalStore`（落 `eval/<id>.json`）。
- [x] `infra/evolution/eval/compare.py`：四项指标阈值与回归判定。
- [x] `infra/evolution/eval/runner.py`：复用网关流式入口执行任务集，聚合 token/工具调用/错误/延迟。
- [x] `infra/evolution/apply_flow.py`：应用前后评估、回归自动回退、`EVOLUTION_EVAL_REGRESSED`。
- [x] `infra/evolution/service.py`：`record_eval`；应用后 `diff` 以应用前快照为基线。

## T9 自发掘（P1）

- [x] `infra/evolution/mining.py`：`Issue`、`IssueQueue`（30 天去重 + 0.8 相似度 + claim/dismiss/complete）、`SignalMiner`（失败任务/被拒提案/评估快照/Bao `eval_status` 低分/HITL 拒绝/用户追加纠正）。
- [x] `infra/gateway/hitl/store.py` + `coordinator.py`：`mark_resolved("rejected")` 钩子把 `hitl.denied` 写入 `audit_log`，供自发掘读取。
- [x] `infra/evolution/loop.py`：`EvolutionLoop` 周期挖掘、`EvolutionRuntime`、`build_runtime`。

## T10 自执行（P2）

- [x] `infra/evolution/executor.py`：`Budget`（每日配额 + 连续失败 24h 熔断）、`SelfTaskRunner.run_once`。
- [x] `api/routers/evolution.py`：`POST /run-once` 手动触发，受策略与配额约束。

## T11 自编译与自覆写（P3/P4）

- [x] `infra/evolution/code_lab.py`：`build(job_id)` 沙箱构建（`--no-isolation` 优先、900s 超时、产物 sha256/version 写入 `job.build`、证据追加构建段）。
- [x] `infra/evolution/models.py`：`CodeJob.build` 序列化。
- [x] `infra/evolution/artifact.py`：产物校验与版本号提取。
- [x] `infra/evolution/merge.py`：`RepoMerger`——仅干净仓库、只落 `evolution/auto` 分支、失败自动反向应用。
- [x] `infra/evolution/canary.py`：金丝雀安装到临时目录并探测 `/api/health`。
- [x] `infra/evolution/promote.py`：`stage/promote/rollback/versions/current`，Linux 符号链接原子切换、Windows 指针 + 延迟重启；`rollback(version)` 支持回退到指定版本。

## T12 策略、信任根与审计（P5）

- [x] `infra/evolution/policy.py`：`evolution.*` 设置键、默认值、`effective_level` 降级链、环境变量暂停。
- [x] `infra/evolution/trust_root.py`：关键控制代码哈希清单，首次 pin，启动校验失败降级 L0。
- [x] `infra/evolution/audit.py`：自动动作统一审计（`actor="evolution"`）。
- [x] `infra/server_boot.py`：启动信任根校验、自治循环启动与停止。
- [x] `api/routers/evolution.py`：`GET/PATCH /policy`、`GET /issues`、`POST /issues/{id}/claim|dismiss`、`POST /run-once`、`GET /eval/{proposal_id}`、`POST /code/jobs/{id}/build|promote|merge`、`GET /versions`、`POST /versions/{version}/rollback`（构建受 `build_enabled` 约束、合并受生效级别约束）。
- [x] `infra/errors.py` + `i18n/{zh,en}.json` + `dashboard/src/locales/{zh,en}.json`：`EVOLUTION_EVAL_REGRESSED`、`EVOLUTION_ISSUE_NOT_FOUND`、`EVOLUTION_BUILD_DISABLED`、`EVOLUTION_MERGE_BLOCKED`。
- [x] `infra/evolution/executor.py` 与 `loop.py`：自动应用必须经过评估包装、受生效级别与证据来源约束；`skipped` 不消耗配额。

## T13 闭环验证

- [x] `tests/unit/evolution/test_policy.py`、`test_eval.py`、`test_mining.py`、`test_loop.py`、`test_executor.py`、`test_build.py`、`test_canary.py`、`test_promote.py`、`test_trust_root.py`、`test_merge.py`。
- [x] `tests/integration/test_evolution_api.py` 追加策略往返、议题与 run-once、版本与评估查询、构建开关拦截、合并级别拦截与 L2 合并到 `evolution/auto`。
- [x] `ruff check` 与 `mypy src/happyclaw/infra/evolution` 全绿。
- [x] `tests/unit/api`、`tests/unit/agents`、`tests/unit/infra`、`tests/unit/evolution` 回归通过。
