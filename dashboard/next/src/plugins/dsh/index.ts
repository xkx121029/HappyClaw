import { getApiUrl, getAuthToken } from "@/api/client";
import type { PluginInfo } from "@/api/types";
import { unregisterPluginPages } from "../pages/registry";
import { unregisterPluginSurfaces } from "../surfaces/registry";
import { createPluginUiHost } from "../toolRenderers/host";
import type { HappyClawPluginUIHost } from "../toolRenderers/types";
import {
  createDshRequire,
  hasDshModule,
  importDshClientSource,
  installDshModuleLoader,
  instantiateDshModule,
  loadedDshModuleIds,
} from "./moduleLoader";
import { DshSlotsService } from "./slots";

/**
 * DSH client bundle support.
 *
 * A DSH bundle's browser half is served by ``/api/dsh-compat/ui/{id}/client.js``
 * as a ``window.__ModuleLoader__.load({id, factory})`` script. This module
 * fetches it, runs it against the host React, and calls the bundle's
 * ``apply(ctx)`` with a client context whose ``slots`` service writes into
 * Octop's surface registry. The result: a DSH plugin's settings panel, sidebar
 * item or conversation view renders in the Octop Dashboard next to Octop
 * plugins' own surfaces.
 */

export interface DshClientPlugin extends PluginInfo {
  native_id?: string;
  client_url?: string | null;
  client_slots?: string[];
  client_unsupported_slots?: string[];
  client_code?: string | null;
}

interface DshClientExports {
  name?: string;
  inject?: unknown;
  apply?: (ctx: unknown) => unknown;
  default?: { apply?: (ctx: unknown) => unknown };
}

interface DshClientContext {
  slots: DshSlotsService;
  get(name: string): unknown;
  on(event: string, handler: (...args: unknown[]) => void): () => void;
  emit(event: string, ...args: unknown[]): void;
  effect(fn: () => unknown): () => void;
  inject(deps: string[], callback: (ctx: DshClientContext) => unknown): () => void;
  provide(): () => void;
  logger: { info: (...args: unknown[]) => void; warn: (...args: unknown[]) => void; error: (...args: unknown[]) => void; debug: (...args: unknown[]) => void };
}

const dshSlotsByPlugin = new Map<string, DshSlotsService>();
const dshCleanups = new Map<string, Array<() => void>>();

async function fetchDshSource(path: string): Promise<string> {
  const url = getApiUrl(path);
  const token = getAuthToken();
  const headers: Record<string, string> = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  const res = await fetch(url, { headers });
  if (!res.ok) throw new Error(`dsh client fetch failed: ${res.status} ${path}`);
  return res.text();
}

function buildClientContext(
  pluginId: string,
  slots: DshSlotsService,
  host: HappyClawPluginUIHost,
): DshClientContext {
  const listeners = new Map<string, Set<(...args: unknown[]) => void>>();
  const ctx: DshClientContext = {
    slots,
    logger: {
      info: (...args: unknown[]) => console.info(`[dsh:${pluginId}]`, ...args),
      warn: (...args: unknown[]) => console.warn(`[dsh:${pluginId}]`, ...args),
      error: (...args: unknown[]) => console.error(`[dsh:${pluginId}]`, ...args),
      debug: () => {},
    },
    get(name: string) {
      if (name === "slots") return slots;
      if (name === "host") return host;
      if (name === "logger") return ctx.logger;
      return undefined;
    },
    on(event, handler) {
      if (!listeners.has(event)) listeners.set(event, new Set());
      listeners.get(event)?.add(handler);
      return () => {
        listeners.get(event)?.delete(handler);
      };
    },
    emit(event, ...args) {
      for (const handler of listeners.get(event) ?? []) {
        try {
          handler(...args);
        } catch {
          /* a broken listener must not break the host */
        }
      }
    },
    effect(fn) {
      const result = fn();
      return typeof result === "function" ? (result as () => void) : () => {};
    },
    inject(_deps, callback) {
      const result = callback(ctx);
      return typeof result === "function" ? (result as () => void) : () => {};
    },
    provide() {
      return () => {};
    },
  };
  // ``ctx.slots`` is a plain property on the client context, matching DSH's
  // ``ctx.get('slots')`` and ``ctx.slots`` access patterns.
  return ctx;
}

function resolveExports(value: unknown): DshClientExports {
  if (!value || typeof value !== "object") return {};
  const exports = value as DshClientExports;
  if (typeof exports.apply === "function") return exports;
  if (exports.default && typeof exports.default === "object") return exports.default;
  return exports;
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

  installDshModuleLoader();
  const source = await fetchDshSource(clientUrl);
  const before = new Set(loadedDshModuleIds());
  await importDshClientSource(source);
  const added = loadedDshModuleIds().filter((id) => !before.has(id));
  const candidates = [
    ...added,
    String(plugin.native_id ?? ""),
    String(plugin.name ?? ""),
    pluginId,
    pluginId.replace(/^dsh:/, ""),
  ].filter(Boolean);
  const moduleId = candidates.find((id) => hasDshModule(id));
  if (!moduleId) throw new Error(`DSH_MODULE_NOT_LOADED:${pluginId}`);

  const host = createPluginUiHost(pluginId);
  const slots = new DshSlotsService(pluginId, host);
  const unsupportedRequires: string[] = [];
  const exports = resolveExports(
    instantiateDshModule(moduleId, createDshRequire(pluginId, (spec) => unsupportedRequires.push(spec))),
  );
  const apply = exports.apply ?? exports.default?.apply;
  if (typeof apply !== "function") throw new Error(`DSH_CLIENT_ENTRY_SHAPE:${pluginId}`);
  const ctx = buildClientContext(pluginId, slots, host);
  // Fresh module id → fresh registration set; drop anything stale from a
  // previous load of this plugin before applying.
  unregisterPluginSurfaces(pluginId);
  unregisterPluginPages(pluginId);
  dshSlotsByPlugin.get(pluginId)?.dispose();
  dshSlotsByPlugin.set(pluginId, slots);
  const cleanup = apply(ctx);
  if (typeof cleanup === "function") {
    const existing = dshCleanups.get(pluginId) ?? [];
    existing.push(cleanup as () => void);
    dshCleanups.set(pluginId, existing);
  }
  if (unsupportedRequires.length) {
    console.warn(`[dsh-ui] ${pluginId} unsupported requires:`, unsupportedRequires);
  }
  return true;
}

/** Dispose DSH client registrations for one plugin (reload/uninstall). */
export function resetDshPluginUi(pluginId: string): void {
  for (const cleanup of (dshCleanups.get(pluginId) ?? []).splice(0)) {
    try {
      cleanup();
    } catch {
      /* teardown is best effort */
    }
  }
  dshCleanups.delete(pluginId);
  const slots = dshSlotsByPlugin.get(pluginId);
  if (slots) {
    slots.dispose();
    dshSlotsByPlugin.delete(pluginId);
  }
  unregisterPluginSurfaces(pluginId);
  unregisterPluginPages(pluginId);
}

/** Dispose every DSH client registration. */
export function resetAllDshPluginUi(): void {
  for (const pluginId of [...dshSlotsByPlugin.keys()]) resetDshPluginUi(pluginId);
}
