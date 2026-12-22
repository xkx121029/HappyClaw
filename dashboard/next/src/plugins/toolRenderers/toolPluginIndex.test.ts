import { afterEach, describe, expect, it, vi } from "vitest";
import {
  clearToolPluginIndex,
  getToolPluginIndexVersion,
  isToolPluginIndexReady,
  lookupPluginIdForTool,
  subscribeToolPluginIndex,
  updateToolPluginIndex,
} from "./toolPluginIndex";
import type { PluginInfo } from "@/api/types";

afterEach(() => clearToolPluginIndex());

describe("tool plugin index", () => {
  it("maps tool names to plugin ids", () => {
    updateToolPluginIndex([
      { plugin_id: "p1", tools: [{ name: "alpha" }] },
      { plugin_id: "p2", tools: [{ name: "beta" }] },
    ] as PluginInfo[]);
    expect(lookupPluginIdForTool("alpha")).toBe("p1");
    expect(lookupPluginIdForTool("beta")).toBe("p2");
    expect(lookupPluginIdForTool("missing")).toBeNull();
    expect(isToolPluginIndexReady()).toBe(true);
  });

  it("skips errored plugins and tools without names", () => {
    updateToolPluginIndex([
      { plugin_id: "bad", error: "boom", tools: [{ name: "alpha" }] },
      { plugin_id: "p2", tools: [{ name: "" }] },
    ] as unknown as PluginInfo[]);
    expect(lookupPluginIdForTool("alpha")).toBeNull();
  });

  it("bumps a version and notifies subscribers on updates", () => {
    const listener = vi.fn();
    const unsubscribe = subscribeToolPluginIndex(listener);
    const before = getToolPluginIndexVersion();
    updateToolPluginIndex([]);
    expect(getToolPluginIndexVersion()).toBe(before + 1);
    expect(listener).toHaveBeenCalledTimes(1);
    unsubscribe();
    updateToolPluginIndex([]);
    expect(listener).toHaveBeenCalledTimes(1);
  });

  it("resets readiness on clear", () => {
    updateToolPluginIndex([]);
    clearToolPluginIndex();
    expect(isToolPluginIndexReady()).toBe(false);
    expect(lookupPluginIdForTool("alpha")).toBeNull();
  });
});
