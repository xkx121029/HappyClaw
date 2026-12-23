/**
 * Route prefetching.
 *
 * Every page is a lazy chunk; hovering or focusing a nav item starts the
 * download so the click feels instant. Failures are ignored — the real
 * navigation still loads the chunk and shows the normal error state.
 */
const loaders: Record<string, () => Promise<unknown>> = {
  "/home": () => import("@/pages/HomePage"),
  "/chat": () => import("@/pages/ChatPage"),
  "/experts": () => import("@/pages/ExpertsPage"),
  "/tasks": () => import("@/pages/TasksPage"),
  "/personalization": () => import("@/pages/personalization/PersonalizationPage"),
  "/admin/models": () => import("@/pages/admin/ModelsPage"),
  "/token-usage": () => import("@/pages/UsagePage"),
  "/mobile/sessions": () => import("@/pages/mobile/MobileSessionsPage"),
  "/mobile/control": () => import("@/pages/mobile/MobileControlPage"),
  "/mobile/info": () => import("@/pages/mobile/MobileInfoPage"),
  "/connectors": () => import("@/pages/ConnectorsPage"),
  "/skill-packages": () => import("@/pages/SkillsPage"),
  "/knowledge-bases": () => import("@/pages/KnowledgePage"),
  "/bridge": () => import("@/pages/BridgePage"),
  "/workbench": () => import("@/pages/workbench/WorkbenchPage"),
  "/remote-desktop": () => import("@/pages/RemoteDesktopPage"),
  "/acp": () => import("@/pages/AcpPage"),
  "/admin/backend": () => import("@/pages/admin/StoragePage"),
  "/admin/plugins": () => import("@/pages/admin/PluginsPage"),
  "/admin/security": () => import("@/pages/admin/SecurityPage"),
  "/admin/advanced": () => import("@/pages/admin/AdvancedPage"),
  "/admin/migrate": () => import("@/pages/admin/MigratePage"),
  "/agent-config": () => import("@/pages/AgentConfigPage"),
  "/solo": () => import("@/pages/SoloPage"),
  "/bao": () => import("@/pages/BaoPage"),
};

const started = new Set<string>();

export function prefetchPath(path: string): void {
  const clean = path.split("?")[0] ?? path;
  if (started.has(clean)) return;
  const loader = loaders[clean];
  if (!loader) return;
  started.add(clean);
  void loader().catch(() => {
    // A failed prefetch must not surface; the route load will retry.
    started.delete(clean);
  });
}
