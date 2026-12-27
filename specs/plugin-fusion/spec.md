# HappyClaw × DSH 插件融合后端 spec（v1）

状态：实施中。范围：`src/happyclaw` 后端、`dashboard` 前端、`tests`。

## 1. 目标与边界

目标：同一台 HappyClaw 上，HappyClaw（Python `plugin.yaml`）插件与 DSH（npm/Cordis bundle）插件可以被**同时装载、同时执行、同时出界面**；插件后端可按全局 / 项目 / 专家 / 对话四级覆盖；DSH 插件在安装与首次装载时自动完成依赖安装、TS 构建、原生模块准备与 Node 版本校验。

明确边界（如实声明，不承诺做不到的事）：

- “任意插件 100% 原生等价”不可达。DSH 上游没有稳定公开的宿主契约；本 spec 的验收口径是：**已安装插件全部被尝试装载，能力缺口有稳定原因码，单个插件失败不影响其他插件与宿主**。
- 客户端插件 UI 仍是同源受信 ESM，不是沙箱。服务端 `index.html` 字符串改写仍不做（预构建 SPA），`webServer.tapIndex` 用客户端等价注入。
- Node 运行时优先使用宿主机 Node；不随包分发 Node。缺失或版本不满足时给出可解释原因码，并由工具链尝试受管 Node 目录（`HAPPYCLAW_NODE_BINARY` / `~/.happyclaw/tools/node/<major>/bin/node`）。

## 2. 决策（已与用户确认）

| 决策点 | 结论 |
|---|---|
| 后端选择层级 | 全局 → 项目 → 专家 → 对话，逐级覆盖；对话优先 |
| 融合语义 | 运行层融合：同一专家/对话同时装配两类插件的工具、提示段、UI 挂载点 |
| 工具链深度 | 全套：npm 依赖安装、TS 构建、原生模块准备、Node 版本校验，失败给原因码 |
| 网络 | 允许联网安装依赖与下载真实插件包；验证使用隔离 `HAPPYCLAW_HOME` |

## 3. 后端模式与解析

模式枚举：`happyclaw` | `dsh` | `fusion`。默认 `happyclaw`（保持既有行为不变）。

解析顺序（命中即停）：

1. 对话级：`settings.plugins.backend.thread.<thread_id>`
2. 专家级：`settings.plugins.backend.agent.<agent_id>`
3. 项目级：`settings.plugins.backend.project.<project_id>`（项目 id 由 `threads.project_id` 解析）
4. 全局级：`settings.plugins.backend.global`
5. 默认 `happyclaw`

约束：

- 值必须是三种模式之一，非法值忽略并继续向下一级解析，同时返回 `source` 与 `ignored` 诊断。
- 项目/专家/对话行被删除后，对应键成为孤儿；读取时忽略，另提供清理入口（后续任务，不阻塞主流程）。
- 关系库不可用时降级为默认值，不抛错。
- 对话级覆盖在每轮开始时解析；当它与专家/全局模式不同时，该对话使用独立的 pooled harness 实例（工具表在构图时固定，不能原地切换）。

实现：`infra/agents/plugins/backend_scope.py`。存储复用现有全局 `settings` 表（KV），不新增迁移。

## 4. 融合执行层

装配点在 `agents/harness_config.py::_build_harness_config`：

| 模式 | HappyClaw 插件工具/中间件 | DSH compat 工具/提示段 |
|---|---|---|
| `happyclaw` | 是 | 否 |
| `dsh` | 否 | 是 |
| `fusion` | 是 | 是 |

- HappyClaw 侧沿用现有 `PluginRegistry` + `build_plugin_tools` + `sanitize_plugin_tool_names`，行为不变。
- DSH 侧沿用 `dsh/compat` 的 Node runner；新增 `allowed_plugin_ids` 过滤，只暴露“该专家/对话启用”的 bundle。
- DSH 插件启用状态存放在 `agents.config_json.plugins["dsh:<native>"]`，与 HappyClaw 插件共用同一张开关表；缺省为启用（与 HappyClaw 默认一致）。
- 提示段：`compat_prompt_block()` 只在 `dsh`/`fusion` 且 DSH 运行时开启时注入。
- 事件（`turn.done`）维持现有 shadow 路径。
- DSH 运行时总开关：`HAPPYCLAW_DSH_COMPAT` 仍为最终安全闸；额外提供 `settings.plugins.dsh.runtime` 的进程内覆盖（API 写入并持久化，启动时加载）。环境变量关闭时以关闭为准。

工具命名与冲突：

- HappyClaw 工具保持原名（兼容既有调用与 UI 配置）。
- DSH compat 工具保持 `dsh_compat_<native>_<tool>`。
- 融合时先装 HappyClaw，再装 DSH；DSH 名称冲突跳过并记 `SKIP_NAME_CONFLICT`，在 `/api/dsh-compat/status` 可见。
- 状态接口返回 `mode`、`source`、`happyclaw_tools`、`dsh_tools`、`skipped`，便于前端解释“为什么某个插件没生效”。

## 5. DSH 工具链

新增 `infra/agents/plugins/plugin_build.py`（复用 `node_deps.py` 的安装器与探测）：

阶段与原因码：

1. `node.resolve`：托管目录 → `HAPPYCLAW_NODE_BINARY` → `PATH`。缺失 `TOOL_RUNTIME_NODE_MISSING`；版本不满足 `engines.node` → `TOOL_RUNTIME_ENGINE_UNSATISFIED`。
2. `deps.install`：缺 `node_modules` 或 lockfile 更新时执行 `npm/pnpm install`；需要构建时包含 devDependencies。失败沿用 `DSH_DEP_*`。
3. `build`：入口为 TS/TSX 或 `package.json` 有 `build` 脚本时执行 `npm run build`；无构建脚本但存在 `tsconfig.json` 时用本地 `tsc`。失败 `DSH_BUILD_FAILED` / `DSH_BUILD_TOOL_MISSING` / `DSH_BUILD_TIMEOUT`。
4. `native`：命中原生模块信号或存在 `.node` 引用时执行 `npm rebuild`（允许预编译下载）；失败 `NATIVE_BUILD_FAILED` / `NATIVE_TOOLCHAIN_MISSING`。
5. `probe`：复用现有入口探针；失败 `DSH_PROBE_*`。

工程约束：

- 构建锁：插件目录下 `.happyclaw-build.lock`（`O_EXCL` + 超时），避免并发安装。
- 结果记录：插件目录 `build.json`（阶段、耗时、node 版本、原因码、时间），供状态接口与 UI 展示。
- 缓存：`node_modules` 留在插件目录；构建产物留在插件目录；不设全局共享缓存（避免跨插件污染）。
- 触发点：DSH 市场安装完成后、`registry.start()` 挂载前（按 `build.json` 指纹判断是否需要重跑）。
- 迁移期安全：工具链失败不阻塞宿主启动，只把该插件置为 `not_ready` 并带原因码。

## 6. HTTP 契约

新增/扩展（均需登录）：

- `GET /api/plugins/backend?agent_id=&thread_id=&project_id=` → `{mode, source, chain, available:{happyclaw,dsh,fusion}, dsh_runtime}`。
- `PUT /api/plugins/backend` body `{scope:"global"|"project"|"agent"|"thread", scope_id?, mode}` → 写入并返回解析结果。
- `GET /api/plugins/unified?agent_id=` → 两类插件统一行：`{source, id, native_id?, name, version, enabled, agent_enabled, installed, state, reason_code, ui}`。
- `GET /api/plugins/agents/{id}` 扩展返回 `dsh:<native>` 行（`source:"dsh"`）。
- `PATCH /api/plugins/agents/{id}` 接受 `{"plugins":{"dsh:<native>":{"enabled":false}}}`。
- 对话级后端通过 `PUT /api/plugins/backend`（`scope:"thread"`）写入，不新增 `threads` 列。
- `GET/PUT /api/plugins/dsh/runtime` → DSH 运行时覆盖开关（持久化到 settings；env 关闭时只读）。
- `GET /api/dsh-compat/status` 增加 `mode/source/allowed_plugins/toolchain` 摘要。

## 7. 前端

1. 插件管理页顶部（`PageShell` actions）加全局后端 `Segmented`：HappyClaw / DSH / 融合；旁边显示解析来源。
2. “已安装”页把 DSH 行并入统一列表：source 标签、版本、运行时状态、原因码、启停（DSH 走专家级启用）、卸载/升级动作。
3. 专家插件面板（`AgentPluginsPanel`）加专家级后端选择器；列表合并 DSH 行；开关写回 `config_json.plugins["dsh:<native>"]`。
4. 对话输入区工具条（`ChatInputActionsRow`）加对话级后端选择器，写对话 scope 覆盖；未设置时显示继承来源。
5. 项目级：在插件管理页新增“作用域覆盖”抽屉，可为项目设置后端；项目列表来自 `projectsApi.list`。
6. UI 宿主：`pluginNav` 已同时产出两段导航，合并时保留 source 标识；`boot.tsx` 依据 `dshCompat.status` 与解析模式决定是否启动。
7. i18n：`plugins.backend.*`、`plugins.unified.*`、`plugins.toolchain.*` 中英同步；`tests/unit/i18n` 通过。

## 8. 测试与验收

- 后端单测：`tests/unit/plugins/test_backend_scope.py`（四级解析、非法值、降级）、`tests/unit/dsh_compat/test_fusion_tools.py`（模式裁剪、冲突）、`tests/unit/plugins/test_plugin_build.py`（fake node/npm：版本、安装、构建、原生、锁、失败码）。
- API 测试：`tests/unit/api/test_plugins_backend.py`、`test_plugins_unified.py`、thread patch 扩展。
- 前端：`AgentPluginsPanel` / `InstalledPluginsPanel` / `ChatInputActionsRow` 的 vitest；`loaderShim` 回归。
- 隔离实例：`HAPPYCLAW_HOME=.tmp/plugin-fusion/home`，安装至少 2 个真实 HappyClaw 插件与 2 个真实 DSH 包，验证：
  1. `happyclaw` 模式看不到 DSH 工具；
  2. `dsh` 模式看不到 HappyClaw 工具；
  3. `fusion` 同一次对话同时出现两类工具并各调用成功一次；
  4. 对话级覆盖优先于专家/项目/全局；
  5. 坏插件只失败自身，其他插件仍可用；
  6. 关闭 DSH 运行时后 `/status.enabled=false` 且零 Node 进程。

## 9. 分阶段

1. **P1 作用域与模式解析**（存储、解析、API）。
2. **P2 融合装配**（harness_config 模式裁剪、DSH 允许列表、状态）。
3. **P3 工具链**（安装/构建/原生/Node 校验、接入安装与挂载）。
4. **P4 前端**（全局/项目/专家/对话选择器、统一列表、导航）。
5. **P5 验证**（单测、API、隔离实例、真实包回归）。

每阶段完成即运行对应测试并记录证据；不提交 git。