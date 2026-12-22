import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PluginInfo } from "@/api/types";

vi.mock("@/api/client", () => ({
  getApiUrl: (path: string) => path,
  getAuthToken: () => "test-token",
}));
vi.mock("./host", () => ({
  createPluginUiHost: vi.fn((pluginId: string) => ({ pluginId })),
}));
vi.mock("./registry", () => ({
  unregisterPluginRenderers: vi.fn(),
}));
vi.mock("../surfaces/registry", () => ({
  unregisterPluginSurfaces: vi.fn(),
}));
vi.mock("../pages/registry", () => ({
  unregisterPluginPages: vi.fn(),
}));

import {
  isPluginUiLoaded,
  loadInstalledPluginUis,
  reloadPluginToolUis,
  resetPluginUiLoader,
} from "./loader";
import { unregisterPluginRenderers } from "./registry";
import { unregisterPluginSurfaces } from "../surfaces/registry";
import { unregisterPluginPages } from "../pages/registry";

const plugin = (id: string, overrides: Partial<PluginInfo> = {}): PluginInfo => ({
  plugin_id: id,
  id,
  ui: { entry: "ui/dist/index.js", manifest: "ui/dist/manifest.json" },
  ...overrides,
});

let currentSource = "export function setup() {}";
const createObjectURL = vi.fn(() => {
  const encoded = Buffer.from(currentSource, "utf8").toString("base64");
  return `data:text/javascript;base64,${encoded}`;
});
const revokeObjectURL = vi.fn();
const sources: Record<string, string> = {};

beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string) => {
      const id = decodeURIComponent(String(url).split("/")[2] ?? "");
      currentSource = sources[id] ?? "export function setup() {}";
      return { ok: true, text: async () => currentSource };
    }),
  );
  Object.defineProperty(URL, "createObjectURL", {
    configurable: true,
    writable: true,
    value: createObjectURL,
  });
  Object.defineProperty(URL, "revokeObjectURL", {
    configurable: true,
    writable: true,
    value: revokeObjectURL,
  });
});

afterEach(() => {
  resetPluginUiLoader();
  vi.unstubAllGlobals();
  for (const key of Object.keys(sources)) delete sources[key];
});

describe("plugin UI loader lifecycle", () => {
  it("calls the setup cleanup and drops every registration on reset", async () => {
    sources.cleanup = [
      "export function setup(host) {",
      "  if (!host.pluginId) throw new Error('missing host');",
      "  globalThis.__pluginCleanupCalled = false;",
      "  return () => { globalThis.__pluginCleanupCalled = true; };",
      "}",
    ].join("\n");

    await loadInstalledPluginUis([plugin("cleanup")]);
    expect(isPluginUiLoaded("cleanup")).toBe(true);
    expect(createObjectURL).toHaveBeenCalledTimes(1);

    resetPluginUiLoader();

    expect((globalThis as Record<string, unknown>).__pluginCleanupCalled).toBe(true);
    expect(unregisterPluginRenderers).toHaveBeenCalledWith("cleanup");
    expect(unregisterPluginSurfaces).toHaveBeenCalledWith("cleanup");
    expect(unregisterPluginPages).toHaveBeenCalledWith("cleanup");
    expect(revokeObjectURL).toHaveBeenCalledTimes(1);
    expect(isPluginUiLoaded("cleanup")).toBe(false);
    delete (globalThis as Record<string, unknown>).__pluginCleanupCalled;
  });

  it("does not register a failed setup as loaded and clears its surfaces", async () => {
    sources.broken = [
      "export function setup() {",
      "  globalThis.__brokenSetupCalled = true;",
      "  throw new Error('boom');",
      "}",
    ].join("\n");
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});

    await loadInstalledPluginUis([plugin("broken")]);

    expect((globalThis as Record<string, unknown>).__brokenSetupCalled).toBe(true);
    expect(isPluginUiLoaded("broken")).toBe(false);
    expect(unregisterPluginSurfaces).toHaveBeenCalledWith("broken");
    expect(unregisterPluginPages).toHaveBeenCalledWith("broken");
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
    delete (globalThis as Record<string, unknown>).__brokenSetupCalled;
  });

  it("skips disabled, errored and UI-less plugins", async () => {
    await loadInstalledPluginUis([
      plugin("disabled", { enabled: false }),
      plugin("errored", { error: "load failed" }),
      { plugin_id: "backend-only" },
    ]);
    expect(fetch).not.toHaveBeenCalled();
    expect(isPluginUiLoaded("disabled")).toBe(false);
  });

  it("loads each plugin once and re-fetches on reload", async () => {
    await loadInstalledPluginUis([plugin("once")]);
    await loadInstalledPluginUis([plugin("once")]);
    expect(fetch).toHaveBeenCalledTimes(1);

    await reloadPluginToolUis([plugin("once")]);
    expect(fetch).toHaveBeenCalledTimes(2);
    expect(revokeObjectURL).toHaveBeenCalledTimes(1);
  });
});
