import type { ComponentType, ReactNode } from "react";
import type {
  DataDomain,
  ProductEventName,
  SurfaceRegistration,
  SurfaceSlot,
} from "../surfaces/types";
import type { PluginPageRegistration } from "../pages/types";

/** Parsed ``happyclaw_ui`` envelope from a tool JSON string output. */
export interface HappyClawUiHint {
  renderer: string;
  version?: number;
}

export interface ParsedToolOutput {
  /** True when ``output`` parsed as JSON object. */
  isJson: boolean;
  raw: unknown;
  happyclawUi?: HappyClawUiHint;
  data?: unknown;
  text?: string;
}

export type ToolRenderStatus = "running" | "done" | "error";

export interface ToolRenderContext {
  agentId: string | null;
  threadId: string | null;
  locale: string;
  theme: "light" | "dark";
}

export interface ToolRenderProps {
  pluginId: string;
  toolName: string;
  displayName?: string;
  callId?: string;
  status: ToolRenderStatus;
  args: unknown;
  /** Parsed ``data`` field, or full parsed object / raw string. */
  data: unknown;
  textFallback?: string;
  host: HappyClawPluginUIHost;
  /** Original tool output string (for builtins that need media parsing). */
  output?: string;
  isStreaming: boolean;
  hideMediaPreview?: boolean;
  onAcpPermissionSelect?: (message: string) => void;
  agentId?: string | null;
}

export interface ToolRendererRegistration {
  /** Plugin-local renderer id (matches ``happyclaw_ui.renderer``). */
  id: string;
  /** Owning plugin id (``builtin`` for first-party renderers). */
  pluginId: string;
  /** Tool names this renderer handles when ``happyclaw_ui`` is absent. */
  tools?: string[];
  component: ComponentType<ToolRenderProps>;
}

export interface OpenSidePanelOptions {
  callId: string;
  title?: string;
  toolName?: string;
}

export interface PluginSurfacesHostApi {
  /** True only for slots the current Dashboard actually renders. */
  supports(slot: string): slot is SurfaceSlot;
  list(slot: SurfaceSlot): Array<{ id: string; title: string; order: number }>;
  /** Register a component into a slot; returns its dispose function. */
  register(reg: SurfaceRegistration): () => void;
}

export interface PluginDataHostApi {
  read<T = unknown>(domain: DataDomain): Promise<T>;
  subscribe<T = unknown>(
    domain: DataDomain,
    cb: (value: T) => void,
  ): () => void;
}

export interface PluginEventsHostApi {
  on<T = unknown>(
    event: ProductEventName,
    cb: (payload: T) => void,
  ): () => void;
}

export interface PluginPagesHostApi {
  /** Register a full page; returns its dispose function. */
  register(reg: PluginPageRegistration): () => void;
}

export interface PluginUiKitHostApi {
  /** Render trusted plugin text as Markdown with the host's renderer. */
  markdown(content: string): ReactNode;
}

export interface HappyClawPluginUIHost {
  /** Host contract version; v1 = 1. */
  apiVersion: 1;
  registerRenderer(
    reg: Omit<ToolRendererRegistration, "pluginId"> & { pluginId?: string },
  ): void;
  getToolContext(): ToolRenderContext;
  /** L2: update display payload for a tool call without re-running the LLM. */
  patchResult(callId: string, nextData: unknown): void;
  /** Authenticated HappyClaw API request (path starts with ``/`` under ``/api``). */
  request<T = unknown>(path: string, init?: RequestInit): Promise<T>;
  /** Open this tool call's UI in the chat side dock (one tab per callId). */
  openSidePanel(opts: OpenSidePanelOptions): void;
  /** Close the side dock tab for this tool call, if open. */
  closeSidePanel(callId: string): void;
  /** v1: mount a plugin-owned information view into a host slot. */
  surfaces: PluginSurfacesHostApi;
  /** v1: read-only product data domains. */
  data: PluginDataHostApi;
  /** v1: product events derived from real backend state. */
  events: PluginEventsHostApi;
  /** v1.1: full pages rendered inside the plugin's sidebar section. */
  pages: PluginPagesHostApi;
  /** v1.1: host-provided UI primitives (currently Markdown). */
  ui: PluginUiKitHostApi;
  context: { locale: string; theme: "light" | "dark" };
}

/** Shape expected from ``ui/dist/index.js``. */
export interface PluginUiModule {
  setup?: (host: HappyClawPluginUIHost) => void | (() => void);
  default?: {
    setup?: (host: HappyClawPluginUIHost) => void | (() => void);
  };
}

export interface PluginUiManifest {
  renderers?: Array<{
    id: string;
    tools?: string[];
  }>;
}
