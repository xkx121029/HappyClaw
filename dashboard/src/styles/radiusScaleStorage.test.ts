import { afterEach, describe, expect, it } from "vitest";
import {
  DEFAULT_RADIUS_CUSTOM,
  DEFAULT_RADIUS_SCALE,
  RADIUS_BASE_MD,
  RADIUS_CUSTOM_STORAGE_KEY,
  RADIUS_CUSTOM_MAX,
  RADIUS_CUSTOM_MIN,
  RADIUS_SCALE_STORAGE_KEY,
  RADIUS_SCALE_VALUE,
  applyRadiusScale,
  initRadiusScale,
  radiusFactorFor,
  readRadiusCustom,
  readRadiusScale,
  writeRadiusScale,
} from "./radiusScaleStorage";

afterEach(() => {
  localStorage.removeItem(RADIUS_SCALE_STORAGE_KEY);
  localStorage.removeItem(RADIUS_CUSTOM_STORAGE_KEY);
  document.documentElement.removeAttribute("data-radius-scale");
  document.documentElement.style.removeProperty("--fn-radius-custom-factor");
});

describe("radiusScaleStorage", () => {
  it("defaults to the standard scale", () => {
    expect(readRadiusScale()).toBe(DEFAULT_RADIUS_SCALE);
    expect(DEFAULT_RADIUS_SCALE).toBe("standard");
    expect(readRadiusCustom()).toBe(DEFAULT_RADIUS_CUSTOM);
  });

  it("falls back to standard for unknown stored values", () => {
    localStorage.setItem(RADIUS_SCALE_STORAGE_KEY, "square");
    expect(readRadiusScale()).toBe("standard");
  });

  it("persists the chosen scale", () => {
    writeRadiusScale("rounded");

    expect(localStorage.getItem(RADIUS_SCALE_STORAGE_KEY)).toBe("rounded");
    expect(readRadiusScale()).toBe("rounded");
    expect(document.documentElement.getAttribute("data-radius-scale")).toBe(
      "rounded",
    );
  });

  it("applies the stored scale on boot", () => {
    localStorage.setItem(RADIUS_SCALE_STORAGE_KEY, "compact");

    expect(initRadiusScale()).toBe("compact");
    expect(document.documentElement.getAttribute("data-radius-scale")).toBe(
      "compact",
    );
  });

  it("applyRadiusScale only touches the data attribute and the custom factor", () => {
    applyRadiusScale("rounded");
    expect(document.documentElement.dataset.radiusScale).toBe("rounded");
    // 非自定义档也要写入因子，切到自定义时才能立刻拿到上次的值。
    expect(
      document.documentElement.style.getPropertyValue(
        "--fn-radius-custom-factor",
      ),
    ).toBe(String(DEFAULT_RADIUS_CUSTOM / RADIUS_BASE_MD));
  });

  it("keeps the standard multiplier at 1 so antd stays untouched by default", () => {
    expect(RADIUS_SCALE_VALUE.standard).toBe(1);
    expect(RADIUS_SCALE_VALUE.compact).toBeLessThan(1);
    expect(RADIUS_SCALE_VALUE.rounded).toBeGreaterThan(1);
  });

  it("derives the custom factor from the chosen md px value", () => {
    expect(radiusFactorFor("custom", 12)).toBeCloseTo(12 / RADIUS_BASE_MD, 6);
    expect(radiusFactorFor("custom", 4)).toBeCloseTo(0.5, 6);
    // 档位模式忽略自定义值，确保切档后立刻回到该档的固定比例。
    expect(radiusFactorFor("rounded", 4)).toBe(1.4);
  });

  it("clamps the custom radius into the slider range and persists it", () => {
    writeRadiusScale("custom", 999);
    expect(readRadiusCustom()).toBe(RADIUS_CUSTOM_MAX);
    expect(localStorage.getItem(RADIUS_CUSTOM_STORAGE_KEY)).toBe(
      String(RADIUS_CUSTOM_MAX),
    );

    writeRadiusScale("custom", -5);
    expect(readRadiusCustom()).toBe(RADIUS_CUSTOM_MIN);

    writeRadiusScale("custom", 14);
    expect(document.documentElement.dataset.radiusScale).toBe("custom");
    expect(
      document.documentElement.style.getPropertyValue(
        "--fn-radius-custom-factor",
      ),
    ).toBe(String(14 / RADIUS_BASE_MD));
  });
});
