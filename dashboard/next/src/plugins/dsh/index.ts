import { createElement, type ReactNode } from "react";

import { getApiUrl, getAuthToken } from "@/api/client";
import type { PluginInfo } from "@/api/types";
import { unregisterPluginPages } from "../pages/registry";
import { unregisterPluginSurfaces } from "../surfaces/registry";
import { createPluginUiHost } from "../toolRenderers/host";
import {
  DshPageView,
  DshSlotSurface,
  mapDshSlot,
  mountDshClient,
  type DshMountResult,
  type DshSlotEntry,
} from "./loaderShim";

/**
 * DSH client bundle support (full browser-half compatibility shim).
 *
 * A DSH bundle's browser half is served by ``/api/dsh-compat/ui/{id}/client.js``
 * as a ``window.__ModuleLoader__.load({id, factory})`` script. ``mountDshClient``
 * installs the loader, React globals, primitives shim, theme/config/hooks/input
 * services, and returns the entries the bundle registered on ``ctx.slots``.
 * Those entries become HappyClaw surfaces (or generated plugin pages for ``main``
 * slots), so DSH and HappyClaw plugins coexist on the same Dashboard.
 */

export interface DshClientPlugin extends PluginInfo {
  native_id?: string;
  client_url?: string | null;
  client_slots?: string[];
  client_unsupported_slots?: string[];
  client_code?: string | null;
}

interface MountedPlugin {
  result: DshMountResult;
  disposers: Array<() => void>;
}

const mounted = new Map<string, MountedPlugin>();

async function fetchDshSource(path: string): Promise<string> {
  const url = getApiUrl(path);
  const token = getAuthToken();
  const headers: Record<string, string> = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(url, { headers });
  if (!res.ok) throw new Error(`dsh client fetch failed: ${res.status} ${path}`);
  return res.text();
}

function entryGroup(entry: DshSlotEntry): string | undefined {
  const meta = entry.meta || {};
  const raw = meta.group ?? meta.section ?? meta.category;
  return typeof raw === "string" && raw.trim() ? raw.trim() : undefined;
}

function entryIcon(entry: DshSlotEntry): ReactNode {
  const raw = (entry.meta || {}).icon;
  if (!raw) return undefined;
  if (typeof raw === "string") {
    if (/^(https?:|\/|data:image\/)/.test(raw)) {
      return createElement("img", {
        src: raw,
        alt: "",
        width: 14,
        height: 14,
        style: { objectFit: "contain", borderRadius: "var(--fn-radius-xs)" },
      });
    }
    return createElement("span", { "aria-hidden": "true" }, raw);
  }
  if (typeof raw === "function" || typeof raw === "object") {
    try {
      return createElement(raw as never, { size: 14 });
    } catch {
      return undefined;
    }
  }
  return undefined;
}

/**
 * Load one DSH bundle's browser half.
 *
 * @returns true when a client module was mounted, false when the row has no
 * servable client bundle (the host half may still be running).
 */
export async function loadDshPluginUi(plugin: DshClientPlugin): Promise<boolean> {
  const pluginId = plugin.plugin_id || plugin.id || "";
  const clientUrl = plugin.client_url;
  if (!pluginId || !clientUrl) return false;
  if (plugin.enabled === false) return false;

  // Drop any previous mount for this id before installing a fresh one.
  resetDshPluginUi(pluginId);
  const host = createPluginUiHost(pluginId);
  const source = await fetchDshSource(clientUrl);
  const result = await mountDshClient({
    pluginId,
    host,
    source,
    sourceUrl: getApiUrl(clientUrl),
  });

  const registered = new Set<string>();
  const disposers: Array<() => void> = [];
  try {
    for (const entry of result.entries) {
      const target = mapDshSlot(entry.dshSlot);
      if (!target) continue;
      const key = `${target.slot}:${entry.id}`;
      if (registered.has(key)) continue;
      registered.add(key);

      if (target.slot === "main" || target.slot === "main.conversation") {
        // Whole-page DSH slots become a generated plugin page instead of being
        // squeezed into a sidebar or the message list.
        const fullPageSlot = target.slot;
        const pageId = fullPageSlot === "main" ? "main" : "main-conversation";
        disposers.push(
          host.pages.register({
            id: pageId,
            title: entry.title,
            component: (pageProps) =>
              createElement(DshPageView, {
                result,
                slot: fullPageSlot,
                host: pageProps.host,
                entryId: entry.id,
              }),
          }),
        );
        continue;
      }

      disposers.push(
        host.surfaces.register({
          id: `dsh:${target.slot}:${entry.id}`,
          slot: target.slot,
          title: entry.title || plugin.name || pluginId,
          order: entry.order,
          group: entryGroup(entry),
          icon: entryIcon(entry),
          component: (props) =>
            createElement(DshSlotSurface, {
              result,
              slot: target.slot,
              host: props.host,
              context: props.context,
              entryId: entry.id,
            }),
        }),
      );
    }
  } catch (error) {
    for (const dispose of disposers.splice(0).reverse()) {
      try {
        dispose();
      } catch {
        /* teardown is best effort */
      }
    }
    result.dispose();
    unregisterPluginSurfaces(pluginId);
    unregisterPluginPages(pluginId);
    throw error;
  }

  mounted.set(pluginId, { result, disposers });
  return true;
}

/** Dispose DSH client registrations for one plugin (reload/uninstall). */
export function resetDshPluginUi(pluginId: string): void {
  const record = mounted.get(pluginId);
  if (record) {
    for (const dispose of record.disposers.splice(0).reverse()) {
      try {
        dispose();
      } catch {
        /* teardown is best effort */
      }
    }
    try {
      record.result.dispose();
    } catch {
      /* teardown is best effort */
    }
    mounted.delete(pluginId);
  }
  unregisterPluginSurfaces(pluginId);
  unregisterPluginPages(pluginId);
}

/** Dispose every DSH client registration. */
export function resetAllDshPluginUi(): void {
  for (const pluginId of [...mounted.keys()]) resetDshPluginUi(pluginId);
}
