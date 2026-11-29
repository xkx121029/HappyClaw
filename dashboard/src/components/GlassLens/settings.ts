/**
 * 玻璃设置：用户可调的透明度 / 磨砂 / 折射 / 倒角，以及全局开关与后端偏好。
 *
 * 设计约束：
 * - 只落本机 localStorage，不进后端、不同步账号（单人本机模式）。
 * - 设置一旦变化就同步到 `<html>` 的 CSS 变量，CSS 玻璃（GlassLayer、antd
 *   弹层、输入栏、侧栏）无需 React 重渲染即可换参数。
 * - 液体玻璃（liquidGL）无法热改大部分参数，由 `GlassLens` 监听设置变化重建透镜。
 */
import {
  GLASS_LAYER_SCALE,
  GLASS_PRESETS,
  surfaceFor,
  tintAlpha,
  withAlpha,
  type GlassLayerKind,
  type GlassMaterial,
  type GlassPreset,
  type GlassSurface,
} from "./presets";
import { readGlassTheme } from "./engine";

export const GLASS_SETTINGS_KEY = "happyclaw.glass.settings";
/** 设置变化时广播，供独立入口（预览页）与跨组件同步。 */
export const GLASS_SETTINGS_EVENT = "happyclaw:glass-settings";

export type GlassEnginePreference =
  | "auto"
  | "webgpu"
  | "webgl2"
  | "webgl"
  | "css";

export interface GlassPresetTuning {
  /** 染色透明度 0–0.9，越小越透 */
  alpha: number;
  /** 磨砂半径 0–32px */
  frost: number;
  /** 折射 0–0.12 */
  refraction: number;
  /** 倒角深度 0–0.4 */
  bevel: number;
}

export interface GlassSettings {
  version: 1;
  /** 全局玻璃开关；关闭后所有表面回退为实色 */
  enabled: boolean;
  /** 渲染后端偏好；css = 不挂液体玻璃，只用 CSS 叠层 */
  engine: GlassEnginePreference;
  /** 全局透明度倍率 0.3–1.5 */
  tintScale: number;
  /** 全局磨砂倍率 0.5–2 */
  frostScale: number;
  /** 每档覆盖；未出现的档位用默认值 */
  tunings: Partial<Record<GlassPreset, Partial<GlassPresetTuning>>>;
}

export const GLASS_PRESET_ORDER: GlassPreset[] = [
  "modal",
  "drawer",
  "sheet",
  "card",
  "composer",
  "field",
  "send",
  "chip",
  "toolbar",
  "header",
  "sidebar",
  "toast",
];

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.max(min, Math.min(max, value));
}

function defaultTuning(preset: GlassPreset): GlassPresetTuning {
  const material = GLASS_PRESETS[preset].material;
  return {
    alpha: tintAlpha(material.tintLight),
    frost: material.frost,
    refraction: material.refraction,
    bevel: material.bevelDepth,
  };
}

/** 读取某档的完整参数：用户覆盖缺失的字段回落到默认档位。 */
export function presetTuning(
  settings: GlassSettings,
  preset: GlassPreset,
): GlassPresetTuning {
  const base = defaultTuning(preset);
  const override = settings.tunings[preset];
  if (!override) return base;
  return {
    alpha: override.alpha ?? base.alpha,
    frost: override.frost ?? base.frost,
    refraction: override.refraction ?? base.refraction,
    bevel: override.bevel ?? base.bevel,
  };
}

/**
 * 深色主题的染色换算。
 *
 * 每个档位的设计值里 dark/light 的 alpha 比稳定在 0.58–0.64（深色背景本身
 * 就压得住内容，染色必须更淡才透）。用户只调一条「染色强度」滑杆，深色按
 * 该档位的真实比例换算，避免深色下整片玻璃被染成实心板。
 */
export function alphaForTheme(
  preset: GlassPreset,
  lightAlpha: number,
  theme: "light" | "dark",
): number {
  if (theme === "light") return lightAlpha;
  const material = GLASS_PRESETS[preset].material;
  const light = tintAlpha(material.tintLight);
  const dark = tintAlpha(material.tintDark);
  return light > 0 ? lightAlpha * (dark / light) : lightAlpha * 0.62;
}

export function createDefaultGlassSettings(): GlassSettings {
  const tunings: GlassSettings["tunings"] = {};
  for (const preset of GLASS_PRESET_ORDER) {
    tunings[preset] = defaultTuning(preset);
  }
  return {
    version: 1,
    enabled: true,
    engine: "auto",
    tintScale: 1,
    frostScale: 1,
    tunings,
  };
}

function normalizeTuning(
  preset: GlassPreset,
  raw: unknown,
): GlassPresetTuning {
  const fallback = defaultTuning(preset);
  if (!raw || typeof raw !== "object") return fallback;
  const input = raw as Partial<GlassPresetTuning>;
  return {
    alpha: clamp(
      typeof input.alpha === "number" ? input.alpha : fallback.alpha,
      0,
      0.9,
    ),
    frost: clamp(
      typeof input.frost === "number" ? input.frost : fallback.frost,
      0,
      32,
    ),
    refraction: clamp(
      typeof input.refraction === "number"
        ? input.refraction
        : fallback.refraction,
      0,
      0.12,
    ),
    bevel: clamp(
      typeof input.bevel === "number" ? input.bevel : fallback.bevel,
      0,
      0.4,
    ),
  };
}

/** 容错读取：坏数据、旧版本、字段缺失都回落到默认值，绝不抛错。 */
export function normalizeGlassSettings(raw: unknown): GlassSettings {
  const defaults = createDefaultGlassSettings();
  if (!raw || typeof raw !== "object") return defaults;
  const input = raw as Partial<GlassSettings>;
  const engine: GlassEnginePreference =
    input.engine === "webgpu" ||
    input.engine === "webgl2" ||
    input.engine === "webgl" ||
    input.engine === "css"
      ? input.engine
      : "auto";
  const tunings: GlassSettings["tunings"] = {};
  for (const preset of GLASS_PRESET_ORDER) {
    tunings[preset] = normalizeTuning(preset, input.tunings?.[preset]);
  }
  return {
    version: 1,
    enabled: typeof input.enabled === "boolean" ? input.enabled : true,
    engine,
    tintScale: clamp(
      typeof input.tintScale === "number" ? input.tintScale : 1,
      0.3,
      1.5,
    ),
    frostScale: clamp(
      typeof input.frostScale === "number" ? input.frostScale : 1,
      0.5,
      2,
    ),
    tunings,
  };
}

export function readGlassSettings(): GlassSettings {
  if (typeof window === "undefined") return createDefaultGlassSettings();
  try {
    const raw = window.localStorage.getItem(GLASS_SETTINGS_KEY);
    if (!raw) return createDefaultGlassSettings();
    return normalizeGlassSettings(JSON.parse(raw));
  } catch {
    return createDefaultGlassSettings();
  }
}

/** 写入并立即应用到文档；`broadcast` 用于跨入口同步。 */
export function writeGlassSettings(
  settings: GlassSettings,
  options: { broadcast?: boolean } = {},
): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(GLASS_SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    // 隐私模式 / 配额满时静默降级：设置当次有效，刷新后回默认。
  }
  applyGlassDocument(settings);
  if (options.broadcast !== false) {
    window.dispatchEvent(
      new CustomEvent<GlassSettings>(GLASS_SETTINGS_EVENT, { detail: settings }),
    );
  }
}

function surfaceVars(
  preset: GlassPreset,
  settings: GlassSettings,
  theme: "light" | "dark",
  layer: GlassLayerKind = "base",
): Record<string, string> {
  const tuning = presetTuning(settings, preset);
  const surface = surfaceFor(preset, layer);
  const base = GLASS_PRESETS[preset].material;
  const tint = theme === "dark" ? base.tintDark : base.tintLight;
  const alpha = clamp(
    alphaForTheme(preset, tuning.alpha, theme) *
      settings.tintScale *
      GLASS_LAYER_SCALE[layer].alpha,
    0,
    0.95,
  );
  const border = theme === "dark" ? surface.borderAlpha * 1.4 : surface.borderAlpha;
  const edge = theme === "dark" ? surface.borderAlpha * 0.8 : surface.borderAlpha * 0.6;
  const shadow = base.shadow
    ? theme === "dark"
      ? "0 12px 32px rgba(0, 0, 0, 0.45)"
      : "0 12px 32px rgba(15, 17, 23, 0.1)"
    : "none";
  return {
    "--hc-layer-tint": withAlpha(tint, alpha),
    "--hc-layer-blur": `${(surface.blur * settings.frostScale).toFixed(1)}px`,
    "--hc-layer-sat": surface.saturate.toFixed(2),
    "--hc-layer-highlight": surface.highlight.toFixed(2),
    "--hc-layer-sheen": `rgba(255, 255, 255, ${(surface.highlight * 0.55).toFixed(3)})`,
    "--hc-layer-border": `rgba(255, 255, 255, ${border.toFixed(3)})`,
    "--hc-layer-edge": `rgba(15, 17, 23, ${edge.toFixed(3)})`,
    "--hc-layer-shadow": shadow,
  };
}

/**
 * 把设置写进文档：`data-glass` 开关、`data-glass-engine` 后端偏好，
 * 以及每个档位一份 CSS 变量，供产品内的 CSS 玻璃直接引用。
 */
export function applyGlassDocument(
  settings: GlassSettings,
  theme: "light" | "dark" = readGlassTheme(),
): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.dataset.glass = settings.enabled ? "on" : "off";
  root.dataset.glassEngine = settings.engine;

  for (const preset of GLASS_PRESET_ORDER) {
    const vars = surfaceVars(preset, settings, theme);
    for (const [key, value] of Object.entries(vars)) {
      root.style.setProperty(
        key.replace("--hc-layer", `--hc-g-${preset}`),
        value,
      );
    }
  }
}

/** 解析液体玻璃参数：默认档位 → 用户微调 → 一次性覆盖。 */
export function resolveMaterial(
  preset: GlassPreset,
  settings: GlassSettings,
  _theme: "light" | "dark",
  override?: Partial<GlassMaterial>,
): GlassMaterial {
  const spec = GLASS_PRESETS[preset].material;
  const tuning = presetTuning(settings, preset);
  const lightAlpha = clamp(tuning.alpha * settings.tintScale, 0, 0.95);
  const darkAlpha = clamp(
    alphaForTheme(preset, tuning.alpha, "dark") * settings.tintScale,
    0,
    0.95,
  );
  const surface: GlassSurface = { ...spec.surface, ...override?.surface };
  return {
    ...spec,
    ...override,
    refraction: clamp(tuning.refraction, 0, 0.12),
    bevelDepth: clamp(tuning.bevel, 0, 0.4),
    frost: clamp(tuning.frost * settings.frostScale, 0, 40),
    tintLight: withAlpha(spec.tintLight, lightAlpha),
    tintDark: withAlpha(spec.tintDark, darkAlpha),
    surface,
  };
}

/** 给 `GlassLayer` 用的内联 CSS 变量。 */
export function resolveSurfaceStyle(
  preset: GlassPreset,
  settings: GlassSettings,
  theme: "light" | "dark",
  layer: GlassLayerKind,
): Record<string, string> {
  return surfaceVars(preset, settings, theme, layer);
}

/** 用户没动过任何参数时，面板可以显示「已恢复默认」。 */
export function isDefaultGlassSettings(settings: GlassSettings): boolean {
  const defaults = createDefaultGlassSettings();
  if (
    settings.enabled !== defaults.enabled ||
    settings.engine !== defaults.engine ||
    Math.abs(settings.tintScale - 1) > 0.001 ||
    Math.abs(settings.frostScale - 1) > 0.001
  ) {
    return false;
  }
  return GLASS_PRESET_ORDER.every((preset) => {
    const a = presetTuning(settings, preset);
    const b = presetTuning(defaults, preset);
    return (
      Math.abs(a.alpha - b.alpha) < 0.001 &&
      Math.abs(a.frost - b.frost) < 0.001 &&
      Math.abs(a.refraction - b.refraction) < 0.0005 &&
      Math.abs(a.bevel - b.bevel) < 0.0005
    );
  });
}

/** 单档恢复默认（面板里的「恢复此档」）。 */
export function withPresetDefault(
  settings: GlassSettings,
  preset: GlassPreset,
): GlassSettings {
  return {
    ...settings,
    tunings: { ...settings.tunings, [preset]: defaultTuning(preset) },
  };
}
