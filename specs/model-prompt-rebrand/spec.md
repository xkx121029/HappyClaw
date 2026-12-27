# Spec：模型侧提示词品牌清理（HappyClaw → HappyClaw）

## 目标与范围

清掉所有会进入模型上下文的提示词文本里残留的 HappyClaw 品牌自称，统一为 HappyClaw。

只改「面向模型的品牌与自称」。以下一律不动：

- 包名/模块名 `happyclaw`、`happyclaw_harness`、`happyclaw_memory`、`happyclaw_gateway`、`HappyClawError` 等代码标识符
- CLI 命令 `happyclaw` 与 `python -m happyclaw.cli.main`
- 路径 `~/.happyclaw/`、`.happyclaw/`、`/.happyclaw/...`
- 环境变量 `HAPPYCLAW_*`、模板变量 `{{HAPPYCLAW_*}}`
- API 路径与请求头 `X-HappyClaw-Agent-Id`、`X-HappyClaw-Access-Token`
- 日志前缀、许可证与版权归属
- URL：`https://github.com/xkx121029/HappyClaw`、`https://github.com/xkx121029/HappyClaw/...`、`https://github.com/...`、GitHub 仓库地址

## 现状结论（已核实）

1. 默认专家 `library/happyclaw/{AGENTS,SOUL}.md`、`library/default/AGENTS.md` 的品牌自称已经是 HappyClaw 或无品牌；`persona/loader.py` 的通用人格模板无品牌。
2. 真正会进入每个 Agent 上下文的「通用」提示词是 **`experts/supplements/happyclaw-assistant/SKILL.md`**：`install_supplements()` 会把 `supplements/*` 复制进每个工作区 `skills/<slug>/`，模型每次都能看到，且标题已是 `# HappyClaw Assistant`、正文仍是「你是 HappyClaw 助手」。这是本次主修复点。
3. 专家库 `library/tencent-cvm-ops/` 的 SOUL/IDENTITY/SKILL/kb 里把「跑 HappyClaw 的宿主机」作为产品自称使用，属于模型可见品牌，需改。
4. 规划类内置提示 `experts/manifest_generator_skill.md`（英文 system prompt）仍有 3 处 HappyClaw。
5. 内置技能 `builtin_skills/skill-manager/scripts/manage_skills.py` 有一条工具结果文本 `cannot replace an HappyClaw-owned built-in skill`，模型可见，需改。
6. 已安装的 `happyclaw_harness`（`.venv`，非本仓库源码）中检索不到 `HappyClaw` 品牌文本，无需也无法在本仓库修改。
7. 子代理库 `subagents/library/**` 无 HappyClaw 品牌文本。

## 改动清单（逐文件）

### 1. `src/happyclaw/infra/agents/experts/supplements/happyclaw-assistant/SKILL.md`

保留：`happyclaw` CLI、`~/.happyclaw/`、`HAPPYCLAW_AGENT`、网址、GitHub 地址、`HappyClaw Memory`/`HappyClaw Harness`/`HappyClaw Gateway`（组件/包名）。

| 行 | 原文片段 | 改为 |
|---|---|---|
| 4 | 帮助用户了解 HappyClaw、解答产品与使用问题 | 帮助用户了解 HappyClaw、解答产品与使用问题 |
| 5 | HappyClaw 是什么、能做什么 | HappyClaw 是什么、能做什么 |
| 10 | 即使用户只是问「HappyClaw 是什么」或「怎么配置 happyclaw」 | 即使用户只是问「HappyClaw 是什么」或「怎么配置 HappyClaw」 |
| 16 | `zh: "HappyClaw 助手"` | `zh: "HappyClaw 助手"` |
| 19 | 介绍 HappyClaw、解答使用问题 | 介绍 HappyClaw、解答使用问题 |
| 20 | Introduce HappyClaw, answer usage questions | Introduce HappyClaw, answer usage questions |
| 25 | 你是 HappyClaw 助手。先帮用户理解 HappyClaw | 你是 HappyClaw 助手。先帮用户理解 HappyClaw |
| 27 | 与 LightClaw 不同，HappyClaw 的 CLI | 与 LightClaw 不同，HappyClaw 的 CLI |
| 33 | 用户问「HappyClaw 是什么」 | 用户问「HappyClaw 是什么」 |
| 39 | **HappyClaw** 是开源、自托管的 AI 助手 | **HappyClaw** 是开源、自托管的 AI 助手 |
| 160 | 配置 HappyClaw 时 | 配置 HappyClaw 时 |
| 172 | 本次对话的 HappyClaw 用户 | 本次对话的 HappyClaw 用户 |
| 190 | 通道映射的 HappyClaw 用户 id | 通道映射的 HappyClaw 用户 id |
| 304 | HappyClaw 的 Provider 为**全局（管理员）**配置 | HappyClaw 的 Provider 为**全局（管理员）**配置 |
| 609 | 场景：HappyClaw 是什么 / 能做什么 / 求助 | 场景：HappyClaw 是什么 / 能做什么 / 求助 |

不改：67 行 `基于 HappyClaw Memory`、76 行 `HappyClaw Harness`/`HappyClaw Gateway`、85 行 GitHub 地址、全部 `happyclaw` 命令与 `~/.happyclaw/` 路径。

### 2. `src/happyclaw/infra/agents/experts/manifest_generator_skill.md`（英文 system prompt）

| 行 | 原文 | 改为 |
|---|---|---|
| 3 | Generate bilingual HappyClaw expert manifest metadata | Generate bilingual HappyClaw expert manifest metadata |
| 8 | manifest metadata HappyClaw needs | manifest metadata HappyClaw needs |
| 142 | HappyClaw may remap | HappyClaw may remap |

其余格式、语气、内容不动。

### 3. 专家库 `src/happyclaw/infra/agents/experts/library/tencent-cvm-ops/`

只改「产品/宿主机自称」；`.happyclaw/skills` 路径、`happyclaw-<uid>` profile、`systemctl status happyclaw`、域名都不动。

| 文件:行 | 原文片段 | 改为 |
|---|---|---|
| `IDENTITY.md:20` | 跑 HappyClaw 的这台宿主机 | 跑 HappyClaw 的这台宿主机 |
| `SOUL.md:18` | 系统医生只看跑 HappyClaw 的这台宿主机 | 系统医生只看跑 HappyClaw 的这台宿主机 |
| `SOUL.md:101` | 不要在 HappyClaw 主机本地跑（那诊断的是 HappyClaw 自己） | 不要在 HappyClaw 主机本地跑（那诊断的是 HappyClaw 自己） |
| `SOUL.md:240` | 跑 HappyClaw 的这台宿主机自己出问题 | 跑 HappyClaw 的这台宿主机自己出问题 |
| `kb/06-TAT远程执行规范.md:76` | 不要在 HappyClaw 主机本地跑这些脚本——那诊断的是 HappyClaw 自己 | 不要在 HappyClaw 主机本地跑这些脚本——那诊断的是 HappyClaw 自己 |
| `skills/cvm-ai-doctor/SKILL.md:3` | 不在 HappyClaw 宿主机上执行 | 不在 HappyClaw 宿主机上执行 |
| `skills/cvm-ai-doctor/SKILL.md:17` | 在 HappyClaw 本机执行这些脚本，诊断的是 HappyClaw 自己 | 在 HappyClaw 本机执行这些脚本，诊断的是 HappyClaw 自己 |
| `skills/cvm-ai-doctor/scripts/README.md:3` | 不在 HappyClaw 本机上跑 | 不在 HappyClaw 本机上跑 |
| `skills/cvm-ai-doctor/references/skill-collaboration-tencentcloud.md:32` | 在 HappyClaw 所在机器上编码 | 在 HappyClaw 所在机器上编码 |
| `skills/cvm-ai-doctor/references/cluster-quick-check.md:99` | 在 HappyClaw 所在机器上编码 | 在 HappyClaw 所在机器上编码 |

### 4. 工具结果文本

`src/happyclaw/infra/agents/builtin_skills/skill-manager/scripts/manage_skills.py:443`

- 原文：`"cannot replace an HappyClaw-owned built-in skill: "`
- 改为：`"cannot replace a HappyClaw-owned built-in skill: "`

同步测试 `tests/unit/agents/test_happyclaw_builtin_skills.py:196` 的断言 `"HappyClaw-owned built-in"` → `"HappyClaw-owned built-in"`。

## 明确保留（剩余项，待用户确认）

| 位置 | 原句/片段 | 理由 |
|---|---|---|
| `experts/library/default/AGENTS.md:14` | 保存到 `happyclaw-memory` | 记忆命名空间/标识符，属代码标识 |
| `happyclaw-assistant/SKILL.md:67` | 基于 HappyClaw Memory | 组件名，对应 `happyclaw_memory` 包 |
| `happyclaw-assistant/SKILL.md:76` | HappyClaw Harness / HappyClaw Gateway | 组件名，对应 `happyclaw_harness` / `happyclaw_gateway` 包 |
| `happyclaw-assistant/SKILL.md:85` | github.com/xkx121029/HappyClaw | 仓库地址，属路径 |
| `experts/library/tencent-cvm-ops/MEMORY.md:8` | HappyClaw 运行在腾讯云 CVM 上，域名 `<internal-host>`，服务 `systemctl status happyclaw` | 该条绑定具体部署的域名与服务名；品牌词虽可改，但属「分不清」项，默认先保留，等用户确认 |
| `builtin_skills/skill-manager/SKILL.md` | `happyclaw:` 元数据键、`{{HAPPYCLAW_SKILLS}}` 等 | 元数据键与模板变量，属代码标识 |
| `subagents/library/**` | 无 HappyClaw | 无需改 |
| `tests/unit/trajectory/test_projector.py:145` | `You are HappyClaw` | 测试用合成 prompt 夹具，不进入产品上下文 |
| `tests/unit/test_docker_entrypoint.py` | 密码样例 `HappyClaw123` | 测试夹具 |
| `tests/unit/cli/*` | `Not applicable for HappyClaw`、`HappyClaw bootstrapped` | CLI 输出，非模型上下文 |
| `dashboard/src/locales/*.json` | `happyclawbot`、`askHappyClawHint` 等 | 外部平台名/代码 key，且非模型上下文 |
| `plugins/**` | `happyclaw_ui`、`happyclaw:`、CLI 示例 | 协议/元数据/命令，属代码标识 |

## 验收与验证

1. 品牌扫描（模型可见文件）：
   - `src/happyclaw/infra/agents/experts/**/*.md`、`src/happyclaw/infra/agents/subagents/**/*.md`、`src/happyclaw/infra/agents/builtin_skills/**/*.md`、`src/happyclaw/infra/agents/persona/*.py` 中 `HappyClaw[^A-Za-z_]` 仅剩上表「明确保留」项。
   - `manage_skills.py` 中不再有 `HappyClaw-owned`。
2. 断言更新后运行：
   - `.venv\Scripts\python.exe -m pytest tests/unit/agents/test_happyclaw_builtin_skills.py tests/unit/agents/test_default_agent.py tests/unit/agents/test_library_quick_prompts.py tests/unit/i18n/test_skills.py tests/integration/test_setup_bootstrap.py -q`
   - 如涉及提示词模板，再跑 `tests/unit/agents/test_manifest_generator.py`（若存在）。
3. 不改 dashboard、不改 `.venv`、不提交。

## 非目标 / 边界

- 不重命名 `happyclaw` 包、CLI、目录、环境变量、API 头。
- 不修改 `.venv` 内已安装的 `happyclaw_harness`（检索确认无 HappyClaw 品牌文本）。
- 不改 dashboard 的 UI 文案与非模型可见的日志/错误信息。
- 不改写提示词风格、不补内容、不调整段落结构。
