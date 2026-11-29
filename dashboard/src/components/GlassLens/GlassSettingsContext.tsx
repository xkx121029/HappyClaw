/**
 * 玻璃设置的 React 上下文。
 *
 * 三层消费方：
 * - `GlassSettingsPanel`：读写设置；
 * - `GlassLens`：拿开关 / 后端偏好 / 解析后的材质；
 * - `GlassLayer` 与产品 CSS：通过根变量消费，不依赖 React 重渲染。
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from "react";
import type { ReactNode } from "react";

import type { GlassPreset } from "./presets";
import { readGlassTheme } from "./engine";
import {
  applyGlassDocument,
  createDefaultGlassSettings,
  GLASS_SETTINGS_KEY,
  normalizeGlassSettings,
  readGlassSettings,
  withPresetDefault,
  writeGlassSettings,
  type GlassPresetTuning,
  type GlassSettings,
} from "./settings";

export interface GlassSettingsContextValue {
  settings: GlassSettings;
  /** 实际生效的开关（叠加系统「减少透明度」偏好） */
  effectiveEnabled: boolean;
  update: (patch: Partial<GlassSettings>) => void;
  setTuning: (preset: GlassPreset, patch: Partial<GlassPresetTuning>) => void;
  resetPreset: (preset: GlassPreset) => void;
  reset: () => void;
}

const GlassSettingsContext = createContext<GlassSettingsContextValue | null>(
  null,
);

function readReducedTransparency(): boolean {
  if (typeof window === "undefined" || !window.matchMedia) return false;
  return window.matchMedia("(prefers-reduced-transparency: reduce)").matches;
}

/** 跟随 `<html data-theme>`；独立入口（预览页）也复用它。 */
export function useGlassTheme(): "light" | "dark" {
  const [theme, setTheme] = useState(readGlassTheme);
  useEffect(() => {
    setTheme(readGlassTheme());
    const observer = new MutationObserver(() => setTheme(readGlassTheme()));
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    return () => observer.disconnect();
  }, []);
  return theme;
}

export function GlassSettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<GlassSettings>(readGlassSettings);
  const [reduced, setReduced] = useState(readReducedTransparency);
  const theme = useGlassTheme();

  // 系统偏好变化时立刻降级，不改用户自己的开关值。
  useEffect(() => {
    if (typeof window === "undefined" || !window.matchMedia) return;
    const query = window.matchMedia("(prefers-reduced-transparency: reduce)");
    const onChange = () => setReduced(query.matches);
    query.addEventListener?.("change", onChange);
    return () => query.removeEventListener?.("change", onChange);
  }, []);

  // 设置或主题变化 → 重写根变量（CSS 玻璃无需重渲染）。
  useEffect(() => {
    applyGlassDocument(
      { ...settings, enabled: settings.enabled && !reduced },
      theme,
    );
  }, [settings, reduced, theme]);

  // 其他标签页改设置时同步过来。
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key !== GLASS_SETTINGS_KEY || !event.newValue) return;
      try {
        setSettings(normalizeGlassSettings(JSON.parse(event.newValue)));
      } catch {
        /* 坏数据保持当前值 */
      }
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);

  const commit = useCallback((next: GlassSettings) => {
    setSettings(next);
    writeGlassSettings(next);
  }, []);

  const update = useCallback(
    (patch: Partial<GlassSettings>) => {
      setSettings((prev) => {
        const next = normalizeGlassSettings({ ...prev, ...patch });
        writeGlassSettings(next);
        return next;
      });
    },
    [],
  );

  const setTuning = useCallback(
    (preset: GlassPreset, patch: Partial<GlassPresetTuning>) => {
      setSettings((prev) => {
        const next = normalizeGlassSettings({
          ...prev,
          tunings: {
            ...prev.tunings,
            [preset]: { ...prev.tunings[preset], ...patch },
          },
        });
        writeGlassSettings(next);
        return next;
      });
    },
    [],
  );

  const resetPreset = useCallback((preset: GlassPreset) => {
    setSettings((prev) => {
      const next = withPresetDefault(prev, preset);
      writeGlassSettings(next);
      return next;
    });
  }, []);

  const reset = useCallback(() => {
    commit(createDefaultGlassSettings());
  }, [commit]);

  const value = useMemo<GlassSettingsContextValue>(
    () => ({
      settings,
      effectiveEnabled: settings.enabled && !reduced,
      update,
      setTuning,
      resetPreset,
      reset,
    }),
    [settings, reduced, update, setTuning, resetPreset, reset],
  );

  return (
    <GlassSettingsContext.Provider value={value}>
      {children}
    </GlassSettingsContext.Provider>
  );
}

/** 没有 Provider 时回落到本机设置，避免独立入口（预览页）直接崩掉。 */
export function useGlassSettings(): GlassSettingsContextValue {
  const ctx = useContext(GlassSettingsContext);
  if (ctx) return ctx;
  const settings = readGlassSettings();
  return {
    settings,
    effectiveEnabled: settings.enabled,
    update: () => undefined,
    setTuning: () => undefined,
    resetPreset: () => undefined,
    reset: () => undefined,
  };
}
