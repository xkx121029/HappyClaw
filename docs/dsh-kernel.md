# DSH 内核完全整合（In-Process Kernel + 双生态插件兼容）

> 原则：**不启动真实的 `dsh` / `dsh web` 进程**，把 DeepSeek Harness（DSH）的真实 Cordis 内核直接内嵌到 HappyClaw（HappyClaw）的插件运行时里。HappyClaw 原生插件与 DSH 插件可以**同时挂载、同时生效**，前端与后端能力都能扩展。

## 1. 总体架构

```
┌──────────────────────────────── HappyClaw Server (Python / FastAPI) ────────────────────────────────┐
│  HappyClaw 原生插件 (happyclaw_harness.plugins.PluginRegistry)  ──► 工具 / plugin.yaml ui / ESM UI      │
│  DshCompatRegistry (src/happyclaw/infra/dsh/compat/registry.py)                                      │
│    ├── 每个 DSH 插件 1 个宿主托管的 Node 子进程（node runner.mjs，不是 dsh 进程！）                    │
│    │     └── runner.mjs → createKernel() → 真实 @deepseek-ai/cordis 4.2.0 Context（进程内）         │
│    │           ├── ctx.provide(...) 注入宿主服务（tools / webServer / systemPrompt / llm / ...）      │
│    │           ├── ctx.plugin(plugin, config) 挂载真实插件 apply()                                  │
│    │           ├── loader-hooks.mjs 把 @deepseek-ai/* 解析到 vendor 内核（ESM + CJS 双钩子）         │
│    │           └── JSON Lines RPC 桥接回 Python：tools.register / call_tool / dispatch_http / ...    │
│    └── list_unified_plugins (GET /api/plugins/unified) 合并 source="happyclaw" 与 source="dsh" 行       │
└─────────────────────────────────────────────────────────────────────────────────────────────────────┘
                          ▲                                        ▲
        HappyClaw ESM UI      │ plugins/dsh 桥（浏览器）               │ DSH __ModuleLoader__ client.js
┌─────────────────────────┴────────────────────────────────────────┴───────────────────────────────┐
│ Dashboard (dashboard/next)                                                                        │
│  usePluginToolUis: 并行拉取 pluginsApi.list() 与 pluginsApi.unified()                              │
│    ├── HappyClaw 插件：import(ui.entry) → setup(createPluginUiHost)                                   │
│    └── DSH 插件：fetch(client_url) → window.__ModuleLoader__ → apply(clientCtx)                    │
│          └── DshSlotsService：slots.inject / slots.register → mapDshSlot → registerPluginSurface   │
└───────────────────────────────────────────────────────────────────────────────────────────────────┘
```

为什么每个插件仍然跑在独立的 Node 子进程里？
- **内核完全整合、不启动 `dsh`**：Cordis Context、工具 schema 编译、`ctx.plugin` 生命周期都在 Node 进程内由真实的 `@deepseek-ai/cordis` 驱动，没有任何 `dsh` 二进制或 `dsh web` sidecar。
- **故障隔离与热卸载**：第三方插件死循环或崩溃不会拖垮 FastAPI 主进程；卸载只需 `runtime.close()` 杀掉该 runner 进程。
- **模块解析隔离**：不同插件目录互不污染，同时通过 loader-hooks 共享同一份 vendored Cordis（避免两个 Cordis 实例导致服务表分裂）。

## 2. 真实内核与 Vendor 包

- 代码位置：`src/happyclaw/infra/dsh/compat/node/`
  - `kernel.mjs`：`createKernel({ services })` 直接 `new Context()`（来自 `./vendor/node_modules/@deepseek-ai/cordis/lib/index.js`），逐个 `ctx.provide` 宿主服务，返回 `{ ctx, info }`；`info.mode === "in-process"`，`info.version === "4.2.0"`。
  - `runner.mjs`：长驻 JSON-RPC 循环。启动时 `register("./loader-hooks.mjs")` + `installCjsHooks()`；把 `console.log/info/debug/trace` 重定向到 stderr，保护 stdout 上的 JSON-RPC 通道；`mount` 支持导出函数、`{ apply }`、ESM default 包装等插件形态，并支持数组或对象形式的 `inject` 声明。
  - `host-services.mjs`：宿主提供给插件的服务实现，并登记 `hostServiceNames`、`SERVICE_GAPS`（不支持能力显式上报原因码而非静默失败）。
  - `loader-hooks.mjs`：ESM `resolve` 钩子 + `installCjsHooks()` patch `Module._resolveFilename`，让 CJS 插件的 `require("@deepseek-ai/dsh-tools")` 与 ESM 插件的 `import ... from "@deepseek-ai/dsh-tools"` 都解析到 `vendor/` 下的真实包。
  - `vendor/node_modules/`：从官方 DeepSeek Harness 桌面版 `app.asar` 提取的完整运行时闭包，共 383 个受 git 跟踪的文件（约 2.6 MB），包含：
    - `@deepseek-ai` 内核与工具链包：`cordis` 4.2.0、`cosmokit`、`schemastery`、`dsh-tools`、`dsh-llm`、`dsh-scope`、`dsh-util-values`、`dsh-util-crypto`、`dsh-timeout`、`dsh-error`、`dsh-brand`、`dsh-typert-protocol`、`dsh-agent`、`dsh-session*`、`dsh-storage*`、`dsh-workspace`、`cordis-plugin-loader` 等（以 `kernel.mjs` 返回的 `packages` 列表为准）。
    - 外部依赖：`zod`、`yaml`、`p-limit`、`@standard-schema/spec`、`node-addon-require-builtin`。
  - 打包与忽略规则：
    - `.gitignore` 对 `vendor/**` 有显式反忽略规则，覆盖全局 `node_modules/` 忽略。
    - `pyproject.toml` 的 `[tool.hatch.build] include` 包含 `src/happyclaw/infra/dsh/compat/node/**/*`，确保打进 wheel 后 vendor 内核不丢失。

### 模块解析策略
1. `@deepseek-ai/*`：**始终**使用 `vendor/` 中的版本（保证全局只有一个 `Context` 类、一张服务注册表）；`@deepseek-ai/schemastery/esm` 自动别名到 `@deepseek-ai/schemastery`。
2. `zod` / `yaml` / `p-limit` / `@standard-schema/spec` 等辅助包：优先插件包自带的版本，找不到再回落到 `vendor/`。
3. 仅当 `vendor/` 被裁剪掉且插件未自带时，`dsh-tools` / `schemastery` 才最后回落到 `shims/*.mjs` 兜底（正常发行包不会走到）。

## 3. 后端：工具、HTTP 路由与服务扩展

- **工具**：插件调用 `ctx.tools.register(defineTool({...}))`（`@deepseek-ai/dsh-tools` 真实 `defineTool`）时：
  - 宿主直接接管 `definition.handler || definition.execute`；`defineTool` 内部已经编译了 `parameters` 校验，因此参数错误会抛出真实的 `ToolArgsError`。
  - 注册信息通过 RPC `tools.register` 同步给 Python `DshCompatRegistry._merge_tool`，纳入统一插件工具列表。
  - 调用路径：`registry.call_tool(plugin_id, name, args)` → runner `tools.call` → 传入 `{ toolCallId, signal, abortSignal, agent, cwd, ... }` 执行上下文。
- **HTTP 路由**：`ctx.webServer.register({ method, path, handler(req, res) })` 注册到内存路由表，外部请求经 `registry.dispatch_http(...)` → runner `http.request` 分发到插件 `handler`，支持 `res.json` / `res.writeHead` / `res.end` 等响应接口。
- **Cordis 原生能力**：插件可以用 `ctx.provide(name, value)` 发布自己的服务、用 `ctx.inject` 声明依赖、用 `ctx.on` / `ctx.emit` 收发事件；挂载完成后 runner 会把插件额外 `provide` 的服务摘要放进 `state.kernel` / `state.published` 上报，`GET /api/dsh-compat/status`（及 registry `status()`）返回 `kernel: { name: "@deepseek-ai/cordis", version: "4.2.0", mode: "in-process" }`。
- **任意 `inject` 声明不阻塞挂载**：`host-services.mjs` 导出 `DSH_SERVICE_CATALOG`（从 DSH 0.3.0-rc.2 全部 391 个 `@deepseek-ai` 包中提取的 103 个真实服务名）和 `ensureDeclaredServices()`。runner 在 `ctx.plugin()` 之前为目录中缺失的服务、以及插件实际声明的任意服务名（**含 `remote.pluginManager` 这类带点号的精确名称**）注册拒绝代理。Cordis 的 fiber 不会因依赖缺失停留在 INACTIVE，因此任意 DSH 插件的 `apply(ctx)` 都会真正执行；调用未实现服务的方法时记录 `service:<name>.<method>:HOST_SERVICE_UNAVAILABLE`，返回稳定拒绝对象而非 `undefined` 崩溃。
- **sidecar 已彻底移除**：不再包含 `infra/dsh/runtime.py`、`api/routers/dsh_runtime.py`、`docs/dsh-runtime.md` 或 `/api/dsh-runtime` 路由，启动/关闭流程里也没有任何真实 DSH 进程的拉起或关闭逻辑。

## 4. 前端：DSH `__ModuleLoader__` 与 HappyClaw Surface 共存

代码位于 `dashboard/next/src/plugins/dsh/`：

- `loaderShim.tsx`（完整浏览器半边垫片，源自此前经 9 个真实市场插件验证的实现）：
  - 安装 `__ModuleLoader__.load({ id, factory })` 以及 `__HAPPYCLAW_REACT__` / `__HAPPYCLAW_REACT__` 等 React 全局别名（兼容旧构建产物）；
  - `require` 除 React 系列外还提供 `@deepseek-ai/dsh-client-ui-primitives`（`primitivesShim.tsx`）及 DSH client 服务：`slots`、`theme`/`uiTheme`（写入宿主消费的 `--dsh-font-size-*` / `--dsh-font-family-*`）、`configForms`、`locale`/`translator`、`hooks`、`inputActions`、`sessions`/`sessionStatus`、`attachments`（走 `upload.ts` → `/api/agents/{id}/upload`）、`webServer.tapIndex` 的客户端等价注入等；
  - 支持 `slots.inject` / `slots.register` / generator 回调、portal 叠加层、`inject` 属性注入、`shell.overlay` 等 portal 标记；对每个插件产出 `DshMountResult`（`entries`、`unsupportedSlots`、`unsupportedMembers`、`clientInjected`、`shellProps`、`dispose`）。
- `index.ts` (`loadDshPluginUi(plugin)`)：
  - 校验 `client_url` 与启用状态，带 `Authorization` 请求 `/api/dsh-compat/ui/{native_id}/client.js`；
  - 调 `mountDshClient` 获得挂载结果，再用 `mapDshSlot` 把每个 entry 映射成 HappyClaw surface（`host.surfaces.register`，带 `order`/`group`/`icon`、独立 `DshSlotSurface` 错误边界）；`main` / `main.conversation` 整页 slot 生成插件页（`host.pages.register` + `DshPageView`）；
  - `resetDshPluginUi` / `resetAllDshPluginUi` 负责释放 surface/page 注册与 client 资源。
- `mapSlot.ts`、`slots.ts`、`moduleLoader.ts`：轻量基线桥（保留供兼容测试使用），`upload.ts` 为浏览器垫片提供附件上传适配。

### DSH Slot → HappyClaw Surface 映射表（与 Python `probe.map_slot` 一致）

| DSH slot 名 | HappyClaw surface slot |
| --- | --- |
| `main.conversation` / `main.conversation.*` | `main.conversation` |
| `main` / `main.*` | `main` |
| `settings.plugins.tab` / `settings.plugins.*` | `settings.plugins.tab` |
| `plugins.detail.section` / `plugins.detail.*` | `plugins.detail.section` |
| `conversation.input.overlay*` / `conversation.input.float*` | `conversation.input.overlay` |
| `conversation.input` / `conversation.input.left*` | `conversation.input.left` |
| `conversation.view` / `conversation.view.*` | `conversation.view` |
| `settings.section*` / `plugins.bundle.config*` | `settings.section` |
| `shell.overlay` / `overlay.*` / `modal.*` / `toast.*` | `chat.messages.top` |
| `sidebar.*` / `home.*` | `home.sidebar` |
| `conversation.header*` / `chat.*` | `chat.messages.top` |
| 其它 | 不映射：记入 `client_unsupported_slots` 和 `DshSlotsService.unsupported`，显式上报而非静默丢弃 |

后端 `GET /api/plugins/unified` 对每个 `source: "dsh"` 行返回 `native_id`、`client_url`（仅当客户端形态为 `module-loader` 且文件存在）、`client_code`、`client_slots`、`client_unsupported_slots`。`usePluginToolUis` 同时请求 `pluginsApi.list()`（HappyClaw 插件）与 `pluginsApi.unified()`（DSH 插件），因此两类插件的前端 UI 在同一页面内并存，互不覆盖（注册 id 加 `dsh:` 前缀防止冲突）。

## 5. 开关与配置

| 开关 | 作用 |
| --- | --- |
| `HAPPYCLAW_DSH_COMPAT` | 设为 `1` 启用 DSH 兼容层；未启用时不会挂载任何 DSH 宿主半边 |
| `HAPPYCLAW_DSH_COMPAT_PLUGINS` | 允许列表，如 `dsh:*` 或逗号分隔的 `dsh-auto-memory,...` |
| `HAPPYCLAW_DSH_MARKET_ROOT` | DSH 市场根目录覆盖（测试与自定义安装位置） |
| 设置项 `dsh_runtime_preference` | 仅控制兼容层 / 插件后端模式偏好，**与任何外部 dsh 进程无关** |

## 6. 已知边界（显式上报）

- `webServer.tapIndex` / `tap` / `addMiddleware`：不注入 HappyClaw 主服务器中间件链（涉及宿主安全与中间件顺序），调用会记入 `SERVICE_GAPS`（`HOST_SERVER_HOOK_UNSUPPORTED`）。普通 `webServer.register` 自定义路由正常工作。
- `slots.registerFactory`：未做特殊工厂模式桥接；标准 `slots.inject` + `slots.register` 已支持。
- DSH client bundle 引用的非 React 第三方裸包（如未打包进 bundle 的 UI 库）：若未内联在 bundle 里，会记入 `unsupportedModules` 并返回空对象。
- 插件 `stdout` 非协议输出：已在 `runner.mjs` 把 `console.*` 重定向到 stderr，避免污染 JSON-RPC；直接写 `process.stdout.write` 的原生二进制输出仍可能干扰单插件通道（不影响主进程）。

## 7. 验证方式

- 后端：`pytest tests/unit/dsh_compat tests/unit/api/test_plugins_backend.py`（67 passed；`test_kernel.py` 覆盖 vendored cordis 4.2.0 单实例、`defineTool` 真实参数校验与 `ToolArgsError`、`webServer` 路由回环、ESM/CJS 双形态解析、任意 `inject` 声明不阻塞 `apply()`、挂载状态 `kernel.mode == "in-process"`）。
- 前端：`cd dashboard && node_modules/.bin/tsc -p next/tsconfig.json --noEmit`（零错误）；`node_modules/.bin/vitest run --config vitest.next.config.ts next/src/plugins`（66 passed，含 `dsh/loaderShim.test.tsx` 与 `dsh/dshBridge.test.ts`）。

## 8. 「完全加载所有 DSH 插件」的达成度与升级路径

分三层理解，避免把「挂载成功」误当成「语义完全等价」：

| 层级 | 当前状态 | 说明 |
| --- | --- | --- |
| **① 任意 DSH 插件都能挂载并执行** | **已达成** | 真实 Cordis 内核 + 103 个服务名兜底（含任意 `inject` 声明精确匹配）+ 完整浏览器垫片。插件的 `apply()`、`tools`、`webServer`、10 类 surface、主题/配置/叠加层/整页视图都能工作。此前 9 个真实市场插件的盘点（见 `dsh-compat-inventory.md`）已验证这套客户端垫片可原样加载其 bundle。 |
| **② 每个 DSH 宿主服务都具备真实 DSH 行为** | 未达成，可实现 | 本机 DSH 桌面版 `app.asar` 内含完整的 391 个 `@deepseek-ai` 包（约 363 MB），真实宿主由 `dsh-app-boot` 的 `boot()` 通过 `new Context()` + `ctx.plugin(Loader)` + `mountRootInclude()` 装配。若需要插件调用 `sessions` / `llm` / `storage` / `workspace` / `pluginManager` 等全部得到真实 DSH 语义，可将该宿主图整体嵌入 HC 的 Node 运行时（仍不启动 `dsh` 进程），并把 HC 的会话、模型、存储、权限状态双向桥接；代价是约 363 MB 的 vendor 体积与原生模块/账号鉴权依赖。 |
| **③ 任意 client bundle 直接使用 DSH 内部 React 模块** | 未达成，工程量最大 | 少数 bundle 若 `require("@deepseek-ai/dsh-client-ui-*")` 内部包或依赖 DSH 自身的 React Context/路由，当前垫片无法 100% 等价；需要把 `dsh-web-frontend` 与约 90 个 `dsh-client-ui-*` 包嵌入 Dashboard 作为宿主壳。 |

因此：**是按 DSH 插件契约「完整加载并运行」已经做到；若要「连 DSH 全部内部服务与前端壳都原样复刻」，技术上同样可行，但属于把整个 DSH 桌面宿主嵌进 HC 的下一阶段工程**，而不是再补几个适配方法的问题。所有未实现的宿主能力都会以稳定原因码上报（`/api/dsh-compat/status` 与 `state.unsupported`），不会静默失败。
