/**
 * CSS 叠层玻璃：用于「玻璃上再叠玻璃」的细节位置。
 *
 * 为什么不用 liquidGL：库按 `z-index` 分画布，每多一层就多一张整页快照；
 * 而弹层、发送键、chip 这些位置要么在 fixed 容器里、要么面积很小，
 * 用 `backdrop-filter` + 多层 tint/高光反而更稳、更便宜，观感与 L1 一致。
 */
import type { CSSProperties, ElementType, ReactNode } from "react";
import cx from "classnames";

import styles from "./GlassLayer.module.less";
import type { GlassLayerKind, GlassPreset } from "./presets";
import { resolveSurfaceStyle } from "./settings";
import { useGlassSettings, useGlassTheme } from "./GlassSettingsContext";

export interface GlassLayerProps {
  /** 材质档位，与 liquidGL 共用同一套数值。 */
  preset: GlassPreset;
  /** 叠层深度：底色 / 抬升圆盘 / 图标盘。 */
  layer?: GlassLayerKind;
  as?: ElementType;
  className?: string;
  style?: CSSProperties;
  children?: ReactNode;
}

export function GlassLayer({
  preset,
  layer = "base",
  as,
  className,
  style,
  children,
}: GlassLayerProps) {
  const { settings, effectiveEnabled } = useGlassSettings();
  const theme = useGlassTheme();
  const Tag = (as ?? "span") as ElementType;
  const vars = effectiveEnabled
    ? resolveSurfaceStyle(preset, settings, theme, layer)
    : {};

  return (
    <Tag
      className={cx(
        styles.layer,
        styles[layer],
        !effectiveEnabled && styles.off,
        className,
      )}
      data-glass-surface={preset}
      data-glass-layer={layer}
      style={{ ...(vars as CSSProperties), ...style }}
    >
      {children}
    </Tag>
  );
}
