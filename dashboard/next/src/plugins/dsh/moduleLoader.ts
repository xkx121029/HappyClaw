import * as React from "react";
import * as ReactDOM from "react-dom";
import * as ReactDOMClient from "react-dom/client";
import * as JsxDevRuntime from "react/jsx-dev-runtime";
import * as JsxRuntime from "react/jsx-runtime";

/**
 * Browser-side ``window.__ModuleLoader__`` bridge.
 *
 * DSH client bundles are pre-built classic factories:
 *
 * ```js
 * window.__ModuleLoader__.load({
 *   id: 'my-bundle',
 *   factory: (require) => { ... return exports },
 * })
 * ```
 *
 * The Dashboard installs this shim before executing any bundle. The bundle is
 * imported as a blob module (same trusted same-origin model as HappyClaw plugin
 * ESM), which calls ``load``; the factory is then instantiated with a
 * ``require`` that serves React from the host.
 */

export type DshFactory = (require: (specifier: string) => unknown) => unknown;

export interface DshModuleEntry {
  id: string;
  factory: DshFactory;
}

export interface DshModuleLoader {
  load(entry: DshModuleEntry): () => void;
}

type GlobalWithLoader = typeof globalThis & { __ModuleLoader__?: DshModuleLoader };

const factories = new Map<string, DshFactory>();
let installed = false;

/** Install the global ``__ModuleLoader__`` once; safe to call repeatedly. */
export function installDshModuleLoader(): void {
  if (installed) return;
  installed = true;
  const globalScope = globalThis as GlobalWithLoader;
  const existing = globalScope.__ModuleLoader__;
  if (existing && typeof existing.load === "function") return;
  globalScope.__ModuleLoader__ = {
    load(entry: DshModuleEntry) {
      if (!entry || typeof entry.factory !== "function" || !entry.id) {
        throw new Error("DSH_MODULE_LOADER_INVALID");
      }
      const id = String(entry.id);
      factories.set(id, entry.factory);
      return () => {
        if (factories.get(id) === entry.factory) factories.delete(id);
      };
    },
  };
}

/** Ids of every factory currently registered by loaded bundles. */
export function loadedDshModuleIds(): string[] {
  return [...factories.keys()];
}

export function hasDshModule(id: string): boolean {
  return factories.has(id);
}

/** Instantiate a registered factory with the given ``require``. */
export function instantiateDshModule(id: string, requireImpl: (specifier: string) => unknown): unknown {
  const factory = factories.get(id);
  if (!factory) throw new Error(`DSH_MODULE_NOT_LOADED:${id}`);
  return factory(requireImpl);
}

const HOST_MODULES: Record<string, unknown> = {
  react: React,
  "react-dom": ReactDOM,
  "react-dom/client": ReactDOMClient,
  "react/jsx-runtime": JsxRuntime,
  "react/jsx-dev-runtime": JsxDevRuntime,
};

/**
 * ``require`` handed to a bundle factory. React resolves to the host copy so
 * hooks and context share one dispatcher; anything else is reported as
 * unsupported instead of crashing the whole bundle.
 */
export function createDshRequire(
  pluginId: string,
  onUnsupported?: (specifier: string) => void,
): (specifier: string) => unknown {
  return (specifier: string) => {
    if (specifier in HOST_MODULES) return HOST_MODULES[specifier];
    onUnsupported?.(specifier);
    console.warn(`[dsh-ui] ${pluginId} required unsupported module: ${specifier}`);
    return {};
  };
}

/** Execute a fetched bundle source; the blob import calls ``__ModuleLoader__.load``. */
export async function importDshClientSource(source: string): Promise<void> {
  const blob = new Blob([source], { type: "text/javascript" });
  const url = URL.createObjectURL(blob);
  try {
    await import(/* @vite-ignore */ url);
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** Drop every registered factory (called when plugin UIs are reloaded). */
export function resetDshModuleLoader(): void {
  factories.clear();
}
