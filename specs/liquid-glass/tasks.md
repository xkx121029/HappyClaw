# 任务清单：液态玻璃二期

状态（本轮执行结果）：
- T1–T5、T7、T8：已完成，`npx tsc -b` 与定向 `eslint` 通过。
- T6：侧栏已完成；移动顶栏**按既有 #874 约束刻意保持不透明**（`Header.tsx` 里写明
  「Opaque inset…frosts page content through the iOS status bar」），不做玻璃；
  产品卡片未接入（后端 8088 未运行，无法实测布局，留待下一轮）。
- T9：类型检查、eslint、4 个测试文件通过；浏览器实测了 12 档渲染、发送键三层、
  开关与持久化、控制台无错误；帧率在该自动化浏览器里读数不稳定（4–31），
  不能作为性能结论。

## 深色模式修复（T10）

- 根因：`defaultTuning` 用浅色 tint 的 alpha 作为唯一染色值，深色主题也套用了
  0.55 / 0.60，导致深色下玻璃被染成实心深色板（实测弹层为 `rgba(26,28,34,0.55)`）。
- 修复：
  1. `alphaForTheme()` 按各档位 `dark/light` 的真实比例换算，深色弹层回到 0.34、
     抽屉 0.38（已在运行中的产品里读取 computed style 验证）。
  2. `--hc-sheen-strong/soft/border` 按主题取白；深色下不再出现发灰的亮斑。
  3. 新增深色专用 `--hc-glass-film`（0.055 白膜），给 CSS 叠层与弹层以厚度——
     液体玻璃的 tint 只能压暗，纯深色底上不加膜会完全隐形。
  4. 遮罩按主题分别取 0.55（深）/ 0.3（浅）。
  5. `send` 档深色染色 0.18 → 0.5，主操作在深色下不丢品牌色。
  6. 预览页无 URL 参数时跟随产品里选择的外观，不再固定跟系统。

依赖顺序：T1 → T2 → T3 → (T4 / T5 并行) → T6 → T7

## 全站推广（T11）

新增两个全局工具类（`glass.css`），只在 `html[data-glass="on"]` 下生效，关闭玻璃时零样式：

- `.fn-glass-surface`：卡片/面板（card 档位 + 深色白膜 + 内高光 + 描边）
- `.fn-glass-bar`：顶栏/工具条/底部标签栏（header 档位）
- `.fn-glass-field`：内胆（field 档位）

已接入：

| 位置 | 文件 | 方式 |
| --- | --- | --- |
| 所有非 Chat 页面的内容卡 + agent 条 | `layouts/PageShell.tsx` / `.module.less` | 语义变量 `--hc-surface-page/bar` |
| 全站 antd Card | `styles/glass.css` | 全局选择器 `.ant-card` / `.happyclaw-card` |
| 首页统计卡、收件箱、会话预览 | `pages/Home/*` | `.fn-glass-surface` |
| 专家卡片 / 团队卡片 / 专家模板卡 | `pages/Experts/components/*` | `.fn-glass-surface` |
| 技能卡 / 技能包卡 | `pages/Agent/Skills/*`、`SkillPackages/PackageSkillCard.tsx` | `.fn-glass-surface` |
| 对话欢迎快捷卡 | `pages/Chat/components/WelcomeQuickCards.tsx` | `.fn-glass-surface` |
| 知识库文档卡 | `pages/KnowledgeBases/index.tsx` | `.fn-glass-surface` |
| 自动化任务卡 | `pages/Control/CronJobs/components/CronJobCard.tsx` | `.fn-glass-surface` |
| 移动端底部标签栏 | `layouts/MobileTabBar.tsx` | `.fn-glass-bar` |
| 移动端「我的」底部弹层 | `layouts/MobileMoreSheet.tsx` | `.fn-glass-surface` |
| 安装向导卡片 | `pages/Setup/index.tsx` | `.fn-glass-surface` |

未接入（有意保留）：登录页（无独立卡片容器）、聊天消息流与终端（正文/等宽文本优先可读性）、
表格行（背景透明，跟随外层）、业务内联输入框（保持原生对比度）。

## T13 守卫测试收口（2026-11-29）

全量 vitest 遗留的两处守卫红已修，均为「12px 下限 / 键盘焦点环」规则，不改任何交互：

1. `glass-preview/preview.module.less`：9 处 `font-size: 11px` → `var(--fn-text-2xs)`；
   `.composerInput` / `.fieldInput` 抑制原生 outline 后补 `:focus-visible` 焦点环
   （纯 input 不在 `layout.css` 的全局兜底范围）。
2. `components/GlassLens/GlassSettingsPanel.module.less`：`.sub` 的 `11px` → `var(--fn-text-2xs)`。

验证：`npx vitest run src/styles/tokens.guard.test.ts src/a11y.guard.test.ts`
→ 7 passed + 6 passed，0 failed。

## T14 透镜生命周期守卫（2026-11-29）

`GlassLens` 此前只有设置与预览页的测试，透镜本身「什么时候建、什么时候销毁」没有守卫，
后续改参数或主题很容易悄悄退化成每次重渲染建一张画布。新增
`dashboard/src/components/GlassLens/GlassLens.lifecycle.test.tsx`（6 条）：

| 用例 | 守住的契约 |
| --- | --- |
| 多个透镜共用画布常量 | 每个透镜都传同一 `GLASS_Z_INDEX` / `GLASS_RESOLUTION`、`snapshot: "body"` |
| 内容不镜像 | 始终 `content: false`，交互 DOM 不会被画进画布 |
| `disabled` | 不调用 liquidGL，页面保留原有造型 |
| CSS 后端 | 不建画布，只写 `--hc-layer-*` 叠层变量 |
| 卸载 | 调用一次 `lens.destroy()`，画布不常驻 |
| 主题切换 | 只 `setTint`，不重建透镜（避免闪一下） |

验证：`npx vitest run src/components/GlassLens/GlassLens.lifecycle.test.tsx` → 6 passed；
`npx prettier --write` + `npx eslint` 该文件通过。

## T1 档位表升级（更透 + 子表面）

- 文件：`dashboard/src/components/GlassLens/presets.ts`
- 内容：
  - `GlassPreset` 扩展为 `modal | drawer | sheet | card | composer | field | send | chip | toolbar | header | sidebar | toast`。
  - `GlassMaterial` 保留 liquidGL 参数；新增 `surface: { blur, saturate, highlight, borderAlpha }`。
  - 按 spec 第 3 节写入 12 档数值（比一期更透）。
  - 新增 `glassAlpha(material, theme)` 与 `resolveSurface(preset, overrides, theme, layer)`。
- 验收：`npx tsc -b` 通过；无任何档位 alpha 高于一期同档。

## T2 设置模型与上下文

- 文件：`settings.ts`（新）、`GlassSettingsContext.tsx`（新）
- 内容：
  - 类型、默认值、读写 `happyclaw.glass.settings`、容错解析（坏数据回落默认）。
  - `tintScale` / `frostScale` 参与 `resolveMaterial` / `resolveSurface` 计算。
  - Provider 同步 `<html data-glass>`、`--hc-glass-*`，监听 `prefers-reduced-transparency`。
  - `useGlassSettings` / `useGlassSurface`。
- 验收：`tsc` 通过；手动在控制台改 localStorage 后刷新，值仍生效。

## T3 L2 玻璃组件

- 文件：`GlassLayer.tsx`、`GlassLayer.module.less`（新）
- 内容：
  - `layer: "base" | "raise" | "icon"`，按 spec 的派生系数生成三层参数。
  - `backdrop-filter: blur() saturate()`、多层 inset 高光、外描边、可选投影。
  - `data-glass="off"` 时退化为 `var(--fn-bg-elevated)` + 描边。
  - 透传 `className` / `as` / `children`，不引入额外包裹层语义（默认 `span`）。
- 验收：预览页三层可辨；`tsc` / `eslint` 通过。

## T4 全局 antd 玻璃 + 命令面板

- 文件：`styles/glass.css`（新）、`App.tsx`、`CommandPalette/index.module.less`
- 内容：
  - 覆盖 `.ant-modal-content` / `.ant-drawer-content` / `.ant-message-notice-content` / `.ant-popover-inner` / `.ant-dropdown-menu`，统一走 `--hc-glass-*`。
  - `html[data-glass="off"]` 全部回退。
  - 命令面板搜索行改为 `field` 档内胆玻璃。
- 验收：预览页与产品页无白底闪变；关闭玻璃后与改前一致。

## T5 输入栏与发送键三层

- 文件：`ChatInput.tsx`、`chatInputCore.partial.less`
- 内容：
  - `.inputWrapper` 内新增 `<span className={styles.glassBackdrop} aria-hidden />`，作为底层玻璃，不参与布局（`position:absolute; inset:0; z-index:0`），其余内容保持原位（`position:relative; z-index:1`）。
  - `.sendBtn` 用 `::before`（base）、`::after`（raise）两层玻璃；`svg { position:relative; z-index:2 }`（icon 层）；禁用态只降透明度、不改分层。
  - 关闭玻璃时恢复原渐变底色。
- 验收：`ChatInput.composer.test.tsx` 通过；发送键点击/禁用态行为不变。

## T6 侧栏 / 顶栏 / 卡片接入

- 文件：`Sidebar.tsx`、`Sidebar.module.less`、`Header.tsx`、欢迎卡片或首页统计卡（1–2 处 `GlassLens preset="card"`）
- 内容：半透明 + 模糊；保留原有描边与投影；不改变宽度、滚动与折叠逻辑。
- 验收：`Sidebar.railCollapse.test.tsx`、`Header.test.tsx` 通过；无布局位移。

## T7 设置面板与文案

- 文件：`GlassSettingsPanel.tsx`、`GlassSettingsPanel.module.less`（新）、`AvatarDropdown.tsx`、`locales/zh.json`、`locales/en.json`
- 内容：
  - 设置抽屉新增「玻璃材质」分区（懒加载）。
  - 全局开关、透明度、磨砂、档位四滑杆、恢复默认、后端展示。
  - 新增 `glass.*` 双语文案。
- 验收：`tsc` / `eslint` 通过；`AvatarDropdown.displayName.test.tsx` 通过；面板改值即时生效并持久化。

## T8 预览页升级

- 文件：`glass-preview/main.tsx`、`glass-preview/preview.module.less`
- 内容：
  - 12 档布局；发送键三层独立可调（base/raise/icon）。
  - 全局透明度与磨砂滑杆；参数写入 localStorage；「恢复默认」。
- 验收：浏览器实测 4 项（无错误 / ≥55 FPS / 深浅可读 / 无横向滚动）。

## T9 收尾验证

- 命令：
  - `cd Octop/dashboard && npx tsc -b`
  - `npx eslint src/components/GlassLens src/glass-preview src/layouts src/pages/Chat/components/ChatInput.tsx`
  - `npx vitest run src/components/CommandPalette/PaletteSurface.test.tsx src/pages/Chat/components/ChatInput.composer.test.tsx src/layouts/Header.test.tsx src/components/AvatarDropdown.displayName.test.tsx`
- 浏览器：`glass-preview.html` 浅/深两轮截图；后端在线时补产品页一轮。
- 产出：一份简报（改了什么 / 如何自查 / 剩余风险），不提交 git。

## T12 全站按钮玻璃 + 侧栏选择器

只改两处，都只在 `html[data-glass="on"]` 下生效。

1. **所有按钮**（`styles/glass.css`）
   - 默认：`toolbar` 档（中性玻璃底 + 深色白膜 + 顶部内高光 + 描边 + 同档 blur/saturate）。
   - 主按钮（类名含 `btn-primary`）：换 `send` 档品牌玻璃，不降级成中性工具条。
   - 悬停：内高光 + 2px/10px 外投影。
   - 排除：`data-glass-plain`、`.fn-glass-surface`、类名含 `switch` / `btn-text` / `btn-link` / `sendBtn`。
     导航行、分段控件、开关、文字按钮、发送键都已有自己的形态，不叠盒子。
   - 已补 `data-glass-plain` 的位置：`Sidebar`（导航行按钮、群组头、对话历史开关）、
     `SidebarCollapsedIconNav`（折叠图标）、`MobileTabBar`（两个标签）、
     `MobileMoreSheet`（主题/语言分段、导航行）。
2. **侧栏选择器**（`layouts/Sidebar.module.less`）
   - 导航行圆角 999px，读过像一枚分段选择器。
   - 选中行 = `chip` 档玻璃滑块（品牌染色 + 深色白膜 + 内高光 + 内描边 + 外投影）；
     导航行按钮本身透明，滑块里不会再套一层按钮底色。
   - 折叠导轨同一枚滑块收成圆形，仅选中项浮现。

实测（`npx tsc -b` 与定向 `eslint` 均 exit 0，浏览器运行中的产品页读取 computed style）：

| 项 | 浅色 | 深色 |
| --- | --- | --- |
| 选中导航行 | `rgba(201,67,92,0.24)` / `blur(10px) saturate(1.4)` / 半径 999px | `rgba(214,92,116,0.14)` / 同左 |
| 普通玻璃按钮 | `rgba(250,250,252,0.3)` / `blur(14px) saturate(1.5)` | `rgba(26,28,34,0.18)` / 同左 |
| 导航行按钮 | 透明、无投影（未被全局规则二次染色） | 同左 |

控制台无 error。

## T13 手机端全量液态玻璃

改动集中在 `dashboard/src/mobile/mobile.css` 末尾新增的一层「Liquid glass」，
全部以 `html[data-glass="on"]` 为前提：关闭玻璃时一条规则都不匹配，移动端与
改动前完全一致；参数仍然只来自 12 档变量，用户在设置里调透明度/磨砂即时生效。

1. **环境光**：`.m-app` 铺一层固定的品牌色 + 冷色 + 青色氛围光。玻璃必须有东西
   可折射，纯色底上参数怎么调都看不出液态感。
2. **导航类**：`.m-topbar` / `.m-chat-head` / `.m-tabbar` / `.m-composer-wrap` 用
   `header` 档（blur + 半透明 + 顶部内高光 + 描边）；`.m-sheet` 用 `sheet` 档并给
   遮罩加 3px 模糊；标签栏选中项是一枚 `card` 档玻璃滑块。
3. **内容类**：`.m-card` / `.m-group` / `.m-quicklink` / `.m-stat` / `.m-task-mini` /
   `.m-prompt` / `.m-jump-bottom` 用 `card` 档；行本身强制透明，只让分组容器是玻璃
   ——否则会变成一叠灰条。助手气泡与 Bao 气泡用 `card` 档，用户气泡用 `send` 档。
   系统消息 / 思考过程 / 工具行 / 状态条 / 附件用 `field` 档内胆。
4. **控件类**：输入栏 `composer` 档、发送键 `send` 档、分段与搜索 `field` 档、
   选中分段与标签 `card` 档、普通按钮 `toolbar` 档、主按钮 `send` 档；
   `chip` 的语义色变体（accent/warn/ok/danger）不受影响。
5. **深色**：氛围光整体压到 0.12–0.20，toast 从深墨底换成浅色玻璃 + 深色文字。
6. **隔离**：`glass.css` 的桌面「按钮悬停玻璃」用 `:not([class^="m-"]):not([class*=" m-"])`
   排除移动端按钮，移动端外观完全由 `mobile.css` 说了算。

实测（390×844 视口，深色主题，浏览器读取 computed style）：

| 元素 | backgroundColor | backdropFilter |
| --- | --- | --- |
| `.m-tabbar` | `rgba(26,28,34,0.28)` | `blur(20px) saturate(1.4)` |
| `.m-tab.is-active .m-tab-inner` | `rgba(26,28,34,0.22)` + 三层 inset | — |
| `.m-group` | `rgba(26,28,34,0.18)` | `blur(16px) saturate(1.3)` |
| `.m-stat` | `rgba(26,28,34,0.22)` | `blur(18px) saturate(1.4)` |
| `.m-quicklink` | `rgba(26,28,34,0.20)` | `blur(16px) saturate(1.3)` |

布局核对：`.m-app` 1 个、`.m-page` 1 个、宽度 390、`scrollWidth` 390（无重复、无横向溢出），
控制台无 error。`/m/chat` 的输入栏因自动化浏览器无法再次进入 390 视口，只做了编译级验证。

同时把侧栏选中项从品牌粉改成中性玻璃滑块（浅色 72% 白膜 / 深色 10% 白膜 +
`toolbar` 档 blur/高光/描边），折叠导轨同步。

## T14 手机底部 TAB 切换器

把静态的「选中项自带底色」换成演示程序里那种随行切换器：

- 结构：`.m-tabbar` 内新增 `.m-tab-thumb > .m-tab-thumb-glass`，宽度 = `100% / --m-tab-count`，
  `translateX(calc(--m-tab-index * 100%))`；`--m-tab-index` 由 `MobileTabBar` 按
  `activeTabKey()` 计算后写在内联样式里（6 个 tab 自动适配，不写死）。
- 动效：`transform 420ms cubic-bezier(0.32, 1.42, 0.58, 1)` 带轻微回弹；切换后 420ms 内
  nav 挂 `is-moving`，滑块 `scaleX(1.1) scaleY(0.9)` 压扁一下，读起来像液体而不是硬切。
- 材质：关闭玻璃时是一枚 `--m-surface` 实色胶囊 + 投影；开启玻璃时对齐演示程序的
  `chipRow`——未选中只留文字，选中项是 `chip` 档玻璃（品牌染色 + 内高光 + 内描边 + 外投影），
  文案沿用 `.m-tab.is-active` 的品牌色。
- 层级：滑块 `z-index: 0`、tab 按钮 `z-index: 1`，按钮点击区不受影响。
- 旧规则删除：`.m-tab.is-active .m-tab-inner` 的内联胶囊（会和滑块叠成两层）。

实测（390×844）：`.m-tab-thumb` 65.06×46（=390/6），`--m-tab-index` 0→2 后
`translateX` 0→130.125px；`.m-tab-thumb-glass` 为 `rgba(26,28,34,0.22)` +
`blur(16px) saturate(1.35)`；控制台 0 error，`eslint` 通过。
