# 实施任务：插件界面扩展平台 v1

依赖顺序执行；每完成一组先自检，再进入下一组。全部不提交。

> 状态更新（2026-12-20）：平台主体已在仓库中实现；后端经重构后 `manager.py` 的插件目录/市场逻辑拆到 `catalog.py`、`metadata.py`、`dsh_status.py`，功能位置以实际代码为准。
> 本轮补齐了卸载清理、DSH 差异与内置插件闭环测试。验收命令结果见文末「验证记录」。

## T0 对外文档与信任模型提示

- [x] `docs/plugin-ui-surfaces.md`：规范正文，含 slot/data/event、错误码、卸载语义。
- [x] 管理页（已安装/市场）显示「插件界面为同源受信代码，非沙箱」提示（`plugins.uiTrustTitle` / `uiTrustNotice`，InstalledPluginsPanel + PluginMarketPanel）。
- [x] DSH 条目显示「无界面扩展」原因码与解释，不呈现为故障（`plugins.uiNoSurface` / `uiNoSurfaceHint`，DshMarketPanel + InstalledPluginsPanel）。

## T1 后端 manifest 与能力清单

- [x] `src/happyclaw/infra/agents/plugins/metadata.py`（原 `manager.py`）
  - 扩展 `parse_plugin_ui_meta`：解析 `ui.surfaces`，校验 `id/slot/title`，返回 `supported`、`reason_code`。
  - 常量集中在 `constants.py`：`PLUGIN_UI_SLOTS = ("home.sidebar", "chat.messages.top", "conversation.view", "conversation.input.left", "conversation.input.overlay", "settings.section", "settings.plugins.tab", "plugins.detail.section", "main", "main.conversation")`、`PLUGIN_UI_DATA_DOMAINS`、`PLUGIN_UI_EVENTS`。
- [x] `src/happyclaw/api/routers/plugins.py`：新增 `GET /plugins/ui/capabilities`（含 `trust.sandboxed=false` 明示）。
- [x] 验收：`GET /api/plugins` 带出 `ui.surfaces`；未知 slot 返回 `supported=false` 且不影响插件加载（`test_ui_surfaces.py`）。

## T2 内置市场源与一键装载

- [x] `src/happyclaw/infra/agents/plugins/catalog.py`（原 `manager.py`）
  - `_bundled_plugin_rows(language)`：读 `default_bundled_plugins_root()` 下每个含 `plugin.yaml` 的目录，生成 `MarketPlugin` 行（`source:"bundled"`、`install_kind:"bundled"`、installed/version/update 状态）。
  - `list_market`：合并内置行；portal 失败且内置非空时返回内置行。
  - `install_bundled(plugin_id, force=False)`：路径白名单 + `copytree` + 校验 + `_load_plugin_dir(install_deps=False)` + 启用。
- [x] `plugins.py`：新增 `POST /plugins/market/bundled/{plugin_id}/install?force=`。
- [x] 验收：全新 `HAPPYCLAW_HOME` 可装载；重复装载给 `force` 语义；未知 id 返回 404（路径穿越 404、重复安装 `force` 语义、portal 不可达仍可浏览均已覆盖）。

## T3 DSH 能力差异

- [x] `src/happyclaw/infra/agents/plugins/dsh_status.py` 的 `_dsh_runtime_status`：所有返回的 `status` 加 `surface_supported=false`、`surface_reason_code="DSH_UI_SURFACE_UNSUPPORTED"`、`surface_reason`。
- [x] `dashboard/src/api/modules/plugins.ts`：`DshRuntimeStatus` 补三个字段。
- [x] `DshMarketPanel.tsx`：市场与已安装条目显示「无界面扩展」标签与原因。
- [x] 验收：DSH 状态三字段有断言，前端不把 DSH 当作可挂界面插件。

## T4 前端 surface 运行时

- [x] 新增 `dashboard/src/plugins/surfaces/`
  - `types.ts`：slot/data/event 类型与 surface 注册类型。
  - `registry.ts`：按 `pluginId` 注册/注销、按 slot 查询、`useSyncExternalStore` 版本号。
  - `data.ts`：`runtime.activity`、`sessions.running`、`plugins.installed`、`host.context` 的读取、轮询、差分事件；引用计数，无订阅停止。
  - `SurfaceBoundary.tsx`：单个 surface 错误隔离。
  - `PluginSurfaceSlot.tsx`：排序渲染、空态不占位、`data-plugin-surface` 标记。
  - `index.ts`：导出。
- [x] `toolRenderers/types.ts`：`HappyClawPluginUIHost` 增加 `apiVersion/surfaces/data/events/context`；`setup` 可返回清理函数。
- [x] `toolRenderers/host.ts`：实现新接口，旧成员不变。
- [x] `toolRenderers/loader.ts`：保存/调用 setup 清理函数；`resetPluginUiLoader` 增加 `unregisterPluginSurfaces`（并注销 pages/renderers、撤销 blob URL）。
- [x] `Home/index.tsx`：`<aside className={styles.side}>` 内会话盒后挂 `<PluginSurfaceSlot slot="home.sidebar" />`。
- [x] `Chat/index.tsx`：`<MessageList>` 上方挂 `<PluginSurfaceSlot slot="chat.messages.top" />`。
- [x] 验收：`registry.test.ts` + 新增 `loader.test.ts` 覆盖注册/卸载/清理/失败加载不留残留。

## T5 首个插件 task-progress-monitor

- [x] `src/happyclaw/infra/agents/plugins/bundled/task-progress-monitor/plugin.yaml`
- [x] `.../main.py`：`setup(ctx)` 注册只读工具 `task_progress_about`。
- [x] `.../ui/dist/manifest.json`
- [x] `.../ui/dist/index.js`：自包含 ESM；订阅数据；列表/计数/空态；返回 dispose。
- [x] 验收：安装后目录带回真实 `ui.surfaces` 且 `supported=true`；卸载后目录删除。

## T6 市场与管理页

- [x] `PluginMarketPanel.tsx`：内置标签、按 `source` 选安装接口、已安装可卸载、操作后刷新。
- [x] `InstalledPluginsPanel.tsx`：展示 `ui.surfaces` 挂载位置与不支持原因。
- [x] i18n（`dashboard/src/locales/zh.json` / `en.json`）：新增标签与提示文案，键值一一对应。
- [x] 验收：市场可浏览/装载/卸载；portal 不可达时内置条目仍可见（后端行合并有测试）。

## T7 测试与实测

- [x] `tests/unit/plugins/test_ui_surfaces.py`：manifest 解析、slot 校验、DSH 差异、market 合并、install_bundled（含 force）、uninstall 闭环。
- [x] `tests/unit/api/test_plugins_dsh_market.py`：`ui/capabilities` 与 bundled install 接口断言（规格中提到的 `tests/unit/api/test_plugins_ui.py` 未单独建文件，断言并入此文件）。
- [x] DSH 现有测试补 surface 字段断言（在 `test_ui_surfaces.py` 中新增 `_dsh_runtime_status` 用例）。
- [x] `dashboard/src/plugins/surfaces/registry.test.ts`、`dashboard/src/plugins/toolRenderers/loader.test.ts`（注册/卸载/清理/错误边界）。
- [x] 运行：
  - `./.venv/Scripts/python.exe -m pytest tests/unit/plugins tests/unit/api/test_plugins_dsh_market.py tests/unit/api/test_plugins_backend.py tests/unit/test_plugin_manager.py -q` → 188 passed
  - `cd dashboard && npx tsc --noEmit` → 通过
  - `npx vitest run src/plugins/surfaces src/plugins/toolRenderers/loader.test.ts` → 10 passed
  - `npx eslint src/plugins/toolRenderers/loader.test.ts`、`npx prettier --check`、`ruff check/format` → 通过
- [ ] 隔离实例：全新 `HAPPYCLAW_HOME` 启动，API 安装/卸载；浏览器实点首页与市场（本轮未做浏览器人工实测）。

## 验证记录（2026-12-20）

- 后端：`tests/unit/plugins/test_ui_surfaces.py` 9 passed；插件/API/管理器合并测试 188 passed（pytest 临时目录清理触发安全钩子提示，不影响测试结果）。
- 前端：`src/plugins/surfaces` 6 passed；`src/plugins/toolRenderers/loader.test.ts` 4 passed；`tsc --noEmit` 无报错。
- 工作区：仅新增/修改本任务相关文件，既有液态玻璃改动未触碰。
