/**
 * 液态玻璃材质档位（二期：更透 + 子表面 + 双层渲染）。
 *
 * 一套参数同时驱动两种渲染器，避免「两种玻璃」观感分裂：
 * 1. `GlassLens`（liquidGL）—— 大面玻璃，有真实折射与倒角。
 * 2. `GlassLayer`（CSS）—— 叠在玻璃上的子层（发送键底色 / 抬升圆盘 /
 *    图标盘 / chip / 内胆），以及 fixed 弹层里无法安全建画布的位置。
 *
 * 「更透明」只能靠降 tint alpha 实现（液体玻璃的 tint 是乘法语义，只能压暗）；
 * 可读性由 frost 与 CSS blur 兜底，因此磨砂值同步加大。
 */

export type GlassPreset =
  | "modal"
  | "drawer"
  | "sheet"
  | "card"
  | "composer"
  | "field"
  | "send"
  | "chip"
  | "toolbar"
  | "header"
  | "sidebar"
  | "toast";

/** CSS 叠层的三种材质深度：底色 → 抬升 → 图标盘。 */
export type GlassLayerKind = "base" | "raise" | "icon";

/** CSS 玻璃表面参数（不是 liquidGL 的参数，但共用同一档位）。 */
export interface GlassSurface {
  /** `backdrop-filter: blur()` 半径（px） */
  blur: number;
  /** 背景饱和度倍率 */
  saturate: number;
  /** 顶部内高光强度 0–1 */
  highlight: number;
  /** 外描边透明度 0–1 */
  borderAlpha: number;
}

export interface GlassMaterial {
  /** 基础折射强度 0–1 */
  refraction: number;
  /** 色差强度 0–1，随折射偏移放大，只在倒角处可见 */
  aberration: number;
  /** 边缘倒角深度 0–1 */
  bevelDepth: number;
  /** 倒角宽度，按最短边比例 0–1 */
  bevelWidth: number;
  /** 磨砂半径（px），0 为完全清晰 */
  frost: number;
  /** 透镜内容放大倍数 */
  magnify: number;
  specular: boolean;
  shadow: boolean;
  /** 浅色主题染色；alpha 即染色强度，决定正文可读性 */
  tintLight: string;
  /** 深色主题染色 */
  tintDark: string;
  /** CSS 玻璃表面参数 */
  surface: GlassSurface;
}

export interface GlassPresetSpec {
  label: string;
  /** 为什么要用这组参数（可用性依据） */
  rationale: string;
  material: GlassMaterial;
}

/**
 * 共享画布的分辨率。同一页所有透镜必须一致，否则会各自建一张画布。
 * 1.5 在 2× 屏上仍然清晰，但比 2.0 少 44% 的像素着色：一页挂十几块透镜时，
 * 这是肉眼无感、帧率最划算的一档。
 */
export const GLASS_RESOLUTION = 1.5;

/**
 * 共享画布的层叠位置。同一页所有透镜（及其 CSS z-index）必须一致，
 * 否则 liquidGL 会为每个 z-index 单独建画布。
 */
export const GLASS_Z_INDEX = 20;

/** 叠层相对底色档位的派生系数。 */
export const GLASS_LAYER_SCALE: Record<
  GlassLayerKind,
  { alpha: number; blur: number; highlight: number }
> = {
  base: { alpha: 1, blur: 0, highlight: 1 },
  raise: { alpha: 0.72, blur: 4, highlight: 1.3 },
  icon: { alpha: 0.5, blur: 6, highlight: 1.15 },
};

export const GLASS_PRESETS: Record<GlassPreset, GlassPresetSpec> = {
  modal: {
    label: "弹层",
    rationale:
      "承载文字最多，压在遮罩上：用 18px 磨砂压掉背景轮廓，染色只保留 0.55，比一期更透但仍保住正文对比度。",
    material: {
      refraction: 0.014,
      aberration: 0,
      bevelDepth: 0.12,
      bevelWidth: 0.18,
      frost: 18,
      magnify: 1,
      specular: true,
      shadow: true,
      tintLight: "rgba(250, 250, 252, 0.55)",
      tintDark: "rgba(26, 28, 34, 0.34)",
      surface: { blur: 24, saturate: 1.5, highlight: 0.5, borderAlpha: 0.16 },
    },
  },
  drawer: {
    label: "抽屉",
    rationale:
      "整列长列表、贴页面边缘：磨砂最重（20px）、染色 0.6，滚动时文字不抖、不被背景穿透。",
    material: {
      refraction: 0.01,
      aberration: 0,
      bevelDepth: 0.1,
      bevelWidth: 0.15,
      frost: 20,
      magnify: 1,
      specular: true,
      shadow: true,
      tintLight: "rgba(250, 250, 252, 0.6)",
      tintDark: "rgba(26, 28, 34, 0.38)",
      surface: { blur: 26, saturate: 1.45, highlight: 0.45, borderAlpha: 0.14 },
    },
  },
  sheet: {
    label: "底部弹层",
    rationale:
      "移动端从底部升起、带遮罩：比抽屉略透，靠 18px 磨砂和圆角边缘维持层级。",
    material: {
      refraction: 0.012,
      aberration: 0,
      bevelDepth: 0.12,
      bevelWidth: 0.18,
      frost: 18,
      magnify: 1,
      specular: true,
      shadow: true,
      tintLight: "rgba(250, 250, 252, 0.48)",
      tintDark: "rgba(26, 28, 34, 0.3)",
      surface: { blur: 22, saturate: 1.5, highlight: 0.45, borderAlpha: 0.14 },
    },
  },
  card: {
    label: "卡片",
    rationale:
      "信息流骨架：保留卡片描边与轻投影，染色降到 0.38，让底色和玻璃同时可见。",
    material: {
      refraction: 0.018,
      aberration: 0,
      bevelDepth: 0.1,
      bevelWidth: 0.12,
      frost: 10,
      magnify: 1,
      specular: true,
      shadow: false,
      tintLight: "rgba(250, 250, 252, 0.38)",
      tintDark: "rgba(26, 28, 34, 0.22)",
      surface: { blur: 16, saturate: 1.35, highlight: 0.35, borderAlpha: 0.12 },
    },
  },
  composer: {
    label: "输入栏",
    rationale:
      "连续输入、需要稳定焦点：关掉高光、16px 磨砂 + 0.42 染色，光标与正文不被背景晃到。",
    material: {
      refraction: 0.01,
      aberration: 0,
      bevelDepth: 0.1,
      bevelWidth: 0.2,
      frost: 16,
      magnify: 1,
      specular: false,
      shadow: true,
      tintLight: "rgba(250, 250, 252, 0.42)",
      tintDark: "rgba(26, 28, 34, 0.26)",
      surface: { blur: 20, saturate: 1.5, highlight: 0.4, borderAlpha: 0.14 },
    },
  },
  field: {
    label: "输入内胆",
    rationale:
      "输入栏里再嵌一层的输入框底：不承载长文本，允许最透（0.2），只需维持边界感。",
    material: {
      refraction: 0.004,
      aberration: 0,
      bevelDepth: 0.05,
      bevelWidth: 0.1,
      frost: 10,
      magnify: 1,
      specular: false,
      shadow: false,
      tintLight: "rgba(250, 250, 252, 0.2)",
      tintDark: "rgba(26, 28, 34, 0.12)",
      surface: { blur: 12, saturate: 1.3, highlight: 0.25, borderAlpha: 0.1 },
    },
  },
  send: {
    label: "发送键",
    rationale:
      "小面积、主色按钮：底色玻璃 0.3 + 抬升圆盘 + 图标盘三层叠加，靠高光而不是重染色区分层次。",
    material: {
      refraction: 0.026,
      aberration: 0.1,
      bevelDepth: 0.16,
      bevelWidth: 0.18,
      frost: 10,
      magnify: 1,
      specular: true,
      shadow: false,
      tintLight: "rgba(201, 67, 92, 0.3)",
      // 主操作不能因为「更透」在深色下消失：深色底上保留一半品牌色，
      // 层次交给白色膜与抬升圆盘，而不是把染色压到几乎透明。
      tintDark: "rgba(214, 92, 116, 0.5)",
      surface: { blur: 12, saturate: 1.6, highlight: 0.7, borderAlpha: 0.18 },
    },
  },
  chip: {
    label: "选中态",
    rationale:
      "列表行与标签的选中底色：只提示「这里被选中」，染色 0.24，不能盖过文字。",
    material: {
      refraction: 0.02,
      aberration: 0.06,
      bevelDepth: 0.12,
      bevelWidth: 0.16,
      frost: 8,
      magnify: 1,
      specular: true,
      shadow: false,
      tintLight: "rgba(201, 67, 92, 0.24)",
      tintDark: "rgba(214, 92, 116, 0.14)",
      surface: { blur: 10, saturate: 1.4, highlight: 0.55, borderAlpha: 0.14 },
    },
  },
  toolbar: {
    label: "工具条",
    rationale:
      "小面积、图标为主：可承受更强折射（0.024），用高光和倒角强化「玻璃条」的存在感。",
    material: {
      refraction: 0.024,
      aberration: 0.04,
      bevelDepth: 0.14,
      bevelWidth: 0.11,
      frost: 12,
      magnify: 1,
      specular: true,
      shadow: true,
      tintLight: "rgba(250, 250, 252, 0.3)",
      tintDark: "rgba(26, 28, 34, 0.18)",
      surface: { blur: 14, saturate: 1.5, highlight: 0.5, borderAlpha: 0.12 },
    },
  },
  header: {
    label: "顶栏",
    rationale:
      "横跨整页、内容会滚到它下面：16px 磨砂 + 0.44 染色，保证标题栏上的文字始终清晰。",
    material: {
      refraction: 0.008,
      aberration: 0,
      bevelDepth: 0.06,
      bevelWidth: 0.1,
      frost: 16,
      magnify: 1,
      specular: false,
      shadow: false,
      tintLight: "rgba(250, 250, 252, 0.44)",
      tintDark: "rgba(26, 28, 34, 0.28)",
      surface: { blur: 20, saturate: 1.4, highlight: 0.3, borderAlpha: 0.1 },
    },
  },
  sidebar: {
    label: "侧栏",
    rationale:
      "整列导航、面积最大：折射最弱（0.006）、磨砂 20px，染色 0.52，避免大面积闪动。",
    material: {
      refraction: 0.006,
      aberration: 0,
      bevelDepth: 0.06,
      bevelWidth: 0.08,
      frost: 20,
      magnify: 1,
      specular: false,
      shadow: false,
      tintLight: "rgba(250, 250, 252, 0.52)",
      tintDark: "rgba(26, 28, 34, 0.32)",
      surface: { blur: 24, saturate: 1.35, highlight: 0.3, borderAlpha: 0.1 },
    },
  },
  toast: {
    label: "提示",
    rationale:
      "瞬间出现、只放一句话：允许最明显的折射与色差，0.5 染色 + 18px 磨砂保证一句话能读清。",
    material: {
      refraction: 0.03,
      aberration: 0.14,
      bevelDepth: 0.16,
      bevelWidth: 0.2,
      frost: 18,
      magnify: 1,
      specular: true,
      shadow: true,
      tintLight: "rgba(250, 250, 252, 0.5)",
      tintDark: "rgba(26, 28, 34, 0.32)",
      surface: { blur: 22, saturate: 1.5, highlight: 0.6, borderAlpha: 0.16 },
    },
  },
};

export function materialFor(
  preset: GlassPreset,
  overrides?: Partial<GlassMaterial>,
): GlassMaterial {
  const base = GLASS_PRESETS[preset].material;
  return { ...base, ...overrides, surface: { ...base.surface, ...overrides?.surface } };
}

/** 按叠层深度派生 CSS 表面参数：越靠上越淡、越糊、高光越强。 */
export function surfaceFor(
  preset: GlassPreset,
  layer: GlassLayerKind = "base",
  overrides?: Partial<GlassSurface>,
): GlassSurface {
  const base = GLASS_PRESETS[preset].material.surface;
  const scale = GLASS_LAYER_SCALE[layer];
  const merged = { ...base, ...overrides };
  return {
    blur: merged.blur + scale.blur,
    saturate: merged.saturate,
    highlight: Math.min(1, merged.highlight * scale.highlight),
    borderAlpha: merged.borderAlpha,
  };
}

export function glassTint(
  material: GlassMaterial,
  theme: "light" | "dark",
): string {
  return theme === "dark" ? material.tintDark : material.tintLight;
}

/** 读取 rgba 颜色的 alpha；解析失败按 1 处理，避免透明设置被静默吞掉。 */
export function tintAlpha(tint: string): number {
  const match = tint.match(/rgba?\(([^)]+)\)/);
  if (!match) return 1;
  const parts = match[1].split(",").map((part) => Number(part.trim()));
  return parts.length >= 4 && Number.isFinite(parts[3]) ? parts[3] : 1;
}

/** 只替换 alpha，保留颜色分量；用于「统一透明度倍率」与叠层派生。 */
export function withAlpha(tint: string, alpha: number): string {
  const match = tint.match(/rgba?\(([^)]+)\)/);
  if (!match) return tint;
  const parts = match[1].split(",").map((part) => part.trim());
  if (parts.length < 3) return tint;
  const clamped = Math.max(0, Math.min(1, alpha));
  return `rgba(${parts[0]}, ${parts[1]}, ${parts[2]}, ${clamped.toFixed(3)})`;
}

/** 叠层的实际染色（在底色 alpha 基础上按层衰减）。 */
export function layerTint(
  preset: GlassPreset,
  layer: GlassLayerKind,
  alpha: number,
  theme: "light" | "dark",
): string {
  const base = GLASS_PRESETS[preset].material;
  const tint = theme === "dark" ? base.tintDark : base.tintLight;
  return withAlpha(tint, alpha * GLASS_LAYER_SCALE[layer].alpha);
}
