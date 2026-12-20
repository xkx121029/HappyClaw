# 认知层（Cognition Layer）设计

> 目标：在现有 agent 系统上增加一层**可独立验证、可迭代**的认知能力，覆盖多模态统一理解、自主学习、长期记忆与迁移、可解释推理、开放扩展和三维度量化评估。核心能力全部以确定性算法实现，LLM 是消费者而非事实来源。

## 1. 需求映射

| 需求 | 实现 |
| --- | --- |
| 1. 多模态统一理解与关联推理 | `schema.py` + `fusion.py`：Percept → UnifiedContext，含统一文本视图、加权向量、跨模态实体链接 |
| 2. 自主学习与知识迭代 | `knowledge.py`（无标注归纳 + 版本化账本）、`rules.py`（从文本归纳 if-then 规则）、`questions.py`（缺口登记与回填）、`promotion.py`（经验沉淀）、`autolearn.py`（回合自动学习）、`calibration.py`（置信度自校准） |
| 3. 长期记忆与跨任务迁移 | `memory.py`：Episode 持久化 + 混合召回（向量 + 词重叠）+ `transfer()` 经验迁移 + 图式抽象；`plans.py` 让多步决策跨回合续接 |
| 4. 逻辑推理与因果建模 | `reasoning.py`：前向推理链（带规则/前提/置信度）、缺口分析、最小解释、矛盾检测与因果图（时序强度、干预、反事实）；`service.py` 的证明快照与复核让结论可被重新验证 |
| 5. 开放接口与可扩展架构 | `registry.py`：8 项能力的注册表（依赖排序、健康探针）；HTTP 接口、7 个 agent 工具与 service 分层 |
| 6. 标准化测试验证体系 | `evaluation.py`：推理准确率 / 任务泛化 / 自改进效率三维度、16 个子套件 61 条用例 + 报告落盘 + 趋势闸门 |
| 7. 模块化、可独立验证 | 每个模块零交叉依赖（仅 `vectors/schema` 基础层），各自有单元测试；`questions.py` / `rules.py` 均独立可测 |

## 2. 目录

```
src/happyclaw/infra/cognition/
  vectors.py      # 确定性特征哈希向量、分词、余弦、Jaccard
  schema.py       # Modality / Percept / CrossModalLink / UnifiedContext
  fusion.py       # MultimodalFuser
  memory.py       # CognitiveMemory（Episode / RecallHit / TransferPlan）
  knowledge.py    # KnowledgeInductor / KnowledgeLedger / KnowledgeAtom
  reasoning.py    # Fact / Rule / ReasoningEngine / CausalModel
  planner.py      # DecisionPlanner / DecisionPlan / PlanProgress
  plans.py        # PlanStore：跨回合持久化的计划与进度
  registry.py     # Capability / CapabilityRegistry
  evaluation.py   # 三维度基准与报告
  calibration.py  # 置信度校准：预测 → 结算 → 收缩系数
  feedback.py     # 经验可靠性统计与淘汰
  promotion.py    # 反复成功的经验沉淀为知识原子
  questions.py    # 推理缺口登记、关闭与重放
  rules.py        # 从文档归纳 if-then 规则
  causal_journal.py # 回合间累积的因果观测
  autolearn.py    # 结束回合 → episode / 文档缓冲 / 归纳
  middleware.py   # 自动召回注入到本轮上下文
  tools.py        # 7 个 agent 内建工具
  service.py      # CognitionService 编排 + 默认能力注册
  paths.py        # ~/.happyclaw/cognition
api/routers/cognition.py
```

持久化全部落在 `~/.happyclaw/cognition/`（JSON，原子写，复用 `JsonStore`），不动控制面数据库，无需迁移。

## 3. 多模态统一表示

- 每个输入先归一化为 `Percept(modality, content, uri, confidence, embedding)`。`content` 是该模态的文本投影（OCR、字幕、转写、文件名/摘要、结构化键值）。
- `MultimodalFuser.fuse()` 产出：
  - **统一文本**：`[modality] content` 逐行拼接，去重；
  - **统一向量**：按 `模态可靠度 × 置信度` 加权平均并归一化；
  - **跨模态链接**：仅连接不同模态，token Jaccard ≥ 0.25 记为 `shared_entity`，权重为相似度，并记录 `shared` 共享词（按长度倒序，长词更能代表实体）；
  - **关联事实**：每条链接的共享词转成 `「内存」同时出现在 text 与 image` 这样的前提，写入 `UnifiedContext.facts`；
  - **一致性校验**：从每个感知的文本投影里读出 `(实体, 数值)`（数值前最近的名词是实体），同一实体在不同模态下相差超过 `max(1, 5%)` 记为 `ModalConflict`，事实通道额外产出 `「使用率」在 text 与 image 上数值不一致`（数值本身只在 `detail` 里）。冲突事实排在 `facts` 最前（上限 10 条），因此不会被链接事实挤掉；每个冲突再扣 0.1 置信度——两个模态说法不一致时，融合结论本就该更不可信。
  - **时序一致性**：两个感知都带 `created_at` 且相差 ≥ 300 秒（`stale_after` 可配）时，较旧的一方被标为 `stale_id`，`detail` 追加「（image 的观测早 10000 秒，可能已过期）」，事实通道再产出一条 `「使用率」的 image 观测已过期`。于是「数值不一致」与「其中一条读数过期」成为两个可分别命中的前提：规则可以据此选择「以较新观测为准」而不是一律升级人工核实。过期冲突只扣一半置信度（0.05），因为分歧已被时间解释；缺时间戳的感知不会被判为过期。
  - **跨模态趋势**：同一实体在两个带时间戳的跨模态读数上数值不同时，按时间排序产出 `ModalTrend(entity, first, last, first_value, last_value)`，`direction` 为「上升/下降」，事实通道追加 `「使用率」从 62 变为 98（image → text）`。分歧因此有三种解释：实时冲突（需人工核实）、过期读数（以较新为准）、真实变化（按趋势决策）——第三种才是容量类规则真正需要的前提。缺时间戳或同模态不产生趋势。
  - **覆盖率与置信度**：按模态计数，冲突时低于文本的可靠度。
  - **模态可信度学习**：静态可靠度表只是先验。`trust.py` 的 `ModalityTrust` 把「过期观测在冲突中落败」当作关于模态的证据：每次落败把该模态的乘数乘以 0.9（下限 0.5，不会把模态静音）；胜出方只是赢在时间上，不因此免罚也不因此受罚，但每次提供较新读数会获得小幅恢复（乘 1.05，上限 1.0）——可信度是双向的，不再「只降不升」，停止迟到的模态能逐步爬回先验。乘数持久化在 `cognition/fusion/trust.json`，`fuse()` 在计算权重前先记录本轮落败与胜出，因此同一次融合的置信度就反映新证据。`GET /fusion/trust` 给出各模态的原始乘数与生效可靠度（基础可靠度 × 乘数）。
- `CognitionService.think()/plan()` 会把 `context.facts` 并入推理前提，所以「图像和文本都提到内存」可以直接作为规则前件被前向链命中，调用方不必自己复述这种关联；`cognition_perceive` 工具也会把 `facts` 与 `conflicts` 一并返回，供模型直接喂给 `cognition_reason`。计划里的 `perceive` 步骤会引用冲突原文（`text 称「使用率」为 98，image 称 62`），人和模型都先看到分歧。
- 下游（记忆/推理/服务）只消费 `UnifiedContext`，不分支原始模态。新增模态只需补一个 `Modality` 值与可靠度，不改调用方。
- **真实会话摄取**：`ingest.py` 把 `thread_messages.message_json` 里的 LangChain 内容块（text / image_url / input_audio / video_url / file）投影为 `Percept`；图片优先用 caption，其次文件名；空块直接丢弃。`cognition_perceive` 工具据此读取当前 thread 最近 N 条消息并融合，多模态理解因此进入真实对话链路，而不只是 HTTP 演示。

## 4. 长期记忆与跨任务迁移

- `Episode`：task、outcome、lessons、tags、success、agent_id、embedding、时间戳、`uses` / `last_used_at`（被召回并带来成功的次数与最近一次时间）。
- `remember()` 原子落盘；`recall()` 打分 `0.65 × 余弦 + 0.2 × 词 Jaccard + 0.1 × 时效 + 0.05 × 显著性`，其中时效按 30 天半衰期指数衰减（`RecallHit.recency` 一并返回），显著性为 `min(1, uses / 10)`。相似度仍然主导，时效只用来打破「同样相似」的平局——长期记忆不该把一年前的 episode 和昨天的等同看待。
- **记忆强化**：被召回并带来成功的 episode 应当更容易再次被召回。`reinforce(episode_id)` 把 `uses + 1` 并记录 `last_used_at`，更新后的记录追加到索引（按 id 取最后一行），因此跨实例持久化。`AutoLearner.observe()` 在回合成功时对 `transfer()` 引用的来源 episode 调用强化，失败回合不强化；`POST /memory/reinforce` 允许显式补记。显著性权重只有 0.05 且饱和于 10 次，所以它只做平局裁决，不会压过时效（0.1）或相似度（0.85）。
- **抗哈希噪声**：无共享词且余弦 < 0.6 时不计为召回，避免「无关任务因哈希碰撞被迁移」；注入真实 embedder 后语义召回自然生效。
- `transfer(task)` 聚合 top-k 相似任务的经验，去重保序，置信度为命中均值，并返回来源 episode；同时给出 `success_rate`（按相似度加权的成功率）与 `samples`（命中数）——相似度只说「这是同一类任务」，成功率才说「上次做成了没有」。服务层再按经验可靠性重排（见第 15 节）。
- **索引**：`memory/index.jsonl` 每行一个 episode，`remember()` 追加一行，`list_episodes()` 只读这一个文件；索引缺失时从 `*.json` 重建，坏行跳过。这样每回合召回不再需要打开 N 个文件。
- **图式（schema）**：episode 是证据，图式是抽象。`consolidate()` 把任务词重叠 ≥ 0.75 的 episode 聚成一族，每族 ≥ 2 条才生成一个 `Schema`：代表任务、最近结果、按出现次数排序的经验并集、聚合成功率、样本数与来源 id。单条 episode 只是轶事，不生成图式。`transfer()` 优先用匹配（词重叠 ≥ 0.45，探测任务是改写而非重复）的图式：它的成功率覆盖整族，不取决于召回恰好返回了哪 top-k 条——否则「6 次里成 4 次」的一族可能因为 top-3 全是成功而看起来 100% 可靠。图式落盘在 `memory/schemas/`，`stats()` 暴露 `schemas` 计数。

## 5. 无标注知识归纳与迭代

- `KnowledgeInductor.induce(documents)`：
  - `token_sequence` 把空白分隔的中文词保持为整词，连续长中文串拆字，保证 n-gram 能跨词/跨字；
  - 统计 2/3-gram 与实体的**文档支持度**，`support ≥ min_support` 才成为候选；
  - 语句由 `_render` 生成：相邻单字合并为词，词间保留空格（如「部署 失败」）。
- `KnowledgeLedger`：
  - 以语句为键合并；证据取并集，支持度取最大/证据数，置信度**只增不减**（noisy-OR 且不低于旧值）；
  - 每次合并 `version + 1`，记录 `last_seen`；
  - `decay(max_unseen)` 将连续多轮未被强化的原子标记 `deprecated`（软删除，可追溯）。
- **遗忘也由评测驱动**：`service.decay_policy()` 读最近两次基准报告——自改进维度回退时把 `max_unseen` 放宽到 5（「先保住已有知识」），否则用默认 3；`learn()` 用该阈值调用 `iterate()`，`/status` 的 `decay_policy` 字段给出当前阈值与理由。于是「评测」不只打分，还调节知识更新节奏：能力变差时先别忘。
- 迭代入口 `iterate(documents)` 返回 `KnowledgeDelta(added, updated, deprecated, iteration)`，可直接用于自改进效率度量。
- **经验 → 知识**：`promotion.py` 的 `promote_lessons(memory, ledger, episode)` 在一条 episode 成功后统计同一 lesson 在成功 episode 中出现的次数，达到 2 次即写成 `kind="lesson"` 的原子，语句带任务范围（`「部署 服务 失败 排查」类任务：先检查端口占用`），置信度 `0.5 + 0.1×(次数−1)`（上限 0.95），证据为最近 5 条 episode id。`service.remember()` 与 `AutoLearner.observe()` 都会调用它，因此「显式记住」和「自动学习」两条路径都能把反复奏效的经验沉淀为知识；失败 episode 不计入。原子随后可被 `relevant_knowledge()` 检索，成为 `ground` 步骤与推理前提——经验不再只是建议，而是可演绎的事实。
- **检索的时效加权**：`relevant_knowledge()` 的打分是 `词重叠 × 置信度 × 新鲜度`，新鲜度按 `updated_at` 以 30 天半衰期衰减并下限 0.5（`0.5 + 0.5 × 0.5^(age/30d)`），缺时间戳的旧原子按 1.0 处理。于是同样相关、同样可信的两条知识里最近被强化的优先；但折扣只到一半，证据强得多的旧知识仍然胜出——时效是排序信号，不是删除。
- **索引**：`knowledge/index.jsonl` 每行一个原子，`upsert`/`deprecate` 追加，`list_atoms()` 只读这一个文件并按 id 取最后一行（即最新版本）；索引缺失时从 `atoms/*.json` 重建。
- **冲突检测与证据化裁决**：知识库可以同时持有「需要 扩容」和「不需要 扩容」——一条是事实变化前推出的，一条是之后推出的。静默保留两者意味着此后每次检索都在引用矛盾，所以 `find_conflicts(atoms)` 用与推理引擎同一套否定词规则找出互相否定的成对原子，`KnowledgeConflict.winner` 按**置信度 → 支持度 → 更新时间**排序选出证据更强的一方，`explain()` 写明「保留前者（置信度 0.90 vs 0.60，支持度 3 vs 1）」。`ledger.resolve(conflict, keep=...)` 把败者标记 `deprecated`（软删除，可追溯）而不是删除，`keep` 允许人工覆盖证据判断。`think()` 检索到互相矛盾的知识时直接告警，`/knowledge/conflicts` 与 `/knowledge/resolve` 暴露检测与裁决，`stats()` 给出 `conflicts` 计数。
- **裁决反馈给归纳**：裁决若不留痕，下一批归纳会把同一语句以原强度写回来，同一对矛盾每批重开一次。`resolve()` 因此把败者记入 `knowledge/rejections.json`（语句、次数、胜者与其支持度），`upsert()` 见到被否决过的语句时把置信度按 `0.5^min(次数,3)` 打折（0.5 / 0.25 / 0.125），复活已废弃原子时同样从打折后的先验起步。**但裁决是先验不是禁令**：新证据的支持度超过当初胜者时惩罚自动解除，事实真的变了就能翻案。`stats()` 暴露 `rejected` 计数。
- **推理链快照与复核**：`derived` 原子若只记规则 id，「为什么相信这条」在规则被改写或删除后就无从复核。`_remember_conclusion()` 因此把整条链写入 `knowledge/proofs/<atom_id>.json`（目标、前提、每步的规则/前件/置信度、整体置信度），`verify_derived(atom_id, rules)` 用**当前**规则重放这条链：规则缺失时返回 `missing_rules`（「规则已不存在：…」），重放不成立时 `holds=false`（「当前规则无法复现该结论」）。`revalidate(rules)` 遍历全部 `derived` 原子，把复核不通过的标记 `deprecated`（软删除，可追溯）并返回 `checked` / `retired` 明细；`/knowledge/revalidate` 暴露该动作。知识不是一次性写入——规则库演进后旧结论要能被主动复核并退场。
- **缺口追问与知识回填**：`think()` 报出缺失前提却随即丢弃，下一轮会从零再发现一次同样的缺口，归纳也不知道自己新写的原子关闭了什么。`questions.py` 因此把每个缺口记成一条开放问题（目标 + 某条规则路线仍缺的前提），同一目标同一组前提只累加 `asked` 而不重复登记；`think()` 用本轮的前提与检索到的原子先结算旧问题，仍不成立时再登记新问题并把 id 放进 `CognitionResult.questions`。`learn()` / `remember()` / `consolidate()` 在写入知识后调用 `_close_questions()`，用活跃原子重放问题：一条问题的所有缺失前提都被覆盖（语句归一化后的包含关系，去掉「」等装饰）就标记 `resolved` 并写明是哪些原子补齐的。`GET /knowledge/questions` 同时给出 `stats` / `open` / `resolved`，`status()` 的 `questions` 字段给出未解决缺口数——归纳第一次有了「这条新知识有没有用」的判定依据。
- **缺口关闭后自动重推**：前提被补齐不等于结论可推出。登记问题时把当时的已知前提与规则快照一并存下，`resolve()` 在覆盖判定通过后用这些规则重放一次：`reproduced=true` 且给出重放置信度，或 `reproduced=false` 并说明「给定规则仍无法复现该结论」。于是「知识补上了」与「结论成立了」是两条可区分的事实，`explain()` 也分别表述；重复追问同一缺口时用最新一轮的规则覆盖旧快照，规则被改过之后重放用的是改后的版本。
- **复现的结论自动沉淀**：重放成功且置信度达到 `DERIVE_THRESHOLD` 时，`_close_questions()` 调用 `_remember_replayed()` 把结论写成 `derived` 原子并落盘证明快照（与直接推导走同一条 `_remember_conclusion()` 路径）。于是「无标注文档 → 补齐前提 → 自动推出结论 → 成为可检索知识」整条链路不需要调用方再问一次；`verify_derived()` 之后仍可用当前规则复核这条自动沉淀的结论。
- **从文本归纳规则**：直到此前，推理规则只能来自调用方或因果日志。`rules.py` 的 `extract_rules()` 用显式连接词（如果/若/只要…那么/则/就、导致/引起/意味着/说明、if…then、causes/implies/leads to）从文档中抽出 `(前提, 结论)`，`RuleBook.ingest()` 按「前提 + 结论」合并、按**文档**计数支持度（同篇重复只算一次），置信度 `min(0.9, 0.5 + 0.1×(支撑−1))`，累计到 `MIN_SUPPORT = 2` 才可用；前提组里的**显式并列连接词**（并且/而且/同时/且/以及/顿号、and、和）会拆成多条前提，「如果 磁盘 满 并且 服务 停止 那么 写入 失败」因此是带两条前提的规则，只有两条前提都满足才会触发；**析取连接词**（或/或者/or）会把前提组拆成多条规则，「如果 磁盘 满 或 服务 停止 那么 写入 失败」等价于两条单前提规则，任一前提成立即可触发；两者可嵌套（「A 且 B 或 C」→ 两条规则：`(A,B)` 与 `(C)`）。`rules()` 以 `learned-<hash>` 为 id 交出 `Rule`，`think()` / `plan()` 的 `use_learned_rules=true` 把它们并进规则库。**归纳规则默认不生效**：文本归纳出的规则弱于调用方明说的规则，所以必须显式开启，且 `rule_id` 前缀可追溯到来源；`learn()` 与 `AutoLearner.flush()` 两条路径都会喂给规则本，因此自动学习也能积累规则。

## 6. 可解释推理与因果

- `Fact(key, statement, confidence)`、`Rule(id, premises, conclusion, confidence, explanation)`。
- `ReasoningEngine.query(goal)`：
  - 前向链：规则所有前提均已成立才触发，置信度 = `min(前提置信度) × 规则置信度`；
  - 结论携带产生它的规则与前提；`_trace` 逆推得到**有序推理链**；
  - 循环规则因「已触发集合 + 已存在事实」终止；
  - `chain.explain()` 输出「因为 A、B，由规则 r（说明）推出 C，置信度 x」。
  - 这是符号匹配而非字符串相似：前提必须被事实满足。
- `CausalModel`：
  - `observe(cause, effect, cause_ts, effect_ts)` 记录共现与时序；
  - `build()` 仅保留 `count ≥ min_support` 的边，`strength = 时序一致率 × 条件频率`；
  - `intervene(cause)` 沿 DAG 传播（强度相乘、去环、最大深度）；
  - `counterfactual(cause, effect)` 回答「如果没有它，还会这样吗」：先判断可达性，再**移除该因的出边**重跑根因搜索——若效果仍有其他根因链可达，它只是充分原因之一（返回替代链与剩余强度）；若不再可达，它是必要条件。`Counterfactual.explain()` 渲染成「即使「内存 泄漏」没有发生，「请求 失败」仍可由「磁盘 满」经 1 步（链路强度 1.00）导致——它只是充分原因之一，不是必要条件」。可达性只是「能导致」，必要性才是「非它不可」；直接入边只有在它的因仍然可达时才算替代路径，否则只是断掉的碎片。
  - `explain(effect)` 回答「为什么会这样」：从每个**无入边的根因**出发向前搜索到该效果，取链强度（各边相乘）最高者，同强度取更短链；若所有路线都在环里，退化为最强的直接入边。返回 `CausalPath(cause, effect, strength, steps)`，`explain()` 渲染成 `「内存 泄漏」→(1.00)「服务 重启」→(1.00)「请求 失败」（2 步，链路强度 1.00）`；
  - `risks(effects=FAILURE_EFFECTS, min_strength=0.6)` 回答「该避开什么」：只保留指向失败效果的边，按强度与观测次数排序。这是因果图的操作面——不是「X 会导致什么」，而是「动手前别做什么」。
- **因果日志**：`causal_journal.py` 让因果图不再完全由调用方提供。每个结束回合贡献它实际表现出的关联——用过的工具 → 任务成功/失败、错误文本 → 任务失败——并带上回合起止时间，`CausalModel` 因此能计算时序一致率。日志有界（默认保留最近 500 条），因为因果强度应反映当前行为而非全部历史。`cognition_causal` 工具与 `POST /causal` 都支持 `use_journal=true` 直接查询这份日志。
- **因果 → 推理**：`CausalJournal.rules(min_support, min_strength)` 把强度足够的边转成 `Rule`（`工具 shell → 任务失败`，置信度取边强度，说明里写明观测次数）。`think()` / `plan()` 的 `use_causal=True` 会把这些规则并入推理前件，于是「本次使用了工具 shell」就能推出「任务失败」——观测到的关联变成了可演绎的前提，而不是两套互不相干的机制。
- **知识 → 推理**：`think()` / `plan()` 在 `use_knowledge=True`（默认）时把检索到的知识陈述也并入前提，置信度取原子自身的置信度。于是「「部署 失败」是反复出现的实体」这类从无标注文档归纳出的陈述可以直接作为规则前件被命中，知识不再只是给模型看的提示，而是可演绎的事实。显式传入的 `facts` 优先：同一陈述两边都有时保留调用方版本，因为调用方的陈述比归纳更具体。
- **矛盾检测**：`ReasoningEngine.contradictions()` 在闭包里找互相否定的成对事实：中文否定词既可以贴在首词（`需要` ↔ `不需要`），也可以出现在句中任意位置——独立的否定词（不、未、没、没有、不会、不能、无法、并非）直接去掉，带否定前缀的词去掉前缀（`未启动` ↔ `启动`），英文 `not`/`no` 同样支持前导与句中两种位置。规则库可以局部一致却同时推出「需要 扩容」和「不需要 扩容」——静默保留先触发的那条是最坏结果，所以引擎把冲突对写进 `ReasoningChain.contradictions`，`explain()` 追加「注意：结论自相矛盾——…，需要人工裁决」，`think()`/`plan()` 同步告警。目标推不出时也照样报告冲突，因为矛盾本身与目标无关。同一套否定规则也用于知识库的冲突检测（`find_conflicts`），所以「服务 未启动」与「服务 启动」会被识别为一对互相否定的原子并进入证据化裁决。
- **反向推理（缺口分析）**：`ReasoningEngine.gaps(goal)` 把同一批规则反向跑一遍，返回 `Gap(goal, missing, rule_id, confidence, deeper)`——「要推出「需要 扩容」，规则 r1 还缺前提「阈值 已超」」。`deeper` 递归说明某个缺失前提为什么也拿不到（它自己的规则还缺什么），因此失败不再是「无法证明」，而是可执行的补前提清单。缺口按「缺得最少 → 置信度最高」排序，最省力的证明路径排在最前；目标已可推出时返回空元组。`think()` 把缺口写进 `gaps` 与告警，`plan()` 把缺口变成一个 `verify` 步骤（`补齐推理前提：<goal>`，`execute` 依赖它），`cognition_reason` 工具同样返回 `gaps`。
- **最小解释（必要 vs 可省略前提）**：推理链回答「怎么推出来的」，`ReasoningEngine.justification(goal)` 回答「去掉什么就不成立」。它把链上触达的每个输入前提依次移除后重跑闭包：若目标仍可由另一条路径推出，该前提是**可省略**的；否则是**必要**的。返回 `Justification(goal, complete, necessary, redundant, derived, given)`，`explain()` 渲染成「「需要 清理」的必要前提：「磁盘 满」；可省略前提：「磁盘 告警」」。目标本身就是输入事实时 `given=True`。这一步把「链上出现过」与「结论依赖」分开，避免解释退化成「当时恰好为真的一切」；`think()` 在链完整时把结果放进 `justification` 字段。
- **结论沉淀（推理 → 知识）**：`think()` 在链完整且置信度 ≥ 0.8 时，把结论写成 `kind="derived"` 的知识原子，`evidence` 记录用到的规则 id——推理不写下来就无法复利，下一回合只能从同样的事实重新推一遍。`derived` 原子与归纳原子一样参与检索与衰减，但**默认不作为推理前提**：推断不是观测，拿自己的旧结论当事实会让「证明」变成循环。调用方显式 `use_derived=true` 才允许它入前件，此时 `Fact.source="derived"`，`Justification.derived` 会点名哪些前提是推断出来的（目标本身就是推断结论时 `given=True` 且 `derived` 非空）。`learn=false` 可关闭沉淀。

## 7. 多步决策规划

`planner.py` 把四类证据编排成可执行、可解释的步骤序列：

| 步骤 | 触发条件 | 证据 |
| --- | --- | --- |
| `perceive` | 有感知输入 | 各模态计数、percept id，以及跨模态关联事实（`context.facts`） |
| `recall` | 有可迁移经验 | 相似 episode id 与 lessons，以及同类任务的历史成功率（`samples` / `success_rate`） |
| `ground` | 有相关知识 | 知识原子 id 与语句 |
| `reuse` | 有已完成的相似计划（组合任务按部分各取一份，后续为 `reuse-2`…） | 原计划 id 与它的证据步骤顺序 |
| `risk` | `use_causal=true` 且因果日志有失败模式 | 失败模式（因→果、强度、观测次数） |
| `verify` | 提供了目标与事实/规则 | 推理链规则 id；链不完整则给出警告 |
| `execute` | 总是 | 依赖前面所有步骤 |
| `record` | 总是 | 依赖 `execute`，提示写回 episode |

置信度从 0.5 起，按证据源累加，推理链完整时取链置信度，上限 0.95。计划是确定性脚手架，不替代模型措辞，但保证「为什么做这一步」可追溯。

**结果证据进入置信度**：`recall` 步骤不只引用相似度，还引用同类任务**做成了没有**——说明前置「历史同类任务 N 次，成功率 X%」，置信度增量按 `0.15 × success_rate` 缩放（无历史时按 1.0），成功率低于 50% 时追加告警「执行前先确认前提」。相似度只说「这是同一类任务」，成功率才说「上次做成了没有」，因此「同类任务反复失败」不会因为「很像」而抬高计划置信度。计划响应同时以 `memory` 字段返回同一份迁移摘要（`samples` / `success_rate` / `sources`），调用方可以核对置信度来源，而不必解析说明文字。

**过程迁移**：`PlanStore.similar(task)` 只在**已完成**的计划里找任务文本最相似的一份（`0.7 × 余弦 + 0.3 × 词 Jaccard`，阈值 0.6），`service.plan()` 把它的证据步骤（去掉 `execute` / `record`）包装成 `PlanTemplate` 交给 planner，生成 `reuse` 步骤：「上次同类任务按「A → B」完成；本次沿用该顺序，按差异调整」，置信度取原计划置信度并 +0.1。经验迁移的是**建议**，模板迁移的是**做事顺序**；只复用真正跑完的计划，阈值也偏高——复用错的过程比从零规划更糟。`use_plans=false` 可关闭。

**计划续接**：`PlanStore.open_for(task)` 是 `similar()` 的镜像——在**未完成**的计划里找最相似的一份（同一打分、阈值 0.6），`service.plan()` 命中时直接返回 `continuation(stored, score)`：只保留尚未完成的步骤，去掉对已完成步骤的依赖（它们已满足，留着会让续接看起来被阻塞），并带上 `resumed_from`（原计划 id）、`done`（已完成步骤）与告警「续接未完成计划（已完成 N 步，剩余 M 步）」。`save_plan()` 见到 `resumed_from` 就更新同一份计划，不会分叉出第二份同样的工作。有 `failed` / `blocked` 步骤的计划**不参与续接**——坏掉的计划该走 `replan` 修复，而不是盲目往下执行。`resume=false` 可强制从零规划。

**组合迁移**：`split_task()` 按连接词（`并` / `然后` / `接着` / `再` / `and` / `then`，需两侧空格，避免拆开「合并」）与标点（`，,;；`）把请求拆成有序子任务，每个子任务各自检索一份已完成计划，planner 依次生成 `reuse`、`reuse-2`…，`execute` 依赖全部。于是「部署 服务 并 整理 文档」能同时复用两个不同任务族的过程，而不是只匹配整句最像的那一份；单任务请求的拆分结果就是它自己，行为不变。

**风险前置**：`use_causal=true` 时，`CausalJournal.risks()` 找到的失败模式会变成 `risk` 步骤（「避开已知失败模式」），说明里写明「「工具 shell」之后任务失败（强度 0.80，3 次观测）」，证据为 `因→果`，`execute` 依赖它。于是计划先说要避开什么、再说要做什么；没有目标可验证时 `use_causal` 也不再是空开关。

**执行跟踪**：`DecisionPlanner.track(plan, outcomes)` 接收每个步骤的实际结果（`done` / `failed` / `skipped`），返回 `PlanProgress`：

- `done` / `failed` / `blocked` / `remaining` 四类步骤；
- `next_step`：按计划顺序第一个依赖已满足的待执行步骤；
- `confidence`：已完成步骤的置信度之和 ÷ 总步骤数，即「已验证的比例」；
- `notes`：每个被阻塞步骤的具体阻塞原因；
- `complete`：没有待执行、被阻塞或失败的步骤。

依赖在计划中总是先于依赖者出现，所以一次线性扫描即可判定阻塞。`POST /cognition/plan/track` 暴露同一能力，Dashboard 决策计划页可逐步标记状态并看到进度。

**重规划**：`DecisionPlanner.replan(plan, outcomes, lessons)` 在步骤失败后修复计划，而不是从头再来：

- 已完成/已跳过的步骤被丢弃（效果已实现），失败步骤替换为 `recover-<id>` 修复步骤；
- 修复步骤的说明引用失败备注与可迁移经验（服务层未显式传入时自动用 `transfer()` 取同类任务经验）；
- 幸存步骤的依赖被重连：指向失败步骤的依赖改指对应修复步骤，指向已完成/已跳过步骤的依赖直接移除，因此新计划不会残留悬空依赖；
- 返回 `ReplanResult(plan, reason, dropped, added, kept)`，`POST /cognition/plan/replan` 同时返回修复前的 `progress`。

**跨回合续做**：`plans.py` 的 `PlanStore` 把计划连同最近一次进度落盘（`~/.happyclaw/cognition/plans/<id>.json`，原子写）。`POST /plan` 带 `persist=true` 时返回 `plan_id`；后续回合只需 `plan_id` 就能 `POST /plan/track` 续算进度（进度同时写回存储），或 `POST /plan/replan` 修复失败步骤——修复后的计划沿用同一 `plan_id`，因为它是同一任务的延续，而响应里的 `dropped` / `added` / `kept` 已记录改了什么。`GET /plans` 列出计划与各自进度，`GET /plans/{id}` 取回单份计划。这样「多步决策」不再被回合边界切断：计划是持久对象，进度是它的状态，而不是每次重新生成的一次性文本。

**完成即学习，失败也学习**：计划第一次变为完成时，`track_stored` 把它写回一条 episode（`tags=("plan",)`，`success=True`，lessons 取证据步骤的动作）。计划第一次出现失败步骤时同样写回一条 episode（`tags=("plan", "failed")`，`success=False`，lessons 是「步骤「X」失败，需先排查」这样的告警，`outcome` 写明未完成或步骤备注）。于是执行计划本身会教给下一回合三样东西：可复用经验（`recall`）、成功率（`recall` 的置信度缩放）、以及过程模板（`reuse`）——计划不再只是消费已有知识，而是生产新经验。失败的告警会随 `transfer()` 出现在同类任务里，提醒下一回合避开已知会失败的步骤；`success=False` 又让它不会进入知识沉淀（`promote_lessons` 只统计成功 episode）。两种情况都只写一次，重复跟踪同一份计划不会重复写入。

**失败即证据**：`track_stored` 同时把步骤结果写进因果日志——新失败的步骤记为 `步骤动作 → 任务失败`，完成时证据步骤记为 `步骤动作 → 任务成功`（时间戳取计划创建与当前时刻）。同一失败重复跟踪不会重复记录。于是「复用历史经验」这类步骤若反复失败，两次之后就会成为 `risks()` 里的失败模式，并在下一次 `use_causal=true` 的计划里变成 `risk` 步骤——计划执行反过来修正了计划本身。

## 8. 开放扩展

- `Capability(name, version, description, requires, probe)`；`CapabilityRegistry` 提供注册/注销/依赖拓扑排序/健康快照。
- **探针返回诊断而非布尔**：`probe()` 可返回 `bool` 或 `ModuleHealth(ok, detail, metrics)`，异常被捕获成 `ok=False` 并写明原因。`/status` 因此能回答「哪个模块坏了、为什么、当前数字是多少」，而不是只给一个红点。
- **无需改核心即可接入**：`CognitionService(modules=[...])` 或运行期 `register_module()` 即可挂载新模块；`allow_missing=True` 允许插件先于其依赖注册，快照用 `missing` 列出缺口并把该模块判为不健康，依赖到位后自动恢复。
- 重名与循环依赖在注册期报 `ValueError`；依赖缺失默认也报错，只有显式 `allow_missing` 才延后。
- 默认注册 8 项，每项都带真实探针：`multimodal-fusion`（融合两路感知）、`episodic-memory`（记忆统计）、`knowledge-induction`（账本统计）、`explainable-reasoning`（推理链与最小解释一致）、`multi-step-planning`（任务可拆分）、`confidence-calibration`（校准日志）、`cognitive-benchmark`（基准历史）、`gap-questioning`（缺口登记簿的未解决/已解决数）。`/status` 的 `modules_ok` 是全部模块健康的合取。

## 9. HTTP 接口（`/api/cognition`）

| 方法 | 路径 | 作用 |
| --- | --- | --- |
| GET | `/status` | 能力快照（含每模块 `health` 诊断与 `missing` 依赖）+ `modules_ok` + 记忆/知识统计 + 已淘汰经验数 + `decay_policy`（当前遗忘阈值与理由）+ `calibration`（Brier/偏差/收缩系数） |
| GET | `/capabilities` | 能力清单与健康状态 |
| POST | `/think` | 融合感知 + 迁移经验 + 检索知识（并入推理前提）+ 可选规则推理，返回答案/链条/证据/矛盾对/`justification`（必要、可省略与推断前提）/`derived`（沉淀的结论原子 id）；`use_causal=true` 并入因果日志归纳出的规则；`use_derived=true` 允许把此前推断的结论当前提；`use_learned_rules=true` 并入从文档归纳出的规则；`learn=false` 关闭结论沉淀；链不完整时 `gaps` 给出缺失前提 |
| POST | `/plan` | 生成带依赖与置信度的多步决策计划；`use_causal=true` 并入因果规则并插入 `risk` 步骤（已知失败模式）；`use_learned_rules=true` 并入文档归纳出的规则；链不完整时插入 `verify` 补前提步骤并返回 `gaps`；`memory` 字段给出迁移摘要（`samples` / `success_rate`）；`use_plans=false` 关闭过程迁移；命中未完成计划时返回续接（`resumed_from` / `done`），`resume=false` 强制重规划；`persist=true` 时落盘并返回 `plan_id` |
| POST | `/plan/track` | 按步骤结果计算进度、阻塞与下一步；传 `plan_id` 时读取已存计划并把进度写回，首次完成时写回一条 episode，新失败/完成的步骤写入因果日志 |
| POST | `/plan/replan` | 失败步骤替换为修复步骤并重连依赖，返回新计划与变更明细；传 `plan_id` 时修复后的计划沿用同一 id 并落盘 |
| GET | `/plans` | 已持久化的计划列表（含各自进度），按更新时间倒序 |
| GET | `/plans/{plan_id}` | 取回单份计划与进度；不存在返回 404 |
| POST | `/remember` | 记录一个任务 episode |
| POST | `/recall` | 混合召回 |
| POST | `/memory/reinforce` | 为被召回并带来成功的 episode 记一次强化（`uses + 1`），返回更新后的 episode |
| POST | `/learn` | 无标注文档归纳并更新账本 |
| POST | `/consolidate` | 立即跑一次归纳（缓冲文档 → 知识）并把近重复 episode 折成图式，返回 `delta` 与 `memory`（图式列表） |
| GET | `/knowledge/conflicts` | 互相否定的活跃原子对，附证据对比与建议保留方 |
| POST | `/knowledge/resolve` | 按置信度 → 支持度 → 更新时间裁决全部冲突，败者软删除，返回每次裁决的理由 |
| POST | `/knowledge/revalidate` | 传入当前规则集，用每条 `derived` 原子落盘的推理链快照重放；失配的原子软删除，返回 `checked` 与 `retired`（id / 语句 / 原因） |
| GET | `/knowledge/questions` | 推理缺口登记簿：`stats`（未解决/已解决数）、`open` 与 `resolved`（目标、缺失前提、追问次数、由哪些原子补齐、是否重放复现） |
| GET | `/knowledge/rules` | 从文档归纳的 if-then 规则：`stats`（总数/可用数）与 `rules`（前提组、结论、支撑文档数、置信度、证据文档 id） |
| GET | `/fusion/trust` | 从过期冲突中学到的模态可信度：`stats`（被调整的模态数与原始乘数）与 `effective`（各模态生效可靠度） |
| POST | `/causal` | 由时序观测建因果图，回答 effects / intervene / counterfactual（可达性 + 必要性 + 替代链）/ explain（根因链）/ risks（反复导致失败的因）；`use_journal=true` 改用回合累积的观测 |
| GET | `/memory` | 最近 episode 列表（可观测性） |
| GET | `/benchmarks` | 历史基准报告（趋势） |
| GET | `/benchmarks/trend` | 最近两次报告的逐维度增减与回退标记 |
| GET | `/knowledge` | 知识账本统计与原子列表 |
| POST | `/benchmark` | 运行三维度基准并落盘报告 |

权限统一 `require_permission("update")`；请求体用 Pydantic 校验（空任务/空文档直接 422）。

### Agent 内建工具

除 HTTP 外，认知层通过 `cognition/tools.py` 以七个 LangChain `StructuredTool` 挂到每个独立专家（团队宿主不挂）：

| 工具 | 作用 | 副作用 |
| --- | --- | --- |
| `cognition_recall` | 迁移相似任务经验 + 召回相关知识 | 只读 |
| `cognition_reason` | 显式事实/规则推理，返回链条与解释 | 纯计算 |
| `cognition_gaps` | 列出尚未解决的推理缺口与缺失前提，让模型向用户追问而不是猜 | 只读 |
| `cognition_remember` | 记录任务、结果与可迁移经验 | 写本 agent 的 episode |
| `cognition_causal` | 时序观测 → 因果边、干预影响、反事实 | 纯计算 |
| `cognition_perceive` | 读取当前会话最近消息，融合文本/图片/音频/视频/文件 | 只读 |
| `cognition_plan` | 生成多步决策计划（经验/知识/推理链 → 步骤） | 只读 |

七个工具全部加入 `HITL_TOOL_EXCLUDE`（本地、确定性、无外部副作用），显示名在 zh/en 的 `tools.*` 同步维护；Dashboard 与后端标签一致由 `tests/unit/i18n/test_tools.py` 守护。

## 10. 评估体系

| 维度 | 用例 | 指标 |
| --- | --- | --- |
| 推理准确率 | 规则 15 条（传递链、否定、多前提、置信度传播、循环、跨模态共享实体、跨模态数值冲突、跨模态过期观测、跨模态趋势、矛盾检测 2 条（句首否定、句中否定）、缺口分析、最小解释 3 条）+ 多模态融合学习 3 条（过期落败方降可信度且胜方不受罚、反复落败停在下限、落败后连续胜出按 0.9³×1.05³ 恢复）+ 反事实 3 条（必要条件、替代根因、无因果链） | 结论正确率 + 期望规则覆盖率 + 缺失前提命中 + 矛盾对命中（含句中否定）+ 必要/可省略前提判定 + 模态可信度乘数（落败方 < 1、胜方 = 1、下限 0.5、恢复后的精确乘数）+ 反事实可达性与必要性判定 |
| 任务泛化 | 经验 3 个任务族（部署/文档/日程），训练 1 条，探测改写的同类任务；过程 3 条（已完成计划 → 相似任务检索）；续接 3 条（未完成计划 → 只返回剩余步骤、已完成计划不续接、无关任务不劫持）；图式 3 条（6 条近重复 episode → 聚合成功率、单条不生成图式、混合结果不被 top-k 掩盖）；强化 3 条（同任务两条 episode 中强化过的一条赢得平局、饱和显著性最多只加 0.05、强化跨实例持久化）；计划经验 2 条（失败计划写回带告警的失败 episode 且重复跟踪不重复写、完成计划写回成功 episode） | 期望经验命中率（可部分得分）+ 过程检索命中率 + 续接剩余步骤与已完成步骤 + 图式样本数与成功率 + 强化后的召回排序、uses 计数与分数差上界 + 计划 episode 的数量、成功标志与告警是否随迁移到达探测任务 |
| 自改进效率 | 文档 2 组批次流 + 经验沉淀 2 条（重复 lesson → 可检索知识）+ 置信度校准 4 条（过度自信收缩、校准良好保持、偏保守不放大、样本不足不校准）+ 结论沉淀 3 条（高置信结论可复用、默认不当前提、弱链不沉淀）+ 冲突裁决 4 条（置信度决胜、支持度决胜、无关语句不误报、句中否定成对冲突）+ 裁决反馈 3 条（被否决语句回归打折、更强证据解除惩罚、无关语句不打折）+ 证明复核 3 条（快照重放通过、规则改写后退役、规则缺失后退役）+ 缺口追问 3 条（缺口成为开放问题、新知识按覆盖关系关闭问题并重放规则复现结论、无关知识不误关）+ 规则归纳 7 条（重复陈述成为可用规则、单次陈述不成规则、归纳规则必须显式开启、并列前提缺一条则不触发、两条前提都满足则触发、析取前提任一成立即触发、析取前提都不成立则不触发）+ 知识检索 2 条（同词同置信度时较新的原子赢得平局、证据强得多的旧原子仍胜过弱的新原子） | 1 − (所需批次−1)/总批次；未获得则 0；沉淀效率在最小支持处即满分，多花的 episode 扣分；校准用例检查偏差方向、Brier 上界与收缩系数；结论沉淀用例检查原子是否落盘、第二轮是否可达、`justification.derived` 是否点名推断前提；冲突用例检查成对检测、胜者选择与败者软删除；裁决反馈用例检查回归后的置信度数值；证明复核用例检查是否用当前规则重放快照、`missing_rules` 是否点名失效规则、失配原子是否退役；缺口追问用例检查本轮是否登记问题、学习后未解决/已解决数量、填补来源、关闭后是否重放规则复现结论以及复现的结论是否沉淀为带证明快照的 `derived` 原子；规则归纳用例检查可用规则集合（并列前提的拆分、析取拆成多条规则）、单篇不达标、未开启 `use_learned_rules` 时规则不参与推理，以及并列规则缺一条前提不得触发、析取规则在任一前提成立时触发且都不成立时不触发；检索用例检查按年龄写入的原子在探测任务下的排序 |

- 每个维度可含多个子套件（推理 = 规则 + 多模态融合学习 + 反事实，泛化 = 经验 + 过程 + 续接 + 图式 + 强化 + 计划经验，自改进 = 文档批次 + 经验沉淀 + 置信度校准 + 结论沉淀 + 冲突裁决 + 裁决反馈 + 证明复核 + 缺口追问 + 规则归纳 + 知识检索），`_merge_dimensions` 按用例数加权合并并保留部分得分，`details` 里用 `suite` 标明来源。
- 反事实用例要求区分「能导致」与「非它不可」：必要条件用例移除该因后无替代链，替代根因用例必须找到另一条根因链，无因果链用例必须报告不支持——只回答可达性的实现拿不到后两条分。
- 过程用例先落盘一份**已完成**的计划，再用改写后的任务检索：只复用未完成计划、或阈值过低的实现会拿不到分。
- 沉淀用例走完整链路：成功 episode → `promote_lessons()` → 原子可被探测任务检索（语句含期望经验且与探测任务有词重叠）。达到最小支持（2 次）即满分，多花的 episode 按比例扣分，因此「沉淀变慢」会体现为回退。

- 跨模态用例的前件**不由用例传入**：`evaluate_reasoning` 先跑 `MultimodalFuser` 得到 `context.facts`，再交给推理引擎，因此这些用例同时验证融合与推理两段——共享实体用例要求推出「多模态一致」，数值冲突用例要求推出「需要人工核实」，过期观测用例（感知带时间戳）要求推出「以较新观测为准」，趋势用例要求推出「需要 扩容」。
- 缺口分析用例要求「推不出」时还必须点名缺失前提（`expected_gaps`），所以「只会说无法证明」的引擎拿不到分。
- 矛盾检测用例要求引擎报告互相否定的结论对（`expected_contradictions`），静默保留一条的引擎拿不到分。
- 总分为 `0.4×推理 + 0.3×泛化 + 0.3×自改进`。
- 基准在临时目录运行，**不污染真实记忆/知识**；报告写入 `cognition/benchmarks/benchmark-<ts>.json`（同一秒内多次运行追加 `-1`、`-2` 后缀，不覆盖基线）。
- 默认基线：推理 1.0、泛化 1.0、自改进 0.9848、总分 0.9955（用例总数 21 / 17 / 33）。
- 验证入口：认知层自身为 `pytest tests/unit/cognition tests/integration/test_cognition_api.py`（422 项：381 单测 + 41 集成）；全量套件为 `pytest tests`——`pyproject.toml` 设 `--import-mode=importlib`，因为多个测试目录共用 `test_service.py` / `test_planner.py` / `test_agent_tools.py` 基名且未建包，默认 `prepend` 模式按基名注册模块会让全量收集直接以 "import file mismatch" 中断。
- **趋势即闸门**：`BenchmarkReport.compare(previous)` 逐维度给出 `DimensionDelta(previous, current, delta, regressed)`，任一维度跌幅超过 `REGRESSION_THRESHOLD = 0.05` 即记为回退，`BenchmarkTrend.regressions` 列出维度名。`GET /benchmarks/trend` 取最近两次报告做比较（不足两次返回 `null`，不凭空造基线），Dashboard 基准页用标签显示「较上次」的总分与各维度增减，回退标红。基准因此从「一个数字」变成「可判定的回归闸门」。

## 11. 边界与后续

- 本层是「可验证的认知骨架」，不是 AGI 声明；默认向量为特征哈希，语义能力随注入 embedder 提升。
- 归纳基于支持度统计，不替代领域本体；后续可接 LLM 抽取、实体消歧与图数据库。
- 因果强度是观测关联 + 时序一致性，不等于真实因果；干预/反事实只在该图内成立。
- 冲突检测基于语句级否定词规则，能识别句首与句中两种位置的中文否定（`不需要 X` / `不会 X` / `未启动`）与英文 `not` / `no`，但不做语义等价或实体消歧；更细的矛盾需要 LLM 抽取或领域本体。
- 推理链快照目前只覆盖 `derived` 原子；归纳出的 `cooccurrence` / `entity` / `lesson` 原子没有前提结构，无法用同一套重放机制复核，它们的可信度仍由支持度与衰减决定。
- 模态可信度只从「过期冲突」学习：实时冲突没有客观胜负，不调整可信度；落败乘 0.9、胜出乘 1.05，乘数在 [0.5, 1.0] 内双向变化，但恢复速度慢于惩罚（1.05 < 1/0.9），且没有人工重置入口。
- 记忆强化只来自「回合成功」这一信号：`AutoLearner` 在成功回合强化 `transfer()` 引用的来源 episode，失败回合不扣分也不强化；显著性饱和于 10 次且权重仅 0.05，只影响平局，不改变相似度与时效的主导地位。
- 知识检索的时效折扣只看 `updated_at`（最近一次被归纳/断言/合并的时间），不区分「被检索使用」与「被新证据强化」；下限 0.5 意味着极旧但高置信的知识仍可能排在新鲜弱证据之前。
- 失败计划只按「首次出现失败步骤」写回一条告警 episode：同一计划后续再失败、或失败后经 `replan` 修复，都不会再写新的失败 episode，因此一条计划的失败经历只保留最完整的一次告警。
- 缺口与原子的匹配是归一化后的**包含关系**，不处理同义改写与上下位（「集群 余量」不会覆盖「集群 容量」）；真正的语义匹配仍需 embedder 或本体。
- 规则归纳只认显式连接词：不处理否定、量词与嵌套，析取按「每个分支各成一条规则」表达，因此「A 或 B」不会表达为「A、B 至少一条但都要求」之外的语义；规则之间的一致性不做检查——两条互相矛盾的归纳规则会同时进入规则库，由推理引擎的矛盾对检测暴露出来。
- 计划中的下一步：给 `lesson` 原子补上「来自哪些成功 episode」的可重放证据，把经验类知识也纳入复核范围。

## 12. Dashboard 面板

「设置 → 高级设置 → 认知层」提供只读观测与手动触发入口，数据全部来自上面的 HTTP 接口：

| 分区 | 数据来源 | 内容 |
| --- | --- | --- |
| 总览 | `GET /status`、`GET /benchmarks`、`GET /benchmarks/trend`、`POST /benchmark` | 健康能力数、记忆片段数、生效知识数、最新综合分、待归纳文档数；基准历史表（三维度 + 综合）；「较上次」趋势标签（总分与各维度增减，回退标红）；一键运行基准 / 立即归纳 |
| 知识 | `GET /knowledge` | 陈述、类型、支持度、置信度、版本、状态 |
| 记忆 | `GET /memory`、`GET /status` | 任务、结果、可迁移经验、成败；经验可靠性表（应用次数/可靠性/生效或已淘汰） |
| 决策计划 | `POST /plan`、`POST /plan/track`、`POST /plan/replan`、`GET /plans` | 任务/目标/事实/规则表单（含「使用因果规则」「复用已完成计划」「保存计划」开关）→ 步骤、依赖、证据、置信度与告警；链不完整时展示「缺失前提」标签（悬停看完整解释）；逐步标记状态后显示已完成/下一步/被阻塞/失败，有失败步骤时可一键重规划并显示修复原因；已保存的计划列在表单上方，点击即恢复计划与已完成的步骤状态，计划 ID 与同类任务成功率一并展示 |

- 前端模块：`dashboard/src/api/modules/cognition.ts`（类型 + 调用）、`pages/Settings/AdvancedSettings/CognitionPanel.tsx`。
- 权限沿用 `ADVANCED_TAB_PERMISSIONS.cognition = "update"`，与后端 `require_permission("update")` 一致。
- 文案键：`nav.cognition` 与 `advancedSettings.cognition.*`，zh/en 同步。

## 13. 自主学习闭环

`cognition/autolearn.py` 把「工具驱动」的认知层变成「自动驱动」：不需要模型主动调用工具，每个结束的回合都会进入记忆与知识。

- **入口**：`HistoryMixin._record_turn_history` 在历史投影写完后调用 `_auto_learn_turn`，覆盖 Dashboard WS、IM、HITL 恢复与失败回合；`_persist_incomplete_turn` 传 `failed=True`。
- **回合摘要**：`digest_turn()` 从已落库消息里取第一条用户文本作为 `task`、最后一条助手文本作为 `outcome`，并收集工具名与流式错误标记。
- **经验**：`AutoLearner.observe()` 写一条 `Episode`；`lessons` 只放可迁移的具体结论（失败先排查什么、该任务需要哪些工具），不写空话。写完立即调用 `promote_lessons()`：同一 lesson 在成功 episode 中出现 ≥2 次就沉淀为知识原子，自动学习因此不只积累经验，也迭代知识。
- **知识**：回合文本进入 `cognition/autolearn/pending.json` 缓冲，累计到 `batch_size`（默认 5 篇文档）才跑一次 `KnowledgeLedger.iterate`，避免每回合都全量读写账本、也避免 `decay` 过快。
- **开关**：`HAPPYCLAW_COGNITION_AUTOLEARN=0` 关闭；`POST /cognition/consolidate` 可手动触发一次归纳。
- **周期性图式化**：每 `consolidate_every`（默认 20）个结束回合，`observe()` 顺手跑一次 `memory.consolidate()`——重复出现的同类任务被折成一个图式，长期记忆因此不会无限堆积近重复 episode。计数存在 `pending.json` 的 `turns` 字段，不额外读全量索引。
- **安全边界**：整段逻辑同步执行但只做两次小 JSON 写入；任何异常只记 debug 日志，绝不影响回合结果。`paths` 不是真实 `PathLayout`（测试替身）时直接跳过。

## 14. 自动召回注入

工具让模型「可以问」，但不知道自己「知道什么」的模型不会问。`cognition/middleware.py` 把召回结果直接送进本轮上下文：

- `CognitionContextMiddleware` 挂在 `_agent_middleware_chain`（`KnowledgeSearchHintMiddleware` 之后），每个独立专家都有。
- 只在**本轮第一次模型调用**注入（最后一条消息是 `HumanMessage`）；后续工具循环不再重复注入，避免浪费 token。
- 内容：**未完成的计划**（`open_plans()`：已持久化且尚未完成的计划，带下一步）+ **风险提示**（`CausalJournal.risks()`：历史上反复导致任务失败的因，带强度与观测次数）+ **推理缺口**（`questions.open()` 中与本任务有词重叠的，最多 1 条，写明目标与缺失前提并提示先追问）+ `transfer()` 的可复用经验 + `relevant_knowledge()` 的相关知识（带置信度），渲染为「## 认知上下文（自动召回，供参考）」，默认最多 2 条计划 + 2 条风险 + 1 条缺口 + 3 条经验 + 3 条知识、600 字符。计划排在最前，因为「上一回合做到哪一步」是本回合最该接上的事实；风险紧随其后，因为字符上限会截断尾部，而「别再踩这个坑」比建议更重要。
- 追加在系统提示**末尾**，稳定前缀不变，provider 的 prompt cache 仍然命中。
- 召回失败只返回原请求，绝不影响回合；`HAPPYCLAW_COGNITION_CONTEXT=0` 可关闭。

## 15. 经验反馈闭环

注入只是「给建议」，还需要知道建议有没有用。`cognition/feedback.py` 记录每条经验被复用后的结果：

- `LessonFeedback.record(lessons, success=...)`：每个结束回合，把**该任务当时可迁移的经验**记一次成功/失败。
- 可靠性用 Laplace 平滑：`(succeeded + 1) / (applied + 2)`，新经验从 0.5 起步，不会因为一次成功就变成 1.0。
- `rank(lessons)` 按可靠性稳定排序，未知经验保持原顺序；`CognitionService.transfer()` 用它重排 `memory.transfer()` 的结果，中间件注入的因此是「历史上真的管用」的经验。
- 关键顺序：`AutoLearner.observe` 在写入本回合 episode **之前**读取可迁移经验，避免本回合自己产生的经验被自己的结果记功。
- 存储：`cognition/feedback/lessons.json`，经验只有几十条，一次读改写比索引更简单；`/status` 暴露 `feedback` 摘要与 `retired_lessons` 计数，Dashboard 记忆页展示可靠性。
- **淘汰（信念修正）**：`applied ≥ 3` 且可靠性 `< 0.4` 的经验被标记 `retired`，`rank()` 直接把它从迁移结果里剔除——系统因此会停止重复一条反复失败的建议，而不是一直把它排到最后。淘汰是降级不是删除：`record()` 仍在统计，同类任务重新成功会把可靠性拉回阈值以上，经验自动恢复。`LessonStat.retired` 与 `summary()` 的 `retired` 字段让这一步可观测。

## 16. 置信度校准

基准衡量「答得对不对」，校准衡量「说的把握准不准」。`cognition/calibration.py` 把每次给出的置信度当成一次预测，等结果回来再结算：

- `CalibrationJournal.predict(task, confidence)`：`/think` 与 `/plan` 每次给出置信度时记一条未结算预测（`cognition/calibration/predictions.json`，最多保留 200 条）。
- `resolve(task, success=...)`：`service.remember()` 与 `AutoLearner.observe()` 在拿到任务结果时结算**最新一条**未结算且任务词重叠 ≥ 0.5 的预测；一条预测只结算一次，重复上报同一结果不算新证据。
- 指标：`brier`（预测概率的均方误差，越低越好）、`bias = 平均置信度 − 实际成功率`（正数即过度自信）、`mean_predicted` / `observed_rate`。
- **校准即自我修正**：已结算样本 ≥ 4 且 `bias > 0.15` 时，后续置信度乘以 `observed / mean_predicted`（下限 0.5）。于是「一直说 0.9、实际只成 0.6」的系统会自己把置信度降到 0.6 附近，而不是继续报 0.9。偏保守（`bias < −0.15`）只记录不放大——在薄证据上抬高置信度是同一个错误的另一面。
- 样本不足 4 条时系数恒为 1.0：几次运气差不该改写系统被允许的自信程度。
- `/status` 的 `calibration` 字段给出 `samples` / `brier` / `bias` / `factor` / `reason`，Dashboard 与调用方都能看到「当前置信度是否可信」。
- **基准覆盖校准**：自改进维度新增 `evaluate_calibration()` 子套件（4 条用例），把「说 0.9 却全失败」的流回放进真实日志，检查偏差方向、Brier 上界与收缩系数。只统计样本数、或在两次失败后就收缩的实现拿不到分；因此校准能力和文档批次、经验沉淀一样被量化，而不是只靠单测。