import { createElement, lazy, Suspense } from "react";

import { request } from "@/api/client";
import i18n from "@/i18n";
import {
  listPluginSurfaceInfo,
  registerPluginSurface,
} from "../surfaces/registry";
import {
  readPluginData,
  subscribePluginData,
  subscribePluginEvent,
} from "../surfaces/data";
import { PLUGIN_UI_API_VERSION, isSurfaceSlot } from "../surfaces/types";
import { registerPluginPage } from "../pages/registry";
import {
  mergePatchedToolOutput,
  parseHappyClawToolOutput,
} from "./parseToolOutput";
import { registerToolRenderer } from "./registry";
import type {
  HappyClawPluginUIHost,
  ToolRenderContext,
  ToolRendererRegistration,
} from "./types";

let contextOverride: Partial<ToolRenderContext> = {};
let dockHandlers: {
  openSidePanel?: (opts: {
    callId: string;
    title?: string;
    toolName?: string;
  }) => void;
  closeSidePanel?: (callId: string) => void;
} = {};

type ToolResultPatcher = (callId: string, nextData: unknown) => void;
let toolResultPatcher: ToolResultPatcher | null = null;

/** Chat session wires L2 ``patchResult`` so tool UIs can rewrite their data. */
export function setPluginUiToolResultPatcher(
  patcher: ToolResultPatcher | null,
): void {
  toolResultPatcher = patcher;
}

/** Chat page wires dock open/close for plugin ``host.openSidePanel``. */
export function setPluginUiDockHandlers(handlers: typeof dockHandlers): void {
  dockHandlers = handlers;
}

/** Chat page sets agent/thread so plugin UIs can call scoped APIs. */
export function setPluginUiToolContext(
  partial: Partial<ToolRenderContext>,
): void {
  contextOverride = { ...contextOverride, ...partial };
}

function readTheme(): "light" | "dark" {
  if (typeof document === "undefined") return "light";
  const attr = document.documentElement.getAttribute("data-theme");
  if (attr === "dark") return "dark";
  if (document.documentElement.classList.contains("dark")) return "dark";
  return "light";
}

/**
 * Markdown renderer for plugin UIs, loaded on first use. The shell imports the
 * tool-renderer host eagerly; keeping react-markdown/KaTeX behind a lazy chunk
 * removes ~126 KB gzip from the first screen.
 */
const LazyMarkdown = lazy(() =>
  import("@/components/Markdown").then((mod) => ({ default: mod.Markdown })),
);

function createHost(defaultPluginId: string): HappyClawPluginUIHost {
  const host: HappyClawPluginUIHost = {
    apiVersion: PLUGIN_UI_API_VERSION,
    registerRenderer(reg) {
      const pluginId = reg.pluginId ?? defaultPluginId;
      const full: ToolRendererRegistration = {
        id: reg.id,
        pluginId,
        tools: reg.tools,
        component: reg.component,
      };
      registerToolRenderer(full);
    },
    getToolContext(): ToolRenderContext {
      return {
        agentId: contextOverride.agentId ?? null,
        threadId: contextOverride.threadId ?? null,
        locale: contextOverride.locale ?? i18n.language ?? "en",
        theme: contextOverride.theme ?? readTheme(),
      };
    },
    patchResult(callId: string, nextData: unknown) {
      if (!callId) return;
      toolResultPatcher?.(callId, nextData);
    },
    request<T = unknown>(path: string, init?: RequestInit) {
      return request<T>(path, init as Parameters<typeof request>[1]);
    },
    openSidePanel(opts) {
      dockHandlers.openSidePanel?.(opts);
    },
    closeSidePanel(callId) {
      dockHandlers.closeSidePanel?.(callId);
    },
    surfaces: {
      supports: isSurfaceSlot,
      list(slot) {
        return listPluginSurfaceInfo(slot);
      },
      register(reg) {
        return registerPluginSurface(defaultPluginId, reg, host);
      },
    },
    data: {
      read<T = unknown>(domain: string) {
        return readPluginData<T>(domain);
      },
      subscribe<T = unknown>(domain: string, cb: (value: T) => void) {
        return subscribePluginData<T>(domain, cb);
      },
    },
    events: {
      on<T = unknown>(event: string, cb: (payload: T) => void) {
        return subscribePluginEvent<T>(event, cb);
      },
    },
    pages: {
      register(reg) {
        return registerPluginPage(defaultPluginId, reg, host);
      },
    },
    ui: {
      markdown(content: string) {
        return createElement(
          Suspense,
          { fallback: null },
          createElement(LazyMarkdown, { text: content }),
        );
      },
    },
    get context() {
      return {
        locale: contextOverride.locale ?? i18n.language ?? "en",
        theme: contextOverride.theme ?? readTheme(),
      };
    },
  };
  return host;
}

/** Host bound to ``builtin`` for first-party renderers. */
export const builtinPluginHost: HappyClawPluginUIHost = createHost("builtin");

/** Build a host scoped to an installed plugin id (for dynamic UI modules). */
export function createPluginUiHost(pluginId: string): HappyClawPluginUIHost {
  return createHost(pluginId);
}

export { mergePatchedToolOutput, parseHappyClawToolOutput };
