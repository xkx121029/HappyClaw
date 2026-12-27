/**
 * Module resolution for the in-process DSH kernel.
 *
 * HappyClaw vendors the real DeepSeek Harness kernel packages under
 * ``./vendor/node_modules`` (``@deepseek-ai/cordis`` 4.2.0, ``cosmokit``,
 * ``schemastery``, ``dsh-tools`` and the rest of their closure). A bundle
 * installed from the DSH market lives outside this package and resolves bare
 * specifiers against its own ``node_modules`` first; anything it cannot find
 * there is served from the vendored kernel, so a plugin written for DSH runs
 * against the same Cordis instance the host uses.
 *
 * ``@deepseek-ai/*`` always resolves to the vendored copy: two Cordis copies
 * would mean two service stores. ``zod``/``yaml``/``p-limit``/``@standard-schema``
 * prefer the bundle's own copy when present and fall back to ours.
 *
 * CJS bundles (the common DSH host entry shape) bypass ESM hooks, so
 * :func:`installCjsHooks` patches ``Module._resolveFilename`` with the same
 * policy.
 */

import Module, { createRequire } from "node:module";
import { pathToFileURL } from "node:url";

const VENDOR_DIR = new URL("./vendor/", import.meta.url);
const vendorRequire = createRequire(new URL("./package.json", VENDOR_DIR));

/** Packages a bundle may import without shipping them itself. */
const VENDOR_EXTERNALS = new Set([
  "zod",
  "yaml",
  "p-limit",
  "@standard-schema/spec",
  "node-addon-require-builtin",
]);

/** Historical alias some bundles still use for the ESM schemastery entry. */
const ALIASES = new Map([["@deepseek-ai/schemastery/esm", "@deepseek-ai/schemastery"]]);

/** Last-resort shims if the vendor tree is absent from a trimmed install. */
const SHIMS = new Map([
  ["@deepseek-ai/dsh-tools", "./shims/dsh-tools.mjs"],
  ["@deepseek-ai/schemastery", "./shims/schemastery.mjs"],
  ["@deepseek-ai/schemastery/esm", "./shims/schemastery.mjs"],
]);

function normalize(specifier) {
  return ALIASES.get(specifier) ?? specifier;
}

function packageName(specifier) {
  if (specifier.startsWith("@")) return specifier.split("/").slice(0, 2).join("/");
  return specifier.split("/")[0];
}

function isVendorPackage(specifier) {
  return specifier.startsWith("@deepseek-ai/") || VENDOR_EXTERNALS.has(packageName(specifier));
}

/** Resolve ``specifier`` against the vendored tree; ``null`` when absent. */
export function resolveVendor(specifier) {
  try {
    return vendorRequire.resolve(normalize(specifier));
  } catch {
    return null;
  }
}

export async function resolve(specifier, context, nextResolve) {
  const target = normalize(specifier);
  if (!isVendorPackage(target)) return nextResolve(specifier, context);

  const vendored = resolveVendor(target);
  // ``@deepseek-ai/*`` is pinned to the kernel copy so every plugin shares one
  // Cordis service store. External helpers prefer the bundle's own version.
  if (target.startsWith("@deepseek-ai/") && vendored) {
    return { url: pathToFileURL(vendored).href, shortCircuit: true };
  }
  try {
    return await nextResolve(specifier, context);
  } catch (error) {
    if (vendored) return { url: pathToFileURL(vendored).href, shortCircuit: true };
    const shim = SHIMS.get(target);
    if (shim && String(error && error.code) === "ERR_MODULE_NOT_FOUND") {
      return { url: new URL(shim, import.meta.url).href, shortCircuit: true };
    }
    throw error;
  }
}

let cjsInstalled = false;

/**
 * Teach CommonJS ``require()`` the same vendor fallback as the ESM hook.
 * Safe to call more than once.
 */
export function installCjsHooks() {
  if (cjsInstalled) return;
  cjsInstalled = true;
  const original = Module._resolveFilename;
  Module._resolveFilename = function resolveFilename(request, parent, isMain, options) {
    const target = normalize(request);
    if (!isVendorPackage(target)) {
      return original.call(this, request, parent, isMain, options);
    }
    const vendored = resolveVendor(target);
    if (vendored && target.startsWith("@deepseek-ai/")) return vendored;
    try {
      return original.call(this, request, parent, isMain, options);
    } catch (error) {
      if (vendored && error && error.code === "MODULE_NOT_FOUND") return vendored;
      throw error;
    }
  };
}
