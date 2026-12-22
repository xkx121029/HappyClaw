import { afterEach, describe, expect, it, vi } from "vitest";
import {
  getPluginPage,
  listPagePlugins,
  listPluginPageIds,
  registerPluginPage,
  subscribePluginPages,
  unregisterPluginPages,
} from "./registry";
import type { HappyClawPluginUIHost } from "../toolRenderers/types";
import type { PluginPageRegistration } from "./types";

const host = {} as HappyClawPluginUIHost;

function reg(id: string): PluginPageRegistration {
  return { id, path: `/plugin/${id}`, title: id, component: () => null } as PluginPageRegistration;
}

afterEach(() => {
  for (const plugin of listPagePlugins()) unregisterPluginPages(plugin);
});

describe("plugin page registry", () => {
  it("registers and resolves pages with plugin scoping", () => {
    const dispose = registerPluginPage("p1", reg("home"), host);
    expect(getPluginPage("p1", "home")?.pluginId).toBe("p1");
    expect(getPluginPage("p2", "home")).toBeNull();
    expect(listPluginPageIds("p1")).toEqual(["home"]);
    dispose();
    expect(getPluginPage("p1", "home")).toBeNull();
  });

  it("rejects malformed registrations", () => {
    expect(() => registerPluginPage("p1", { id: "" } as PluginPageRegistration, host)).toThrow(
      "PAGE_REGISTER_FAILED",
    );
  });

  it("notifies subscribers on register and unregister", () => {
    const listener = vi.fn();
    const unsubscribe = subscribePluginPages(listener);
    const dispose = registerPluginPage("p1", reg("a"), host);
    unregisterPluginPages("p1");
    expect(listener).toHaveBeenCalledTimes(2);
    dispose();
    unsubscribe();
  });

  it("dispose is idempotent", () => {
    const dispose = registerPluginPage("p1", reg("a"), host);
    dispose();
    dispose();
    expect(listPagePlugins()).toEqual([]);
  });
});
