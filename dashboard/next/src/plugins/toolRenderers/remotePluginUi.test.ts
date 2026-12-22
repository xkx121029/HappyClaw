import { afterEach, describe, expect, it } from "vitest";
import { isBridgeAgentId, remotePluginUiUnavailable } from "./remotePluginUi";
import { clearToolPluginIndex, updateToolPluginIndex } from "./toolPluginIndex";
import type { PluginInfo } from "@/api/types";

const weather = {
  plugin_id: "weather",
  id: "weather",
  tools: [{ name: "get_weather" }],
} as PluginInfo;

afterEach(() => {
  clearToolPluginIndex();
});

describe("remotePluginUiUnavailable", () => {
  it("parses bridge agent ids", () => {
    expect(isBridgeAgentId("bridge:39CF56:FW1MED")).toBe(true);
    expect(isBridgeAgentId("bridge:onlyone")).toBe(false);
    expect(isBridgeAgentId("C10WX7")).toBe(false);
  });

  it("stays quiet until the local plugin list has loaded", () => {
    expect(
      remotePluginUiUnavailable({
        agentId: "bridge:39CF56:FW1MED",
        toolName: "get_weather",
        hasHappyClawUi: true,
      }),
    ).toBe(false);
  });

  it("annotates a cloud expert tool this machine has not installed", () => {
    updateToolPluginIndex([]);
    expect(
      remotePluginUiUnavailable({
        agentId: "bridge:39CF56:FW1MED",
        toolName: "get_weather",
        hasHappyClawUi: true,
      }),
    ).toBe(true);
  });

  it("keeps the real card path when the same plugin is installed locally", () => {
    updateToolPluginIndex([weather]);
    expect(
      remotePluginUiUnavailable({
        agentId: "bridge:39CF56:FW1MED",
        toolName: "get_weather",
        hasHappyClawUi: true,
      }),
    ).toBe(false);
  });

  it("does not annotate local experts", () => {
    updateToolPluginIndex([]);
    expect(
      remotePluginUiUnavailable({
        agentId: "C10WX7",
        toolName: "get_weather",
        hasHappyClawUi: true,
      }),
    ).toBe(false);
  });
});
