/**
 * Boots the DSH compatibility adapter's browser half.
 *
 * The Python side tells us which installed bundles are allowed and have a
 * servable client bundle; we fetch that bundle, mount it on the loader shim,
 * and register one HappyClaw surface per mapped DSH slot. A bundle that throws
 * is reported to ``/dsh-compat/report`` and skipped — it never blocks another
 * plugin or the host page.
 */

import { createElement, type ReactNode } from "react";

import { getApiUrl } from "../../api/config";
import { getAuthToken } from "../../api/request";
import {
  dshCompatApi,
  type DshCompatPlugin,
  type DshCompatStatus,
} from "../../api/modules/dshCompat";
import { createPluginUiHost } from "../toolRenderers/host";
import {
  DshPageView,
  DshSlotSurface,
  mapDshSlot,
  mountDshClient,
  type DshMountResult,
  type DshSlotEntry,
} from "./loaderShim";

/** Client assets that mount as-is; everything else is reported, not retried. */
const MOUNTABLE_CODES = new Set(["OK", "MISSING_API"]);

interface MountedPlugin {
  pluginId: string;
  result: DshMountResult;
  disposers: Array<() => void>;
}

const mounted = new Map<string, MountedPlugin>();
let booting: Promise<void> | null = null;

function clientSourceUrl(plugin: DshCompatPlugin): string {
  return getApiUrl(`/dsh-compat/ui/${encodeURIComponent(plugin.native_id)}/client.js`);
}

async function fetchClientSource(plugin: DshCompatPlugin): Promise<string> {
  const token = getAuthToken();
  const response = await fetch(clientSourceUrl(plugin), {
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });
  if (!response.ok) {
    throw new Error(`CLIENT_FETCH_${response.status}`);
  }
  return response.text();
}

async function report(pluginId: string, state: string, error = ""): Promise<void> {
  try {
    await dshCompatApi.report({ plugin_id: pluginId, state, error: error.slice(0, 500) });
  } catch {
    /* reporting is diagnostic; losing it must not break mounting */
  }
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

/** One HappyClaw surface per DSH entry, so order/group survive the mapping. */
async function mountPlugin(plugin: DshCompatPlugin): Promise<void> {
  if (mounted.has(plugin.id)) return;
  const host = createPluginUiHost(plugin.id);
  let result: DshMountResult;
  try {
    const source = await fetchClientSource(plugin);
    result = await mountDshClient({
      pluginId: plugin.id,
      host,
      source,
      sourceUrl: clientSourceUrl(plugin),
    });
  } catch (error) {
    await report(plugin.id, "failed", `${typeName(error)}: ${String(error)}`);
    return;
  }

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
        // squeezed into the sidebar or the message list.
        const fullPageSlot = target.slot;
        const pageId = fullPageSlot === "main" ? "main" : "main-conversation";
        disposers.push(
          host.pages.register({
            id: pageId,
            title: entry.title,
            component: (pageProps) => (
              <DshPageView
                result={result}
                slot={fullPageSlot}
                host={pageProps.host}
                entryId={entry.id}
              />
            ),
          }),
        );
        continue;
      }

      disposers.push(
        host.surfaces.register({
          id: `dsh:${target.slot}:${entry.id}`,
          slot: target.slot,
          title: entry.title || plugin.title || plugin.package_name || plugin.id,
          order: entry.order,
          group: entryGroup(entry),
          icon: entryIcon(entry),
          component: (props) => (
            <DshSlotSurface
              result={result}
              slot={target.slot}
              host={props.host}
              context={props.context}
              entryId={entry.id}
            />
          ),
        }),
      );
    }
  } catch (error) {
    for (const dispose of disposers) dispose();
    result.dispose();
    await report(plugin.id, "failed", `SURFACE_REGISTER: ${String(error)}`);
    return;
  }

  mounted.set(plugin.id, { pluginId: plugin.id, result, disposers });
  const unsupported = [...result.unsupportedSlots, ...result.unsupportedMembers];
  await report(
    plugin.id,
    registered.size > 0 ? "mounted" : "no-surface",
    unsupported.join(", "),
  );
}

function typeName(error: unknown): string {
  return error instanceof Error ? error.name : typeof error;
}

async function bootFrom(status: DshCompatStatus): Promise<void> {
  if (!status.enabled) return;
  const candidates = status.plugins.filter(
    (plugin) =>
      plugin.allowed &&
      plugin.client.exists &&
      MOUNTABLE_CODES.has(plugin.client.code),
  );
  for (const plugin of candidates) {
    try {
      await mountPlugin(plugin);
    } catch (error) {
      // Belt and braces: mountPlugin already reports, but a bug in the shim
      // itself must not stop the remaining plugins from loading.
      await report(plugin.id, "failed", `BOOT: ${String(error)}`);
    }
  }
}

/** Cheap wait for the login token; a login page has nothing to mount. */
async function waitForToken(timeoutMs = 30_000): Promise<boolean> {
  if (getAuthToken()) return true;
  const started = Date.now();
  while (Date.now() - started < timeoutMs) {
    await new Promise((resolve) => window.setTimeout(resolve, 1_000));
    if (getAuthToken()) return true;
  }
  return false;
}

/** Public entry: idempotent, never throws. */
export function startDshCompat(): Promise<void> {
  if (booting) return booting;
  booting = (async () => {
    try {
      if (!(await waitForToken())) return;
      const status = await dshCompatApi.status();
      await bootFrom(status);
    } catch (error) {
      console.warn("[dsh-compat] boot skipped:", error);
    }
  })();
  return booting;
}

/** Test/diagnostic helper: which plugins currently render surfaces. */
export function mountedDshPlugins(): string[] {
  return [...mounted.keys()];
}
