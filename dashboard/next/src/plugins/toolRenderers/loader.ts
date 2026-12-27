import { getApiUrl, getAuthToken } from "@/api/client";
import type { PluginInfo } from "@/api/types";
import { loadDshPluginUi, resetDshPluginUi, type DshClientPlugin } from "../dsh";
import { resetDshModuleLoader } from "../dsh/moduleLoader";
import { unregisterPluginPages } from "../pages/registry";
import { unregisterPluginSurfaces } from "../surfaces/registry";
import { createPluginUiHost } from "./host";
import { unregisterPluginRenderers } from "./registry";
import type { PluginUiModule } from "./types";

const loadedPlugins = new Set<string>();
const blobUrls: string[] = [];
const cleanups = new Map<string, Array<() => void>>();

function pluginIdOf(plugin: PluginInfo): string {
  return plugin.plugin_id || plugin.id || "";
}

async function fetchAuthedText(path: string): Promise<string> {
  const url = getApiUrl(path);
  const token = getAuthToken();
  const headers: Record<string, string> = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(url, { headers });
  if (!res.ok) {
    throw new Error(`plugin UI fetch failed: ${res.status} ${path}`);
  }
  return res.text();
}

/**
 * Dynamically import a plugin ESM via authenticated fetch + blob URL.
 * Plugins must ship a self-contained ``ui/dist/index.js`` (no relative imports).
 */
async function importPluginEsm(
  pluginId: string,
  entryRel: string,
): Promise<PluginUiModule> {
  // plugin.yaml entry is usually ``ui/dist/index.js``; API paths are under ``…/ui/``.
  const normalized = entryRel.replace(/^\/+/, "");
  const underUi = normalized.startsWith("ui/")
    ? normalized.slice(3)
    : normalized;
  const apiPath = `/plugins/${encodeURIComponent(pluginId)}/ui/${underUi}`;
  const source = await fetchAuthedText(apiPath);
  const blob = new Blob([source], { type: "text/javascript" });
  const blobUrl = URL.createObjectURL(blob);
  blobUrls.push(blobUrl);
  return (await import(/* @vite-ignore */ blobUrl)) as PluginUiModule;
}

function runSetup(mod: PluginUiModule, pluginId: string): void {
  const host = createPluginUiHost(pluginId);
  const setup = mod.setup ?? mod.default?.setup;
  if (typeof setup !== "function") return;
  const cleanup = setup(host);
  if (typeof cleanup === "function") {
    const existing = cleanups.get(pluginId) ?? [];
    existing.push(cleanup);
    cleanups.set(pluginId, existing);
  }
}

/**
 * Load UI modules for installed plugins.
 *
 * HappyClaw plugins declare ``ui.entry`` and ship an ESM module with ``setup(host)``.
 * DSH bundles declare no ``ui``: their browser half is a
 * ``window.__ModuleLoader__`` script exposed as ``client_url`` on the unified
 * plugin row, mounted through the DSH client bridge into the same surfaces.
 */
export async function loadInstalledPluginUis(
  plugins: PluginInfo[],
): Promise<void> {
  for (const plugin of plugins) {
    const pluginId = pluginIdOf(plugin);
    if (!pluginId || plugin.error) continue;
    // Disabled plugins must not own nav sections, pages or surfaces.
    if (plugin.enabled === false) continue;
    if (loadedPlugins.has(pluginId)) continue;
    const dshClient = plugin as DshClientPlugin;
    if (plugin.source === "dsh" || dshClient.client_url) {
      if (!dshClient.client_url) continue;
      try {
        const mounted = await loadDshPluginUi(dshClient);
        if (mounted) loadedPlugins.add(pluginId);
      } catch (err) {
        resetDshPluginUi(pluginId);
        console.warn(`[dsh-ui] failed to load ${pluginId}:`, err);
      }
      continue;
    }
    if (!plugin.ui?.entry) continue;
    try {
      const mod = await importPluginEsm(pluginId, plugin.ui.entry);
      unregisterPluginRenderers(pluginId);
      runSetup(mod, pluginId);
      loadedPlugins.add(pluginId);
    } catch (err) {
      // A setup that throws halfway may have registered a surface already.
      unregisterPluginSurfaces(pluginId);
      unregisterPluginPages(pluginId);
      console.warn(`[plugin-ui] failed to load ${pluginId}:`, err);
    }
  }
}

/**
 * Force re-fetch and re-register UI modules (after install/uninstall in Admin).
 * Keeps builtin renderers; drops previously loaded third-party UI blobs.
 */
export async function reloadPluginToolUis(
  plugins: PluginInfo[],
): Promise<void> {
  resetPluginUiLoader();
  await loadInstalledPluginUis(plugins);
}

/** Drop cached load state (e.g. after uninstall); blob URLs are revoked. */
export function resetPluginUiLoader(): void {
  for (const [id, fns] of cleanups) {
    for (const fn of fns) {
      try {
        fn();
      } catch (err) {
        console.warn(`[plugin-ui] cleanup failed for ${id}:`, err);
      }
    }
  }
  for (const id of loadedPlugins) {
    resetDshPluginUi(id);
    unregisterPluginRenderers(id);
    unregisterPluginSurfaces(id);
    unregisterPluginPages(id);
  }
  resetDshModuleLoader();
  cleanups.clear();
  loadedPlugins.clear();
  while (blobUrls.length) {
    const url = blobUrls.pop();
    if (url) URL.revokeObjectURL(url);
  }
}

export function isPluginUiLoaded(pluginId: string): boolean {
  return loadedPlugins.has(pluginId);
}
