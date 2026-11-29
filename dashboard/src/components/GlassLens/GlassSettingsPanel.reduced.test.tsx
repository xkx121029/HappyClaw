import { render, screen } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";

import { GlassSettingsProvider } from "./GlassSettingsContext";
import { GlassSettingsPanel } from "./GlassSettingsPanel";
import { GLASS_SETTINGS_KEY } from "./settings";

// 系统「降低透明度」是静默降级：开关仍然是开，但渲染已经回退为实色。
// 面板必须把这件事说出来，否则用户只会看到「开关开着却没效果」。

const originalMatchMedia = window.matchMedia;
// jsdom 没有 canvas 实现，engine 探测会往控制台刷「Not implemented」。返回 null
// 即可让探测稳定落到 css 档，这里只关心开关与文案。
const originalGetContext = HTMLCanvasElement.prototype.getContext;

function mockReducedTransparency(reduce: boolean) {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    configurable: true,
    value: (query: string) => ({
      matches:
        reduce && query.includes("prefers-reduced-transparency"),
      media: query,
      onchange: null,
      addListener: () => {},
      removeListener: () => {},
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatchEvent: () => false,
    }),
  });
}

function renderPanel() {
  return render(
    <GlassSettingsProvider>
      <GlassSettingsPanel />
    </GlassSettingsProvider>,
  );
}

describe("GlassSettingsPanel — 降级说明", () => {
  beforeAll(() => {
    window.localStorage.clear();
    HTMLCanvasElement.prototype.getContext = (() =>
      null) as unknown as typeof originalGetContext;
  });

  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute("data-glass");
  });

  afterAll(() => {
    Object.defineProperty(window, "matchMedia", {
      writable: true,
      configurable: true,
      value: originalMatchMedia,
    });
    HTMLCanvasElement.prototype.getContext = originalGetContext;
  });

  it("系统要求降低透明度时给出说明，且文档开关回退为 off", async () => {
    mockReducedTransparency(true);
    renderPanel();
    expect(
      await screen.findByText(/系统已要求降低透明度/),
    ).toBeInTheDocument();
    expect(document.documentElement.dataset.glass).toBe("off");
  });

  it("正常状态下不显示说明，玻璃保持开启", async () => {
    mockReducedTransparency(false);
    renderPanel();
    // 等 provider 的 effect 写回文档变量后再断言。
    await screen.findByText("液态玻璃");
    expect(screen.queryByText(/系统已要求降低透明度/)).toBeNull();
    expect(document.documentElement.dataset.glass).toBe("on");
    expect(window.localStorage.getItem(GLASS_SETTINGS_KEY)).toBeNull();
  });
});
