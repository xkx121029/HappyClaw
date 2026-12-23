import { lazy } from "react";
import { Navigate, Route, Routes } from "react-router-dom";

const HomePage = lazy(() => import("@/pages/HomePage"));
const ChatPage = lazy(() => import("@/pages/ChatPage"));
const ExpertsPage = lazy(() => import("@/pages/ExpertsPage"));
const ExpertDetailPage = lazy(() => import("@/pages/ExpertDetailPage"));
const TasksPage = lazy(() => import("@/pages/TasksPage"));
const PersonalizationPage = lazy(() => import("@/pages/personalization/PersonalizationPage"));
const ModelsPage = lazy(() => import("@/pages/admin/ModelsPage"));
const UsagePage = lazy(() => import("@/pages/UsagePage"));
const MobileSessionsPage = lazy(() => import("@/pages/mobile/MobileSessionsPage"));
const MobileControlPage = lazy(() => import("@/pages/mobile/MobileControlPage"));
const MobileInfoPage = lazy(() => import("@/pages/mobile/MobileInfoPage"));
const MobileBaoPage = lazy(() => import("@/pages/mobile/MobileBaoPage"));
const ConnectorsPage = lazy(() => import("@/pages/ConnectorsPage"));
const SkillsPage = lazy(() => import("@/pages/SkillsPage"));
const KnowledgePage = lazy(() => import("@/pages/KnowledgePage"));
const BridgePage = lazy(() => import("@/pages/BridgePage"));
const WorkbenchPage = lazy(() => import("@/pages/workbench/WorkbenchPage"));
const RemoteDesktopPage = lazy(() => import("@/pages/RemoteDesktopPage"));
const AcpPage = lazy(() => import("@/pages/AcpPage"));
const StoragePage = lazy(() => import("@/pages/admin/StoragePage"));
const PluginsPage = lazy(() => import("@/pages/admin/PluginsPage"));
const SecurityPage = lazy(() => import("@/pages/admin/SecurityPage"));
const AdvancedPage = lazy(() => import("@/pages/admin/AdvancedPage"));
const EvolutionPage = lazy(() => import("@/pages/admin/EvolutionPage"));
const AgentConfigPage = lazy(() => import("@/pages/AgentConfigPage"));
const SoloPage = lazy(() => import("@/pages/SoloPage"));
const BaoPage = lazy(() => import("@/pages/BaoPage"));
const SetupPage = lazy(() => import("@/pages/SetupPage"));
const MigratePage = lazy(() => import("@/pages/admin/MigratePage"));
const PluginPageHost = lazy(() => import("@/pages/PluginPageHost"));
const NotFoundPage = lazy(() => import("@/pages/NotFoundPage"));

export function AppRoutes() {
  return (
    <Routes>
      <Route path="/" element={<Navigate to="/home" replace />} />
      <Route path="/home" element={<HomePage />} />

      <Route path="/chat" element={<ChatPage />} />
      <Route path="/chat/:agentId" element={<ChatPage />} />
      <Route path="/chat/:agentId/:threadId" element={<ChatPage />} />

      <Route path="/experts" element={<ExpertsPage />} />
      <Route path="/experts/:agentId" element={<ExpertDetailPage />} />
      <Route path="/tasks" element={<TasksPage />} />

      <Route path="/personalization" element={<PersonalizationPage />} />
      <Route path="/personalization/:tab" element={<PersonalizationPage />} />
      <Route path="/channels" element={<Navigate to="/personalization/channels" replace />} />
      <Route path="/personalization/acp" element={<Navigate to="/acp" replace />} />
      <Route path="/skills" element={<Navigate to="/personalization/skills" replace />} />
      <Route path="/subagents" element={<Navigate to="/personalization/subagents" replace />} />
      <Route path="/mbti" element={<Navigate to="/personalization/mbti" replace />} />
      <Route path="/memory" element={<Navigate to="/personalization/memory" replace />} />

      <Route path="/admin/models" element={<ModelsPage />} />
      <Route path="/models" element={<Navigate to="/admin/models" replace />} />
      <Route path="/admin/shared-models" element={<Navigate to="/admin/models" replace />} />
      <Route path="/token-usage" element={<UsagePage />} />
      <Route path="/usage" element={<Navigate to="/token-usage" replace />} />

      <Route path="/mobile" element={<Navigate to="/mobile/sessions" replace />} />
      <Route path="/mobile/sessions" element={<MobileSessionsPage />} />
      <Route path="/mobile/control" element={<MobileControlPage />} />
      <Route path="/mobile/info" element={<MobileInfoPage />} />
      <Route path="/mobile/bao" element={<MobileBaoPage />} />

      <Route path="/connectors" element={<ConnectorsPage />} />
      <Route path="/skill-packages" element={<SkillsPage />} />
      <Route path="/knowledge-bases" element={<KnowledgePage />} />
      <Route path="/knowledge" element={<Navigate to="/knowledge-bases" replace />} />
      <Route path="/bridge" element={<BridgePage />} />

      <Route path="/workbench" element={<WorkbenchPage />} />
      <Route path="/workbench/:tab" element={<WorkbenchPage />} />
      <Route path="/terminal" element={<Navigate to="/workbench/terminal" replace />} />
      <Route path="/remote-browser" element={<Navigate to="/workbench/browser" replace />} />

      <Route path="/remote-desktop" element={<RemoteDesktopPage />} />
      <Route path="/remote-desktop/:tab" element={<RemoteDesktopPage />} />
      <Route path="/remote-phone" element={<Navigate to="/remote-desktop/link" replace />} />
      <Route path="/remote-android" element={<Navigate to="/remote-desktop/link" replace />} />
      <Route
        path="/remote-desktop/phone"
        element={<Navigate to="/remote-desktop/link" replace />}
      />
      <Route
        path="/remote-desktop/phone/screen"
        element={<Navigate to="/remote-desktop/link" replace />}
      />
      <Route
        path="/remote-desktop/phone/shell"
        element={<Navigate to="/remote-desktop/link" replace />}
      />

      <Route path="/acp" element={<AcpPage />} />

      <Route path="/admin" element={<Navigate to="/admin/backend" replace />} />
      <Route path="/admin/backend" element={<StoragePage />} />
      <Route path="/admin/storage" element={<Navigate to="/admin/backend" replace />} />
      <Route path="/admin/plugins" element={<PluginsPage />} />
      <Route path="/plugins" element={<Navigate to="/admin/plugins" replace />} />
      <Route path="/admin/security" element={<SecurityPage />} />
      <Route path="/admin/audit" element={<Navigate to="/admin/security?tab=audit" replace />} />
      <Route path="/admin/advanced" element={<AdvancedPage />} />
      <Route path="/admin/migrate" element={<MigratePage />} />
      <Route path="/migrate" element={<Navigate to="/admin/migrate" replace />} />
      <Route path="/admin/evolution" element={<EvolutionPage />} />
      <Route path="/evolution" element={<Navigate to="/admin/evolution" replace />} />
      <Route path="/advanced-settings" element={<Navigate to="/admin/advanced" replace />} />
      <Route path="/environments" element={<Navigate to="/admin/advanced" replace />} />
      <Route path="/updates" element={<Navigate to="/admin/advanced?tab=updates" replace />} />
      <Route path="/admin/updates" element={<Navigate to="/admin/advanced?tab=updates" replace />} />
      <Route path="/admin/voice" element={<Navigate to="/admin/models?tab=voice" replace />} />
      <Route path="/admin/users" element={<Navigate to="/chat" replace />} />
      <Route path="/admin/sso" element={<Navigate to="/chat" replace />} />
      <Route path="/admin/agents" element={<Navigate to="/chat" replace />} />

      <Route path="/agent-config" element={<AgentConfigPage />} />
      <Route path="/solo" element={<SoloPage />} />
      <Route path="/bao" element={<BaoPage />} />
      <Route path="/setup" element={<SetupPage />} />

      <Route path="/plugins/:pluginId/:pageId?" element={<PluginPageHost />} />

      <Route path="/workspace" element={<Navigate to="/experts" replace />} />
      <Route path="/sessions" element={<Navigate to="/chat" replace />} />
      <Route path="/cron-jobs" element={<Navigate to="/tasks" replace />} />
      <Route path="/orca/cron" element={<Navigate to="/tasks" replace />} />
      <Route path="/happyclaw/cron" element={<Navigate to="/tasks" replace />} />
      <Route path="/orca/channels" element={<Navigate to="/personalization/channels" replace />} />
      <Route
        path="/happyclaw/channels"
        element={<Navigate to="/personalization/channels" replace />}
      />
      <Route path="/orca/admin/users" element={<Navigate to="/chat" replace />} />
      <Route path="/happyclaw/admin/users" element={<Navigate to="/chat" replace />} />
      <Route path="/orca/admin/audit" element={<Navigate to="/admin/security?tab=audit" replace />} />
      <Route
        path="/happyclaw/admin/audit"
        element={<Navigate to="/admin/security?tab=audit" replace />}
      />
      <Route path="/pwa-debug" element={<Navigate to="/admin/advanced" replace />} />
      <Route path="/motion-preview" element={<Navigate to="/home" replace />} />

      <Route path="*" element={<NotFoundPage />} />
    </Routes>
  );
}

/** Routes that own the full content area (no page padding, no scroll wrapper). */
export function isFullscreenPath(pathname: string): boolean {
  return (
    pathname.startsWith("/chat") ||
    pathname.startsWith("/solo") ||
    pathname.startsWith("/workbench") ||
    pathname.startsWith("/bao") ||
    pathname.startsWith("/remote-desktop")
  );
}

/** Routes that take over the entire viewport with no application shell chrome. */
export function isOverlayPath(pathname: string): boolean {
  return pathname.startsWith("/setup");
}
