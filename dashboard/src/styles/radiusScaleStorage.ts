/**
 * 圆角（紧凑 / 标准 / 圆润 / 自定义）。
 *
 * 全站只有一个圆角来源：`--fn-radius-factor` 乘以基准值。
 *   - 档位（紧凑 / 标准 / 圆润）→ 固定倍率；
 *   - 自定义 → 用「md 档像素值」反推倍率。
 * 因此 `--fn-radius-*`、移动端 `--m-radius-*`、antd 的 borderRadius
 * 全部由同一个倍率驱动，不会出现两套圆角各走各的。
 */

export type RadiusScale = "compact" | "standard" | "rounded" | "custom";

export const RADIUS_SCALE_STORAGE_KEY = "happyclaw:radius-scale";
export const RADIUS_CUSTOM_STORAGE_KEY = "happyclaw:radius-custom";
export const DEFAULT_RADIUS_SCALE: RadiusScale = "standard";

export const RADIUS_SCALES: RadiusScale[] = [
  "compact",
  "standard",
  "rounded",
  "custom",
];

/** 自定义圆角的锚点：md 档的像素值（标准档也是 8）。 */
export const RADIUS_BASE_MD = 8;
export const RADIUS_CUSTOM_MIN = 2;
export const RADIUS_CUSTOM_MAX = 24;
export const DEFAULT_RADIUS_CUSTOM = RADIUS_BASE_MD;

/** 档位 → 倍率。CSS 与 antd 共用同一份倍率，避免两套圆角漂移。 */
export const RADIUS_SCALE_VALUE: Record<RadiusScale, number> = {
  compact: 0.72,
  standard: 1,
  rounded: 1.4,
  // 占位：自定义的真实倍率由 `radiusFactorFor()` 依用户像素值算。
  custom: 1,
};

export function isRadiusScale(value: unknown): value is RadiusScale {
  return (
    typeof value === "string" && (RADIUS_SCALES as string[]).includes(value)
  );
}

export function clampRadiusCustom(px: number): number {
  if (!Number.isFinite(px)) return DEFAULT_RADIUS_CUSTOM;
  return Math.min(RADIUS_CUSTOM_MAX, Math.max(RADIUS_CUSTOM_MIN, px));
}

/** 当前档位真正生效的倍率；自定义档按用户像素值反推。 */
export function radiusFactorFor(
  scale: RadiusScale,
  customPx: number = DEFAULT_RADIUS_CUSTOM,
): number {
  if (scale !== "custom") return RADIUS_SCALE_VALUE[scale];
  return clampRadiusCustom(customPx) / RADIUS_BASE_MD;
}

/** 读取本机圆角档位；非法或未设置时回退到标准。 */
export function readRadiusScale(): RadiusScale {
  try {
    const raw = localStorage.getItem(RADIUS_SCALE_STORAGE_KEY);
    return isRadiusScale(raw) ? raw : DEFAULT_RADIUS_SCALE;
  } catch {
    return DEFAULT_RADIUS_SCALE;
  }
}

/** 读取自定义圆角像素值（md 档）。 */
export function readRadiusCustom(): number {
  try {
    const raw = localStorage.getItem(RADIUS_CUSTOM_STORAGE_KEY);
    const parsed = raw === null ? NaN : Number(raw);
    return Number.isFinite(parsed)
      ? clampRadiusCustom(parsed)
      : DEFAULT_RADIUS_CUSTOM;
  } catch {
    return DEFAULT_RADIUS_CUSTOM;
  }
}

/**
 * 把档位写到 `html[data-radius-scale]`，并把自定义倍率写到
 * `--fn-radius-custom-factor`（CSS 里 `custom` 档引用它）。
 */
export function applyRadiusScale(
  scale: RadiusScale,
  customPx: number = readRadiusCustom(),
): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  root.setAttribute("data-radius-scale", scale);
  root.style.setProperty(
    "--fn-radius-custom-factor",
    String(clampRadiusCustom(customPx) / RADIUS_BASE_MD),
  );
}

/** 持久化并立即应用。 */
export function writeRadiusScale(
  scale: RadiusScale,
  customPx: number = readRadiusCustom(),
): void {
  applyRadiusScale(scale, customPx);
  try {
    localStorage.setItem(RADIUS_SCALE_STORAGE_KEY, scale);
    localStorage.setItem(
      RADIUS_CUSTOM_STORAGE_KEY,
      String(clampRadiusCustom(customPx)),
    );
  } catch {
    // localStorage 不可用：本次仍已生效，只是刷新后回退
  }
}

/** 应用启动时读取并应用一次，保证刷新后档位仍生效。 */
export function initRadiusScale(): RadiusScale {
  const scale = readRadiusScale();
  applyRadiusScale(scale, readRadiusCustom());
  return scale;
}
