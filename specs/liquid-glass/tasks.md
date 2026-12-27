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
  - `cd HappyClaw/dashboard && npx tsc -b`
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

## T15 按钮全量玻璃 + 可选玻璃背景

用户要求「所有按钮都用液态玻璃，支持选择背景」，同时上一轮的「手机端全量铺玻璃」
被反馈层次不清，所以这一轮把两件事一起收口：

1. **按钮全量常驻玻璃**（`styles/glass.css`）
   - 所有 `<button>` 回到常驻 `toolbar` 档玻璃（半透明底 + 深色白膜 + 内高光 + 描边），
     不再只在 hover 时出现；hover / focus-visible 只额外加投影。
   - 主按钮（类名含 `btn-primary`）保持 `send` 档品牌玻璃。
   - 排除链仍用 `:where()` 压低特异性，并新增 `:not([class^="m-"]):not([class*=" m-"])`
     ——移动端按钮由 `mobile.css` 自己管，避免两套规则打架。
   - 移动端同步补 `.m-btn` / `.m-iconbtn` / `.m-sheet-action` 的玻璃（桌面规则已排除移动端）。
2. **可选玻璃背景**（`components/GlassLens/settings.ts` + `glass.css`）
   - 新增 `GlassBackground = plain | aurora | ocean | sunset | grove`，
     每档一对浅/深渐变，纯 CSS，不加载图片。默认 `plain`（不花）。
   - `applyGlassDocument()` 写 `data-glass-scene` 与 `--hc-scene-light/dark`；
     `plain` 时整体删除该属性（不能置空——CSS 用属性存在性判断）。
   - 桌面画在 `body::before`（`position:fixed; z-index:-1`），并让
     `.happyclaw-window-shell` / `.page-container` / `.ant-layout` 让开实色底；
     聊天页（`html.happyclaw-chat-open`）保持实色，正文优先可读性。
   - 手机端 `.m-app` 消费同一个变量，深色走 `--hc-scene-dark`。
3. **设置面板**：新增「玻璃背景」一行，5 个渐变色块（`swatchBtn`），
   带 `aria-pressed` 与双语 `glassBackgroundNames`。
4. **层次**：上一轮把手机端所有表面都上了玻璃，这轮明确分四层——
   背景（可选景物）／容器（半透明面，不模糊）／悬浮栏（真玻璃）／控件（工具条玻璃）。

验证：`npx tsc -b` exit 0；`eslint` exit 0；`vitest settings.test.ts` 17 个用例全过
（新增 4 个覆盖背景默认值、场景写入/删除、未知值回落、非默认判定）。
浏览器实测本轮被阻塞：本地 Chrome 扩展未运行（`os error 10061`），
5173 开发服务器已确认在跑，但自动化通道连不上；因此按钮与背景的运行时读数
尚未取得，需要浏览器恢复后补测。

## T17 收窄玻璃范围 + 圆角单一来源 + 自定义圆角

反馈「不要所有组件都用上玻璃，r角全部统一，支持自定义」，三件事一起收口。

### 1. 玻璃只留在「悬浮层」

| 层 | 表面 | 材质 |
| --- | --- | --- |
| 悬浮 | 顶栏 / 聊天头 / 标签栏 / 输入栏 / 弹层 / 弹窗 / 抽屉 / 气泡提示 | 真玻璃（`backdrop-filter`） |
| 内容 | 卡片 / 分组 / 气泡 / 消息内胆 / `.fn-glass-surface` / `.ant-card` | 半透明面 + 发丝描边，**不模糊** |
| 控件 | 分段 / 搜索 / chip / 胶囊 / 图标按钮 / 普通按钮 / 弹层操作行 | 扁平，不挂玻璃 |
| 焦点 | 发送键 / 主按钮 / 标签滑块 | 品牌玻璃（`send` / `chip` 档） |

桌面按钮从「常驻玻璃」回到「hover / focus-visible 才浮起玻璃」；手机端
`.m-iconbtn`、`.m-sheet-action`、`.m-btn`、`.m-seg`、`.m-search`、`.m-pill`、`.m-chip`
全部退回扁平面。

### 2. 圆角只有一个来源

- `theme-vars.css`：`--fn-radius-xs/sm/md/lg/xl/2xl` 改为由 `--fn-radius-factor`
  推导（基准 4/6/8/12/16/20），档位只写 factor（0.72 / 1 / 1.4），不再各写一套 px。
- 新增 `--fn-radius-custom-factor`，`custom` 档直接引用它。
- 全仓 480 处 `calc(Npx * var(--fn-radius-factor))` 归并到 6 个档位 token
  （4–5→xs, 5–7→sm, 8–9→md, 10–13→lg, 14–16→xl, 18–28→2xl），
  1–2px 的细线归 xs；`999px` / `100px` 统一成 `--fn-radius-full`（读 tokens.generated.css）。
- 移动端 `--m-radius-*` 也改为 `calc(Npx * var(--fn-radius-factor))`，跟随同一档位。

### 3. 自定义圆角

- `radiusScaleStorage.ts`：新增 `custom` 档、`RADIUS_CUSTOM_MIN=2` / `MAX=24`、
  `radiusFactorFor(scale, customPx)`（按 md=8px 反推倍率）、
  `RADIUS_CUSTOM_STORAGE_KEY = "happyclaw:radius-custom"`、`clampRadiusCustom()`。
- `ThemeContext` 暴露 `radiusCustom` / `setRadiusCustom`；拖动滑杆即切到 `custom` 档。
- `App.tsx` 把 antd 的 `radiusScale` 换成 `radiusFactorFor(...)`，CSS 与 antd 同步。
- `AppearanceLab` 新增「自定义圆角」滑杆（2–24px，带 tooltip），沿用面板既有样式；
  中英双语文案 `radiusScaleCustom` / `radiusCustomLabel` / `radiusCustomHint`。

验证：`npx tsc -b` exit 0；`eslint` exit 0；`vitest src/styles` 8 个文件 72 个用例全过
（新增/改写 `radiusScaleStorage.test.ts` 到 8 个用例，覆盖默认值、非法值回落、
持久化、启动应用、自定义倍率、越界夹取、非默认判定）。

浏览器实测（桌面 1512 视口）：
- `data-radius-scale="standard"`、`--fn-radius-factor=1`、`--fn-radius-md=calc(8px * 1)`，
  主按钮 `borderRadius=8px`；
- `custom` + `--fn-radius-custom-factor=2` → 8px 的元素集体变 16px、12px 变 24px；
- `rounded` → 8px 变 11.2px、12px 变 16.8px；控制台 0 error；
- 内容表面（`.fn-glass-surface`）`backdropFilter=none`，侧栏 `blur(24px) saturate(1.35)`，
  确认「卡片不模糊、悬浮层才模糊」；
- 全页 79 个非零圆角元素里，9999px（胶囊）51 个、8px 17 个、6px/4px 各 3 个、12px 2 个，
  已收敛到 token 刻度。

实测中抓到并修掉一个真 bug：批量归并 `calc(Npx * factor)` 时，把 `theme-vars.css`
里 `--fn-radius-*` 的定义本身也替换成了自引用（`--fn-radius-md: var(--fn-radius-md)`），
导致变量为空、圆角全部失效。已恢复为 `calc(8px * var(--fn-radius-factor))` 等真实定义。
手工全局替换必须先排除定义文件，这是这一轮的唯一教训。

收尾时又发现批量 `prettier --write "src/**/*.{less,css}"` 波及了 100+ 个无关文件
（纯格式化 + PowerShell `Set-Content` 带入 BOM）。已全部 `git checkout` 还原，
再用「只匹配 `border-radius` 行、UTF-8 无 BOM、保留原换行」的脚本重做，
并逐个校验：除 `glass.css` / `mobile.css` / `theme-vars.css` / `GlassSettingsPanel.module.less`
四个本轮设计文件外，其余差异只剩 `border-radius` 行。
最终 `git diff --shortstat` 里没有一行无关格式化。

另：`Home` 的统计格子原本也挂了 `fn-glass-surface`，但它是同一张卡里的分隔格
（`border-right` 分隔、外层 `.stats` 才有圆角），属于「所有组件都上玻璃」的典型误伤，
已去掉，只保留外层容器。

## T16 玻璃作用域守卫测试

新增 `dashboard/src/styles/glass.guard.test.ts`（vitest，Node 环境读文件，沿用
`tokens.guard.test.ts` 的 `readFileSync` + `resolve(process.cwd(), …)` 约定，cwd = `dashboard/`），
把「关闭玻璃（`html[data-glass="off"]` 或无 `data-glass`）时页面必须和接入前完全一致」
这条唯一硬契约，从人肉记忆变成 4 条静态断言。只新增这一个测试文件，未改任何 CSS/Less/TSX。

### 4 条断言的语义

1. **`styles/glass.css` 的模糊作用域**：所有声明了 `backdrop-filter` / `-webkit-backdrop-filter`
   的规则块，其选择器（逗号列表则逐项）必须包含 `[data-glass="on"]`。关闭玻璃时该属性不存在，
   `[data-glass="on"]` 一律不匹配，因此不会残留模糊。
2. **`mobile/mobile.css` 的 Liquid glass 段**：同一约束，只扫「Liquid glass（手机端）」注释头到文件末尾。
   段外 129 / 775 / 867 / 944 行有 4 处接入玻璃前就存在的 `backdrop-filter`（顶栏、弹层等原有材质），
   不在本契约范围，缩窄区间是为了不把它们误判为违规，而不是放宽标准。
3. **三个玻璃工具类**：`.fn-glass-surface` / `.fn-glass-bar` / `.fn-glass-field` 出现的**所有**规则
   （不限于带 blur 的）必须处于 `[data-glass="on"]` 作用域；裸的全局定义即使只写底色，
   关玻璃后也会与接入前不一致。
4. **桌面按钮规则不串味**：带 `button:where(…)` 且声明了 blur 的全局按钮玻璃规则，
   必须同时带 `:not([class^="m-"])` 与 `:not([class*=" m-"])`。缺任一条，移动端按钮会同时被
   桌面规则与 `mobile.css` 染色（两套底色/投影叠加）。

### 扫描器做法

不用一条正则啃整份 CSS，而是一个约 200 行的轻量分块扫描器：

- `skipComment` / `skipString` / `skipTrivia`：注释、引号（含转义）内部不参与结构判断，
  所以 `content: "{"` 之类不会打乱分块。
- `findStructural`：只在括号深度为 0 时把 `{` / `;` / `}` 当结构符，
  因此 `var(--hc-g-card-tint, var(--fn-bg-container))`、`url(…)`、`:is(…)`、
  `@supports ((backdrop-filter: …))` 都不影响切块；at 规则的前置条件单独成 prelude，
  不会被误当成声明去检查。
- `parseBlocks` / `parseStyleBody`：递归进入 `@media` / `@supports` 与 CSS 嵌套，
  产出带行号的「选择器 + 声明」扁平规则；`splitSelectorList` 只在顶层逗号处切，
  `:is(a, b, [role="button"])` 内部的逗号不切（`.fn-glass-surface:is(…)` 这类选择器靠它才能正确逐项判断）。
- 行号由「下标 → 1 基行号」的行首表二分得出，报错信息为
  `文件:行号 选择器「原文」原因`，可直接定位。
- 每条断言都带「扫描器自检」（要求找到的规则数 ≥ 阈值），避免解析退化成空集合后断言空转变绿。

### 实际运行结果

- `cd dashboard && npx vitest run src/styles/glass.guard.test.ts`
  → `Test Files 1 passed (1)`、`Tests 4 passed (4)`，0 failed。
- 覆盖量：`glass.css` 命中 13 条声明 blur 的规则（含 `@supports` / `@media` 两个回退块），
  `mobile.css` Liquid glass 段命中 17 条；工具类规则 ≥4 条；桌面按钮规则 1 条。
- 反证（临时注入后已还原，仓库 CSS 未改）：追加 `.probe-bare { backdrop-filter: … }` 与
  `@media` 内的 `.probe-nested` 后，测试立即报 2 条违规并给出 `glass.css:417`、
  `glass.css:418` 与选择器原文；同一条 `@media` 里 `html[data-glass='on'] .probe-ok` 未被误报。
- `npx tsc -b` exit 0；`npx eslint src/styles/glass.guard.test.ts` exit 0；
  `npx prettier --check` 通过。

### 发现的既有违规

无。4 条断言在现状下全绿，未使用 `.todo` / `skip`，也未修改任何 CSS 去迁就断言。

### 剩余风险

- T15 的运行时读数仍未取得（本地 Chrome 扩展连不上，`os error 10061`）：本测试只证明
  「静态作用域正确」，不能证明关玻璃后视觉逐像素等于接入前，按钮玻璃与玻璃背景的实际渲染
  仍需浏览器恢复后按 T15 的检查项补测。
- 扫描器覆盖的是 `glass.css` 全量 + `mobile.css` 的 Liquid glass 段。其他样式文件
  （如 `layout.css`、各 `*.module.less`）若日后新增 `backdrop-filter`，本测试不会拦下，
  需要时再扩范围。

## T18 多层玻璃控件（凹槽轨道 + 抬起滑块）

反馈「多做一些多层玻璃控件,精致」。控件不再整块套一层玻璃，而是分子母两层。

### 材质分三层

| 变量 | 来源 | 用途 |
| --- | --- | --- |
| `--hc-track` | field 档染色 + 中性填充 | 凹槽底：浅色掺 7.5% 黑，深色掺 13% 白 |
| `--hc-raise` | chip 档（品牌 0.24 / 深色 0.14） | 抬起面：选中项、滑杆把手、选中菜单项 |
| `--hc-knob` | 容器色 82%–86% | 中性抬起：未选中勾选框 / 单选框 / 步骤圆点 |

纯 field 染色在浅色下几乎是白色，轨道会「消失」，所以必须掺中性填充；
反过来深色要掺白。控件面积小，模糊看不出来却要付合成成本，这一层不挂
`backdrop-filter`，层次全部交给内外阴影。

### 覆盖的 14 组

1. 分段控件：轨道内凹、未选中项 hover 提亮、选中项 / thumb 抬起
2. 开关：轨道凹槽，把手是白色玻璃圆盘；选中态 76% 品牌 + send 染色（低于 80% 会丢对比）
3. 滑杆：rail 凹槽、track 品牌亮带、handle 白点 + 品牌光环（hover/focus 扩到 5px）
4. 勾选 / 单选：未选中用 `--hc-knob`，选中用 82% 品牌，wrapper hover 边框转品牌
5. 输入框 / 选择器 / 日期 / 数字：62% field + 容器色补实（要承载文字），
   保留 field 档 backdrop blur；聚焦加 3px 品牌光环
6. 进度条：凹槽 + 品牌亮带
7. 分页 / 标签页：item 走轨道、active 抬起、ink-bar 辉光
8. 标签：只补 inset 高光与投影，**不覆盖 background**，保住十余种语义色
9. 按钮式单选组：整条内凹、选中按钮抬起
10. 下拉 / Select：选中项抬起、悬停提亮
11. 步骤条：圆点 knob → finish 抬起 → process 品牌 + 光环
12. 折叠面板：内容层透明，只有标题行是控件层
13. 树：选中节点抬起、悬停提亮
14. 颜色选择器触发器：与输入内胆同材质

### 前缀问题（本轮最要紧的一条）

`App.tsx` 的 `ConfigProvider` 设了 `prefixCls="happyclaw"`，antd 实际输出
`.happyclaw-*`。这一段最初全写成 `.ant-*`，等于一条都没生效——浏览器实测
`.ant-switch` 不存在、`.happyclaw-switch` 才有。已改为 `:is(.happyclaw-x, .ant-x)`
双前缀：`:is()` 的特异性取参数最高项（仍是一层类），既命中产品内控件，
也保住 `Modal.confirm` 等静态方法不带前缀时的回退。

### 验证

- `npx prettier --write src/styles/glass.css`
- `npx vitest run src/styles` → 8 个文件 / 72 个用例全过（含 `glass.guard` 4 条、
  `tokens.guard` 7 条，`--fn-*` 引用全部可解析）。
- 浏览器实测 `/experts`（深色）：`.happyclaw-tabs-tab-active` 的 `background-color`
  为 `rgba(214, 92, 116, 0.14)`（chip 档深色染色，证明 `--hc-raise` 与 `color-mix`
  都真实生效），`box-shadow` 为 `rgba(255,255,255,0.12) 0 1px 0 inset,
  rgba(15,17,23,0.08) 0 1px 2px`，与规则一致；控制台 0 error。
- 该页 `Segmented` / `Input` 因后端 API 离线未渲染，未取到读数；浅色主题下的
  视觉复核仍待后端起来后补做。

