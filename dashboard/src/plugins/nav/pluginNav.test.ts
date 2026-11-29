import { describe, expect, it } from "vitest";
import type { InstalledPlugin } from "../../api/modules/plugins";
import { buildPluginNavSections } from "./pluginNav";

function plugin(overrides: Partial<InstalledPlugin> = {}): InstalledPlugin {
  return {
    id: "bilibili-tool",
    name: "B站工具箱",
    enabled: true,
    icon: "/api/plugins/bilibili-tool/ui/icon.svg",
    ui: {
      entry: "ui/dist/index.js",
      manifest: "ui/dist/manifest.json",
      nav: {
        id: "bilibili",
        title: "B站",
        titles: { zh: "B站", en: "Bilibili" },
        icon: "/api/plugins/bilibili-tool/ui/icon.svg",
        order: 430,
        supported: true,
        reason_code: null,
      },
      pages: [
        {
          id: "workbench",
          path: "workbench",
          title: "工作台",
          titles: { zh: "工作台", en: "Workbench" },
          supported: true,
          reason_code: null,
        },
        {
          id: "account",
          path: "account",
          title: "账号",
          titles: { zh: "账号", en: "Account" },
          supported: true,
          reason_code: null,
        },
      ],
      invoke: { tools: ["bili_search"], timeout_seconds: 600 },
    },
    ...overrides,
  };
}

describe("buildPluginNavSections", () => {
  it("maps supported pages to a plugin section", () => {
    const [section] = buildPluginNavSections([plugin()], "zh-CN");
    expect(section.id).toBe("plugin:bilibili-tool");
    expect(section.title).toBe("B站");
    expect(section.items.map((item) => item.key)).toEqual([
      "plugin:bilibili-tool:workbench",
      "plugin:bilibili-tool:account",
    ]);
    expect(section.items[0].path).toBe("/plugins/bilibili-tool/workbench");
    expect(section.items[0].label).toBe("工作台");
  });

  it("localizes titles and falls back to zh", () => {
    const [en] = buildPluginNavSections([plugin()], "en-US");
    expect(en.title).toBe("Bilibili");
    expect(en.items[0].label).toBe("Workbench");

    const [fallback] = buildPluginNavSections([plugin()], "fr");
    expect(fallback.title).toBe("B站");
    expect(fallback.items[0].label).toBe("工作台");
  });

  it("skips disabled, errored, and unsupported plugins", () => {
    expect(buildPluginNavSections([plugin({ enabled: false })], "zh")).toEqual([]);
    expect(buildPluginNavSections([plugin({ error: "boom" })], "zh")).toEqual([]);

    const noNav = plugin();
    noNav.ui = { entry: "x", manifest: "y", pages: noNav.ui?.pages, nav: null };
    expect(buildPluginNavSections([noNav], "zh")).toEqual([]);

    const unsupported = plugin();
    unsupported.ui = {
      ...unsupported.ui!,
      pages: (unsupported.ui?.pages ?? []).map((page) => ({ ...page, supported: false })),
    };
    expect(buildPluginNavSections([unsupported], "zh")).toEqual([]);
  });

  it("sorts sections by nav order", () => {
    const late = plugin({ id: "late" });
    late.ui = { ...late.ui!, nav: { ...late.ui!.nav!, order: 900 } };
    const early = plugin({ id: "early" });
    early.ui = { ...early.ui!, nav: { ...early.ui!.nav!, order: 10 } };
    const sections = buildPluginNavSections([late, early], "zh");
    expect(sections.map((section) => section.id)).toEqual(["plugin:early", "plugin:late"]);
  });
});
