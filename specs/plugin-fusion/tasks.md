# 插件融合后端任务清单

图例：`[ ]` 未开始，`[~]` 进行中，`[x]` 完成。每项完成附证据（命令输出 / JSON / 截图路径）。

## P1 作用域与模式解析
- [x] T1.1 `infra/agents/plugins/backend_scope.py`：模式枚举、四级解析、非法值忽略、DB 不可用降级
- [x] T1.2 存储复用 `settings` 表：`plugins.backend.global|project.<id>|agent.<id>|thread.<id>`
- [x] T1.3 `GET/PUT /api/plugins/backend`
- [x] T1.4 对话级覆盖经 scope API + 每轮 pooled runtime（不新增迁移）
- [x] 证据：`tests/unit/plugins/test_backend_scope.py` 16 passed（含缓存/无 DB 读约束）

## P2 融合装配
- [x] T2.1 `harness_config.py` 按解析模式裁剪 HappyClaw / DSH 装配
- [x] T2.2 `compat_structured_tools(allowed_plugin_ids=...)` 按专家/对话过滤
- [x] T2.3 专家配置 `plugins["dsh:<native>"]` 默认启用、禁用生效
- [x] T2.4 `/api/dsh-compat/status` 增加 `mode/source/allowed_plugins/toolchain`
- [x] T2.5 工具冲突策略统一（HappyClaw 优先，DSH 记 `SKIP_NAME_CONFLICT`）
- [x] 证据：`tests/unit/dsh_compat/test_fusion_filter.py` 6 passed；`tests/unit/dsh_compat` 52 passed

## P3 工具链
- [x] T3.1 `infra/agents/plugins/plugin_build.py`：Node 解析 + engines 校验
- [x] T3.2 依赖安装（复用 `node_deps`）与需要构建时的 devDependencies
- [x] T3.3 TS 构建（`npm run build` / 本地 `tsc`）与超时
- [x] T3.4 原生模块准备（`npm rebuild`、`.node` 检测、工具链缺失原因码）
- [x] T3.5 构建锁、`build.json`、指纹判断
- [x] T3.6 接入 DSH 安装完成与 `registry.start()` 前置
- [x] 证据：`tests/unit/plugins/test_plugin_build.py` 9 passed（含 Node/engine/构建/原生/锁/缓存）

## P4 前端
- [x] T4.1 插件管理页全局后端选择器（PageShell actions）+ DSH 运行时开关
- [x] T4.2 已安装页：统一数据源 `GET /plugins/unified` 合并为同一列表（卡片/表格均含来源列），DSH 行带运行时状态标签；启用开关对 DSH 行禁用并提示由 DSH 总开关控制；卸载按来源分别走 `/plugins/{id}` 与 `/plugins/market/dsh/plugin`
- [x] T4.2 证据：`InstalledPluginsPanel.test.tsx` 3 passed（合并列表/DSH 状态/按来源路由卸载）；`tsc -b` 0 错；eslint 改动文件 0 错；`tests/unit/i18n` 96 passed
- [x] T4.3 专家插件面板：专家级选择器 + DSH 行与开关（同一卡片列表）
- [x] T4.4 对话输入区：对话级选择器（含继承来源与 DSH 关闭提示）
- [x] T4.5 项目级覆盖：插件页项目下拉（`/projects` + 项目 scope 选择器）
- [x] T4.6 导航与 UI 宿主沿用既有统一注册表；i18n 中英同步
- [x] 证据：`tsc --noEmit` 通过；`eslint` 改动文件通过；`ChatInputActionsRow.test.tsx` + `loaderShim.test.tsx` 21 passed

## P5 验证
- [x] T5.1 后端单测：`test_backend_scope.py` 16、`test_plugin_build.py` 9、`test_fusion_filter.py` 6
- [x] T5.2 API 测试：`test_plugins_backend.py` 5、`test_plugins_dsh_market.py` 9
- [x] T5.3 前端 vitest：输入区与 DSH 装载器 21 passed
- [~] T5.4 隔离实例：已完成真实 npm/pnpm + TS 构建 + 入口探针（合成 TS bundle，44s，缓存命中），尚未用两个真实市场包跑完整对话
- [x] T5.5 DSH 运行时关闭：`compat_enabled()` 为假时 `ensure_started` 返回空（`tests/unit/dsh_compat` 52 passed）
- [x] 证据：真实构建输出 `ok=true, stage=probe, cached=true`；`engine` 失败码 `TOOL_RUNTIME_ENGINE_UNSATISFIED`