import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createPluginUiHost,
  setPluginUiDockHandlers,
  setPluginUiToolContext,
  setPluginUiToolResultPatcher,
} from "./host";
import { clearToolRenderers, resolveToolRenderer } from "./registry";
import { parseHappyClawToolOutput } from "./parseToolOutput";
import { unregisterPluginSurfaces } from "../surfaces/registry";
import { unregisterPluginPages } from "../pages/registry";

afterEach(() => {
  clearToolRenderers();
  unregisterPluginSurfaces("host-test");
  unregisterPluginPages("host-test");
  setPluginUiToolContext({ agentId: null, threadId: null });
  setPluginUiDockHandlers({});
  setPluginUiToolResultPatcher(null);
});

describe("plugin UI host", () => {
  it("exposes the declared API version and supports known slots", () => {
    const host = createPluginUiHost("host-test");
    expect(host.apiVersion).toBeGreaterThanOrEqual(1);
    expect(host.surfaces.supports("home.sidebar")).toBe(true);
    expect(host.surfaces.supports("not.a.slot")).toBe(false);
  });

  it("registers renderers under the calling plugin id", () => {
    const host = createPluginUiHost("host-test");
    const Component = () => null;
    host.registerRenderer({ id: "card", tools: ["demo_tool"], component: Component });
    expect(
      resolveToolRenderer({
        toolName: "demo_tool",
        parsed: parseHappyClawToolOutput(null),
      })?.id,
    ).toBe("card");
  });

  it("merges tool context set by the chat page", () => {
    setPluginUiToolContext({ agentId: "a1", threadId: "t1" });
    const host = createPluginUiHost("host-test");
    expect(host.getToolContext()).toMatchObject({ agentId: "a1", threadId: "t1" });
  });

  it("forwards result patches to the wired handler", () => {
    const patch = vi.fn();
    setPluginUiToolResultPatcher(patch);
    createPluginUiHost("host-test").patchResult("call-1", { ok: true });
    expect(patch).toHaveBeenCalledWith("call-1", { ok: true });
  });

  it("forwards dock open/close to wired handlers", () => {
    const open = vi.fn();
    const close = vi.fn();
    setPluginUiDockHandlers({ openSidePanel: open, closeSidePanel: close });
    const host = createPluginUiHost("host-test");
    host.openSidePanel({ callId: "call-1", title: "Panel" });
    host.closeSidePanel("call-1");
    expect(open).toHaveBeenCalledWith({ callId: "call-1", title: "Panel" });
    expect(close).toHaveBeenCalledWith("call-1");
  });
});
