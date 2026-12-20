# 认知层任务清单

## T1 统一表示与融合

- [x] `cognition/vectors.py`：分词（latin/CJK 词与字）、特征哈希向量、余弦、Jaccard、加权均值。
- [x] `cognition/schema.py`：`Modality`、`Percept`、`CrossModalLink`、`UnifiedContext`、模态可靠度。
- [x] `cognition/fusion.py`：文本视图、加权向量、跨模态实体链接、覆盖率/置信度。
- [x] `cognition/ingest.py`：会话消息内容块 → Percept（text/image/audio/video/file）。
- [x] 单测：确定性、归一化、去重、跨模态链接、音频低可靠度、摄取与空块过滤。

## T2 长期记忆与迁移

- [x] `cognition/memory.py`：`Episode` 原子落盘、混合召回、`transfer()` 去重聚合、`stats()`。
- [x] 抗哈希噪声：无共享词且余弦 < 0.6 不召回。
- [x] 单测：写入/召回、Episode 往返、相似任务迁移与无关任务过滤。

## T3 无标注知识归纳

- [x] `cognition/knowledge.py`：`KnowledgeInductor`（n-gram/实体支持度）。
- [x] `KnowledgeLedger`：按语句合并、证据并集、置信度单调不减、版本号、`last_seen`。
- [x] `iterate()` 返回 `KnowledgeDelta`；`decay()` 软弃用。
- [x] 单测：支持度过滤、累积版本、衰减、显式弃用。

## T3.5 多步决策规划

- [x] `cognition/planner.py`：`DecisionStep` / `DecisionPlan` / `DecisionPlanner`。
- [x] 步骤：perceive → recall → ground → verify → execute → record，带依赖与置信度。
- [x] `CognitionService.plan()`、`POST /cognition/plan`、`cognition_plan` 工具。
- [x] 单测：步骤顺序/依赖、无证据降级、链不完整告警；集成：`/plan` 返回 verify 证据。

## T4 可解释推理与因果

- [x] `cognition/reasoning.py`：`Fact`/`Rule`/`ReasoningStep`/`ReasoningChain`。
- [x] 前向链：前提必须成立、`min × rule` 置信度、循环终止、`explain()` 文本。
- [x] `CausalModel`：时序强度、`min_support`、`intervene()`、`counterfactual()`、`causes_of()`。
- [x] 单测：传递链、否定、多前提、置信度、循环、因果强度/干预/反事实。

## T5 能力注册与编排

- [x] `cognition/registry.py`：注册/注销、依赖拓扑排序、重名/缺依赖/环检测、健康探针。
- [x] `cognition/service.py`：`CognitionService`（ingest/remember/learn/think/benchmark/status）。
- [x] 默认注册 5 项能力；`CognitionResult` 输出答案、链条、证据、置信度、警告。
- [x] 单测：顺序、拒绝重复、探针、think 组合、知识进入 think、基准不污染真实记忆。

## T6 三维度评估

- [x] `cognition/evaluation.py`：推理/泛化/自改进用例与打分器。
- [x] 总分权重 0.4/0.3/0.3；报告落盘 `cognition/benchmarks`。
- [x] 单测：三维度满分/部分分、聚合、落盘。

## T7 HTTP 与接线

- [x] `api/routers/cognition.py`：status/capabilities/think/remember/recall/learn/knowledge/benchmark。
- [x] `api/app.py` 挂载；`require_permission("update")`；Pydantic 入参校验。
- [x] 集成测试：状态、带感知与链条的 think、记忆往返、学习+基准。
- [x] `cognition/tools.py`：`cognition_perceive` / `cognition_recall` / `cognition_reason` / `cognition_remember` / `cognition_causal` 挂到独立专家。
- [x] 工具加入 `HITL_TOOL_EXCLUDE`；zh/en 后端与 Dashboard 标签同步。
- [x] `/causal` 端点（effects/intervene/counterfactual）与工具、集成测试。
- [x] `/memory` 与 `/benchmarks` 可观测性端点。

## T8 文档与验证

- [x] `docs/specs/cognition/spec.md`。
- [x] `ruff` / `mypy` / 单元 / 集成全部通过。

## T9 Dashboard 面板

- [x] `dashboard/src/api/modules/cognition.ts`：状态/知识/记忆/基准/计划类型与调用。
- [x] `pages/Settings/AdvancedSettings/CognitionPanel.tsx`：总览/知识/记忆/决策计划四个分区。
- [x] 高级设置新增 `cognition` tab，权限 `update`，`parseTab` 与 switch 分支。
- [x] zh/en 增加 `nav.cognition` 与 `advancedSettings.cognition.*`。
- [x] `tsc -b` 与 `localeParity` 通过。

## T10 自主学习闭环

- [x] `cognition/autolearn.py`：`digest_turn()` 回合摘要、`AutoLearner` 记忆写入 + 文档缓冲 + 批量归纳。
- [x] `HistoryMixin._auto_learn_turn` 挂到 `_record_turn_history`，失败回合传 `failed=True`。
- [x] `HAPPYCLAW_COGNITION_AUTOLEARN` 开关；`POST /cognition/consolidate` 手动归纳。
- [x] `/status` 增加 `autolearn.pending`；Dashboard 总览显示待归纳文档并可一键归纳。
- [x] 单测：摘要提取、短回合跳过、批量触发、失败标记、开关、hook 守卫；集成：status + consolidate。

## T11 自动召回注入

- [x] `memory/index.jsonl` 追加式索引：`remember` 追加、`list_episodes` 单文件读取、缺失时从 episode 文件重建、坏行跳过。
- [x] `knowledge/index.jsonl` 追加式索引：`upsert`/`deprecate` 追加、`list_atoms` 按 id 取最新行、缺失时重建。
- [x] `cognition/middleware.py`：`CognitionContextMiddleware` 在本轮首次模型调用把经验/知识追加到系统提示末尾。
- [x] 挂到 `_agent_middleware_chain`；`HAPPYCLAW_COGNITION_CONTEXT=0` 可关闭；召回失败不影响回合。
- [x] 单测：文本提取、首调用判定、空召回、渲染、非首调用跳过、开关、异常兜底；`test_agent_manager` 断言中间件已挂载。

## T12 跨模态事实进入推理

- [x] `CrossModalLink.shared`：记录共享词（长度倒序），链接不再是不可解释的数字。
- [x] `UnifiedContext.facts`：链接转成「X 同时出现在 模态A 与 模态B」的前提，最多 8 条。
- [x] `CognitionService.think()/plan()` 把 `context.facts` 并入推理前件；`cognition_perceive` 工具返回 `facts`。
- [x] 单测：共享词、事实生成、同模态不连边；服务层规则命中跨模态事实；集成：`/think` 端到端证明前件由融合器产生。
- [x] 基准新增 `cross-modal-shared-entity` 推理用例：前件由 `MultimodalFuser` 现场推导，同时验证融合与推理。
- [x] `DecisionPlanner` 的 `perceive` 步骤在 rationale 里引用跨模态关联，计划本身可解释。

## T13 经验反馈闭环

- [x] `cognition/feedback.py`：`LessonFeedback` 记录每条经验的应用/成功/失败，Laplace 平滑可靠性，`rank()` 稳定排序。
- [x] `AutoLearner.observe` 在写 episode 前读取可迁移经验并记反馈，避免自记功。
- [x] `CognitionService.transfer()` 按可靠性重排；`think`/`plan`/中间件统一走它。
- [x] `/status` 增加 `feedback`；Dashboard 记忆页展示经验可靠性。
- [x] 单测：平滑初值、记功/记过、去重、排序稳定性、坏文件、autolearn 反馈、服务层重排、status；集成：status 含 feedback。

## T14 计划执行跟踪

- [x] `planner.py`：`StepOutcome` / `PlanProgress` / `DecisionPlanner.track()`，按依赖判定阻塞、给出下一步与已验证置信度。
- [x] `DecisionStep.from_dict` / `DecisionPlan.from_dict`，计划可 JSON 往返。
- [x] `CognitionService.track_plan()`；`POST /cognition/plan/track`。
- [x] Dashboard 决策计划页：每步可选待执行/已完成/失败，顶部显示已完成数、下一步、被阻塞与失败步骤。
- [x] 单测：无结果、推进解锁、失败阻塞、全部完成、JSON 往返；集成：`/plan/track` 端到端。

## T15 因果日志

- [x] `cognition/causal_journal.py`：`CausalObservation` + 有界 `CausalJournal`（默认保留最近 500 条）。
- [x] `TurnDigest` 记录回合起止时间，`causal_observations()` 产出「工具 → 任务成功/失败」「错误 → 任务失败」。
- [x] `AutoLearner.observe` 写入日志；`CognitionService.causal_from_journal()`；`/status` 增加 `causal`。
- [x] `cognition_causal` 工具与 `POST /causal` 支持 `use_journal`；Dashboard 总览显示因果观测数。
- [x] 单测：读写往返、容量上限、空值忽略、坏文件、摘要产出、成功/失败映射、autolearn 写入、服务层查询、空日志提示；集成：`/causal` 日志模式。

## T16 因果规则进入推理

- [x] `CausalJournal.rules(min_support, min_strength)`：把强度足够的边转成 `Rule`，置信度取边强度，说明写明观测次数；弱边直接丢弃。
- [x] `CognitionService.think()` / `plan()` 增加 `use_causal`，把日志规则并入有效规则集，观测到的关联成为可演绎前提。
- [x] `cognition_reason` 工具增加 `use_causal`；`POST /think`、`POST /plan` 的 `ThinkBody` 同步暴露该开关。
- [x] Dashboard 决策计划页增加「使用因果规则」复选框，勾选后请求带 `use_causal`。
- [x] 单测：弱边被过滤、`think` 使用日志规则推出结论、工具 `use_causal` 生效；集成：`/think` 带 `use_causal` 端到端。

## T17 计划重规划

- [x] `planner.py`：`ReplanResult` + `DecisionPlanner.replan()`，丢弃已完成/已跳过步骤、失败步骤替换为 `recover-<id>`、幸存步骤依赖重连。
- [x] 修复步骤引用失败备注与可迁移经验；`CognitionService.replan()` 未显式传经验时自动 `transfer()` 取同类任务经验。
- [x] `POST /cognition/plan/replan` 返回修复前 `progress` 与 `plan/reason/dropped/added/kept`。
- [x] Dashboard 决策计划页：有失败步骤时出现「重规划」按钮，重规划后展示新计划与修复原因。
- [x] 单测：无失败保持原计划、失败替换与依赖重连、丢弃已完成、引用经验、跳过依赖视为满足、空计划、JSON 往返、服务层经验来源；集成：`/plan/replan` 端到端。

## T18 反向推理与缺口分析

- [x] `reasoning.py`：`Gap(goal, missing, rule_id, confidence, deeper)` + `ReasoningEngine.gaps()`，规则反向搜索、按「缺得最少 → 置信度最高」排序、`deeper` 递归解释、环与深度保护。
- [x] `think()` 返回 `gaps` 并追加「还缺前提：…」告警；`plan()` 把缺口变成 `verify` 步骤（`补齐推理前提`），`DecisionPlan.gaps` 随计划往返。
- [x] `cognition_reason` 工具返回 `gaps`；`/think`、`/plan` 响应同步暴露。
- [x] Dashboard 决策计划页展示「缺失前提」标签，悬停显示完整解释。
- [x] 基准新增 `abduction-missing-premise` 用例：推不出时必须点名缺失前提，否则该用例不得分。

## T19 经验淘汰与记忆时效

- [x] `feedback.py`：`LessonStat.retired`（`applied ≥ 3` 且可靠性 `< 0.4`）、`LessonFeedback.retired()`、`rank()` 剔除淘汰经验、`summary()` 标记 `retired`。
- [x] 淘汰是降级而非删除：`record()` 继续统计，可靠性回升后自动恢复；`/status` 增加 `retired_lessons`。
- [x] `memory.py`：召回打分改为 `0.7 余弦 + 0.2 Jaccard + 0.1 时效`，时效按 30 天半衰期衰减，`RecallHit.recency` 随结果返回。
- [x] Dashboard 记忆页：经验可靠性表新增「状态」列（生效/已淘汰），标题旁显示已淘汰数量。
- [x] 单测：淘汰阈值与证据量、淘汰后退出 `rank()`、可靠性回升后恢复、`summary` 标记、`status` 计数、服务层迁移剔除淘汰经验、召回同相似度时取近期、时效半衰期与 `to_dict`。

## T20 跨模态一致性校验

- [x] `schema.py`：`ModalConflict`（实体、两个模态、两个数值、可读 detail）+ `UnifiedContext.conflicts`。
- [x] `fusion.py`：从文本投影读出 `(实体, 数值)`，同一实体跨模态相差超过 `max(1, 5%)` 记为冲突；冲突事实排在 `facts` 最前并产出 `「X」在 A 与 B 上数值不一致` 前件；每个冲突扣 0.1 融合置信度。
- [x] `planner.py`：`perceive` 步骤引用冲突原文；`cognition_perceive` 工具返回 `conflicts`。
- [x] `cognition_recall` 工具改走 `service.transfer`，与 `think`/`plan`/中间件一致地过滤掉已淘汰经验。
- [x] 基准新增 `cross-modal-conflict` 用例：冲突前件由融合现场推导，规则须据此推出「需要人工核实」。
- [x] 单测：冲突内容与 detail、接近数值不算冲突、冲突拉低置信度、同模态不冲突、计划引用冲突、工具返回冲突、召回剔除淘汰经验、基准用例；集成：`/think` 数值冲突端到端。

## T21 因果根因链

- [x] `reasoning.py`：`CausalPath` + `CausalModel.explain(effect)`，从无入边的根因向前搜索，强度相乘取最高、同强度取更短链，环内退化为最强直接入边。
- [x] `CausalPath.explain()` 渲染成 `「A」→(x)「B」→(y)「C」（N 步，链路强度 z）`。
- [x] `CognitionService.causal()` / `causal_from_journal()` 支持 `query="explain"`（`effect` 为目标，空日志返回 `path: None`）；`cognition_causal` 工具与 `POST /causal` 同步暴露。
- [x] 单测：根因链、同强度取短、无证据返回 None、`max_depth` 生效、环终止、服务层观测与空日志、工具观测与日志、`explain()` 文案；集成：`/causal` explain 端到端。

## T22 基准趋势与回归闸门

- [x] `evaluation.py`：`DimensionDelta` / `BenchmarkTrend` / `BenchmarkReport.compare()`，跌幅超过 `REGRESSION_THRESHOLD = 0.05` 记为回退；`DimensionScore.from_dict` / `BenchmarkReport.from_dict` 支持从历史报告重建。
- [x] `save_report` 同一秒多次运行追加后缀，避免覆盖基线。
- [x] `CognitionService.benchmark_trend()`（不足两次返回 `None`）+ `GET /benchmarks/trend`。
- [x] Dashboard 基准页显示「较上次」总分与各维度增减，回退标红。
- [x] 单测：回退标记、小幅下降不算回退、报告往返、同秒保存不覆盖、服务层趋势；集成：`/benchmarks/trend` 端到端。

## T23 因果风险提示进入回合

- [x] `reasoning.py`：`FAILURE_EFFECTS` + `CausalModel.risks()`（只保留指向失败效果的边，按强度与观测次数排序，可设阈值与上限）。
- [x] `CausalJournal.risks()` 从回合观测归纳风险；`causal()` / `causal_from_journal()` 支持 `query="risks"`，工具与 `POST /causal` 同步暴露。
- [x] `middleware.py`：brief 最前面加「风险提示」，字符上限截断时不会先丢警告。
- [x] 单测：模型风险筛选/阈值/上限、日志风险、服务层风险与空日志、工具风险、brief 含风险且排在经验之前、证据不足时不出现；集成：`/causal` risks 端到端。

## T24 知识进入推理前提

- [x] `think()` / `plan()`：`use_knowledge=True` 时把检索到的知识陈述并入前提，置信度取原子置信度；显式 `facts` 优先，重复陈述不重复注入。
- [x] 单测：知识陈述作为规则前件可推出结论且置信度受原子上限约束、`use_knowledge=False` 时不成立、计划中的 `verify` 变为「验证推理链」且无缺口；集成：`/learn` → `/think` 端到端。

## T25 推理矛盾检测

- [x] `reasoning.py`：`_negations()`（中文否定词贴首词、英文 `not`/`no` 前导）+ `ReasoningEngine.contradictions()`；`ReasoningChain.contradictions` 随结果返回，`explain()` 追加「结论自相矛盾」。
- [x] `think()` / `plan()` 把矛盾写进告警；目标推不出时也照样报告冲突。
- [x] 基准新增 `contradiction` 用例（`expected_contradictions`），静默保留一条结论的引擎不得分。
- [x] 单测：矛盾对与文案、一致规则无矛盾、英文否定、目标缺失时仍报告、服务层告警、计划告警、基准用例；集成：`/think` 矛盾端到端。
- [x] 单测：缺口内容与置信度、可推出时为空、最省力路径排序、`deeper` 解释、环终止、JSON 往返、计划补前提步骤、服务层与工具；集成：`/think` + `/plan` 缺口端到端。

## T26 计划置信度纳入历史成功率

- [x] `memory.py`：`TransferPlan` 增 `success_rate`（按相似度加权的成功率）与 `samples`（命中数），`to_dict()` 一并输出；`transfer()` 用命中 episode 的 `success` 计算。
- [x] `planner.py`：`recall` 步骤说明前置「历史同类任务 N 次，成功率 X%」；置信度增量按 `0.15 × success_rate` 缩放（无历史按 1.0）；成功率 < 50% 时告警「执行前先确认前提」。
- [x] `DecisionPlan.memory` 返回同一份迁移摘要，`/plan` 响应可直接核对置信度来源；`from_dict` 保留该字段。
- [x] 单测：成功率与样本数计算、无历史时 `samples=0`、说明与告警文案、置信度随成功率单调、计划 `memory` 字段；集成：两次 `/remember`（一成一败）→ `/plan` 的 `recall` 说明含「成功率 50%」且 `memory.samples == 2`。

## T27 计划跨回合持久化

- [x] `plans.py`：`StoredPlan`（计划 + 最近进度 + 时间戳）与 `PlanStore`（`save` / `load` / `record` / `list`），落盘 `~/.happyclaw/cognition/plans/<id>.json`；同 id 保存保留 `created_at` 与已有进度。
- [x] `planner.py`：`PlanProgress.from_dict`，使进度可随计划一起持久化与恢复。
- [x] `service.py`：`save_plan` / `load_plan` / `list_plans` / `track_stored`（跟踪后写回进度）。
- [x] `api/routers/cognition.py`：`/plan` 支持 `persist=true` 返回 `plan_id`；`/plan/track`、`/plan/replan` 支持 `plan_id`（修复后沿用同一 id 并落盘）；新增 `GET /plans`、`GET /plans/{id}`（不存在 404）。
- [x] 单测：存取往返、未知 id、进度写回与重载、同 id 保存保留身份与进度、列表倒序、坏载荷拒绝、服务层跟踪；集成：`persist` → `plan_id` → 跨回合 `track` → `GET /plans` 进度可见 → `replan` 沿用同一 id。
- [x] `middleware.py`：`brief()` 最前面加「未完成的计划」（`open_plans()`，带下一步），让下一回合直接接上上一回合的进度；已完成的计划不再出现。
- [x] 单测：未完成计划进入 brief 且含下一步、完成后不再出现、`open_plans()` 过滤已完成；Dashboard 计划页新增「保存计划」开关、计划 ID 标签与「已保存的计划」列表（点击恢复计划与步骤状态）。

## T28 过程迁移（复用已完成计划的步骤顺序）

- [x] `plans.py`：`PlanStore.similar(task)` 只在已完成计划中按 `0.7×余弦 + 0.3×词 Jaccard` 检索（阈值 0.6，默认取 1 份）；`list` 更名为 `recent`，避免遮蔽内置 `list` 导致类型解析错误。
- [x] `planner.py`：`PlanTemplate(id, task, steps, confidence)` 与 `reuse` 步骤——说明引用原计划的证据步骤顺序，证据为原计划 id，置信度取原计划置信度并 +0.1；空模板不生成步骤。
- [x] `service.py`：`plan(use_plans=True)` 用 `_plan_template()` 把最相似的已完成计划转成模板；`api/routers/cognition.py` 的 `PlanBody.use_plans` 可关闭。
- [x] 单测：`similar` 只返回已完成计划、无关任务不匹配、按分数排序；`reuse` 步骤文案/证据/依赖与置信度提升、空模板忽略；服务层复用与 `use_plans=False`；集成：完成一份计划后新任务出现 `reuse` 步骤且证据为原 `plan_id`；Dashboard 计划页新增「复用已完成计划」开关，工具描述同步。

## T29 反事实必要性推理

- [x] `reasoning.py`：`Counterfactual(cause, effect, reachable, necessary, strength_without, alternative)` 与 `CausalModel.counterfactual_detail()`——移除该因的出边后重跑根因搜索：仍有替代链则只是充分原因之一，否则是必要条件；`explain()` 渲染两种结论。`counterfactual()` 保留为可达性布尔值。
- [x] 抽出 `_adjacency()` / `_strongest_path(blocked=…)` / `_reachable_from_roots()`：直接入边只有在它的因仍然可达时才算替代路径，避免把断掉的碎片当成另一条解释。
- [x] `service.causal` 的 `counterfactual` 返回 `supported`（兼容旧字段）+ `necessary` / `strength_without` / `alternative` / `explanation`；空日志分支返回同形状结果。
- [x] 单测：必要条件、替代根因、无因果链三种情形与文案；服务层必要性与空日志形状；集成：`/causal` 反事实返回 `necessary=true` 且解释含「必要条件」。

## T30 基准覆盖反事实与过程迁移

- [x] `evaluation.py`：`CausalCase` + `evaluate_causal()`（可达性 + 必要性判定）、`ProcedureCase` + `evaluate_procedure()`（落盘已完成计划 → 相似任务检索命中）；`_merge_dimensions()` 按用例数加权合并子套件并保留部分得分，`details` 用 `suite` 标明来源。
- [x] 默认用例：反事实 3 条（必要条件 / 替代根因 / 无因果链）、过程 3 条（部署 / 文档 / 日程）；`BenchmarkSuite.run` 新增 `plan_factory`，`service.benchmark()` 传入 scratch `PlanStore`。
- [x] 单测：反事实三条用例全过、错误必要性判定不得分；过程用例全过、无关探测不得分；套件合并后 `reasoning.total = 9 + 3`、`generalization.total = 3 + 3` 且 `suite` 标签正确；集成：基准与趋势仍为三维度、分数 1.0。

## T31 跨模态时序一致性

- [x] `schema.py`：`ModalConflict` 增 `stale_id` / `stale_seconds` 与 `stale` 属性，`to_dict()` 一并输出。
- [x] `fusion.py`：`stale_after`（默认 300 秒）——两个感知都带 `created_at` 且相差超过窗口时，较旧一方标为过期，`detail` 追加「可能已过期」，事实通道追加 `「使用率」的 image 观测已过期`；过期冲突只扣一半置信度，缺时间戳不判过期。
- [x] `api/routers/cognition.py`：`PerceptBody.created_at`，HTTP 调用方可传观测时间。
- [x] 基准：`ReasoningCase.percepts` 支持第三元素时间戳，新增 `cross-modal-stale` 用例（规则前件为过期事实）。
- [x] 单测：过期冲突标记/文案/事实、近期观测不算过期、过期冲突置信度高于实时冲突、缺时间戳不判过期、计划 `perceive` 引用过期说明、基准用例通过；集成：`/plan` 感知带时间戳时 `perceive` 说明含「可能已过期」。

## T32 计划完成写回记忆

- [x] `service.track_stored`：计划首次变为完成时调用 `_remember_plan()` 写回 episode（`tags=("plan",)`、`success=True`、lessons 取证据步骤动作）；已完成计划重复跟踪不重复写入。
- [x] 闭环：执行计划 → episode → 下一同类任务的 `recall`（经验 + 成功率）与 `reuse`（过程模板），计划从「消费知识」变为「生产经验」。
- [x] 单测：完成计划写回一条 episode 且含证据步骤经验、重复跟踪不重复、未完成计划不写；集成：`persist` → 全部完成 → `/memory` 出现 `plan` 标签 episode → 新任务 `recall` 引用该经验。

## T33 计划风险前置

- [x] `planner.py`：`plan(risks=…)` 生成 `risk` 步骤（「避开已知失败模式」），说明引用失败模式与强度/观测次数，证据为 `因→果`，`execute` 依赖它，置信度 +0.05。
- [x] `service.plan`：`use_causal=true` 时取 `CausalJournal.risks(limit=2)` 传入；无目标可验证时该开关也不再是空操作。
- [x] 单测：`risk` 步骤文案/证据/依赖与置信度提升；服务层 `use_causal` 开/关对比；集成：`/plan` 在日志有失败模式时返回 `risk` 步骤且证据为 `工具 shell→任务失败`。

## T34 经验沉淀为知识

- [x] 新增 `promotion.py`：`promote_lessons(memory, ledger, episode)`——成功 episode 的 lesson 在成功 episode 中出现 ≥2 次即写成 `kind="lesson"` 原子，语句带任务范围，置信度 `0.5 + 0.1×(次数−1)`（上限 0.95），证据为最近 5 条 episode id；失败 episode 不计入。
- [x] `knowledge.py`：`assert_atoms()` 公开入口（新迭代 + upsert，不触发衰减）。
- [x] `service.remember()` 与 `AutoLearner.observe()` 都调用 `promote_lessons()`，显式记忆与自动学习两条路径一致。
- [x] 单测：两次成功才沉淀、失败不沉淀、原子可被 `relevant_knowledge()` 检索、自动学习重复回合沉淀；集成：两次 `/remember` → `/knowledge` 出现 lesson 原子 → `/plan` 的 `ground` 步骤引用它。

## T35 基准覆盖经验沉淀

- [x] `evaluation.py`：`PromotionCase` + `evaluate_promotion()`——成功 episode 流 → `promote_lessons()` → 检查原子存在且与探测任务有词重叠；达到最小支持即满分，多花 episode 按比例扣分；`_merge_dimensions` 并入自改进维度。
- [x] 默认用例 2 条（部署 / 文档），`BenchmarkSuite` 新增 `promotion_cases`；自改进维度变为「文档批次 + 经验沉淀」两个子套件。
- [x] 单测：两条用例均在最小支持处获得满分、不可检索的经验不得分、套件合并后 `improvement.total = 2 + 2` 且分数 0.875；集成：基准与趋势仍为三维度。

## T36 组合任务的过程迁移

- [x] `planner.py`：`split_task()` 按连接词（`并`/`然后`/`接着`/`再`/`and`/`then`，需两侧空格）与标点拆分有序子任务；`plan(templates=…)` 为每份模板生成 `reuse`、`reuse-2`…，`execute` 依赖全部，置信度首份 +0.1、后续 +0.05。
- [x] `service._plan_templates()`：逐个子任务检索已完成计划并按 id 去重；单任务请求行为不变。
- [x] 单测：两份模板生成两个 `reuse` 步骤且依赖齐全、`split_task` 不拆「合并」、服务层组合任务分别引用两份计划；集成：完成部署与文档两份计划后，组合任务返回 `reuse` + `reuse-2` 且证据不同。

## T37 跨模态趋势推理

- [x] `schema.py`：`ModalTrend(entity, first, last, first_value, last_value)` 与 `direction` / `delta` / `detail`；`UnifiedContext.trends` 一并输出。
- [x] `fusion.py`：同一实体在两个带时间戳的跨模态读数上数值不同时按时间排序产出趋势，事实通道追加 `「使用率」从 62 变为 98（image → text）`；缺时间戳或同模态不产生趋势。
- [x] `planner.py`：`perceive` 说明追加「跨模态趋势：…」，与冲突、过期并列。
- [x] 基准：新增 `cross-modal-trend` 用例（规则前件为趋势事实）；单测：趋势方向/差值/事实/序列化、无时间戳与同模态不产生趋势、计划引用趋势、基准用例通过；集成：`/plan` 感知带时间戳时 `perceive` 说明含「从 62 变为 98」。

## T38 计划执行写入因果日志

- [x] `service.track_stored`：新失败步骤记为 `步骤动作 → 任务失败`，首次完成时证据步骤记为 `步骤动作 → 任务成功`（时间戳取计划创建与当前时刻）；重复跟踪同一失败不重复记录。
- [x] 闭环：步骤反复失败 → `risks()` 命中 → 下一次 `use_causal=true` 的计划出现 `risk` 步骤，计划执行反过来修正计划。
- [x] 单测：失败步骤写入日志且不重复、两次失败成为风险并进入 `risk` 步骤、完成时写入成功观测；集成：两次失败跟踪后 `/plan?use_causal=true` 的 `risk` 步骤引用该步骤动作。

## T39 评测驱动遗忘阈值

- [x] `service.decay_policy()`：读最近两次基准报告，自改进维度回退时 `max_unseen=5`（先保住已有知识），否则默认 3；无基线时也用 3 并说明理由。
- [x] `service.learn()` 用 `decay_policy()` 的阈值调用 `ledger.iterate()`，评测结果直接调节知识更新节奏；`status()` 暴露 `decay_policy`。
- [x] 单测：无基线→3、回退→5、回退时旧知识保留更久、默认阈值下过期知识被淘汰、`status` 含策略；集成：`/status` 含 `decay_policy`。

## T40 置信度校准

- [x] 新增 `calibration.py`：`CalibrationJournal.predict()` 记录每次给出的置信度，`resolve()` 在结果回来时结算最新一条任务词重叠 ≥ 0.5 的未结算预测（一条只结算一次）；`stats()` 给出 Brier、偏差、平均置信度、实际成功率与收缩系数。
- [x] `service.think()` / `service.plan()` 用 `factor()` 收缩后给出置信度并记录预测；`service.remember()` 与 `AutoLearner.observe()` 结算预测，显式记忆与自动学习两条路径一致。
- [x] 校准即自我修正：已结算 ≥ 4 条且偏差 > 0.15 时系数取 `observed / mean_predicted`（下限 0.5）；偏保守只记录不放大；样本不足时系数恒为 1.0。
- [x] 单测：Brier/偏差计算、按任务重叠结算、无关任务不结算、重复结算无效、样本不足不校准、偏保守不放大、日志上限；服务层：过度自信后置信度降到 0.5、校准良好时不变、计划置信度同样收缩、`status` 含 `calibration`；自动学习：回合结果结算预测；集成：`/status` 含 `calibration`，四次「说 1.0 却失败」后 `/think` 置信度降为 0.5。

## T41 基准覆盖置信度校准

- [x] `evaluation.py`：`CalibrationCase` + `evaluate_calibration()`——把 `(置信度, 结果)` 流回放进真实 `CalibrationJournal`，检查偏差方向（over/under/calibrated）、Brier 上界与收缩系数；每个用例先 `clear()`，避免共享 scratch 存储互相污染。
- [x] 默认用例 4 条（过度自信收缩到 0.5、校准良好保持 1.0、偏保守只记录、样本不足不校准），并入自改进维度；`BenchmarkSuite.run()` 新增必填 `calibration_factory`，`service.benchmark()` 传入 scratch 日志。
- [x] 单测：四条用例全过、声称「永不收缩」的日志不得分、偏差方向判错不得分、套件合并后 `improvement.total = 2 + 2 + 4` 且分数 0.9375；集成：基准与趋势仍为三维度。

## T42 最小解释（必要 vs 可省略前提）

- [x] `reasoning.py`：`Justification(goal, complete, necessary, redundant, given)` 与 `ReasoningEngine.justification(goal)`——把链上触达的每个输入前提依次移除后重跑闭包，目标仍可推出则该前提可省略，否则必要；目标本身是输入事实时 `given=True`；`explain()` 渲染必要/可省略两组。
- [x] `service.think()` 在链完整时把 `justification` 放进结果（`CognitionResult` 新增字段，`to_dict` 一并输出），`/think` 与 `cognition_think` 工具自动带上。
- [x] 基准：`ReasoningCase` 新增 `expected_necessary` / `expected_redundant`（`None` 跳过），`evaluate_reasoning` 用集合相等判定；默认用例 3 条（全必要、全可省略、混合）。
- [x] 单测：必要/可省略分离、目标即事实、不可推出、服务层两种情形、基准用例通过且错误期望不得分；集成：`/think` 返回 `justification` 且可省略前提正确。

## T43 图式记忆（episode 整合）

- [x] `memory.py`：`Schema` / `ConsolidationResult` 与 `CognitiveMemory.consolidate()`——任务词重叠 ≥ 0.75 的 episode 聚成一族，≥ 2 条才生成图式（代表任务、最近结果、按出现次数排序的经验并集、聚合成功率、样本数、来源 id）；单条不生成图式；图式落盘 `memory/schemas/`。
- [x] `transfer()` 优先用匹配（词重叠 ≥ 0.45）的图式：成功率覆盖整族，不再取决于召回恰好返回哪 top-k 条；无图式时回退到原 episode 聚合。`stats()` 暴露 `schemas`。
- [x] `service.consolidate()` 同时跑归纳与图式化并返回 `{"delta", "memory"}`；`POST /consolidate` 透传；`AutoLearner` 每 20 个回合自动图式化一次（计数存 `pending.json` 的 `turns`）。
- [x] 基准：`SchemaCase` + `evaluate_schema()` 并入泛化维度（3 条用例，每条独立临时目录，避免整族聚合被上一个用例污染）。
- [x] 单测：近重复折叠、单条不折叠、经验按出现次数排序、图式优先于 top-k、服务层 `consolidate` 返回图式、自动学习每 N 回合图式化、基准用例通过且错误样本数不得分；集成：`/consolidate` 返回 `memory` 且 `/status` 的 `memory.schemas` 为 1。

## T44 能力模块自注册与健康诊断

- [x] `registry.py`：`ModuleHealth(ok, detail, metrics)`；`Capability.diagnose()` 接受 `bool` 或 `ModuleHealth` 探针，异常捕获为不健康并写明原因；`health()` 保持布尔兼容。
- [x] `CapabilityRegistry.register(allow_missing=True)` 允许插件先于依赖注册，`missing()` / 快照的 `missing` 字段列出缺口并把该模块判为不健康；循环依赖在注册期用可达性检查拒绝（此前只在排序时才发现）。
- [x] `service.py`：`default_registry(service)` 为 7 个模块挂上真实探针（融合两路感知、记忆/账本统计、推理链与最小解释一致、任务可拆分、校准日志、基准历史）；`CognitionService(modules=[...])` 与 `register_module()` 支持不改核心接入；`/status` 新增 `modules_ok`。
- [x] 单测：探针诊断与指标、探针异常不抛出、依赖延后注册后自动恢复、循环依赖拒绝、默认模块全部健康、自定义模块接入、缺依赖模块不健康；集成：`/status` 的 `modules_ok` 为真且模块带 `health`。

## T45 计划续接（跨回合连贯）

- [x] `plans.py`：`PlanStore.open_for(task)` 在未完成计划里按同一打分（阈值 0.6）找最相似的一份，跳过有 `failed` / `blocked` 步骤的计划（坏计划该走 `replan`）；`continuation(stored, score)` 只保留剩余步骤、去掉对已完成步骤的依赖，并带上 `resumed_from` / `done` 与续接告警。
- [x] `planner.py`：`DecisionPlan` 新增 `resumed_from` / `done` 字段并纳入序列化；`service.plan(resume=True)` 命中即返回续接，`save_plan()` 见到 `resumed_from` 更新同一份计划；`/plan` 新增 `resume` 开关。
- [x] 基准：`ResumeCase` + `evaluate_resume()` 并入泛化维度（3 条用例：部分完成只返回剩余、已完成不续接、无关任务不劫持）。
- [x] 单测：`open_for` 只找未完成且未失败的计划、续接只留剩余步骤且丢弃已完成依赖、服务层续接与 `resume=false`、基准用例通过且错误剩余步骤不得分；集成：`/plan` 落盘 + 跟踪后再次 `/plan` 返回 `resumed_from` 与 `done`。

## T46 结论沉淀（推理 → 知识闭环）

- [x] `service.think()`：链完整且置信度 ≥ `DERIVE_THRESHOLD`（0.8）时把结论写成 `kind="derived"` 的知识原子，`evidence` 记录规则 id；`learn=false` 关闭；结果新增 `derived`（原子 id）。
- [x] **推断不是观测**：`derived` 原子默认不进入推理前件，`use_derived=true` 才允许，并以 `Fact.source="derived"` 标记；`think()` / `plan()` 都支持该开关。
- [x] `reasoning.py`：`Justification.derived` 点名哪些前提是推断出来的；目标本身是推断结论时 `given=True` 且 `derived` 非空，`explain()` 区分「此前推出的结论」与「已知事实」。
- [x] 基准：`DerivationCase` + `evaluate_derivation()` 并入自改进维度（3 条用例：高置信结论可复用、默认不当前提、弱链不沉淀），每条独立临时目录。
- [x] 单测：结论落盘与证据、默认不可用 / 显式可用、弱链不沉淀、`learn=false`、`justification.derived` 两种形态、基准用例通过且错误期望不得分；集成：`/think` 返回 `derived`，第二轮默认不可达、`use_derived=true` 可达且 `justification.derived` 正确。

## T47 知识冲突检测与证据化裁决

- [x] `knowledge.py`：`KnowledgeConflict`（`winner` 按置信度 → 支持度 → 更新时间排序，`explain()` 写明证据对比）与 `find_conflicts(atoms)`（复用推理引擎的否定词规则）；`KnowledgeLedger.conflicts()` / `resolve(conflict, keep=...)` 把败者软删除，`stats()` 暴露 `conflicts`。
- [x] `service.py`：`think()` 检索到互相矛盾的知识时告警；`knowledge_conflicts()` / `resolve_conflicts()` 返回裁决理由；`/knowledge/conflicts` 与 `/knowledge/resolve` 暴露。
- [x] 基准：`ConflictCase` + `evaluate_conflict()` 并入自改进维度（3 条用例：置信度决胜、支持度决胜、无关语句不误报），每条独立临时账本——原子按语句合并，共享账本会让上一个用例的证据决定下一个用例的胜者。
- [x] 单测：成对检测与软删除、支持度打破置信度平局、无关语句不误报、服务层告警与裁决、基准用例通过且错误胜者不得分；集成：两轮推出相反结论后 `/knowledge/conflicts` 命中、`/knowledge/resolve` 后归零。

## T48 全量测试审计

- [x] 修复全量套件无法收集：多个测试目录共用 `test_service.py` / `test_planner.py` / `test_agent_tools.py` 基名且未建包，默认 `prepend` 导入模式按基名注册模块，`pytest tests` 直接以 "import file mismatch" 中断；`pyproject.toml` 增加 `addopts = "--import-mode=importlib"`，改为按路径注册模块。
- [x] 逐条核对七项要求与代码/文档现状：多模态（fusion / ingest / 4 条跨模态用例）、自主学习（autolearn / induction / decay / promotion / calibration / 结论沉淀 / 冲突裁决）、长期记忆与多步决策（episodes / schemas / transfer / 计划持久化 + 续接 + 重规划 / middleware 注入）、推理与因果（链 / 缺口 / 矛盾 / 最小解释 / 反事实 / 因果日志）、开放架构（模块注册表 + 健康探针 + 20 个 HTTP 端点 + 6 个 agent 工具）、评测（3 维度 6 子套件 17+12+14 用例，实测总分 0.9893）、模块化（21 个模块各有单测）。
- [x] 修正文档漂移：spec §11 的「下一步」仍写着「把 `/think` 接入 agent 工具；在多模态入口自动生成 Percept」，两者早已完成，改为真实的后续方向；包 `__init__` 补齐 `KnowledgeConflict` / `ModuleHealth` / `Schema` / `ConsolidationResult` / `Justification` / `continuation` / `find_conflicts` 导出。
- [x] 审计结论：认知层 337 项测试全绿（301 单测 + 36 集成）；全量套件 6605 passed / 14 failed，14 项失败全部来自工作区中未提交的 `032_agent_system_unification` 迁移（12 项断言 schema 版本 31，实际 32）与一项团队名册排序断言，均不在认知层范围内，未改动。

## T49 裁决反馈给归纳

- [x] `knowledge.py`：`resolve()` 把败者写入 `knowledge/rejections.json`（语句、次数、胜者与其支持度）；`upsert()` 见到被否决过的语句时按 `0.5^min(次数,3)` 打折，复活已废弃原子时同样从打折后的先验起步；`stats()` 暴露 `rejected`，`rejections()` 可查。
- [x] **裁决是先验不是禁令**：新证据支持度超过当初胜者时惩罚自动解除，事实真的变了就能翻案。
- [x] 基准：`RejectionCase` + `evaluate_rejection()` 并入自改进维度（3 条用例：被否决语句回归打折、更强证据解除惩罚、无关语句不打折），每条独立临时账本。
- [x] 单测：裁决留痕与计数、回归打折到 0.3、支持度 10 > 胜者 3 时保持 0.6、无关语句保持 0.8、基准用例通过且错误期望不得分；集成：`/knowledge/resolve` 后 `/knowledge` 的 `stats.rejected` 为 1。

## T50 推理链快照与复核

- [x] `knowledge.py`：`save_proof(atom_id, proof)` 把整条链写入 `knowledge/proofs/<atom_id>.json`（目标、前提、每步规则/前件/置信度、整体置信度），`proof(atom_id)` 读回并校验为 dict。
- [x] `service.py`：`_remember_conclusion()` 沉淀结论时一并落盘快照；`verify_derived(atom_id, rules)` 用**当前**规则重放快照——规则缺失返回 `missing_rules`（「规则已不存在：…」），重放不成立返回「当前规则无法复现该结论」；`revalidate(rules)` 遍历全部 `derived` 原子，复核不通过的软删除并返回 `checked` / `retired` 明细。
- [x] 基准：`ProofCase` + `evaluate_proof()` 并入自改进维度（3 条用例：快照重放通过、规则改写后退役、规则缺失后退役），每条独立临时目录与独立 `CognitionService`。
- [x] 单测：快照读写往返、`/think` 沉淀后快照存在且目标/前提/步骤正确、`verify_derived` 对当前规则与改写规则的判定、`revalidate` 退役失配原子且保留仍可复现的原子；基准用例通过且错误期望（链仍成立却期望退役）不得分。
- [x] 集成：`POST /knowledge/revalidate` 在规则缺失时把 `derived` 原子退役，`GET /knowledge` 中该原子状态变为 `deprecated`。
- [x] 文档同步：spec §5 增「推理链快照与复核」、§9 端点表增 `POST /knowledge/revalidate`、§10 自改进维度增「证明复核 3 条」并把基线更新为自改进 0.975 / 总分 0.9925（17 / 12 / 20 用例），§11 替换已完成的「下一步」。

## T51 缺口追问与知识回填

- [x] `questions.py`：`OpenQuestion`（目标、缺失前提、`asked`、状态、补齐来源）与 `QuestionBook`（`record()` 按「目标 + 前提下标」去重并累加追问次数，`resolve()` 用归一化语句的包含关系结算，`stats()` 给出未解决/已解决数）；写入上限 `MAX_QUESTIONS`，裁剪时先丢已解决的历史。
- [x] `service.py`：`think()` 先用本轮前提与检索到的原子结算旧问题，链仍不完整且 `learn=true` 时把每个缺口登记为开放问题并把 id 放进 `CognitionResult.questions`；`learn()` / `remember()` / `consolidate()` 写入知识后调用 `_close_questions()` 用活跃原子重放问题；`open_questions()` / `resolved_questions()` 暴露，`status()` 增 `questions`。
- [x] 基准：`QuestionCase` + `evaluate_questions()` 并入自改进维度（3 条用例：缺口成为开放问题、新知识按覆盖关系关闭问题、无关知识不误关），每条独立临时目录与独立 `CognitionService`。
- [x] 单测：去重与追问计数、空输入忽略、覆盖即结算并点名来源、无关语句不结算、多前提需全部覆盖、已解决的问题可重新登记、跨实例持久化、裁剪优先丢已解决；服务层 `think` 登记 / 学习结算 / 陈述事实在下一轮结算 / `learn=false` 不登记；基准用例通过且错误期望（无关知识却期望关闭）不得分。
- [x] 集成：`GET /knowledge/questions` 在缺口登记后返回 1 条未解决，`POST /learn` 后未解决归零、已解决为 1 且 `resolved_by` 非空。
- [x] 文档同步：spec §5 增「缺口追问与知识回填」、§9 端点表增 `GET /knowledge/questions`、§10 自改进维度增「缺口追问 3 条」并把基线更新为自改进 0.9783 / 总分 0.9935（17 / 12 / 23 用例），§11 补边界说明。

## T52 缺口关闭后的自动重推与能力探针

- [x] `questions.py`：`OpenQuestion` 增 `known`（登记时已知前提）、`rules`（当时的规则快照）、`reproduced` / `confidence`；`record()` 接收 `known` / `rules`，重复追问时用最新一轮的规则覆盖旧快照；`resolve()` 在覆盖判定通过后调用 `replay()` 用存储的规则重放，区分「前提补齐」与「结论可复现」；`explain()` 分别表述两种结果。
- [x] `service.py`：`think()` 登记缺口时带上已知前提与生效规则（含因果日志归纳出的规则）；`default_registry()` 注册第 8 项能力 `gap-questioning`，探针读取登记簿的未解决/已解决数。
- [x] 基准：`QuestionCase` 增 `expected_reproduced`，`evaluate_questions()` 在问题被关闭时校验重放结果，`details` 记录 `reproduced`。
- [x] 单测：关闭后重放复现目标（置信度 0.9）、前提补齐但规则仍无法复现、重复追问保留最新规则、含规则/已知前提的序列化往返；服务层学习结算后 `reproduced=true`；能力清单含 `gap-questioning`。
- [x] 集成：`GET /knowledge/questions` 的已解决项 `reproduced` 为 `true`。
- [x] 文档同步：spec §5 增「缺口关闭后自动重推」、§8 能力数 7 → 8 并列出 `gap-questioning`、§10 缺口追问用例说明补重放校验。

## T53 复现结论自动沉淀

- [x] `questions.py`：`OpenQuestion` 增 `steps`（重放链的步骤快照），`replay()` 返回 `(complete, confidence, steps)`，`resolve()` 把步骤写入已解决的问题，序列化往返保留步骤。
- [x] `service.py`：`_close_questions(sources=None)` 统一结算入口（`think()` 传入本轮前提与检索原子，`learn()` / `remember()` / `consolidate()` 用活跃原子），对 `reproduced=true` 的问题调用 `_remember_replayed()` 重建 `ReasoningChain` 并复用 `_remember_conclusion()` 沉淀 `derived` 原子与证明快照。
- [x] 基准：`QuestionCase` 增 `expected_derived`，`evaluate_questions()` 校验复现结论是否以 `derived` 原子落盘且带证明快照，`details` 记录 `derived`。
- [x] 单测：重放步骤含规则 id、序列化往返含步骤、学习结算后知识库出现 `derived` 原子且 `verify_derived()` 成立、基准用例 `derived` 为真。
- [x] 集成：`POST /learn` 关闭缺口后 `GET /knowledge` 出现 `kind=derived` 的「需要 扩容」原子。
- [x] 文档同步：spec §5 增「复现的结论自动沉淀」、§10 缺口追问用例说明补沉淀校验。

## T54 从文本归纳规则

- [x] `rules.py`：`extract_rules()` 用显式连接词（如果/若/只要…那么/则/就、导致/引起/意味着/说明、if…then、causes/implies/leads to）抽出 `(前提, 结论)` 并要求两侧非空且不同；`LearnedRule` 带支撑文档数与证据；`RuleBook.ingest()` 按「前提 + 结论」合并、按文档计数（同篇重复只算一次）、置信度 `min(0.9, 0.5 + 0.1×(支撑−1))`，`rules()` 在 `MIN_SUPPORT = 2` 后交出 `learned-<hash>` 的 `Rule`。
- [x] `service.py`：`learn()` 与 `AutoLearner.flush()` 两条路径都喂给规则本（后者通过新增的 `rule_book` 参数）；`think()` / `plan()` 增 `use_learned_rules`（默认关闭，归纳规则弱于明说规则）；`learned_rules()` 与 `status()["rules"]` 暴露规则本；`knowledge-induction` 探针指标增 `rules`。
- [x] 基准：`RuleCase` + `evaluate_rule_learning()` 并入自改进维度（3 条用例：重复陈述成为可用规则并驱动推理、单次陈述不成规则、未开启 `use_learned_rules` 时规则不参与推理）。
- [x] 单测：六类连接词与英文抽取、自蕴含/空侧忽略、单篇不达标、重复达标且置信度 0.6、同篇重复只计一次、支撑增长到上限 0.9、跨实例持久化、强规则排序；服务层 `learn` 归纳、`think` 需显式开启、`plan` 链路完整时给出「验证推理链」步骤；基准用例通过且错误期望不得分。
- [x] 集成：`POST /learn` 后 `GET /knowledge/rules` 有一条可用规则；`POST /think` 未开启 `use_learned_rules` 时链不完整，开启后完整。
- [x] 文档同步：spec §5 增「从文本归纳规则」、§9 端点表增 `GET /knowledge/rules` 与 `use_learned_rules` 参数说明、§10 自改进维度增「规则归纳 3 条」并把基线更新为自改进 0.9808 / 总分 0.9942（17 / 12 / 26 用例）、§11 补边界说明。

## T55 主动追问：把缺口交给模型

- [x] `tools.py`：新增只读工具 `cognition_gaps`，返回 `stats` 与 `open`（目标、缺失前提、追问次数、解释）并给出「向用户追问或作为 facts 传给 cognition_reason」的提示；模块文档从「三个工具」更新为七个工具清单。
- [x] 注册与本地化：`COGNITION_GAPS_TOOL` 加入工具包与 `__all__`；`i18n/domains/tools.py` 的 `HITL_TOOL_EXCLUDE` 加入该工具；zh/en 后端与 dashboard 的 `tools.*` 同步新增「查看推理缺口 / Review reasoning gaps」。
- [x] 单测：工具包暴露七个工具；`cognition_reason` 推不出后 `cognition_gaps` 返回 1 条缺口且 `missing` 命中；无缺口时返回空列表。
- [x] 文档同步：spec §7 工具表增 `cognition_gaps` 行并把「三个工具」更正为七个。

## T56 缺口进入自动召回

- [x] `middleware.py`：`brief()` 增「推理缺口」段，从 `questions.open()` 里按 token 重叠筛出与本任务相关的缺口（`max_gaps` 默认 1），写明目标与缺失前提并提示先追问；模块文档同步说明注入顺序（计划 → 风险 → 缺口 → 经验 → 知识）。
- [x] 单测：推不出的目标被登记后，提到该目标的回合上下文含「推理缺口」与缺失前提；无词重叠的任务不继承该缺口（brief 为空）。
- [x] 文档同步：spec §14 注入内容与条数上限更新。

## T57 并列前提的规则归纳

- [x] `rules.py`：`_premises()` 用显式并列连接词（并且/而且/同时/且/以及/顿号、and、和）把前提组拆成多条前提；`extract_rules()` 的返回改为 `(premises, conclusion)`；`LearnedRule` 字段 `premise` → `premises`，`_rule_id` 按 `&` 连接前提组哈希；`from_dict()` 兼容旧单前提记录。
- [x] 基准：`RuleCase.expected_rules` 改为前提组形式，新增 2 条用例（并列规则缺一条前提不触发、两条都满足则触发），`evaluate_rule_learning()` 比较 `(premises, conclusion)` 集合。
- [x] 单测：连接词拆分（中/英）、`RuleBook` 保存并列前提、既有抽取/支持度用例适配。
- [x] 文档同步：spec §5 规则归纳补并列拆分说明、§9 `/knowledge/rules` 行、§10 规则归纳 5 条与基线 0.9821 / 0.9946（17 / 12 / 28）、§11 补「且/或」边界说明。

## T58 析取规则归纳

- [x] `rules.py`：新增 `_ALTERNATIONS`（或/或者/or）与 `_alternative_sets()`，析取按「每个分支各成一条单前提规则」表达，可与并列嵌套（「A 且 B 或 C」→ `(A,B)`、`(C)` 两条规则）；`extract_rules()` 对空前提分支加守卫；模块文档同步。
- [x] 基准：新增 2 条用例（析取规则任一前提成立则触发、都不成立则不触发），`RuleCase.expected_rules` 支持多条规则集合。
- [x] 单测：析取拆成多条规则、析取内嵌并列的拆分，规则归纳与基准用例全部通过。
- [x] 回归修复：`cognition_gaps` 工具加入后，`tests/unit/agents/test_agent_manager.py` 两处 harness 工具集合精确断言补上该工具（否则工具包回归会误报失败）。
- [x] 文档同步：spec §5 补析取拆分、§10 规则归纳 7 条与基线 0.9833 / 0.9950（17 / 12 / 30）、§11 边界说明更新。

## T59 模态可信度学习

- [x] `trust.py`：`ModalityTrust` 持久化各模态乘数（`cognition/fusion/trust.json`），`record_stale_loss()` 每次落败乘 0.9、下限 `MIN_TRUST = 0.5`，`factor()` 返回「基础可靠度 × 乘数」，`stats()` 给出被调整模态数与原始乘数。
- [x] `fusion.py`：`MultimodalFuser` 接受 `trust`，在计算权重前先记录本轮过期冲突的落败模态，再用乘数加权向量与置信度；未注入 `trust` 时保持静态权重。
- [x] `service.py` / 路由：`CognitionService` 注入 `ModalityTrust`，`modality_trust()` 与 `status()["modality_trust"]` 暴露状态，`fusion` 探针指标增 `trust_adjusted`；新增 `GET /fusion/trust`。
- [x] 基准：`FusionCase` + `evaluate_fusion()` 并入推理维度（2 条用例：过期落败方降可信度且胜方不受罚、反复落败停在下限）。
- [x] 单测：未见模态保持基础可靠度、落败乘 0.9、20 次落败停在下限、跨实例持久化、融合器从过期冲突学习且不罚胜方、无 trust 时保持静态权重；服务层 `ingest` 后 `effective.image == 0.72`；基准用例通过且「惩罚胜方」的期望不得分。
- [x] 集成：`POST /think` 带过期冲突后 `GET /fusion/trust` 显示 image 乘数 0.9、生效可靠度 0.72，text 保持 1.0。
- [x] 文档同步：spec §3 增「模态可信度学习」、§9 端点表增 `GET /fusion/trust`、§10 推理维度增「多模态融合学习 2 条」并把基线更新为 19 / 12 / 30、§11 补边界说明。

## T60 模态可信度双向学习（胜出恢复）

- [x] `trust.py`：新增 `WIN_BONUS = 1.05` 与 `record_stale_win()`（乘 1.05、上限 1.0，无变化不写盘），模块文档说明可信度双向且恢复慢于惩罚。
- [x] `fusion.py`：过期冲突循环中除记录落败方外，对胜出方（非 stale 一方）调用 `record_stale_win()`。
- [x] 基准：`FusionCase` 增 `expected_factor`，`evaluate_fusion()` 校验精确乘数；新增 `fresh-wins-restore-trust`（3 轮落败 + 3 轮胜出 → image 乘数 0.9³×1.05³ = 0.8439）。
- [x] 单测：胜出恢复 0.9×1.05、连续胜出封顶 1.0、融合器先落败后胜出时 image 恢复且 text 落败、基准恢复用例通过且错误恢复系数不得分。
- [x] 文档同步：spec §3 可信度学习补胜出恢复、§10 推理维度「多模态融合学习 3 条」与基线 20 / 12 / 30（405 项 = 365 单测 + 40 集成）、§11 边界更新。

## T61 记忆强化（episode 显著性）

- [x] `memory.py`：`Episode` 增 `uses` / `last_used_at`（旧记录默认 0）；`reinforce(episode_id)` 递增 `uses`、记录 `last_used_at`，更新后的记录追加到索引（按 id 取最后一行，跨实例持久化）；召回打分改为 `0.65×余弦 + 0.2×Jaccard + 0.1×时效 + 0.05×显著性`，显著性 `min(1, uses / 10)`；`stats()` 增 `reinforced`。
- [x] `service.py` / 路由：`CognitionService.reinforce(episode_ids)`；新增 `POST /memory/reinforce`。
- [x] `autolearn.py`：成功回合对 `transfer()` 引用的来源 episode 调用强化，失败回合不强化。
- [x] 基准：`ReinforcementCase` + `evaluate_reinforcement()` 并入泛化维度（3 条用例：强化赢得平局、饱和显著性最多加 0.05、强化跨实例持久化），每条用例独立临时目录。
- [x] 单测：强化后 `uses == 1` 且新实例可读回、未知 id 忽略、饱和显著性分数差 ≤ 0.05、成功回合强化来源 episode 而失败回合不强化、基准 3 条通过且错误胜者不得分。
- [x] 集成：`POST /memory/reinforce` 返回 `uses == 1`，`GET /memory` 可读到。
- [x] 文档同步：spec §4 召回公式与记忆强化、§9 端点表、§10 泛化维度「强化 3 条」与基线 20 / 15 / 30（412 项 = 371 单测 + 41 集成）、§11 边界。

## T62 句中否定感知的矛盾检测

- [x] `reasoning.py`：`_negations()` 增 `_NEGATION_TOKENS`（不/未/没/没有/不会/不能/无法/并非/not/no），独立否定词在任意位置直接去掉，带否定前缀的词在任意位置去掉前缀，句首前导词与英文前导词行为保持不变。
- [x] 基准：推理维度增 `contradiction-mid-sentence`（`写入 不会 失败` ↔ `写入 失败`）；自改进冲突裁决增 `conflict-mid-sentence-negation`（`服务 未启动` ↔ `服务 启动`）。
- [x] 单测：句中独立否定词、句中带前缀词的矛盾对检测，基准两条新用例通过。
- [x] 文档同步：spec §6 矛盾检测补句中否定，§10 用例数与基线（推理 21 / 泛化 15 / 自改进 31，自改进 0.9839、总分 0.9952，415 项 = 374 单测 + 41 集成），§11 边界更新。

## T63 知识检索的时效加权

- [x] `service.py`：`relevant_knowledge()` 打分改为 `词重叠 × 置信度 × 新鲜度`，新鲜度按 `updated_at` 以 30 天半衰期衰减并下限 0.5（`KNOWLEDGE_HALF_LIFE` / `KNOWLEDGE_FRESH_FLOOR`），缺时间戳按 1.0。
- [x] 基准：`RetrievalCase` + `evaluate_retrieval()` 并入自改进维度（2 条用例：同词同置信度时较新原子赢得平局、证据强得多的旧原子仍胜出），每条用例独立临时目录并按年龄写入原子。
- [x] 单测：旧原子与新原子同分时新原子排前；基准 2 条通过且错误胜者不得分。
- [x] 文档同步：spec §5 检索时效加权、§10 自改进维度「知识检索 2 条」与基线 21 / 15 / 33（自改进 0.9848、总分 0.9955，418 项 = 377 单测 + 41 集成）、§11 边界。

## T64 失败计划沉淀为告警经验

- [x] `service.py`：`track_stored` 在计划**首次**出现失败步骤时写回一条失败 episode（`tags=("plan","failed")`、`success=False`、lessons 为「步骤「X」失败，需先排查」、outcome 写明未完成或备注）；新增 `_remember_failed_plan()`；已有失败步骤时不重复写。
- [x] 基准：`PlanLessonCase` + `evaluate_plan_lessons()` 并入泛化维度（2 条用例：失败计划写回告警且重复跟踪不重复写、完成计划写回成功 episode）。
- [x] 单测：失败计划只写一条 episode、成功标志为 False、告警随 `transfer()` 到达同类任务；基准 2 条通过且告警缺失不得分。
- [x] 文档同步：spec §6「完成即学习，失败也学习」、§10 泛化维度「计划经验 2 条」与基线 21 / 17 / 33、§11 边界。
