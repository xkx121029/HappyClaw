# 液态玻璃二期：更透、分层、可自定义、全站铺开

状态：待批准
范围：`HappyClaw/dashboard`（React 18 + TS + Vite + AntD5 + Less Modules）
不做：git 提交、打包、后端改动、产品文案硬编码（必须走 i18next zh/en）

## 1. 用户要求（原话拆解）

1. 更透一点、更透明一点。
2. 全面推广开（不只预览页）。
3. 注意细节：例如输入栏里「发送键」的图标与底色要分成不同的玻璃层渲染。
4. 加上各种不同的参数，允许用户自定义。

## 2. 结论与架构

已确认的既有事实（来自一期的源码核对与浏览器实测）：

- `liquidGL` 的画布分组键 = `snapshotTarget + 最近 fixed/sticky 祖先 + zIndex`。
- 同一 zIndex、同祖先的透镜共用一张画布；不同 zIndex 会**各自建整页快照画布**。
- 库会把 target 的背景清空、`pointer-events:none`，内容必须自己包一层恢复交互并压在玻璃之上。
- 库会跳过 fixed/sticky 元素做快照，因此弹层可作为透镜，但不会被别的透镜折射。
- tint 是乘法语义，只能压暗；**提高透明度 = 降 tint alpha**，可读性靠 frost（模糊）。
- 既有 `GlassLens` 封装已强制 `content:false`、`resolution=2`、`zIndex=20`，并在 rAF 里等尺寸后挂载。

因此二期采用**双层玻璃（混合渲染）**，而不是把所有元素都做成 liquidGL 透镜：

| 层 | 实现 | 适用 | 原因 |
| --- | --- | --- | --- |
| L1 大面玻璃 | `GlassLens`（liquidGL，WebGPU→WebGL2→WebGL1→CSS 降级） | 页面内的弹层内容、卡片、输入栏外壳、抽屉内容 | 有真实折射/倒角，成本按「画布」计，数量受控 |
| L2 子玻璃 / 叠层 | `GlassLayer`（CSS：`backdrop-filter` + 多层 tint/描边/内高光/投影） | 发送键底色、图标圆盘、chip、输入框内胆、kbd、antd 弹层（portal/fixed） | 零快照成本、可任意嵌套；fixed 容器里 liquidGL 画布层级不可控 |
| 参数源 | `presets.ts` + `settings.ts` | 两层共用同一套档位数值 | 两层观感必须一致，否则「玻璃」会分裂成两种语言 |

**发送键的三层细节（L2）**：`base`（按钮底色玻璃）→ `raise`（抬升圆盘玻璃，更淡更糊）→ 图标（DOM，`z-index:2`）。三层参数各自独立可见，满足「图标和底色分开以不同的玻璃层渲染」。

## 3. 参数矩阵（二期数值，均比一期更透）

alpha 为染色透明度（越小越透）。light/dark 分开；frost 为磨砂 px；css blur 为 L2 模糊 px。

| 档位 | 用途 | refraction | aberration | bevelDepth | bevelWidth | frost | light α | dark α | css blur | highlight |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `modal` | 弹窗内容 | 0.014 | 0 | 0.12 | 0.18 | 18 | 0.55 | 0.34 | 24 | 0.50 |
| `drawer` | 侧边抽屉 | 0.010 | 0 | 0.10 | 0.15 | 20 | 0.60 | 0.38 | 26 | 0.45 |
| `sheet` | 底部/移动弹层 | 0.012 | 0 | 0.12 | 0.18 | 18 | 0.48 | 0.30 | 22 | 0.45 |
| `card` | 信息流卡片 | 0.018 | 0 | 0.10 | 0.12 | 10 | 0.38 | 0.22 | 16 | 0.35 |
| `composer` | 输入栏外壳 | 0.010 | 0 | 0.10 | 0.20 | 16 | 0.42 | 0.26 | 20 | 0.40 |
| `field` | 栏内输入内胆 | 0.004 | 0 | 0.05 | 0.10 | 10 | 0.20 | 0.12 | 12 | 0.25 |
| `send` | 发送键底色 | 0.026 | 0.10 | 0.16 | 0.18 | 10 | 0.30 | 0.50 | 12 | 0.70 |
| `chip` | 选中态/标签 | 0.020 | 0.06 | 0.12 | 0.16 | 8 | 0.24 | 0.14 | 10 | 0.55 |
| `toolbar` | 工具条 | 0.024 | 0.04 | 0.14 | 0.11 | 12 | 0.30 | 0.18 | 14 | 0.50 |
| `header` | 顶栏 | 0.008 | 0 | 0.06 | 0.10 | 16 | 0.44 | 0.28 | 20 | 0.30 |
| `sidebar` | 侧栏 | 0.006 | 0 | 0.06 | 0.08 | 20 | 0.52 | 0.32 | 24 | 0.30 |
| `toast` | 瞬时提示 | 0.030 | 0.14 | 0.16 | 0.20 | 18 | 0.50 | 0.32 | 22 | 0.60 |

`GlassLayer` 三个叠层由档位派生：

- `base`：alpha = α，blur = css blur。
- `raise`：alpha = α × 0.72，**不叠第二层 backdrop-filter**，改用 160° 渐变高光表达厚度。
- `icon`：alpha = α × 0.50，**不叠 backdrop-filter**，改用径向亮斑；无投影。

> 实施偏差（已发生）：原计划给 `raise` / `icon` 各加 +4px / +6px 模糊。实测发现
> 第二层模糊采到的已经是第一层糊过的底，视觉增益接近 0，却要多一次全屏 backdrop
> 采样；同时 `liquidGL` 画布每帧更新时，叠层 backdrop-filter 会放大合成开销。
> 因此改为渐变/径向高光，三层仍然在染色、描边、高光上清晰可辨。

可读性下限：`modal` / `drawer` / `sheet` 正文区域实际 alpha 不得低于 0.45（浅色），否则正文对比度 < 4.5:1；`field` / `chip` 只承载输入与标签，允许更透。

## 4. 用户自定义

### 4.1 设置模型（新文件 `src/components/GlassLens/settings.ts`）

```ts
export interface GlassPresetTuning {
  alpha: number;      // 0–0.9 染色透明度
  frost: number;      // 0–32 磨砂 px
  refraction: number; // 0–0.12
  bevel: number;      // 0–0.4
}

export interface GlassSettings {
  version: 1;
  enabled: boolean;                 // 全局玻璃开关
  engine: "auto" | "webgpu" | "webgl2" | "webgl" | "css";
  tintScale: number;                // 0.3–1.5，全局透明度倍率
  frostScale: number;               // 0.5–2，全局磨砂倍率
  tunings: Partial<Record<GlassPreset, Partial<GlassPresetTuning>>>;
}
```

- 存储键：`happyclaw.glass.settings`。
- 默认值 = 第 3 节矩阵，`enabled: true`、`engine: "auto"`、两个倍率 1。
- 对外函数：`readGlassSettings()`、`writeGlassSettings()`、`resetGlassSettings()`、`resolveMaterial(preset, settings, theme)`、`resolveSurface(preset, settings, theme, layer)`。
- 解析顺序：默认档位 → `tunings[preset]` → `tintScale`/`frostScale`。
- 写入时同步 `<html>`：`data-glass="on|off"`、`data-glass-engine="..."`、`--hc-glass-blur`、`--hc-glass-sat`。

### 4.2 上下文（新文件 `GlassSettingsContext.tsx`）

- `GlassSettingsProvider`：`useState(readGlassSettings)`，变更即 `writeGlassSettings` + 派发 `happyclaw:glass-settings` 自定义事件（预览页与跨组件同步）。
- `useGlassSettings()` 返回 `{ settings, update, reset }`。
- `useGlassSurface(preset, layer)` 返回 `style` 对象（CSS 变量集合），供 `GlassLayer` 与产品 CSS 复用。

### 4.3 面板（新文件 `GlassSettingsPanel.tsx`）

入口放在 `AvatarDropdown` 设置抽屉内新增「玻璃材质」分区（已有外观/动效/语言分区的同一位置，移动端同样可达）。面板内容：

- 玻璃开关（Switch）。
- 全局透明度滑杆（0.3–1.5，默认 1，左透右实）。
- 全局磨砂滑杆（0.5–2）。
- 档位选择（12 档，Segmented 两行或 Select）+ 该档位的染色 / 磨砂 / 折射 / 倒角四个滑杆 + 恢复默认。
- 渲染后端只读展示（探测结果来自 `detectGlassEngine()`）。
- 全部文案走 i18next。

## 5. 全站铺开清单（按风险从低到高）

| # | 位置 | 方式 | 改动点 |
| --- | --- | --- | --- |
| 1 | 全局 antd 弹层 | L2（`glass.css` 全局覆盖） | `.ant-modal-content`、`.ant-drawer-content`、`.ant-message-notice-content`、`.ant-popover-inner`、`.ant-dropdown-menu`：半透明底色 + `backdrop-filter: blur(var(--hc-glass-blur))`，`html[data-glass="off"]` 时全部回退为原色 |
| 2 | 命令面板 | L2 | `CommandPalette/index.module.less`：`.cpSearch` 变为内胆玻璃（`field` 档），modal 内容继承第 1 项 |
| 3 | 聊天输入栏 | L2 外壳 + 三层发送键 | `ChatInput.tsx` 在 `.inputWrapper` 内新增 `<span className={styles.glassBackdrop} aria-hidden />`；`chatInputCore.partial.less` 增加 `.glassBackdrop`（`composer` 档）与 `.sendBtn` 的 `::before`/`::after` 两层玻璃，`svg` 提升到 `z-index:2` |
| 4 | 侧栏 | L2 | `Sidebar.tsx` 的 `.navRail` 由实色改为 `color-mix` 半透明 + 模糊（内联样式改为类名叠加，不动 DOM 结构） |
| 5 | 移动顶栏 | L2 | `Header.tsx` 内联 `background` 改为 `--fn-header-glass`，`backdropFilter` 打开 |
| 6 | 页面卡片 | L1 | 新增可选 `GlassLens` 用法（`preset="card"`），先接入聊天欢迎卡片与首页统计卡；未接入的卡片保持原样 |
| 7 | 弹窗 / 抽屉内容 | L1（待后端可用后实测） | 仅在确认 antd portal + fixed 容器下画布层级正确后启用，否则维持第 1 项的 L2 方案 |

第 1–5 项在本次实施；第 6 项接入 1–2 个示例点；第 7 项作为后续任务，必须先有可运行后端做真机验证。

## 6. 文件级改动

### 新增

- `dashboard/src/components/GlassLens/settings.ts`
- `dashboard/src/components/GlassLens/GlassSettingsContext.tsx`
- `dashboard/src/components/GlassLens/GlassLayer.tsx`
- `dashboard/src/components/GlassLens/GlassLayer.module.less`
- `dashboard/src/components/GlassLens/GlassSettingsPanel.tsx`
- `dashboard/src/components/GlassLens/GlassSettingsPanel.module.less`
- `dashboard/src/styles/glass.css`

### 修改

- `presets.ts`：扩展 12 档 + `surface`（css blur / highlight / borderAlpha / saturate）+ `resolveSurface`。
- `index.tsx`：接入 `useGlassSettings()` 的 `enabled` / `engine`，并导出新 API。
- `GlassLens.module.less`：`.lens` 支持 `data-glass="off"` 回退。
- `App.tsx`：`import "./styles/glass.css"`，在 `ThemeProvider` 内包 `GlassSettingsProvider`。
- `AvatarDropdown.tsx`：设置抽屉新增玻璃分区（懒加载面板）。
- `ChatInput.tsx` + `chatInputCore.partial.less`：输入栏玻璃底 + 发送键三层。
- `Sidebar.tsx` + `Sidebar.module.less`：侧栏玻璃。
- `Header.tsx`：移动顶栏玻璃。
- `CommandPalette/index.module.less`：搜索行内胆玻璃。
- `glass-preview/main.tsx` + `preview.module.less`：12 档、嵌套发送键、全局透明度/磨砂滑杆、localStorage 记忆。
- `locales/zh.json`、`locales/en.json`：新增 `glass.*` 文案（约 14 个键，双份）。

## 7. 兼容与回退

- `html[data-glass="off"]`：所有 L2 玻璃回退为原 `--fn-*` 实色；`GlassLens` 渲染 `.plain`（原样实色 + 描边）。
- `prefers-reduced-motion` 不影响玻璃；但 `prefers-reduced-transparency` 存在时自动置 `data-glass="off"`。
- 低端设备：`detectGlassEngine()` 返回 `css` 时 L1 不挂载，仅保留 L2；面板里显示「当前为 CSS 玻璃」。
- 未改动任何业务逻辑、接口与路由；`ChatInput` 只新增一个 `aria-hidden` 装饰节点，保证既有测试（`ChatInput.composer.test.tsx`）不受影响。

## 8. 验收与验证

1. `cd HappyClaw/dashboard && npx tsc -b` 通过。
2. `npx eslint src/components/GlassLens src/glass-preview src/layouts src/pages/Chat/components/ChatInput.tsx` 通过。
3. `npx vitest run src/components/CommandPalette/PaletteSurface.test.tsx src/pages/Chat/components/ChatInput.composer.test.tsx src/layouts/Header.test.tsx` 通过。
4. 浏览器实测 `http://127.0.0.1:5173/glass-preview.html?theme=light|dark`：
   - 12 档全部渲染，发送键三层可分辨；
   - 控制台 0 错误；
   - 帧率 ≥ 55（一期基准 63–77）；
   - 深浅主题正文可读，`scrollWidth === clientWidth` 无横向滚动；
   - 拖动全局透明度滑杆，玻璃透度立即变化且刷新后保留。
5. 产品页（需 8088 后端在线）：设置抽屉玻璃分区可调、聊天输入栏与发送键分层可见、弹层与侧栏为半透明玻璃。后端不可用时仅记录「未实测」，不宣称通过。

## 9. 明确不做

- 不替换 `ChatInput` 的结构与发送逻辑，不动 `sendBtn` 的交互与可访问性属性。
- 不给所有 antd Modal/Drawer 逐个改写成 `GlassLens`（第 5 节第 7 项单列）。
- 不引入新的第三方依赖。
- 不改后端、不做 git 提交、不打包。
