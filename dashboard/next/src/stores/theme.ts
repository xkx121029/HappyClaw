import { createStore, readStorage, writeStorage } from "./createStore";

export type ThemePreference = "light" | "dark" | "system";
export type AccentName =
  | "rose"
  | "indigo"
  | "blue"
  | "teal"
  | "emerald"
  | "violet"
  | "amber"
  | "slate";
export type RadiusScale = "sharp" | "default" | "round";
export type FontScale = "compact" | "default" | "large";

export interface ThemeState {
  preference: ThemePreference;
  accent: AccentName;
  radius: RadiusScale;
  fontScale: FontScale;
}

export const ACCENTS: Array<{ value: AccentName; label: string; swatch: string }> = [
  { value: "rose", label: "玫瑰", swatch: "hsl(350 72% 62%)" },
  { value: "indigo", label: "靛蓝", swatch: "hsl(243 66% 61%)" },
  { value: "blue", label: "海蓝", swatch: "hsl(212 82% 56%)" },
  { value: "teal", label: "青碧", swatch: "hsl(174 62% 40%)" },
  { value: "emerald", label: "翡翠", swatch: "hsl(158 58% 40%)" },
  { value: "violet", label: "紫罗兰", swatch: "hsl(268 62% 62%)" },
  { value: "amber", label: "琥珀", swatch: "hsl(32 88% 50%)" },
  { value: "slate", label: "石墨", swatch: "hsl(220 12% 46%)" },
];

const STORAGE_KEY = "hc.theme";

const DEFAULTS: ThemeState = {
  preference: "system",
  accent: "rose",
  radius: "default",
  fontScale: "default",
};

function systemDark(): boolean {
  try {
    return window.matchMedia("(prefers-color-scheme: dark)").matches;
  } catch {
    return false;
  }
}

export function resolveMode(preference: ThemePreference): "light" | "dark" {
  if (preference === "system") return systemDark() ? "dark" : "light";
  return preference;
}

function apply(state: ThemeState): void {
  const root = document.documentElement;
  const mode = resolveMode(state.preference);
  root.setAttribute("data-theme", mode);
  root.setAttribute("data-accent", state.accent);
  if (state.radius === "default") root.removeAttribute("data-radius");
  else root.setAttribute("data-radius", state.radius);
  if (state.fontScale === "default") root.removeAttribute("data-font-scale");
  else root.setAttribute("data-font-scale", state.fontScale);

  const color = mode === "dark" ? "#0d0e11" : "#f5f6f8";
  for (const meta of document.querySelectorAll('meta[name="theme-color"]')) {
    meta.setAttribute("content", color);
    meta.removeAttribute("media");
  }
}

const initial = { ...DEFAULTS, ...readStorage<Partial<ThemeState>>(STORAGE_KEY, {}) };

export const themeStore = createStore<ThemeState>(initial);

export function initTheme(): void {
  apply(themeStore.get());
  writeStorage(STORAGE_KEY, themeStore.get());

  themeStore.subscribe(() => {
    const state = themeStore.get();
    apply(state);
    writeStorage(STORAGE_KEY, state);
  });

  try {
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    media.addEventListener("change", () => {
      if (themeStore.get().preference === "system") apply(themeStore.get());
    });
  } catch {
    /* older browsers: system preference simply does not live-update */
  }
}

export const themeActions = {
  setPreference(preference: ThemePreference) {
    themeStore.set((prev) => ({ ...prev, preference }));
  },
  toggle() {
    themeStore.set((prev) => ({
      ...prev,
      preference: resolveMode(prev.preference) === "dark" ? "light" : "dark",
    }));
  },
  setAccent(accent: AccentName) {
    themeStore.set((prev) => ({ ...prev, accent }));
  },
  setRadius(radius: RadiusScale) {
    themeStore.set((prev) => ({ ...prev, radius }));
  },
  setFontScale(fontScale: FontScale) {
    themeStore.set((prev) => ({ ...prev, fontScale }));
  },
  reset() {
    themeStore.set(DEFAULTS);
  },
};
