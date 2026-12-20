import type { HappyClawPluginUIHost } from "../toolRenderers/types";
import type {
  PluginPageRegistration,
  RegisteredPluginPage,
} from "./types";

const byPlugin = new Map<string, Map<string, RegisteredPluginPage>>();
const listeners = new Set<() => void>();
let version = 0;

function bump(): void {
  version += 1;
  for (const fn of listeners) {
    try {
      fn();
    } catch {
      /* a broken subscriber must not block other plugins */
    }
  }
}

export function subscribePluginPages(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Stable snapshot for ``useSyncExternalStore``. */
export function getPluginPageVersion(): number {
  return version;
}

export function registerPluginPage(
  pluginId: string,
  reg: PluginPageRegistration,
  host: HappyClawPluginUIHost,
): () => void {
  if (!pluginId || !reg?.id || typeof reg.component !== "function") {
    throw new Error("PAGE_REGISTER_FAILED");
  }
  let entries = byPlugin.get(pluginId);
  if (!entries) {
    entries = new Map();
    byPlugin.set(pluginId, entries);
  }
  entries.set(reg.id, { ...reg, pluginId, host });
  bump();

  let disposed = false;
  return () => {
    if (disposed) return;
    disposed = true;
    const current = byPlugin.get(pluginId);
    if (!current) return;
    current.delete(reg.id);
    if (current.size === 0) byPlugin.delete(pluginId);
    bump();
  };
}

export function unregisterPluginPages(pluginId: string): void {
  if (!byPlugin.has(pluginId)) return;
  byPlugin.delete(pluginId);
  bump();
}

export function getPluginPage(
  pluginId: string,
  pageId: string,
): RegisteredPluginPage | null {
  return byPlugin.get(pluginId)?.get(pageId) ?? null;
}

export function listPluginPageIds(pluginId: string): string[] {
  return [...(byPlugin.get(pluginId)?.keys() ?? [])];
}

/** Test/diagnostic helper: every plugin that currently registered a page. */
export function listPagePlugins(): string[] {
  return [...byPlugin.keys()];
}
