import type { ComponentType } from "react";
import type { HappyClawPluginUIHost } from "../toolRenderers/types";

/**
 * Plugin page contract v1.1.
 *
 * A page is a full-screen view owned by one plugin and reached through
 * ``/plugins/:pluginId/:pageId``. It runs as same-origin trusted ESM in the
 * Dashboard page and is **not** sandboxed — the same trust model as surfaces.
 */
export interface PluginPageProps {
  pluginId: string;
  pageId: string;
  host: HappyClawPluginUIHost;
  locale: string;
  theme: "light" | "dark";
}

export interface PluginPageRegistration {
  /** Page id from ``plugin.yaml`` → ``ui.pages[].id``. */
  id: string;
  /** Optional label; the sidebar/header falls back to the manifest title. */
  title?: string;
  component: ComponentType<PluginPageProps>;
}

export interface RegisteredPluginPage extends PluginPageRegistration {
  pluginId: string;
  host: HappyClawPluginUIHost;
}
