import { afterEach, describe, expect, it, vi } from "vitest";
import type { HappyClawPluginUIHost } from "../toolRenderers/types";
import {
  getPluginPage,
  getPluginPageVersion,
  listPagePlugins,
  listPluginPageIds,
  registerPluginPage,
  subscribePluginPages,
  unregisterPluginPages,
} from "./registry";

const host = {} as HappyClawPluginUIHost;
const Component = () => null;

afterEach(() => {
  unregisterPluginPages("demo");
  unregisterPluginPages("other");
});

describe("plugin page registry", () => {
  it("registers, lists and unregisters pages", () => {
    const dispose = registerPluginPage("demo", { id: "home", title: "Home", component: Component }, host);
    expect(listPluginPageIds("demo")).toEqual(["home"]);
    expect(listPagePlugins()).toContain("demo");
    expect(getPluginPage("demo", "home")?.title).toBe("Home");

    dispose();
    expect(getPluginPage("demo", "home")).toBeNull();
    expect(listPluginPageIds("demo")).toEqual([]);
  });

  it("bumps a stable version and notifies subscribers", () => {
    const listener = vi.fn();
    const unsubscribe = subscribePluginPages(listener);
    const before = getPluginPageVersion();
    registerPluginPage("demo", { id: "home", component: Component }, host);
    expect(getPluginPageVersion()).toBeGreaterThan(before);
    expect(listener).toHaveBeenCalledTimes(1);
    unsubscribe();
  });

  it("rejects malformed registrations", () => {
    expect(() =>
      registerPluginPage("demo", { id: "", component: Component }, host),
    ).toThrow("PAGE_REGISTER_FAILED");
    expect(() =>
      registerPluginPage("demo", { id: "x", component: undefined as never }, host),
    ).toThrow("PAGE_REGISTER_FAILED");
  });

  it("dispose is idempotent and keeps other plugins", () => {
    const dispose = registerPluginPage("demo", { id: "home", component: Component }, host);
    registerPluginPage("other", { id: "home", component: Component }, host);
    dispose();
    dispose();
    expect(getPluginPage("demo", "home")).toBeNull();
    expect(getPluginPage("other", "home")).not.toBeNull();
  });
});
