import { createElement, type ComponentType } from "react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import type { HappyClawPluginUIHost } from "../toolRenderers/types";
import {
  clearPluginSurfaces,
  listPluginSurfaceInfo,
  listPluginSurfaces,
} from "../surfaces/registry";
import { mapDshSlot } from "./mapSlot";
import { DshSlotsService } from "./slots";
import {
  createDshRequire,
  installDshModuleLoader,
  instantiateDshModule,
  loadedDshModuleIds,
  resetDshModuleLoader,
} from "./moduleLoader";

const fakeHost = {} as HappyClawPluginUIHost;
const Dummy: ComponentType<Record<string, unknown>> = () => createElement("div");

beforeEach(() => {
  clearPluginSurfaces();
  resetDshModuleLoader();
});

afterEach(() => {
  clearPluginSurfaces();
  resetDshModuleLoader();
});

describe("mapDshSlot", () => {
  it("mirrors the Python map_slot rules for common DSH slots", () => {
    expect(mapDshSlot("settings.section")).toBe("settings.section");
    expect(mapDshSlot("settings.plugins.anything")).toBe("settings.plugins.tab");
    expect(mapDshSlot("main.conversation.foo")).toBe("main.conversation");
    expect(mapDshSlot("main.header")).toBe("main");
    expect(mapDshSlot("plugins.detail.overview")).toBe("plugins.detail.section");
    expect(mapDshSlot("conversation.input.overlay.x")).toBe("conversation.input.overlay");
    expect(mapDshSlot("conversation.input.float")).toBe("conversation.input.overlay");
    expect(mapDshSlot("conversation.input")).toBe("conversation.input.left");
    expect(mapDshSlot("conversation.view.custom")).toBe("conversation.view");
    expect(mapDshSlot("plugins.bundle.config.form")).toBe("settings.section");
    expect(mapDshSlot("shell.overlay")).toBe("chat.messages.top");
    expect(mapDshSlot("sidebar.bottom")).toBe("home.sidebar");
    expect(mapDshSlot("conversation.header.right")).toBe("chat.messages.top");
  });

  it("returns null for unmappable or empty slots instead of guessing", () => {
    expect(mapDshSlot("")).toBeNull();
    expect(mapDshSlot("   ")).toBeNull();
    expect(mapDshSlot("totally.unknown.slot")).toBeNull();
  });
});

describe("DshSlotsService", () => {
  it("bridges slots.inject + slots.register onto HappyClaw plugin surfaces", () => {
    const service = new DshSlotsService("dsh:demo", fakeHost);
    service.inject("settings.section", () =>
      service.register(
        { name: "settings.section", id: "my-panel", label: "My Panel", order: 30 },
        Dummy,
      ),
    );

    const surfaces = listPluginSurfaces("settings.section");
    expect(surfaces).toHaveLength(1);
    expect(surfaces[0].pluginId).toBe("dsh:demo");
    expect(surfaces[0].id).toBe("dsh:my-panel");
    expect(surfaces[0].title).toBe("My Panel");
    expect(surfaces[0].order).toBe(30);
    expect(service.unsupported).toEqual([]);
  });

  it("records unsupported slots and cleans up on dispose", () => {
    const service = new DshSlotsService("dsh:demo", fakeHost);
    service.inject("unknown.slot", () => {
      throw new Error("must not run");
    });
    const unregister = service.register({ name: "unknown.slot" }, Dummy);
    expect(service.unsupported).toEqual(["unknown.slot", "unknown.slot"]);
    expect(listPluginSurfaceInfo("main")).toHaveLength(0);
    unregister();
  });
});

describe("__ModuleLoader__ bridge", () => {
  it("loads DSH client bundles and instantiates exports through createDshRequire", async () => {
    const source = `
      window.__ModuleLoader__.load({
        id: "dsh-demo",
        factory: (require) => {
          const React = require("react");
          const { createElement } = require("react");
          return {
            name: "dsh-demo",
            apply(ctx) {
              ctx.slots.inject("settings.section", () =>
                ctx.slots.register({ name: "settings.section", id: "from-bundle" }, () => React.createElement("span")));
            },
          };
        },
      });
    `;
    installDshModuleLoader();
    // jsdom has no URL.createObjectURL; evaluate the bundle like a script tag would.
    new Function("window", source)(window);
    expect(loadedDshModuleIds()).toContain("dsh-demo");

    const requireFn = createDshRequire("dsh-demo");
    const reactNs = requireFn("react") as { createElement?: unknown };
    expect(typeof reactNs.createElement).toBe("function");

    const mod = instantiateDshModule("dsh-demo", requireFn) as {
      name?: string;
      apply?: (ctx: unknown) => void;
    };
    expect(mod.name).toBe("dsh-demo");
    const service = new DshSlotsService("dsh:dsh-demo", fakeHost);
    (mod.apply as (ctx: unknown) => void)({
      slots: service,
      get: (name: string) => (name === "slots" ? service : undefined),
    });
    expect(listPluginSurfaces("settings.section")).toHaveLength(1);
  });
});
