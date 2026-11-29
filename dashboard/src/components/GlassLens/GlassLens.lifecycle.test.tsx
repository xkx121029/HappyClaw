import { render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// 库本体是导入即执行的 IIFE，会去碰 WebGL/画布；单测只关心「我们怎么调它」，
// 因此把模块换成空壳，再由 window.liquidGL 提供可观测的假实现。
vi.mock("../../vendor/liquidgl/liquidGL.js", () => ({}));

import type { GlassPreset } from "./presets";
import { GLASS_RESOLUTION, GLASS_Z_INDEX } from "./presets";
import { GlassLens } from "./index";
import {
  createDefaultGlassSettings,
  GLASS_SETTINGS_KEY,
  writeGlassSettings,
} from "./settings";

type LiquidCall = {
  engine: string;
  snapshot: string;
  target: string;
  resolution: number;
  zIndex: number;
  content: boolean;
};

let lens: {
  renderer: object | null;
  setTint: ReturnType<typeof vi.fn>;
  destroy: ReturnType<typeof vi.fn>;
};
let api: ReturnType<typeof vi.fn>;
let originalGetContext: typeof HTMLCanvasElement.prototype.getContext;

function useSettings(patch: Parameters<typeof writeGlassSettings>[0]): void {
  writeGlassSettings(patch);
}

function renderLens(
  preset: GlassPreset = "card",
  extra?: { disabled?: boolean },
) {
  return render(
    <GlassLens preset={preset} disabled={extra?.disabled}>
      <button type="button">ok</button>
    </GlassLens>,
  );
}

function lastCall(): LiquidCall {
  return api.mock.calls[api.mock.calls.length - 1][0] as LiquidCall;
}

describe("GlassLens — 液体玻璃生命周期", () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute("data-theme");
    lens = { renderer: {}, setTint: vi.fn(), destroy: vi.fn() };
    api = vi.fn(() => lens);
    (window as unknown as { liquidGL?: unknown }).liquidGL = api;
    // jsdom 不做布局，透镜挂载前会一直等一个非零尺寸。
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      width: 320,
      height: 180,
      top: 0,
      left: 0,
      right: 320,
      bottom: 180,
      x: 0,
      y: 0,
      toJSON: () => ({}),
    } as DOMRect);
    originalGetContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = (() =>
      null) as unknown as typeof originalGetContext;
  });

  afterEach(() => {
    vi.restoreAllMocks();
    HTMLCanvasElement.prototype.getContext = originalGetContext;
    delete (window as unknown as { liquidGL?: unknown }).liquidGL;
    window.localStorage.clear();
  });

  it("多个透镜共用同一套画布常量，且不镜像内容", async () => {
    renderLens("card");
    renderLens("toolbar");
    await waitFor(() => expect(api).toHaveBeenCalledTimes(2));

    for (const [opts] of api.mock.calls as [LiquidCall][]) {
      expect(opts.content).toBe(false);
      expect(opts.snapshot).toBe("body");
      expect(opts.zIndex).toBe(GLASS_Z_INDEX);
      expect(opts.resolution).toBe(GLASS_RESOLUTION);
    }
    expect(lastCall().target).toMatch(/^#glass-lens-\d+$/);
  });

  it("组件 disabled 时不挂液体玻璃，也不残留透镜", async () => {
    renderLens("card", { disabled: true });
    await waitFor(() =>
      expect(document.querySelector("[data-glass-preset]")).not.toBeNull(),
    );
    expect(api).not.toHaveBeenCalled();
  });

  it("用户选择 CSS 后端时只画叠层，不建画布", async () => {
    useSettings({ ...createDefaultGlassSettings(), engine: "css" });
    const { container } = renderLens("modal");
    await waitFor(() =>
      expect(
        container.firstElementChild?.getAttribute("data-glass-preset"),
      ).toBe("modal"),
    );
    expect(api).not.toHaveBeenCalled();

    const el = container.firstElementChild as HTMLElement;
    expect(el.style.getPropertyValue("--hc-layer-tint")).not.toBe("");
    expect(el.style.getPropertyValue("--hc-layer-blur")).not.toBe("");
  });

  it("卸载时销毁透镜，避免画布常驻", async () => {
    const { unmount } = renderLens("drawer");
    await waitFor(() => expect(api).toHaveBeenCalledTimes(1));
    unmount();
    expect(lens.destroy).toHaveBeenCalledTimes(1);
  });

  it("主题切换只重设染色，不重建透镜", async () => {
    const { rerender } = render(
      <GlassLens preset="sheet" theme="light">
        <span>ok</span>
      </GlassLens>,
    );
    await waitFor(() => expect(api).toHaveBeenCalledTimes(1));
    const firstTint = api.mock.calls[0][0].tint as string;

    rerender(
      <GlassLens preset="sheet" theme="dark">
        <span>ok</span>
      </GlassLens>,
    );
    await waitFor(() => expect(lens.setTint).toHaveBeenCalled());
    expect(api).toHaveBeenCalledTimes(1);
    expect(lens.setTint.mock.calls[0][0]).not.toBe(firstTint);
  });

  it("全局开关关闭后不挂透镜", async () => {
    useSettings({ ...createDefaultGlassSettings(), enabled: false });
    renderLens("card");
    await waitFor(() =>
      expect(document.querySelector("[data-glass-preset]")).not.toBeNull(),
    );
    expect(api).not.toHaveBeenCalled();
    expect(window.localStorage.getItem(GLASS_SETTINGS_KEY)).not.toBeNull();
  });
});
