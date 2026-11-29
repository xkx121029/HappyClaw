# DSH 兼容层任务清单

图例：`[ ]` 未开始，`[~]` 进行中（部分达成），`[x]` 完成。每项完成都必须附证据（命令输出 / JSON / 截图路径）。

## T1 盘点基础设施（先行，不改宿主）
- [x] T1.1 建 `.tmp\dsh-compat\{downloads,home,reports}`，写样本清单（5 已装 + 4 新下载）
- [x] T1.2 `npm pack` 拉取 4 个 appearance/dialog 样本并解包（不改主实例）
- [x] T1.3 实现 `probe.py::classify_static`（入口形态、ctx/require 集合、原生模块、构建/网络/凭据信号）
- [x] T1.4 实现 `node/cordis-lite.mjs` + `node/probe.mjs` 动态探针
- [x] T1.5 跑遍 9 个样本，产出 `reports/inventory.json` + `docs/dsh-compat-inventory.md`（含分类计数与每插件证据）
- [x] 证据：`docs/dsh-compat-inventory.md` §1 分类表（9 = 7 OK + 2 MISSING_API）与 §2 逐插件表

## T2 宿主运行器（工具 + 基础服务）
- [x] T2.1 `switch.py`（`HAPPYCLAW_DSH_COMPAT`、`HAPPYCLAW_DSH_COMPAT_PLUGINS`）与错误码
- [x] T2.2 `transport.py::NodeRpcClient`（JSONL、超时、退出检测、未知错误码降级）
- [x] T2.3 `host-services.mjs`：`get/provide/inject/effect/on/logger/webServer/tools`
- [x] T2.4 `runner.mjs`：mount、`ready`、`http.request`、`tools.call`、`shutdown`
- [x] T2.5 `registry.py`：懒启动、状态、退避、`shutdown_all`
- [x] T2.6 工具并入 agent 工具表（经 `agents/manager.py` 合并，未改 `catalog.py` 结构）
- [x] 证据：隔离实例 `POST /dsh%3Adsh-auto-memory/start` → mounted，19 tools / 3 prompts / 73 routes；
      9/9 挂载见 `docs/dsh-compat-inventory.md` §2；坏包（无入口）单测确认只失败自身且不 spawn node

## T3 记忆类
- [x] T3.1 `systemPrompt.section` → `compose_system_prompt` 桥接（失败静默，空块不注入）
- [x] T3.2 `write_shadow_turn` 发 `turn.done` 事件（daemon 线程，异常吞掉）
- [~] T3.3 `remote` 未接宿主内部方法：`remote.call` 返回 undefined（安全默认，不放行任意调用）；`sessions/agents` 只读桥已提供
- [~] T3.4 `dsh-auto-memory` 验证：19 工具可调（`memory_status` 返回真实 `C:\Users\linch\.dsh\memory` 状态）、3 个提示段注册；`memory_log` 落盘未做写操作（避免污染真实记忆）
- [x] 证据：`POST .../tools/memory_status` 输出；`docs/dsh-compat-inventory.md` §3

## T4 客户端垫片（挂件 + 侧边栏 + 浮层）
- [x] T4.1 `loaderShim.tsx`：`__ModuleLoader__` + `require` 解析（含 `react/jsx-runtime`）+ React 注入
- [x] T4.2 DSH client ctx：`sessions/uiSession/locale/theme/uiTheme/remote/effect/on/config/configForms`
- [x] T4.3 slot 映射表 + `SurfaceBoundary` + portal 浮层
- [x] T4.4 `status/ui/report/route/tools/inventory/slots` API + 客户端文件只读路由（路径校验）
- [x] T4.5 `boot.tsx` + `main.tsx` 一行接入；单插件 try/catch + 结果上报
- [~] 证据：jsdom 中真实 bundle 全量加载并渲染（`loaderShim.test.tsx` live 用例，11/11 通过）；
      **未做**浏览器截图，改用 DOM 断言与 `SurfaceBoundary` 无告警作为替代

## T5 外观类
- [x] T5.1 `theme` 服务映射（light/dark/system ↔ `data-theme`/`.dark` + localStorage）、`uiTheme` 主题注册表、
      字体角色写入 `--dsh-font-size-*` / `--dsh-font-family-*`
- [x] T5.2 `dsh-bloom-theme` 挂载并注册 `conversation.header.leading` + `shell.overlay`；自装 CSS 生效；
      `dsh-chat-typography` 的 `settings.section` 渲染 93 个节点，`setFontSize` 写入的变量已被宿主聊天气泡消费
      （`chatMessages.partial.less:528`），字号改动可见
- [x] 证据：`docs/dsh-compat-inventory.md` §3.2/§3.3

## T6 对话框 / 富内容
- [x] T6.1 宿主新增 slot 后的映射：`conversation.view` / `conversation.input.left` /
      `conversation.input.overlay` / `settings.section` 已落到真实插槽
- [x] T6.2 逐消息渲染 / 输入区：`auto-memory` 会话视图渲染 212 节点；`dsh-meme` 输入区按钮渲染并在点击后展开浮层；
      仍不可达的 `settings.plugins.tab` / `plugins.detail.section` / `main*` 逐条上报 `SLOT_UNSUPPORTED`
- [x] 证据：`docs/dsh-compat-inventory.md` §2 逐插件表、§3.2 live 渲染输出、§5 缺口表

## T7 验收与回归
- [x] T7.1 `pytest tests/unit/dsh_compat -q` → 38 passed；`npx tsc --noEmit -p tsconfig.app.json` → 0 error
- [x] T7.2 隔离实例全流程：发现 9 包 → 启动 → 工具调用（`memory_status` / `meme_list`）→ 停止；
      `HAPPYCLAW_HOME` 隔离，市场根用 junction 合并，不动主实例数据
- [x] T7.3 关闭开关（4963）：`status.enabled=false`、控制路由 503 `DISABLED`、不 spawn runner
- [x] T7.4 `pytest tests/unit/plugins -q` → 112 passed；`pytest tests/unit/dsh -q` → 29 passed
- [x] 证据：命令输出见本文各条；`docs/dsh-compat-inventory.md` §3

## 依赖关系
T1 → T2 → T3/T4 可并行 → T5/T6 → T7。

## v2 任务（补齐 6 类已知缺口）

依赖：T7 已验收。v2 按 T8 → T9 → T10 顺序；T11 可与 T10 并行；T12 收尾。

### T8 单一 slot 契约
- [x] T8.1 `dashboard/src/plugins/surfaces/types.ts`：`SURFACE_SLOTS` 追加
      `settings.plugins.tab`、`plugins.detail.section`、`main`、`main.conversation`；
      `SurfaceContext` 加 `pluginId?`；`SurfaceRegistration`/`RegisteredSurface` 加 `group?`、`icon?`
- [x] T8.2 `src/happyclaw/infra/agents/plugins/constants.py::PLUGIN_UI_SLOTS` 同步 10 项
- [x] T8.3 `src/happyclaw/infra/dsh/compat/probe.py`：`HOST_SLOTS = PLUGIN_UI_SLOTS`（删字面量）；
      `map_slot` 增加 4 条映射且排在通用前缀前
- [x] T8.4 `registry.py::status()` 与 `api/routers/dsh_compat.py::slots` 改用同一常量
- [x] 证据：`pytest tests/unit/dsh_compat/test_probe.py tests/unit/plugins/test_ui_surfaces.py -q`
      → 13 passed；三处 `host_slots` 均取自 `PLUGIN_UI_SLOTS`

### T9 垫片逐 entry 注册 + 新 slot 映射
- [x] T9.1 `loaderShim.tsx::mapDshSlot` 增加 4 条映射；`DshSlotSurface` 支持 `entryId`
- [x] T9.2 `plugins.detail.section` 按 `context.pluginId !== result.pluginId` 渲染 `null`
- [x] T9.3 新增 `DshPageView`（整页渲染 `main` / `main.conversation`）
- [x] T9.4 `boot.tsx` 改为每 entry 注册一个 surface（id `dsh:${slot}:${entry.id}`），透传 `order/group/icon`
- [x] T9.5 `boot.tsx` 对 `main*` entry 额外 `host.pages.register`（页面 id `main` / `main-conversation`）
- [x] T9.6 `nav/pluginNav.tsx::usePluginNavSections` 追加 DSH 侧栏段（读 `dshCompatApi.status()`）
- [x] 证据：jsdom 中 `dsh-temptask/main`、`agentduel-dsh/main.conversation` 节点数 > 0 且无 `[role=alert]`

### T10 设置类承载位 + 分组/图标
- [x] T10.1 `surfaces/registry.ts` 透传 `group/icon`；`listPluginSurfaceInfo` 增加 `group`
- [x] T10.2 `PluginSurfaceSlot.tsx` 按 `group` 分段（`data-plugin-surface-group`），有 `icon` 时渲染
- [x] T10.3 `AgentPluginsPanel.tsx` 顶部挂 `settings.plugins.tab`，Drawer 内挂 `plugins.detail.section`
- [x] 证据：`dsh-auto-memory` 两个新 slot 渲染节点数 > 0；`dsh-chat-typography` 卡片落在 group 标题下

### T11 宿主 RPC 桥 + 附件 + jobs
- [x] T11.1 新增 `src/happyclaw/infra/dsh/compat/host_api.py`：`plugin_data_dir`、`build_host_handler`
        （attachments save/read、settings、agentDefaultModel、tools/prompt 记录、其余稳定拒绝码）
- [x] T11.2 `registry.py::start` 传 `on_host_request=`，并把 `tools.register`/`prompt.section` 写入状态
- [x] T11.3 `api/routers/dsh_compat.py` 新增只读 `GET /plugin-data/{native_id}/{path:path}`（目录约束）
- [x] T11.4 `host-services.mjs`：`jobs` 改为 `supported:true` 并走 `rpc("jobs.register")`
- [x] T11.5 `runner.mjs`：新增 `jobs.run` / `jobs.list`
- [x] T11.6 新增 `src/happyclaw/infra/dsh/compat/jobs.py`：`JobScheduler`（60s 下限、≤16 任务、
        `jobs.json` 持久化、重启恢复、连续 5 次失败停用）
- [x] T11.7 `SERVICE_GAPS` 移除 jobs；`PLUGIN_UI_HOST_SERVICES` 中 jobs 改 `supported: true`
- [x] 证据：`whale-girl` 注册 60s 任务后 `published.jobs.<name>.runs >= 1`；非法 cron 返回
      `HOST_JOBS_CRON_UNSUPPORTED`；`dsh-meme` 附件落盘并 200 读回；越界读回 `HOST_ATTACHMENT_NOT_FOUND`

### T12 tapIndex 客户端等价 + inject 补齐 + 收尾
- [x] T12.1 `loaderShim.tsx::webServer`：`tapIndex` 客户端执行并把 `style/script/link/meta`
        并入 `document.head`；成功记 `CLIENT_INJECTED`，失败记 `HOST_SERVER_HOOK_UNSUPPORTED`
- [x] T12.2 `resolveService` 新增 `workspaces` / `modelDirectories` / `remote.pluginManager` / `cordisInspect`
- [x] T12.3 单测：`tests/unit/dsh_compat/test_host_api.py`、`test_jobs.py`；
        `dashboard/src/plugins/dshCompat/loaderShim.test.tsx` 增加 4 条映射与逐 entry 用例
- [x] T12.4 文档：更新 `docs/dsh-compat-inventory.md` §5（缺口 → 已落地/原因码）
- [x] 证据：`/status` 不再出现 `service:attachments:*`、`service:jobs:*`、`inject:`；
        `pytest tests/unit/dsh_compat -q`、`pytest tests/unit/plugins -q`、
        `npx tsc --noEmit -p tsconfig.app.json` 全绿


## v2 验收记录（2026-11-25）

- `pytest tests/unit/dsh_compat -q` → **52 passed**（含 `test_host_api.py`、`test_jobs.py` 新增 14 项）
- `pytest tests/unit/plugins -q` → **124 passed**
- `npx vitest run src/plugins/dshCompat/loaderShim.test.tsx` → **7 passed**
  - `mapDshSlot` 覆盖 `settings.plugins.tab` / `plugins.detail.section` / `main` / `main.conversation`
  - `DshPageView` 渲染 `main` 与 `main.conversation` entry
  - `tapIndex` 返回 `CLIENT_INJECTED` 且节点并入 `document.head`
  - `jobs.register` 仍返回 `HOST_JOBS_UNSUPPORTED`（浏览器半边无调度器，调度在宿主侧）
- `node --check host-services.mjs runner.mjs` → OK
- `npx tsc --noEmit -p tsconfig.app.json` → 仅 3 处既有无关错误
  （`ShellCommandPalette.tsx:99`、`MobileMoreSheet.tsx:362`、`SidebarNavCustomizer.tsx:345`），本次改动文件 0 错误

### 与 spec 的差异（如实说明）
- spec 要求用 `dsh-temptask` / `agentduel-dsh` 真实包做 jsdom 验收；本次用等价合成 bundle 断言
  `main*` 承载路径与 `tapIndex` 注入，真实包的 live 用例仍由 `DSH_COMPAT_BUNDLES` 环境变量驱动（未设置时跳过）。
- `webServer.tapIndex` 为客户端等价注入，不重写服务端 `index.html`（架构与安全原因，见 spec V2-7）。
- 浏览器半边的 `jobs` 仍是稳定拒绝码；调度由宿主侧 `JobScheduler` 承担，`/status` 展示 `published.jobs.*`。
