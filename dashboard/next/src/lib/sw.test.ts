import { afterEach, describe, expect, it, vi } from "vitest";
import { UPDATE_READY_EVENT, applyUpdate, hasPendingUpdate } from "./sw";

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("service worker lifecycle", () => {
  it("exposes a stable update-ready event name", () => {
    expect(UPDATE_READY_EVENT).toBe("hc:pwa-update-ready");
  });

  it("reports no pending update before registration", () => {
    expect(hasPendingUpdate()).toBe(false);
  });

  it("reloads the page once when no waiting worker exists", async () => {
    const reload = vi.fn();
    vi.stubGlobal("location", { href: "http://localhost/", reload });
    await applyUpdate();
    expect(reload).toHaveBeenCalledTimes(1);
  });
});
