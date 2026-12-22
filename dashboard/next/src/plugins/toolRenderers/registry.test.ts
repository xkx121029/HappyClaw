import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ComponentType } from "react";
import {
  clearToolRenderers,
  getToolRendererVersion,
  listRegisteredRenderers,
  registerToolRenderer,
  resolveToolRenderer,
  subscribeToolRenderers,
  unregisterPluginRenderers,
} from "./registry";
import { parseHappyClawToolOutput } from "./parseToolOutput";
import type { ToolRenderProps } from "./types";

const Demo: ComponentType<ToolRenderProps> = () => null;

function register(pluginId: string, id: string, tools: string[]) {
  registerToolRenderer({ pluginId, id, tools, component: Demo });
}

beforeEach(() => {
  clearToolRenderers();
});

describe("tool renderer registry", () => {
  it("registers renderers and bumps the version", () => {
    const before = getToolRendererVersion();
    register("alpha", "card", ["alpha_tool"]);
    expect(getToolRendererVersion()).toBeGreaterThan(before);
    expect(listRegisteredRenderers()).toHaveLength(1);
  });

  it("resolves by tool name", () => {
    register("alpha", "card", ["alpha_tool"]);
    const hit = resolveToolRenderer({
      toolName: "alpha_tool",
      parsed: parseHappyClawToolOutput(null),
    });
    expect(hit?.pluginId).toBe("alpha");
    expect(hit?.id).toBe("card");
  });

  it("resolves by happyclaw_ui renderer hint with a plugin id", () => {
    register("alpha", "card", []);
    register("beta", "card", []);
    const parsed = parseHappyClawToolOutput({ happyclaw_ui: { renderer: "card" } });
    const hit = resolveToolRenderer({ pluginId: "beta", parsed });
    expect(hit?.pluginId).toBe("beta");
  });

  it("falls back to any matching renderer id without a plugin id", () => {
    register("alpha", "card", []);
    const hit = resolveToolRenderer({ parsed: parseHappyClawToolOutput({ happyclaw_ui: { renderer: "card" } }) });
    expect(hit?.pluginId).toBe("alpha");
  });

  it("prefers the renderer hint over the tool name", () => {
    register("alpha", "hint_card", []);
    register("beta", "name_card", ["some_tool"]);
    const hit = resolveToolRenderer({
      toolName: "some_tool",
      pluginId: "alpha",
      parsed: parseHappyClawToolOutput({ happyclaw_ui: { renderer: "hint_card" } }),
    });
    expect(hit?.id).toBe("hint_card");
  });

  it("returns null when nothing matches", () => {
    register("alpha", "card", ["alpha_tool"]);
    expect(
      resolveToolRenderer({ toolName: "unknown", parsed: parseHappyClawToolOutput(null) }),
    ).toBeNull();
  });

  it("removes every renderer owned by one plugin", () => {
    register("alpha", "one", ["a1"]);
    register("alpha", "two", ["a2"]);
    register("beta", "three", ["b1"]);
    unregisterPluginRenderers("alpha");
    expect(listRegisteredRenderers().map((r) => r.id)).toEqual(["three"]);
    expect(
      resolveToolRenderer({ toolName: "a1", parsed: parseHappyClawToolOutput(null) }),
    ).toBeNull();
  });

  it("notifies subscribers and allows unsubscribe", () => {
    const listener = vi.fn();
    const unsubscribe = subscribeToolRenderers(listener);
    register("alpha", "card", []);
    expect(listener).toHaveBeenCalledTimes(1);
    unsubscribe();
    register("alpha", "second", []);
    expect(listener).toHaveBeenCalledTimes(1);
  });

  it("clear removes all registrations", () => {
    register("alpha", "one", ["a1"]);
    clearToolRenderers();
    expect(listRegisteredRenderers()).toEqual([]);
  });
});
