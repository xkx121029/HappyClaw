import * as React from "react";
import * as ReactJSX from "react/jsx-runtime";
import { builtinPluginHost } from "./host";
import { registerToolRenderer } from "./registry";
import type { ToolRenderProps } from "./types";

let builtinsRegistered = false;

declare global {
  interface Window {
    __HAPPYCLAW_REACT__?: typeof React;
    __HAPPYCLAW_JSX__?: typeof ReactJSX;
    /** Legacy global names from before the rebrand, kept for already-built third-party plugins. */
    __HAPPYCLAW_REACT__?: typeof React;
  }
}

/** Expose React for plugin ESM blobs (no bundler import map). */
function exposeReactGlobals(): void {
  if (typeof window === "undefined") return;
  window.__HAPPYCLAW_REACT__ = React;
  window.__HAPPYCLAW_JSX__ = ReactJSX;
  window.__HAPPYCLAW_REACT__ = React;
}

/** Load the default card lazily so it stays out of the app shell chunk. */
const LazyDefaultToolRenderer = React.lazy(() =>
  import("./builtin/DefaultToolRenderer").then((mod) => ({
    default: mod.DefaultToolRenderer,
  })),
);

function DefaultToolRendererHost(props: ToolRenderProps) {
  return React.createElement(
    React.Suspense,
    { fallback: null },
    React.createElement(LazyDefaultToolRenderer, props),
  );
}

/** Register first-party fallback renderer once. */
export function ensureBuiltinToolRenderers(): void {
  if (builtinsRegistered) return;
  builtinsRegistered = true;
  exposeReactGlobals();
  registerToolRenderer({
    id: "default",
    pluginId: "builtin",
    component: DefaultToolRendererHost,
  });
  void builtinPluginHost;
}

/** Test helper: allow re-registering builtins after ``clearToolRenderers``. */
export function resetBuiltinToolRenderersForTests(): void {
  builtinsRegistered = false;
}
