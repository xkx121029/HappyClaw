/**
 * The real DSH kernel, in-process.
 *
 * HappyClaw does not spawn ``dsh``: it loads the same ``@deepseek-ai/cordis``
 * runtime that DeepSeek Harness ships (vendored under ``./vendor``) inside its
 * own Node runner, provides the host services through ``ctx.provide()`` and
 * mounts the bundle with ``ctx.plugin()``. A plugin therefore gets a genuine
 * Cordis context: inject resolution, fibers, scoped effects, events, logger
 * and the real ``@deepseek-ai/dsh-tools`` / ``schemastery`` packages.
 */

import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { Context } from "./vendor/node_modules/@deepseek-ai/cordis/lib/index.js";

const VENDOR_ROOT = new URL("./vendor/node_modules/", import.meta.url);
const CORDIS_PACKAGE = new URL("./vendor/node_modules/@deepseek-ai/cordis/package.json", import.meta.url);

function readCordisVersion() {
  try {
    return JSON.parse(readFileSync(CORDIS_PACKAGE, "utf8")).version ?? null;
  } catch {
    return null;
  }
}

function vendoredPackages() {
  try {
    const names = readdirSync(new URL("./vendor/node_modules/@deepseek-ai/", import.meta.url))
      .filter((name) => !name.startsWith("."))
      .sort();
    return names.map((name) => `@deepseek-ai/${name}`);
  } catch {
    return [];
  }
}

/** Facts reported to the host so ``/status`` can name the kernel honestly. */
export function kernelInfo() {
  return {
    name: "@deepseek-ai/cordis",
    version: readCordisVersion(),
    mode: "in-process",
    vendor: fileURLToPath(VENDOR_ROOT),
    packages: vendoredPackages(),
  };
}

/**
 * Create the root Cordis context and register the host services on it.
 *
 * Root-level ``provide`` keeps the services visible to every plugin fiber
 * (including plugins that read them through ``ctx.get()`` without declaring
 * them in ``inject``), which mirrors how DSH's boot app exposes host services.
 *
 * @param {{services: Record<string, unknown>}} options
 */
export function createKernel({ services }) {
  const ctx = new Context();
  const provided = [];
  for (const [name, value] of Object.entries(services || {})) {
    try {
      ctx.provide(name, value);
      provided.push(name);
    } catch (error) {
      // A service name that collides with a Cordis built-in is skipped rather
      // than failing the whole boot; the mount report shows what was provided.
      provided.push(`!${name}:${String(error && error.message ? error.message : error)}`);
    }
  }
  return { ctx, info: { ...kernelInfo(), provided } };
}

/** Unload every plugin fiber. Best effort: used by tests and graceful stop. */
export async function disposeKernel(ctx) {
  try {
    await ctx.fiber?.dispose?.();
  } catch {
    /* the process is going away anyway */
  }
}
