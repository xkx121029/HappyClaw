import { beforeEach, describe, expect, it } from "vitest";
import { GLASS_PRESETS, tintAlpha } from "./presets";
import {
  GLASS_PRESET_ORDER,
  GLASS_SETTINGS_EVENT,
  GLASS_SETTINGS_KEY,
  alphaForTheme,
  applyGlassDocument,
  createDefaultGlassSettings,
  isDefaultGlassSettings,
  normalizeGlassSettings,
  presetTuning,
  readGlassSettings,
  resolveMaterial,
  resolveSurfaceStyle,
  withPresetDefault,
  writeGlassSettings,
  type GlassSettings,
} from "./settings";

// 玻璃设置层是二期的「用户可调参数」入口，坏数据回落、深色换算、降级开关
// 任何一处回归都会直接表现为「滑杆没反应」或「深色变实心板」，这里用纯函数
// 断言把这几条不变量钉住，不依赖后端与浏览器。

function rgbaAlpha(value: string): number {
  const match = /rgba?\([^)]*,\s*([\d.]+)\s*\)/.exec(value);
  return match ? Number(match[1]) : 1;
}

describe("glass settings — 默认值与档位表", () => {
  it("默认开启、自动后端、倍率 1，且 12 档都有完整参数", () => {
    const settings = createDefaultGlassSettings();
    expect(settings.enabled).toBe(true);
    expect(settings.engine).toBe("auto");
    expect(settings.tintScale).toBe(1);
    expect(settings.frostScale).toBe(1);
    for (const preset of GLASS_PRESET_ORDER) {
      const tuning = presetTuning(settings, preset);
      expect(tuning.alpha).toBeCloseTo(
        tintAlpha(GLASS_PRESETS[preset].material.tintLight),
        6,
      );
      expect(tuning.frost).toBe(GLASS_PRESETS[preset].material.frost);
      expect(tuning.refraction).toBe(GLASS_PRESETS[preset].material.refraction);
      expect(tuning.bevel).toBe(GLASS_PRESETS[preset].material.bevelDepth);
    }
  });

  it("未改过任何参数时判定为默认态", () => {
    expect(isDefaultGlassSettings(createDefaultGlassSettings())).toBe(true);
  });

  it("改全局倍率或单档参数后不再算默认态", () => {
    const scaled = { ...createDefaultGlassSettings(), tintScale: 1.2 };
    expect(isDefaultGlassSettings(scaled)).toBe(false);

    const tuned = createDefaultGlassSettings();
    tuned.tunings.card = { ...tuned.tunings.card, frost: 3 };
    expect(isDefaultGlassSettings(tuned)).toBe(false);
  });

  it("单档恢复默认只影响该档位", () => {
    const settings = createDefaultGlassSettings();
    settings.tunings.card = { alpha: 0.05, frost: 31 };
    const next = withPresetDefault(settings, "card");
    expect(presetTuning(next, "card").alpha).toBeCloseTo(
      tintAlpha(GLASS_PRESETS.card.material.tintLight),
      6,
    );
    expect(presetTuning(next, "card").frost).toBe(
      GLASS_PRESETS.card.material.frost,
    );
    // 其它档位保持用户值（这里没有改，仍应等于默认）
    expect(presetTuning(next, "modal").alpha).toBeCloseTo(
      presetTuning(createDefaultGlassSettings(), "modal").alpha,
      6,
    );
  });
});

describe("glass settings — 容错解析", () => {
  it("空值 / 非对象 / 坏字段一律回落默认，不抛错", () => {
    expect(normalizeGlassSettings(null)).toEqual(createDefaultGlassSettings());
    expect(normalizeGlassSettings("nope")).toEqual(
      createDefaultGlassSettings(),
    );
    const broken = normalizeGlassSettings({
      enabled: "yes",
      engine: "vulkan",
      tintScale: "loud",
      frostScale: null,
      tunings: 42,
    });
    expect(broken.enabled).toBe(true);
    expect(broken.engine).toBe("auto");
    expect(broken.tintScale).toBe(1);
    expect(broken.frostScale).toBe(1);
    expect(presetTuning(broken, "card").alpha).toBeCloseTo(
      tintAlpha(GLASS_PRESETS.card.material.tintLight),
      6,
    );
  });

  it("合法但越界的数值被收敛到面板滑杆区间", () => {
    const settings = normalizeGlassSettings({
      tintScale: 99,
      frostScale: 0.1,
      tunings: {
        card: { alpha: -2, frost: 100, refraction: 1, bevel: 9 },
        send: { alpha: 0.4 },
      },
    });
    expect(settings.tintScale).toBe(1.5);
    expect(settings.frostScale).toBe(0.5);
    expect(settings.tunings.card).toEqual({
      alpha: 0,
      frost: 32,
      refraction: 0.12,
      bevel: 0.4,
    });
    // 只覆盖了一个字段时，其余字段仍取默认档位
    expect(settings.tunings.send?.alpha).toBe(0.4);
    expect(settings.tunings.send?.frost).toBe(
      GLASS_PRESETS.send.material.frost,
    );
  });

  it("引擎偏好只接受已知值", () => {
    expect(normalizeGlassSettings({ engine: "css" }).engine).toBe("css");
    expect(normalizeGlassSettings({ engine: "webgpu" }).engine).toBe("webgpu");
    expect(normalizeGlassSettings({ engine: "vulkan" }).engine).toBe("auto");
  });
});

describe("glass settings — 深色换算与倍率", () => {
  it("浅色原样返回，深色按该档位 dark/light 真实比例换算", () => {
    expect(alphaForTheme("card", 0.4, "light")).toBe(0.4);
    const light = tintAlpha(GLASS_PRESETS.card.material.tintLight);
    const dark = tintAlpha(GLASS_PRESETS.card.material.tintDark);
    expect(alphaForTheme("card", 0.4, "dark")).toBeCloseTo(
      0.4 * (dark / light),
      6,
    );
    // 深色必须更淡，否则会退化成实心板
    expect(alphaForTheme("modal", 0.55, "dark")).toBeLessThan(0.55);
  });

  it("resolveMaterial 叠加全局倍率并收敛上限", () => {
    const settings: GlassSettings = {
      ...createDefaultGlassSettings(),
      tintScale: 1.5,
      frostScale: 2,
    };
    settings.tunings.card = { ...settings.tunings.card, alpha: 0.2, frost: 10 };
    const material = resolveMaterial("card", settings, "light");
    expect(tintAlpha(material.tintLight)).toBeCloseTo(0.3, 6);
    expect(material.frost).toBe(20);
    // 深色同样吃倍率，但比浅色更淡
    expect(tintAlpha(material.tintDark)).toBeLessThan(
      tintAlpha(material.tintLight),
    );
  });

  it("CSS 玻璃子层比底色层更淡、更亮", () => {
    const settings = createDefaultGlassSettings();
    const base = resolveSurfaceStyle("card", settings, "light", "base");
    const icon = resolveSurfaceStyle("card", settings, "light", "icon");
    expect(rgbaAlpha(icon["--hc-layer-tint"])).toBeLessThan(
      rgbaAlpha(base["--hc-layer-tint"]),
    );
    expect(Number.parseFloat(icon["--hc-layer-blur"])).toBeGreaterThan(
      Number.parseFloat(base["--hc-layer-blur"]),
    );
  });
});

describe("glass settings — 本地持久化与文档同步", () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute("data-glass");
    document.documentElement.removeAttribute("data-glass-engine");
  });

  it("没有存储时读默认值，坏 JSON 也不抛错", () => {
    expect(readGlassSettings()).toEqual(createDefaultGlassSettings());
    window.localStorage.setItem(GLASS_SETTINGS_KEY, "{not json");
    expect(readGlassSettings()).toEqual(createDefaultGlassSettings());
  });

  it("写入后立刻写进文档并广播事件", () => {
    const events: GlassSettings[] = [];
    const listener = (event: Event) => {
      events.push((event as CustomEvent<GlassSettings>).detail);
    };
    window.addEventListener(GLASS_SETTINGS_EVENT, listener);
    const settings = { ...createDefaultGlassSettings(), tintScale: 1.3 };
    writeGlassSettings(settings);
    window.removeEventListener(GLASS_SETTINGS_EVENT, listener);

    expect(
      JSON.parse(window.localStorage.getItem(GLASS_SETTINGS_KEY) ?? "{}"),
    ).toMatchObject({ tintScale: 1.3 });
    expect(events).toHaveLength(1);
    expect(document.documentElement.dataset.glass).toBe("on");
    expect(readGlassSettings().tintScale).toBe(1.3);
  });

  it("broadcast: false 时不广播（用于静默同步）", () => {
    const listener = () => {
      throw new Error("不应该收到事件");
    };
    window.addEventListener(GLASS_SETTINGS_EVENT, listener);
    writeGlassSettings(createDefaultGlassSettings(), { broadcast: false });
    window.removeEventListener(GLASS_SETTINGS_EVENT, listener);
  });

  it("applyGlassDocument 为 12 档写入 CSS 变量，关闭时只改开关不改数值", () => {
    const settings = createDefaultGlassSettings();
    applyGlassDocument(settings, "dark");
    expect(document.documentElement.dataset.glass).toBe("on");
    expect(document.documentElement.dataset.glassEngine).toBe("auto");
    for (const preset of GLASS_PRESET_ORDER) {
      const tint = document.documentElement.style.getPropertyValue(
        `--hc-g-${preset}-tint`,
      );
      const blur = document.documentElement.style.getPropertyValue(
        `--hc-g-${preset}-blur`,
      );
      expect(tint).toMatch(/^rgba?\(/);
      expect(blur).toMatch(/px$/);
    }

    applyGlassDocument({ ...settings, enabled: false }, "light");
    expect(document.documentElement.dataset.glass).toBe("off");
    expect(
      document.documentElement.style.getPropertyValue("--hc-g-card-tint"),
    ).toMatch(/^rgba?\(/);
  });

  it("玻璃背景：默认纯色，切换后写入 data-glass-scene 与明暗两套渐变", () => {
    const defaults = createDefaultGlassSettings();
    expect(defaults.background).toBe("plain");

    applyGlassDocument(defaults, "light");
    // plain 时不能留 data-glass-scene，否则 CSS 的 [data-glass-scene] 会命中。
    expect(document.documentElement.dataset.glassScene).toBeUndefined();
    expect(
      document.documentElement.style.getPropertyValue("--hc-scene-light"),
    ).toBe("none");

    applyGlassDocument({ ...defaults, background: "ocean" }, "light");
    expect(document.documentElement.dataset.glassScene).toBe("ocean");
    const light =
      document.documentElement.style.getPropertyValue("--hc-scene-light");
    const dark =
      document.documentElement.style.getPropertyValue("--hc-scene-dark");
    expect(light).toContain("radial-gradient");
    expect(dark).toContain("radial-gradient");
    // 深色版本必须更淡，否则深色下面会糊成一片亮色。
    expect(dark).not.toBe(light);

    // 关闭玻璃时场景要跟着关掉，避免留下没有玻璃的彩色背景。
    applyGlassDocument(
      { ...createDefaultGlassSettings(), background: "ocean", enabled: false },
      "light",
    );
    expect(document.documentElement.dataset.glassScene).toBeUndefined();
  });

  it("玻璃背景：未知取值回落纯色，不抛错", () => {
    const parsed = normalizeGlassSettings({ background: "nope" });
    expect(parsed.background).toBe("plain");
    expect(normalizeGlassSettings({ background: "grove" }).background).toBe(
      "grove",
    );
  });

  it("改背景后不再算默认态", () => {
    expect(
      isDefaultGlassSettings({
        ...createDefaultGlassSettings(),
        background: "sunset",
      }),
    ).toBe(false);
  });
});
