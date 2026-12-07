import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import { Puzzle } from "lucide-react";

import { pluginsApi, type InstalledPlugin } from "../../api/modules/plugins";
import type { NavItem, NavSection } from "../../layouts/sidebarNav";
import {
  getPluginPage,
  getPluginPageVersion,
  listPagePlugins,
  listPluginPageIds,
  subscribePluginPages,
} from "../pages/registry";

const iconSize = 16;

function pickTitle(
  entry: { title: string; titles?: Record<string, string> },
  locale: string,
): string {
  const base = (locale || "zh").toLowerCase().split("-")[0];
  return entry.titles?.[base] || entry.titles?.zh || entry.title;
}

function pluginIcon(plugin: InstalledPlugin) {
  const icon = plugin.ui?.nav?.icon || plugin.icon;
  if (icon && /^(https?:|\/|data:image\/)/.test(icon)) {
    return (
      <img
        src={icon}
        alt=""
        width={iconSize}
        height={iconSize}
        style={{ objectFit: "contain", borderRadius: "var(--fn-radius-xs)" }}
      />
    );
  }
  if (icon) {
    return <span style={{ fontSize: 14, lineHeight: "16px" }}>{icon}</span>;
  }
  return <Puzzle size={iconSize} strokeWidth={1.8} />;
}

/**
 * DSH bundles own no ``plugin.yaml``, so their full-page views are discovered
 * from the page registry. Only ``dsh:*`` ids are considered; their pages are
 * generated from ``main`` / ``main.conversation`` slots at boot.
 */
function buildDshNavSections(): NavSection[] {
  const sections: NavSection[] = [];
  for (const pluginId of listPagePlugins()) {
    if (!pluginId.startsWith("dsh:")) continue;
    const items: NavItem[] = [];
    for (const pageId of listPluginPageIds(pluginId)) {
      const page = getPluginPage(pluginId, pageId);
      if (!page) continue;
      items.push({
        key: `dsh:${pluginId}:${pageId}`,
        path: `/plugins/${encodeURIComponent(pluginId)}/${encodeURIComponent(pageId)}`,
        icon: <Puzzle size={iconSize} strokeWidth={1.8} />,
        label: page.title || pageId,
      });
    }
    if (items.length === 0) continue;
    sections.push({
      id: `dsh:${pluginId}`,
      title: pluginId.replace(/^dsh:/, ""),
      items,
    });
  }
  return sections;
}

export function buildPluginNavSections(
  plugins: InstalledPlugin[],
  locale: string,
): NavSection[] {
  const ranked: Array<{ order: number; section: NavSection }> = [];
  for (const plugin of plugins) {
    if (plugin.error || plugin.enabled === false) continue;
    const ui = plugin.ui;
    if (!ui?.nav?.supported || !Array.isArray(ui.pages)) continue;
    const pages = ui.pages.filter((page) => page.supported);
    if (pages.length === 0) continue;
    const items: NavItem[] = pages.map((page) => ({
      key: `plugin:${plugin.id}:${page.id}`,
      path: `/plugins/${plugin.id}/${page.path || page.id}`,
      icon: pluginIcon(plugin),
      label: pickTitle(page, locale),
    }));
    ranked.push({
      order: ui.nav.order ?? 1000,
      section: {
        id: `plugin:${plugin.id}`,
        title: pickTitle(ui.nav, locale),
        items,
      },
    });
  }
  ranked.sort((left, right) => left.order - right.order);
  return ranked.map((row) => row.section);
}

/**
 * Installed-plugin sidebar sections, refreshed whenever a plugin ESM registers
 * or drops a page (install / uninstall / enable toggle without a reload).
 */
export function usePluginNavSections(locale: string): NavSection[] {
  const pageVersion = useSyncExternalStore(
    subscribePluginPages,
    getPluginPageVersion,
    getPluginPageVersion,
  );
  const [plugins, setPlugins] = useState<InstalledPlugin[]>([]);

  useEffect(() => {
    let cancelled = false;
    void pluginsApi
      .list()
      .then((rows) => {
        if (!cancelled) setPlugins(rows);
      })
      .catch(() => {
        /* sidebar keeps builtin sections when the plugin list is unavailable */
      });
    return () => {
      cancelled = true;
    };
  }, [pageVersion]);

  return useMemo(
    () => [...buildPluginNavSections(plugins, locale), ...buildDshNavSections()],
    [plugins, locale, pageVersion],
  );
}
