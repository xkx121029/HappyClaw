import { useEffect, useMemo, useRef } from "react";
import type { CSSProperties, ReactNode } from "react";
import cx from "classnames";

import type { LiquidGLLens } from "../../vendor/liquidgl/liquidGL.js";
import styles from "./GlassLens.module.less";
import {
  GLASS_RESOLUTION,
  GLASS_Z_INDEX,
  glassTint,
  type GlassMaterial,
  type GlassPreset,
} from "./presets";
import { detectGlassEngine, type GlassEngine } from "./engine";
import { useGlassSettings, useGlassTheme } from "./GlassSettingsContext";
import { resolveMaterial, resolveSurfaceStyle } from "./settings";

export interface GlassLensProps {
  /** 材质档位；不同界面内容用不同档位。 */
  preset: GlassPreset;
  /** 在当前档位之上覆盖单个参数（一次性用法；用户调参请走 GlassSettings）。 */
  material?: Partial<GlassMaterial>;
  /** 显式指定主题；不传则跟随 html[data-theme]。 */
  theme?: "light" | "dark";
  /** 关闭玻璃（A/B 对照、低性能设备兜底）。 */
  disabled?: boolean;
  className?: string;
  contentClassName?: string;
  children?: ReactNode;
  onReady?: (info: { engine: GlassEngine; gpu: boolean }) => void;
}

let lensSeq = 0;

/**
 * 把任意一块界面装进液态玻璃透镜。
 *
 * 三个必须遵守的约定：
 * 1. 同一页所有透镜共用一张画布，因此 `zIndex` / `resolution` 取自共享常量，
 *    并且元素自身的 CSS z-index 必须等于 `GLASS_Z_INDEX`。
 * 2. 始终传 `content: false`：我们的内容是可交互 DOM，不能被库镜像进画布。
 * 3. 内容必须包在 `.content` 里，由它恢复 pointer-events 并压在玻璃之上。
 *
 * 参数来源：默认档位 → 用户设置（透明度/磨砂/折射/倒角）→ `material` 覆盖。
 * 关掉玻璃、或用户选择 CSS 后端时，不挂 liquidGL（后者只保留 CSS 叠层）。
 */
export function GlassLens({
  preset,
  material,
  theme,
  disabled = false,
  className,
  contentClassName,
  children,
  onReady,
}: GlassLensProps) {
  const elRef = useRef<HTMLDivElement>(null);
  const lensRef = useRef<LiquidGLLens | null>(null);
  const onReadyRef = useRef(onReady);
  onReadyRef.current = onReady;

  // liquidGL 只接受选择器，useId 的冒号不能进 querySelector，这里自增生成。
  const lensIdRef = useRef("");
  if (!lensIdRef.current) lensIdRef.current = `glass-lens-${++lensSeq}`;
  const lensId = lensIdRef.current;

  const domTheme = useGlassTheme();
  const activeTheme = theme ?? domTheme;
  const { settings, effectiveEnabled } = useGlassSettings();

  const nativeDisabled = disabled || !effectiveEnabled;
  const useCssGlass = settings.engine === "css";
  const noLiquid = nativeDisabled || useCssGlass;

  // 材质对象通常是内联字面量，用序列化后的字符串做依赖，避免每帧重建透镜。
  const merged = useMemo(
    () => resolveMaterial(preset, settings, activeTheme, material),
    [preset, settings, activeTheme, material],
  );
  const mergedKey = JSON.stringify(merged);
  const themeRef = useRef(activeTheme);
  themeRef.current = activeTheme;
  const engineRef = useRef(settings.engine);
  engineRef.current = settings.engine;

  useEffect(() => {
    const el = elRef.current;
    const api = window.liquidGL;
    if (!el || !api || noLiquid) return;

    const spec = JSON.parse(mergedKey) as GlassMaterial;
    let lens: LiquidGLLens | null = null;
    let raf = 0;
    let tries = 0;
    let cancelled = false;

    const mount = () => {
      if (cancelled) return;
      const rect = el.getBoundingClientRect();
      // 首帧可能还在入场动画里，量不到尺寸就再等一帧（最多约 2 秒）。
      if ((rect.width < 2 || rect.height < 2) && tries < 120) {
        tries += 1;
        raf = requestAnimationFrame(mount);
        return;
      }
      const created = api({
        // "css" 走 CSS 玻璃分支，这里只可能出现 GPU 后端偏好。
        engine:
          engineRef.current === "css"
            ? "auto"
            : (engineRef.current as "auto" | "webgpu" | "webgl2" | "webgl"),
        snapshot: "body",
        target: `#${lensId}`,
        resolution: GLASS_RESOLUTION,
        zIndex: GLASS_Z_INDEX,
        // 内容层会把 DOM 镜像进画布并遮罩原节点，交互会失效。
        content: false,
        reveal: "none",
        refraction: spec.refraction,
        aberration: spec.aberration,
        bevelDepth: spec.bevelDepth,
        bevelWidth: spec.bevelWidth,
        frost: spec.frost,
        magnify: spec.magnify,
        specular: spec.specular,
        shadow: spec.shadow,
        tint: glassTint(spec, themeRef.current),
      });
      const single = Array.isArray(created) ? created[0] : created;
      if (!single) return;
      lens = single;
      lensRef.current = single;
      onReadyRef.current?.({
        engine: detectGlassEngine(),
        gpu: Boolean(single.renderer),
      });
    };

    raf = requestAnimationFrame(mount);

    return () => {
      cancelled = true;
      if (raf) cancelAnimationFrame(raf);
      lens?.destroy();
      lens = null;
      lensRef.current = null;
    };
  }, [lensId, mergedKey, noLiquid]);

  // 主题切换只换染色，不重建透镜（避免闪一下）。
  useEffect(() => {
    const spec = JSON.parse(mergedKey) as GlassMaterial;
    lensRef.current?.setTint(glassTint(spec, activeTheme));
  }, [activeTheme, mergedKey]);

  // CSS 后端（或不支持液体玻璃时）用同一套档位画一层 CSS 玻璃，不留空壳。
  const cssVars = useMemo(
    () =>
      !nativeDisabled && useCssGlass
        ? resolveSurfaceStyle(preset, settings, activeTheme, "base")
        : undefined,
    [nativeDisabled, useCssGlass, preset, settings, activeTheme],
  );

  return (
    <div
      id={lensId}
      ref={elRef}
      className={cx(
        styles.lens,
        nativeDisabled && styles.plain,
        !nativeDisabled && useCssGlass && styles.cssGlass,
        className,
      )}
      data-glass-preset={preset}
      style={cssVars as CSSProperties | undefined}
    >
      <div className={cx(styles.content, contentClassName)}>{children}</div>
    </div>
  );
}

export {
  GLASS_PRESETS,
  GLASS_Z_INDEX,
  materialFor,
  surfaceFor,
} from "./presets";
export type {
  GlassLayerKind,
  GlassMaterial,
  GlassPreset,
  GlassPresetSpec,
  GlassSurface,
} from "./presets";
export { detectGlassEngine, readGlassTheme } from "./engine";
export type { GlassEngine } from "./engine";
export { GlassLayer } from "./GlassLayer";
export type { GlassLayerProps } from "./GlassLayer";
export {
  GlassSettingsProvider,
  useGlassSettings,
  useGlassTheme,
} from "./GlassSettingsContext";
export type { GlassSettingsContextValue } from "./GlassSettingsContext";
export {
  GLASS_BACKGROUND_ORDER,
  GLASS_PRESET_ORDER,
  GLASS_SETTINGS_KEY,
  createDefaultGlassSettings,
  glassBackgroundPreview,
  isDefaultGlassSettings,
  normalizeGlassSettings,
  presetTuning,
  readGlassSettings,
  resolveMaterial,
  resolveSurfaceStyle,
  writeGlassSettings,
  withPresetDefault,
} from "./settings";
export type {
  GlassEnginePreference,
  GlassPresetTuning,
  GlassSettings,
} from "./settings";
