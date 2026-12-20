import { useState, useCallback, useEffect, useRef, useMemo } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { useNavigate, useParams, useLocation } from "react-router-dom";
import {
  PanelLeftOpen,
  GraduationCap,
  Users,
  Globe,
  FilePen,
  Terminal,
  FolderOpen,
  FolderPlus,
  Activity,
  MoreHorizontal,
  Search,
  Download,
  Plus,
  Zap,
} from "lucide-react";
import { Alert, App, Button, Dropdown, Tooltip } from "antd";
import type { MenuProps } from "antd";
import cx from "classnames";
import { message as antMessage } from "@/utils/antdMessage";
import { showConfirmModal } from "../../utils/confirmModal";
import PlanReadyCard from "./components/PlanReadyCard";
import { useIsMobile } from "../../hooks/useIsMobile";
import { useHitlEnabled } from "../../hooks/useHitlEnabled";
import { useCurrentUser } from "../../hooks/useCurrentUser";
import { navAllowed, userCan } from "../../utils/permissions";
import { useChat } from "./hooks/useChat";
import { useSessions, fetchAndSyncSessionArtifacts } from "./hooks/useSessions";
import { setActiveQuickChatThread } from "./quickChatState";
import * as chatStore from "./hooks/chatStore";
import { formatRunUsage, assistantTurnsFromEnd } from "./utils/chatMessages";
import { findMessageHits } from "./utils/messageSearch";
import {
  buildTranscriptLines,
  buildTranscriptMarkdown,
  downloadTextFile,
  sanitizeTranscriptFileName,
} from "./utils/exportTranscript";
import { formatMessageTime } from "../../utils/formatMessageTime";
import { useServerTimezone } from "../../hooks/useServerTimezone";
import { useChatSidebarState } from "./hooks/useChatSidebarState";
import { useChatHistoryRail } from "./hooks/useChatHistoryRail";
import { useChatDockPanel } from "./hooks/useChatDockPanel";
import { useChatPresentFile } from "./hooks/useChatPresentFile";
import { useChatSend, type ChatSendOverrides } from "./hooks/useChatSend";
import {
  useChatMessageQueue,
  type ChatQueueFlushContext,
  type QueuedChatItem,
} from "./hooks/useChatMessageQueue";
import { useChatNavigation } from "./hooks/useChatNavigation";
import { useChatSessionActions } from "./hooks/useChatSessionActions";

import { useChatComposerResources } from "./hooks/useChatComposerResources";
import {
  HAPPYCLAW_EXPERT_ID,
  ensureHappyClawAgent,
  hasHappyClawAgent,
} from "./utils/ensureDefaultExpert";
import type { HitlSessionPolicy } from "./utils/hitlSessionPolicy";
import { mentionedExpertIds } from "./utils/expertMention";
import {
  isDefaultWorkspacePath,
  useAgentWorkspaces,
  workspaceBasename,
} from "./hooks/useAgentWorkspaces";
import { createWorkspaceAgent } from "./utils/workspaceAgent";
import WorkspaceFolderPicker from "./components/WorkspaceFolderPicker";
import WorkspaceNoticeBar from "./components/WorkspaceNoticeBar";
import {
  mergeAllowTools,
  parseHitlSessionPolicy,
} from "./utils/hitlSessionPolicy";
import { useChatContextWindow } from "./hooks/useChatContextWindow";
import {
  disableProviderStreamUsage,
  providerIdForTurn,
} from "../../utils/disableProviderStreamUsage";
import { useBrowserToolDetection } from "./hooks/useBrowserToolDetection";
import { useSkillRecordingWorkflow } from "./hooks/useSkillRecordingWorkflow";
import { listDockFilePathsForTree } from "./utils/dockFilePath";
import {
  shouldJumpToChromeInstall,
  WORKBENCH_BROWSER_PATH,
} from "./utils/chromeInstallGate";
import { isFileToolName } from "./constants";
import { browserApi } from "../../api/modules/browser";
import { happyclawThreadsApi } from "../../api/modules/happyclawThreads";
import type { TokenUsage } from "../../api/types";
import type { ChatAttachment } from "./hooks/useChat";
import MessageList from "./components/MessageList";
import { PluginSurfaceSlot } from "../../plugins/surfaces";
import MessageSearchBar from "./components/MessageSearchBar";
import MobileActionSheet from "../../components/MobileActionSheet";
import NewSessionSheet from "./components/NewSessionSheet";
import ShortcutHelpDialog from "./components/ShortcutHelpDialog";
import ChatInput, { type ChatInputHandle } from "./components/ChatInput";
import WelcomeScreen from "./components/WelcomeScreen";
import AgentNotReadyScreen from "./components/AgentNotReadyScreen";
import ModelConfigEmpty from "./components/ModelConfigEmpty";
import AgentProfileDrawer from "../../components/AgentProfileDrawer";
import TrajectoryDrawer from "./components/TrajectoryDrawer";
import CommandPalette from "./components/CommandPalette";
import { useExpertChatWelcome } from "./hooks/useExpertQuickCards";
import { useSkills } from "../Agent/Skills/useSkills";
import { useChatSubagents } from "./hooks/useChatSubagents";
import {
  useAgent,
  selectEnabledExperts,
  projectChatAgentOption,
} from "../../context/AgentContext";
import { useLayoutMode } from "../../context/LayoutModeContext";
import { useBrowserSessionState } from "../../hooks/useBrowserSessionState";
import { prefetchVoiceConfig } from "../../hooks/useVoiceConfig";
import {
  canReadAgentRuntimeStatus,
  chatSkillCatalogAgentId,
  isSharedExpertViewer,
} from "../../utils/sharedExpert";
import { isTeamAgent } from "../../utils/teamAgent";
import { getDesktopBridge } from "../../utils/desktopBridge";
import ChatDockPanels from "./components/ChatDockPanels";
import type { ChatDockAddTabHandlers } from "./components/ChatDockPanel";
import { ChatFilePreviewProvider } from "./ChatFilePreviewContext";
import { ChatAgentProfileProvider } from "./ChatAgentProfileContext";
import {
  ChatToolDockProvider,
  dockTabIdForToolCall,
} from "./ChatToolDockContext";
import ChatSidebarPanel from "./components/ChatSidebarPanel";
import ChatTitleBar from "./components/ChatTitleBar";
import SessionShareMark from "./components/SessionShareMark";
import TeamChatBadge from "./components/TeamChatBadge";
import RemoteExpertHint from "./components/RemoteExpertHint";
import ChatComposerChrome from "./components/ChatComposerChrome";
import AskQuestionCard from "./components/AskQuestionCard";
import {
  findAutoResumableApproval,
  findPendingAsk,
  hasPendingHitl,
} from "./utils/pendingHitl";
import { isAgentChatReady } from "../../utils/agentError";
import { useMemoryMaintenance } from "./hooks/useMemoryMaintenance";
import MemoryMaintenanceBanner from "./components/MemoryMaintenanceBanner";
import { useHistoryMigration } from "./hooks/useHistoryMigration";
import HistoryMigrationBanner from "./components/HistoryMigrationBanner";
import { apiErrorMessage } from "../../utils/apiError";
import PwaInstallPrompt from "../../components/PwaInstallPrompt";
import { promptNeedsUserInput } from "../../utils/quickInputPrefill";
import { OPEN_NAV_RECORDS_EVENT } from "../../layouts/chatHistoryRail";
import {
  usePluginToolUis,
  setPluginUiDockHandlers,
} from "../../plugins/toolRenderers";
import styles from "./index.module.less";

export default function ChatPage() {
  return <ChatPageInner />;
}

function ChatPageInner() {
  const { t } = useTranslation();
  const { modal } = App.useApp();
  const navigate = useNavigate();
  const location = useLocation();
  prefetchVoiceConfig();
  const { agentId: routeAgentId, threadId } = useParams<{
    agentId?: string;
    threadId?: string;
  }>();
  usePluginToolUis({
    agentId: routeAgentId ?? null,
    threadId: threadId ?? null,
  });
  const isMobile = useIsMobile();
  const user = useCurrentUser();
  const { layoutMode } = useLayoutMode();
  const isMinimalLayout = layoutMode === "minimal";
  const canTerminal = userCan(user, "terminal");
  const canConfigureModels = navAllowed(user, "models");
  const chatHistoryRail = useChatHistoryRail();
  const [browserRecording, setBrowserRecording] = useState(false);
  const [browserRecordingId, setBrowserRecordingId] = useState<string | null>(
    null,
  );
  const [, setBrowserLastRecordingId] = useState<string | null>(null);
  const {
    sidebarOpen,
    setSidebarOpen,
    sidebarWidth,
    isSidebarResizing,
    sidebarElRef,
    handleSidebarResizeStart,
  } = useChatSidebarState(isMobile);

  // Pre-fill text from router state or module-level pending prefill
  // (set by cron-jobs suggestions before navigating here).
  // Stored as a ref (not state) so it never triggers a parent re-render —
  // re-renders would cause ChatInput to receive a new initialText prop and
  // potentially overwrite text the user is already editing.
  const prefillInputRef = useRef(
    chatStore.consumePendingPrefillText() ||
      ((location.state as { prefillInput?: string } | null)?.prefillInput ??
        ""),
  );
  // Imperative handle to push a new prefill into the already-mounted ChatInput.
  const chatInputRef = useRef<ChatInputHandle | null>(null);

  // Clear the router state after consuming prefillInput so it doesn't persist
  // on subsequent visits or page refreshes.
  useEffect(() => {
    if (prefillInputRef.current) {
      navigate(location.pathname, { replace: true, state: {} });
    }
    // Only run once on mount
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // When location.state arrives with a new prefillInput (component already mounted,
  // user navigated here again from another page), push it imperatively so we
  // never trigger a parent re-render that could disrupt the user's editing.
  useEffect(() => {
    const pending = chatStore.consumePendingPrefillText();
    const val =
      pending ||
      ((location.state as { prefillInput?: string } | null)?.prefillInput ??
        "");
    if (val && val !== prefillInputRef.current) {
      prefillInputRef.current = val;
      chatInputRef.current?.setPrefillText(val);
      navigate(location.pathname, { replace: true, state: {} });
    }
  }, [location.state, location.pathname, navigate]);

  const activeThreadId = threadId || null;

  const {
    activeAgentId,
    agents,
    setActiveAgent,
    refresh: refreshAgents,
    loading: agentsLoading,
  } = useAgent();
  const happyClawAgent = useMemo(
    () =>
      agents.find(
        (a) =>
          a.template_name === HAPPYCLAW_EXPERT_ID ||
          a.agent_id === HAPPYCLAW_EXPERT_ID,
      ) ?? null,
    [agents],
  );
  // Existing installs predate the built-in HappyClaw expert: create it once so
  // the chat page always has a ready default entry to land on.
  const ensuredHappyClawRef = useRef(false);
  const [happyClawEnsureSettled, setHappyClawEnsureSettled] = useState(false);
  useEffect(() => {
    if (ensuredHappyClawRef.current || agentsLoading || agents.length === 0)
      return;
    if (hasHappyClawAgent(agents)) return;
    ensuredHappyClawRef.current = true;
    void ensureHappyClawAgent().then((created) => {
      if (!created) {
        setHappyClawEnsureSettled(true);
        return;
      }
      void refreshAgents({ silent: true, force: true }).finally(() =>
        setHappyClawEnsureSettled(true),
      );
    });
  }, [agents, agentsLoading, refreshAgents]);

  // A bare `/chat` entry is the "default conversation": land on HappyClaw.
  // Explicit `/chat/:agentId` routes keep their expert, and the sidebar still
  // lists every expert's sessions, so old conversations stay reachable. While
  // HappyClaw is still being materialised, hold the landing instead of
  // silently falling back to the previously stored expert.
  const defaultEntryPending =
    !routeAgentId &&
    !happyClawAgent &&
    !happyClawEnsureSettled &&
    agents.length > 0;
  const resolvedAgentId =
    routeAgentId ??
    (defaultEntryPending ? null : happyClawAgent?.agent_id ?? activeAgentId);

  // Workspace = the executing expert's home. The harness has no per-turn cwd, so
  // the folder is read from the agent and switching means switching to the
  // expert bound to that folder.
  const { byAgent: agentWorkspaces, agentsRoot } = useAgentWorkspaces(
    agents,
    agents.length > 0,
  );
  const {
    sessions,
    loading: sessionsLoading,
    hasMore: sessionsHasMore,
    loadingMore: sessionsLoadingMore,
    createSession,
    deleteSession,
    renameSession,
    pinSession,
    fetchSessions,
    loadMoreSessions,
    fetchAllSessions,
    ensureThreadInList,
  } = useSessions(resolvedAgentId ?? null);

  const hitlEnabled = useHitlEnabled(resolvedAgentId);
  const activeAgent = useMemo(
    () => agents.find((a) => a.agent_id === resolvedAgentId) ?? null,
    [agents, resolvedAgentId],
  );
  const agentChatReady = isAgentChatReady(activeAgent?.state, activeAgent);
  const trajectoryEnabled =
    activeAgent !== null && activeAgent.config?.enable_trajectory !== false;
  const sharedExpertViewer = isSharedExpertViewer(activeAgent ?? {}, user);
  const isTeamChat = isTeamAgent(activeAgent);
  const [agentProfileOpen, setAgentProfileOpen] = useState(false);
  const [profileAgentId, setProfileAgentId] = useState<string | null>(null);
  const profileAgent = useMemo(() => {
    if (!profileAgentId || profileAgentId === activeAgent?.agent_id) {
      return activeAgent;
    }
    const found = agents.find((item) => item.agent_id === profileAgentId);
    if (found) return found;
    if (!activeAgent) return null;
    return {
      ...activeAgent,
      agent_id: profileAgentId,
      name: profileAgentId,
      kind: "expert",
      member_ids: undefined,
      description: null,
    };
  }, [profileAgentId, agents, activeAgent]);
  const profileOpenLabel = isTeamChat
    ? t("chat.agentProfile.openTeam")
    : t("chat.agentProfile.open");
  const ProfileIcon = isTeamChat ? Users : GraduationCap;
  const noAgents = !agentsLoading && agents.length === 0;

  // ---- Workspace switcher -------------------------------------------------
  const [workspacePickerOpen, setWorkspacePickerOpen] = useState(false);
  const [workspaceSubmitting, setWorkspaceSubmitting] = useState(false);
  const currentWorkspaceInfo = resolvedAgentId
    ? agentWorkspaces[resolvedAgentId]
    : undefined;
  const currentWorkspacePath =
    currentWorkspaceInfo?.workspaceDir ??
    (resolvedAgentId && agentsRoot ? `${agentsRoot}/${resolvedAgentId}` : null);
  const currentWorkspaceIsDefault = Boolean(
    currentWorkspacePath &&
      resolvedAgentId &&
      ((currentWorkspaceInfo && !currentWorkspaceInfo.workspaceDir) ||
        isDefaultWorkspacePath(currentWorkspacePath, agentsRoot) ||
        new RegExp(`[\\\\/]agents[\\\\/]${resolvedAgentId}$`, "i").test(
          currentWorkspacePath,
        )),
  );
  // The chip must name the scope the conversation actually writes to: a project
  // thread uses its project root, a conversation workspace uses
  // ``sessions/<thread_id>``. The expert home is only the fallback.
  const threadSession = useMemo(
    () =>
      activeThreadId
        ? sessions.find((session) => session.id === activeThreadId) ?? null
        : null,
    [activeThreadId, sessions],
  );
  const threadScope: "project" | "session" | null = threadSession?.projectId
    ? "project"
    : threadSession?.workspaceKind === "session"
    ? "session"
    : null;
  const threadScopePath =
    threadScope === "session"
      ? threadSession?.workspaceDir?.trim() || null
      : null;
  const workspaceLabel =
    threadScope === "project"
      ? threadSession?.projectName?.trim() ||
        t("chat.workspaceDefaultName", { defaultValue: "默认工作区" })
      : threadScope === "session"
      ? t("chat.workspaceSessionName", { defaultValue: "临时工作区" })
      : currentWorkspaceIsDefault || !currentWorkspacePath
      ? t("chat.workspaceDefaultName", { defaultValue: "默认工作区" })
      : workspaceBasename(currentWorkspacePath);
  const workspaceDisplayPath =
    threadScope === "session"
      ? threadScopePath
      : threadScope === "project"
      ? null
      : currentWorkspacePath;

  const handleChooseWorkspace = useCallback(
    async (path: string) => {
      const normalize = (value: string) =>
        value.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
      const normalized = normalize(path);
      // Picking a folder that is already some expert's home just switches to
      // that expert instead of creating a duplicate.
      const existing = agents.find((agent) => {
        const workspace = agentWorkspaces[agent.agent_id]?.workspaceDir;
        return workspace != null && normalize(workspace) === normalized;
      });
      if (existing) {
        setWorkspacePickerOpen(false);
        navigate(`/chat/${encodeURIComponent(existing.agent_id)}`);
        return;
      }
      if (!resolvedAgentId) return;
      setWorkspaceSubmitting(true);
      try {
        const templateId =
          currentWorkspaceInfo?.templateName || HAPPYCLAW_EXPERT_ID;
        const expertName = activeAgent?.name || "HappyClaw";
        const folder = workspaceBasename(path);
        const { agentId } = await createWorkspaceAgent({
          templateId,
          name: `${expertName} · ${folder}`,
          workspaceDir: path,
        });
        await refreshAgents({ silent: true, force: true });
        setWorkspacePickerOpen(false);
        navigate(`/chat/${encodeURIComponent(agentId)}`);
      } catch (error) {
        antMessage.error(
          t("chat.workspaceCreateFailed", {
            defaultValue: "创建工作区失败：{{message}}",
            message: error instanceof Error ? error.message : String(error),
          }),
        );
      } finally {
        setWorkspaceSubmitting(false);
      }
    },
    [
      activeAgent?.name,
      agentWorkspaces,
      agents,
      currentWorkspaceInfo?.templateName,
      navigate,
      refreshAgents,
      resolvedAgentId,
      t,
    ],
  );

  // ---- Conversation workspace (spec §3.2) --------------------------------
  const [sessionConverting, setSessionConverting] = useState(false);
  const [workspacePickerMode, setWorkspacePickerMode] = useState<
    "agent" | "thread"
  >("agent");

  const workspaceMenuItems = useMemo<MenuProps["items"]>(() => {
    if (!resolvedAgentId) return [];
    const seen = new Set<string>();
    const options: NonNullable<MenuProps["items"]> = [];
    for (const agent of agents) {
      if (isTeamAgent(agent) || agent.agent_id === resolvedAgentId) continue;
      const info = agentWorkspaces[agent.agent_id];
      if (!info) continue;
      const path =
        info.workspaceDir ??
        (agentsRoot ? `${agentsRoot}/${agent.agent_id}` : "");
      if (!path) continue;
      const key = path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      const isDefault =
        !info.workspaceDir || isDefaultWorkspacePath(path, agentsRoot);
      options.push({
        key: `workspace:${agent.agent_id}`,
        label: (
          <div className={styles.chatWorkspaceOption}>
            <span className={styles.chatWorkspaceOptionName}>
              {isDefault
                ? t("chat.workspaceDefaultName", {
                    defaultValue: "默认工作区",
                  })
                : workspaceBasename(path)}
            </span>
            <span className={styles.chatWorkspaceOptionPath}>{path}</span>
          </div>
        ),
        icon: <FolderOpen size={14} aria-hidden />,
        onClick: () => navigate(`/chat/${encodeURIComponent(agent.agent_id)}`),
      });
    }
    const items: NonNullable<MenuProps["items"]> = [
      {
        key: "workspace-current",
        disabled: true,
        label: (
          <div className={styles.chatWorkspaceOption}>
            <span className={styles.chatWorkspaceOptionName}>
              {workspaceLabel}
            </span>
            {workspaceDisplayPath ? (
              <span className={styles.chatWorkspaceOptionPath}>
                {workspaceDisplayPath}
              </span>
            ) : null}
          </div>
        ),
      },
    ];
    if (options.length > 0) {
      items.push({ type: "divider" });
      items.push({
        key: "workspace-group",
        type: "group",
        label: t("chat.workspaceSwitch", { defaultValue: "切换工作区" }),
        children: options,
      });
    }
    items.push({ type: "divider" });
    items.push({
      key: "workspace-pick",
      icon: <FolderPlus size={14} aria-hidden />,
      label: t("chat.workspacePickFolder", {
        defaultValue: "选择文件夹作为工作区…",
      }),
      onClick: () => {
        setWorkspacePickerMode("agent");
        setWorkspacePickerOpen(true);
      },
    });
    return items;
  }, [
    agentWorkspaces,
    agents,
    agentsRoot,
    navigate,
    resolvedAgentId,
    t,
    workspaceDisplayPath,
    workspaceLabel,
  ]);

  // ``?quick=1`` keeps the URL self-describing: a quick thread must stay
  // recognisable after reloads and must not be re-classified as a normal chat.
  const quickQuery = new URLSearchParams(location.search).get("quick") === "1";
  const isQuickThread =
    quickQuery ||
    threadSession?.quickChat === true ||
    threadSession?.workspaceKind === "quick";

  // Thread metadata can arrive after navigation; make the URL carry the flag
  // permanently instead of relying on the in-memory session list.
  useEffect(() => {
    if (
      !activeThreadId ||
      (threadSession?.quickChat !== true &&
        threadSession?.workspaceKind !== "quick")
    ) {
      return;
    }
    const params = new URLSearchParams(location.search);
    if (params.get("quick") === "1") return;
    params.set("quick", "1");
    navigate(`${location.pathname}?${params.toString()}`, { replace: true });
  }, [
    activeThreadId,
    location.pathname,
    location.search,
    navigate,
    threadSession,
  ]);

  // Publish the quick thread so the first-level nav can highlight
  // 「快速对话」 instead of 「对话」 while this conversation is open.
  useEffect(() => {
    setActiveQuickChatThread(isQuickThread ? activeThreadId : null);
  }, [activeThreadId, isQuickThread]);
  useEffect(() => () => setActiveQuickChatThread(null), []);
  const workspaceChip =
    resolvedAgentId && (isQuickThread || currentWorkspacePath) ? (
      isQuickThread ? (
        // Quick chats never bind a workspace; keep the chip informative but
        // non-interactive so users cannot accidentally "switch" out of the mode.
        <span
          className={styles.chatTitleQuickScope}
          title={t("chat.quickChatNoWorkspace", {
            defaultValue: "快速对话 · 不使用工作区",
          })}
        >
          <Zap size={14} strokeWidth={2} aria-hidden />
          <span className={styles.chatTitleWorkspaceLabel}>
            {t("chat.quickChatNoWorkspace", {
              defaultValue: "快速对话 · 不使用工作区",
            })}
          </span>
        </span>
      ) : (
        <Dropdown
          menu={{ items: workspaceMenuItems }}
          trigger={["click"]}
          placement="bottomRight"
        >
          <button
            type="button"
            className={styles.chatTitleWorkspaceBtn}
            title={workspaceDisplayPath ?? workspaceLabel}
            aria-label={t("chat.workspaceSwitch", {
              defaultValue: "切换工作区",
            })}
          >
            <FolderOpen size={14} strokeWidth={2} aria-hidden />
            <span className={styles.chatTitleWorkspaceLabel}>
              {workspaceLabel}
            </span>
          </button>
        </Dropdown>
      )
    ) : null;

  // Sidebar only lists "enabled" experts (harness running). Stopped / failed
  // experts are hidden so the nav stays focused on agents that can actually
  // chat right now — including the focused expert the user just stopped. The
  // main panel still renders ``AgentNotReadyScreen`` on the same URL so users
  // see a clear path back to ``/experts`` to re-enable it.
  const sidebarAgents = useMemo(
    () => selectEnabledExperts(agents, resolvedAgentId, { pinActive: false }),
    [agents, resolvedAgentId],
  );

  /**
   * Experts the user owns that are not chat-ready. The history rail only lists
   * agents that can chat, so it needs this to tell "you have no experts" apart
   * from "none of yours are running" before offering the create-expert nudge.
   */
  const unreadyExperts = Math.max(0, agents.length - sidebarAgents.length);

  const {
    status: memoryMaint,
    visible: memoryMaintVisible,
    blocking: memoryMaintBlocking,
    connectionLost: memoryMaintConnectionLost,
  } = useMemoryMaintenance(
    resolvedAgentId,
    agentChatReady &&
      !noAgents &&
      canReadAgentRuntimeStatus(activeAgent ?? {}, user),
  );
  const historyMigration = useHistoryMigration(
    resolvedAgentId,
    agentChatReady && !noAgents && !sharedExpertViewer,
  );

  useEffect(() => {
    void refreshAgents({ silent: true });
  }, [refreshAgents]);

  const { quickCards: expertQuickCards, welcomeSuffix } =
    useExpertChatWelcome(activeAgent);
  const { skills: chatSkills } = useSkills(
    chatSkillCatalogAgentId(resolvedAgentId, agentChatReady, agentsLoading),
  );
  const chatSubagents = useChatSubagents(
    chatSkillCatalogAgentId(resolvedAgentId, agentChatReady, agentsLoading),
  );
  const [trajectoryDrawerOpen, setTrajectoryDrawerOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [turnRailVisible, setTurnRailVisible] = useState(false);

  const handleLoadMoreSessions = useCallback(() => {
    void loadMoreSessions(activeThreadId ?? undefined);
  }, [loadMoreSessions, activeThreadId]);

  const handleFetchAllSessions = useCallback(() => {
    void fetchAllSessions(activeThreadId ?? undefined);
  }, [fetchAllSessions, activeThreadId]);

  // In-place: the conversation becomes the first thread of a project (§3.2).
  const convertActiveToProject = useCallback(
    async (rootDir?: string) => {
      if (!resolvedAgentId || !activeThreadId) return;
      setSessionConverting(true);
      try {
        const result = await happyclawThreadsApi.convertToProject(
          resolvedAgentId,
          activeThreadId,
          rootDir ? { root_dir: rootDir } : {},
        );
        antMessage.success(
          t("chat.workspaceConverted", {
            defaultValue: "已转为项目「{{name}}」",
            name: result.project_name,
          }),
        );
        await fetchSessions(activeThreadId);
      } catch (error) {
        antMessage.error(
          t("chat.workspaceConvertFailed", {
            defaultValue: "转为项目失败：{{message}}",
            message: error instanceof Error ? error.message : String(error),
          }),
        );
      } finally {
        setSessionConverting(false);
      }
    },
    [activeThreadId, fetchSessions, resolvedAgentId, t],
  );

  useEffect(() => {
    if (routeAgentId && routeAgentId !== activeAgentId) {
      setActiveAgent(routeAgentId);
    }
  }, [routeAgentId, activeAgentId, setActiveAgent]);

  // Keep the stored expert in sync with the landing agent, otherwise every
  // bare `/chat` entry would keep reconciling back to the legacy default.
  useEffect(() => {
    if (
      !routeAgentId &&
      happyClawAgent &&
      activeAgentId !== happyClawAgent.agent_id
    ) {
      setActiveAgent(happyClawAgent.agent_id);
    }
  }, [routeAgentId, happyClawAgent, activeAgentId, setActiveAgent]);

  // Agent profile is agent-scoped — close when switching between two agents.
  const prevProfileAgentRef = useRef(resolvedAgentId);
  useEffect(() => {
    const prev = prevProfileAgentRef.current;
    prevProfileAgentRef.current = resolvedAgentId;
    if (prev == null || resolvedAgentId == null || prev === resolvedAgentId) {
      return;
    }
    setAgentProfileOpen(false);
    setProfileAgentId(null);
    setTrajectoryDrawerOpen(false);
  }, [resolvedAgentId]);

  // Weak stream resume may skip intermediate tokens — hint once after rebind.
  useEffect(() => {
    return chatStore.onStreamEvent((event) => {
      if (event.kind === "streamResume") {
        const key = activeThreadId || "__empty__";
        if (event.sessionId !== key) return;
        antMessage.info(t("chat.streamResumed"));
        return;
      }
      if (event.kind !== "streamEnd") return;
      const key = activeThreadId || "__empty__";
      if (event.sessionId !== key || !resolvedAgentId || key === "__empty__") {
        return;
      }
      void fetchAndSyncSessionArtifacts(resolvedAgentId, key);
    });
  }, [activeThreadId, resolvedAgentId, t]);

  // Refresh thread artifacts after file-producing tools finish (mid-turn updates).
  useEffect(() => {
    return chatStore.onToolEvent((event) => {
      if (event.kind !== "toolDone") return;
      const key = activeThreadId || "__empty__";
      if (event.sessionId !== key || !resolvedAgentId || key === "__empty__") {
        return;
      }
      if (!isFileToolName(event.toolName)) return;
      void fetchAndSyncSessionArtifacts(resolvedAgentId, key);
    });
  }, [activeThreadId, resolvedAgentId]);

  const {
    messages,
    isStreaming,
    thinkingStartedAt,
    historyLoading,
    historyError,
    historyHasMore,
    historyLoadingMore,
    historyRefreshing,
    historyHydrated,
    runUsage,
    contextUsage,
    pendingPlanPath,
    liveSpeakers,
    activeTurnId,
    sendMessage,
    editAndResend,
    cancelStream,
    loadHistory,
    loadMoreHistory,
    refreshHistory,
    retryHistory,
    clearMessages,
    resumeHitl,
  } = useChat(activeThreadId, resolvedAgentId, isTeamChat);

  const hasPendingHitlPause = useMemo(
    () => hasPendingHitl(messages),
    [messages],
  );
  const pendingAsk = useMemo(() => findPendingAsk(messages), [messages]);
  const autoResumedApprovalRef = useRef<string | null>(null);

  // ---- 会话内搜索（Ctrl/Cmd + F）与快捷键帮助 ----
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchHitIndex, setSearchHitIndex] = useState(0);
  const [shortcutHelpOpen, setShortcutHelpOpen] = useState(false);
  /** Phone header overflow: secondary actions live behind one sheet. */
  const [mobileActionsOpen, setMobileActionsOpen] = useState(false);
  const [newSessionOpen, setNewSessionOpen] = useState(false);
  const searchHits = useMemo(
    () => findMessageHits(messages, searchQuery),
    [messages, searchQuery],
  );
  const activeSearchHit =
    searchHits.length === 0
      ? null
      : searchHits[Math.min(searchHitIndex, searchHits.length - 1)] ?? null;

  // 改查询词就回到第一处命中。
  useEffect(() => {
    setSearchHitIndex(0);
  }, [searchQuery]);

  const closeMessageSearch = useCallback(() => {
    setSearchOpen(false);
    setSearchHitIndex(0);
  }, []);

  const stepMessageSearch = useCallback(
    (delta: 1 | -1) => {
      const total = searchHits.length;
      if (total === 0) return;
      setSearchHitIndex((current) => (current + delta + total) % total);
    },
    [searchHits.length],
  );

  const refreshBrowserRef = useRef<() => void>(() => {});

  const { hasBrowserTool, setHasBrowserTool } = useBrowserToolDetection(
    activeThreadId,
    messages,
    () => refreshBrowserRef.current(),
  );

  const {
    sessionId: browserSessionId,
    state: browserSessionState,
    controlOwner: browserControlOwner,
    environment: browserEnvironment,
    refresh: refreshBrowserSession,
  } = useBrowserSessionState(
    threadId,
    hasBrowserTool,
    activeAgent?.bridge ? activeAgent.bridge_connection_id : null,
  );

  refreshBrowserRef.current = refreshBrowserSession;

  const {
    dockOpen,
    dockMode,
    openTabs,
    activeTabId,
    panelSizes: dockPanelSizes,
    isResizing: dockIsResizing,
    handleResizeStart: dockHandleResizeStart,
    handleClose: handleDockClose,
    handleModeChange: handleDockModeChange,
    openFileList,
    openFileAt,
    openKnowledgeCitation,
    openWorkspaceTab,
    openBrowserTab,
    openTerminalTab,
    toggleBrowserPanel,
    toggleWorkspacePanel,
    toggleTerminalPanel,
    openToolUiTab,
    focusToolUiTab,
    closeTab: closeDockTab,
    setActiveTab: setDockActiveTab,
  } = useChatDockPanel(isMobile, resolvedAgentId, activeThreadId);

  useChatPresentFile(
    activeThreadId,
    messages,
    historyHydrated,
    openFileAt,
    resolvedAgentId,
  );

  const chromeCheckInFlightRef = useRef(false);
  const bridgeConnectionId =
    activeAgent?.bridge && activeAgent.bridge_connection_id
      ? activeAgent.bridge_connection_id
      : null;
  const ensureChromeThen = useCallback(
    async (then: () => void) => {
      // A live session means Chrome is already running — skip the probe.
      if (!browserSessionId) {
        if (chromeCheckInFlightRef.current) return;
        chromeCheckInFlightRef.current = true;
        try {
          const env = await browserApi.checkEnvStatus(resolvedAgentId);
          if (shouldJumpToChromeInstall(env)) {
            // Peer Chromium install is not tunneled — only nudge local install UX.
            if (bridgeConnectionId) {
              showConfirmModal(
                {
                  title: t("browserWorkspace.chromeMissingTitle"),
                  content: t("chat.remoteExpert.manageToast"),
                  okText: t("common.confirm"),
                  cancelText: t("common.cancel"),
                },
                { isMobile },
              );
              return;
            }
            showConfirmModal(
              {
                title: t("browserWorkspace.chromeMissingTitle"),
                content: t("browserWorkspace.chromeMissingJumpToInstall"),
                okText: t("common.confirm"),
                cancelText: t("common.cancel"),
                onOk: () => {
                  navigate(WORKBENCH_BROWSER_PATH);
                },
              },
              { isMobile },
            );
            return;
          }
        } catch {
          // Probe failed — keep the existing open-panel behavior.
        } finally {
          chromeCheckInFlightRef.current = false;
        }
      }
      then();
    },
    [
      browserSessionId,
      bridgeConnectionId,
      isMobile,
      navigate,
      resolvedAgentId,
      t,
    ],
  );

  const handleToggleBrowserPanel = useCallback(() => {
    void ensureChromeThen(toggleBrowserPanel);
  }, [ensureChromeThen, toggleBrowserPanel]);

  const handleOpenBrowserTab = useCallback(() => {
    void ensureChromeThen(openBrowserTab);
  }, [ensureChromeThen, openBrowserTab]);

  const dockAddTab = useMemo((): ChatDockAddTabHandlers => {
    const handlers: ChatDockAddTabHandlers = {
      onOpenBrowser: handleOpenBrowserTab,
    };
    if (!sharedExpertViewer) {
      handlers.onOpenWorkspace = openWorkspaceTab;
      handlers.workspaceDisabled = !agentChatReady;
      handlers.workspaceDisabledHint = t("workspace.requiresRunning");
      handlers.onOpenFiles = openFileList;
    }
    if (canTerminal) {
      handlers.onOpenTerminal = openTerminalTab;
    }
    return handlers;
  }, [
    agentChatReady,
    canTerminal,
    handleOpenBrowserTab,
    openFileList,
    openTerminalTab,
    openWorkspaceTab,
    sharedExpertViewer,
    t,
  ]);

  const closeToolUiPanel = useCallback(
    (callId: string) => {
      closeDockTab(dockTabIdForToolCall(callId));
    },
    [closeDockTab],
  );

  useEffect(() => {
    setPluginUiDockHandlers({
      openSidePanel: openToolUiTab,
      closeSidePanel: closeToolUiPanel,
    });
    return () => setPluginUiDockHandlers({});
  }, [openToolUiTab, closeToolUiPanel]);

  const composerSession = useMemo(
    () => sessions.find((session) => session.id === activeThreadId) ?? null,
    [sessions, activeThreadId],
  );

  const panelFilePaths = useMemo(() => {
    const fromTabs = openTabs
      .filter((tab) => tab.kind === "file")
      .map((tab) => ({
        path: tab.path,
        ...(tab.agentId ? { agentId: tab.agentId } : {}),
      }));
    const fromThread = (composerSession?.artifacts ?? []).map((item) => ({
      path: item.path,
      ...(item.agent_id ? { agentId: item.agent_id } : {}),
    }));
    return listDockFilePathsForTree(
      [...fromThread, ...fromTabs],
      resolvedAgentId,
    );
  }, [openTabs, resolvedAgentId, composerSession?.artifacts]);

  const dockAgentNameById = useMemo(() => {
    const map: Record<string, string> = {};
    for (const a of agents) {
      if (a.agent_id) map[a.agent_id] = a.name || a.agent_id;
    }
    return map;
  }, [agents]);

  const {
    selectedModel,
    setSelectedModel,
    selectedConnectors,
    selectedKnowledgeBaseIds,
    chatConnectors,
    chatKnowledgeBases,
    availableModels,
    modelsReady,
    activeModelRef,
    preferredModel,
    reasoningMode,
    reasoningEffort,
    handleReasoningChange,
    conversationMode,
    handleConversationModeChange,
    hitlPolicy,
    handleHitlPolicyChange,
    handleConnectorsChange,
    handleKnowledgeBaseIdsChange,
  } = useChatComposerResources(
    resolvedAgentId,
    activeThreadId,
    composerSession?.modelRef,
    composerSession?.reasoningMode,
    composerSession?.reasoningEffort,
    composerSession?.conversationMode,
    composerSession?.hitlPolicy,
    composerSession?.owned !== false,
  );

  const paletteModels = useMemo(
    () =>
      availableModels.map((model) => ({
        value: `${model.provider_name}/${model.model}`,
        label: model.name || model.model,
        provider: model.provider_name,
      })),
    [availableModels],
  );

  const { contextMaxTokens, contextUsedTokens } = useChatContextWindow(
    messages,
    contextUsage,
    selectedModel,
    availableModels,
    activeAgent?.default_model,
    preferredModel || activeModelRef,
    activeAgent,
  );

  const sessionUsage = useMemo(() => {
    const acc: TokenUsage = {};
    for (const msg of messages) {
      const u = msg.usage;
      if (!u) continue;
      if (typeof u.input_tokens === "number") {
        acc.input_tokens = (acc.input_tokens || 0) + u.input_tokens;
      }
      if (typeof u.cache_read_tokens === "number") {
        acc.cache_read_tokens =
          (acc.cache_read_tokens || 0) + u.cache_read_tokens;
      }
      if (typeof u.output_tokens === "number") {
        acc.output_tokens = (acc.output_tokens || 0) + u.output_tokens;
      }
      if (typeof u.total_tokens === "number") {
        acc.total_tokens = (acc.total_tokens || 0) + u.total_tokens;
      }
      if (typeof u.decision_saved === "number") {
        acc.decision_saved = (acc.decision_saved || 0) + u.decision_saved;
      }
    }
    if (
      !acc.input_tokens &&
      !acc.output_tokens &&
      !acc.total_tokens &&
      !acc.decision_saved
    ) {
      return null;
    }
    return acc;
  }, [messages]);
  const decisionSaved =
    (sessionUsage?.decision_saved ?? 0) +
    (isStreaming ? runUsage?.decision_saved ?? 0 : 0);
  const sessionUsageLabel = formatRunUsage(sessionUsage, {
    input: t("chatUsage.input"),
    output: t("chatUsage.output"),
    total: t("chatUsage.total"),
    cacheHit: t("chatUsage.cacheHit"),
    decisionSaved: t("chatUsage.decisionSaved"),
  });

  const { resetNavForAgentSwitch, markInitialNavDone } = useChatNavigation({
    routeAgentId,
    threadId,
    resolvedAgentId,
    activeThreadId,
    sessions,
    sessionsLoading,
    prefillInputRef,
    loadHistory,
    clearMessages,
    ensureThreadInList,
    fetchSessions,
    refreshAgents,
  });

  // Full projection — used by surfaces that render an *existing* agent chip
  // (the preview bar above the composer and historical message chips). They
  // must still find an expert that was running when the user picked it but
  // has since been stopped, otherwise the chip silently vanishes.
  const chatAgentOptions = useMemo(
    () => agents.map(projectChatAgentOption),
    [agents],
  );
  // Subset for the chat-side *pickers* (`@` button popover, `@` mention menu).
  // Only running experts — picking a stopped one would dispatch into an
  // unloaded harness and silently fail.
  // Bridge sessions: only peers on the same connection (local ask_agent
  // cannot reach them; peer ask_agent cannot reach local experts).
  const chatAgentOptionsPickable = useMemo(() => {
    let list = selectEnabledExperts(agents, null, { pinActive: false }).filter(
      (item) => !isTeamAgent(item),
    );
    if (activeAgent?.bridge && activeAgent.bridge_connection_id) {
      const cid = activeAgent.bridge_connection_id;
      list = list.filter(
        (item) => item.bridge && item.bridge_connection_id === cid,
      );
    } else {
      list = list.filter((item) => !item.bridge);
    }
    return list.map(projectChatAgentOption);
  }, [agents, activeAgent?.bridge, activeAgent?.bridge_connection_id]);
  const teamExpertOptions = useMemo(() => {
    if (!isTeamChat) return chatAgentOptionsPickable;
    const ids = new Set(activeAgent?.member_ids ?? []);
    return chatAgentOptions.filter((item) => ids.has(item.agent_id));
  }, [
    isTeamChat,
    activeAgent?.member_ids,
    chatAgentOptions,
    chatAgentOptionsPickable,
  ]);

  const composerLookups = useMemo(
    () => ({
      skills: chatSkills,
      connectors: chatConnectors,
      knowledgeBases: chatKnowledgeBases,
      agents: chatAgentOptions,
      models: availableModels,
    }),
    [
      chatSkills,
      chatConnectors,
      chatKnowledgeBases,
      chatAgentOptions,
      availableModels,
    ],
  );

  const { handleSend } = useChatSend({
    resolvedAgentId,
    activeThreadId,
    selectedModel,
    selectedConnectors,
    selectedKnowledgeBaseIds,
    reasoningMode,
    reasoningEffort,
    conversationMode,
    hitlPolicy,
    defaultModel: activeAgent?.default_model ?? null,
    sendMessage,
    createSession,
    onAutoRecordingStarted: useCallback((recordingId: string) => {
      setBrowserRecording(true);
      setBrowserRecordingId(recordingId);
      setBrowserLastRecordingId(recordingId);
    }, []),
    t,
  });

  // --- Skill recording workflow ---
  const { interceptUserMessage } = useSkillRecordingWorkflow({
    agentId: resolvedAgentId,
    threadId: activeThreadId,
    browserRecording,
    browserRecordingId,
    setBrowserRecording,
    setBrowserRecordingId,
    setBrowserLastRecordingId,
  });

  const sharedTurnBusy = useCallback(
    (threadId?: string | null) => {
      const id = threadId || activeThreadId || "";
      if (!id) return false;
      const session =
        id === activeThreadId
          ? composerSession
          : sessions.find((item) => item.id === id);
      if (!session?.contributed) return false;
      return chatStore.sharedTurnBlocksSender(id, user?.id, true);
    },
    [activeThreadId, composerSession, sessions, user?.id],
  );

  useEffect(() => {
    return chatStore.onSharedTurnBusy((event) => {
      if (
        event.sessionId &&
        activeThreadId &&
        event.sessionId !== activeThreadId
      ) {
        return;
      }
      antMessage.warning(t("chat.sharedTurnBusy"));
    });
  }, [activeThreadId, t]);

  // Wrap handleSend: skill-recording keywords, then pending HITL routing.
  // An open ask pause must become respond-resume (not a new turn); any other
  // pending HITL must not start a turn that would cancel the interrupt.
  const wrappedHandleSend = useCallback(
    (
      text: string,
      attachments?: ChatAttachment[],
      overrides?: ChatSendOverrides,
    ) => {
      const targetThreadId = overrides?.threadId ?? activeThreadId ?? undefined;
      if (sharedTurnBusy(targetThreadId)) {
        antMessage.warning(t("chat.sharedTurnBusy"));
        return;
      }
      if (interceptUserMessage(text)) {
        // The workflow intercepted the message — don't send it to the agent
        return;
      }
      const ask =
        targetThreadId && targetThreadId === activeThreadId
          ? pendingAsk
          : targetThreadId
          ? findPendingAsk(chatStore.getSnapshot(targetThreadId).messages)
          : pendingAsk;
      if (ask) {
        const trimmed = text.trim();
        if (attachments && attachments.length > 0) {
          antMessage.warning(t("chat.ask.useCardForAttachments"));
          return;
        }
        if (!trimmed) return;
        resumeHitl(
          ask.actions.map(() => ({ type: "respond", message: trimmed })),
          targetThreadId,
        );
        return;
      }
      const blocked =
        targetThreadId && targetThreadId === activeThreadId
          ? hasPendingHitlPause
          : targetThreadId
          ? hasPendingHitl(chatStore.getSnapshot(targetThreadId).messages)
          : hasPendingHitlPause;
      if (blocked) {
        antMessage.warning(t("chat.hitl.finishPendingFirst"));
        return;
      }
      // ``@Name`` tokens travel as mention metadata so the message shows
      // "已提及" chips. The turn still runs on the current expert — the host
      // has no mid-session executor switch.
      const mentionedIds = mentionedExpertIds(text, chatAgentOptions);
      const withMentions =
        mentionedIds.length > 0 && !overrides?.selectedTargetAgents?.length
          ? { ...overrides, selectedTargetAgents: mentionedIds }
          : overrides;
      handleSend(text, attachments, withMentions);
    },
    [
      interceptUserMessage,
      handleSend,
      pendingAsk,
      hasPendingHitlPause,
      activeThreadId,
      resumeHitl,
      sharedTurnBusy,
      chatAgentOptions,
      t,
    ],
  );

  const flushQueuedItem = useCallback(
    (item: QueuedChatItem, ctx: ChatQueueFlushContext): boolean => {
      if (!ctx.threadId) {
        antMessage.error(t("chat.queue.flushFailed"));
        return false;
      }
      // Bypass skill-recording intercept — queued text must not be swallowed
      // after it has already left the queue. Target the queued thread/agent so
      // background streamEnd flushes do not send into the active session.
      const ok = handleSend(item.text, item.attachments, {
        composerContext: item.composerContext,
        modelRef: item.modelRef,
        selectedModel: item.composerContext?.model ?? item.modelRef ?? null,
        selectedConnectors: item.composerContext?.connectors,
        selectedKnowledgeBaseIds: item.composerContext?.knowledgeBaseIds,
        selectedTargetAgents: item.composerContext?.targetAgents,
        threadId: ctx.threadId,
        agentId: ctx.agentId || undefined,
      });
      if (!ok) {
        antMessage.error(t("chat.queue.flushFailed"));
      }
      return ok;
    },
    [handleSend, t],
  );

  const membersStillTalking =
    isTeamChat &&
    liveSpeakers.some(
      (id) => id.trim() && id !== (activeAgent?.agent_id ?? ""),
    );

  const shouldDeferQueueFlush = useCallback(
    (threadId: string) => {
      const snap = chatStore.getSnapshot(threadId);
      if (hasPendingHitl(snap.messages)) return true;
      if (!isTeamChat) return false;
      const hostId = activeAgent?.agent_id ?? "";
      return snap.liveSpeakers.some((id) => id.trim() && id !== hostId);
    },
    [activeAgent?.agent_id, isTeamChat],
  );

  const {
    items: queuedItems,
    enqueue: enqueueQueued,
    remove: removeQueued,
    reclaim: reclaimQueued,
    clear: clearQueued,
  } = useChatMessageQueue({
    agentId: resolvedAgentId,
    threadId: activeThreadId,
    isStreaming: isStreaming || membersStillTalking,
    onFlush: flushQueuedItem,
    shouldDeferFlush: shouldDeferQueueFlush,
  });

  // While streaming, Enter/Send parks a local chip; ↑ Steer on the chip row
  // commits sendSteerWhileBusy. The click always acts: the
  // server routes delivery=auto (busy → steer queue, idle → new turn); a
  // dead socket degrades to the normal send path — never a silent no-op.
  const enqueueUnlessSharedBusy = useCallback<typeof enqueueQueued>(
    (input) => {
      if (sharedTurnBusy(activeThreadId)) {
        antMessage.warning(t("chat.sharedTurnBusy"));
        return "empty";
      }
      return enqueueQueued(input);
    },
    [activeThreadId, enqueueQueued, sharedTurnBusy, t],
  );

  const handleSteerQueued = useCallback(
    (id: string) => {
      const key = activeThreadId || "";
      const item = queuedItems.find((q) => q.id === id);
      if (!item || !key) return;
      if (sharedTurnBusy(key)) {
        antMessage.warning(t("chat.sharedTurnBusy"));
        return;
      }
      const turnId = activeTurnId || chatStore.getActiveTurnId(key) || "";
      const result = chatStore.sendSteerWhileBusy(key, item.text, {
        expectedTurnId: turnId || undefined,
        attachments: item.attachments,
      });
      if (result === "empty") return;
      removeQueued(id);
      if (result === "no_socket") {
        wrappedHandleSend(item.text, item.attachments);
      }
    },
    [
      activeThreadId,
      activeTurnId,
      queuedItems,
      removeQueued,
      sharedTurnBusy,
      t,
      wrappedHandleSend,
    ],
  );

  const handleWithdrawSteer = useCallback(
    (messageId: string) => {
      const key = activeThreadId || "";
      if (!key) return;
      const result = chatStore.withdrawCommittedSteer(key, messageId);
      if (result === "pending_ack") {
        antMessage.info(t("chat.steer.withdrawPending"));
      }
    },
    [activeThreadId, t],
  );

  // Committed steers live in the transcript (optimistic row settled by
  // server frames) — the chip panel holds only uncommitted local drafts
  // (the queue row settles on commit).
  const displayQueuedItems = queuedItems;

  const {
    handleNewChat: startNewChat,
    handleNewChatWithAgent,
    handleQuickChat,
    handleSelectSession,
    navigateToAgent,
    handleDeleteSession,
  } = useChatSessionActions({
    resolvedAgentId,
    activeThreadId,
    sessions,
    isMobile,
    setActiveAgent,
    setSidebarOpen,
    setSelectedModel,
    setHasBrowserTool,
    deleteSession,
    clearMessages,
    resetNavForAgentSwitch,
    markInitialNavDone,
    fetchSessions,
    notifyError: (message) =>
      antMessage.error(
        t("chat.quickChatFailed", {
          defaultValue: "快速对话创建失败：{{message}}",
          message,
        }),
      ),
  });

  // Selecting a quick conversation from the list must keep its flag in the URL.
  const selectSessionWithQuick = useCallback(
    (sessionId: string) => {
      const meta = sessions.find((session) => session.id === sessionId);
      handleSelectSession(
        sessionId,
        meta?.quickChat === true || meta?.workspaceKind === "quick",
      );
    },
    [handleSelectSession, sessions],
  );

  const handleNewChat = useCallback(() => {
    clearQueued();
    startNewChat();
  }, [clearQueued, startNewChat]);

  // Quick chat: the sidebar entry lands here with ``?quick=1``. Create the
  // no-workspace thread, then replace the URL with the real conversation.
  const quickChatAgentId = happyClawAgent?.agent_id ?? null;
  const [quickChatBusy, setQuickChatBusy] = useState(false);
  const quickEntryHandledRef = useRef<string | null>(null);
  const handleQuickChatEntry = useCallback(async () => {
    if (quickChatBusy) return;
    if (!quickChatAgentId) {
      antMessage.warning(
        t("chat.quickChatUnavailable", {
          defaultValue: "HappyClaw 专家正在准备中，请稍后再试",
        }),
      );
      return;
    }
    setQuickChatBusy(true);
    try {
      await handleQuickChat(quickChatAgentId);
    } finally {
      setQuickChatBusy(false);
    }
  }, [handleQuickChat, quickChatAgentId, quickChatBusy, t]);

  // Quick chat: the sidebar entry lands here with ``?quick=1``. Create or
  // reuse the no-workspace thread, then navigate to it *with* the flag still
  // attached. The thread URL keeps the flag so a reload stays in quick mode.
  useEffect(() => {
    const quick = new URLSearchParams(location.search).get("quick") === "1";
    // A thread id in the path means the URL already describes a concrete
    // conversation (quick or not); never create a new thread on reload.
    if (!quick || threadId) {
      quickEntryHandledRef.current = null;
      return;
    }
    const stamp = `${location.pathname}${location.search}`;
    if (
      !quickChatAgentId ||
      quickChatBusy ||
      quickEntryHandledRef.current === stamp
    ) {
      return;
    }
    quickEntryHandledRef.current = stamp;
    void handleQuickChatEntry();
  }, [
    location.search,
    location.pathname,
    threadId,
    quickChatAgentId,
    quickChatBusy,
    handleQuickChatEntry,
  ]);

  const openLocalSettings = useCallback(() => {
    window.dispatchEvent(new CustomEvent("happyclaw:open-settings"));
  }, []);

  const openLocalBackup = useCallback(() => {
    navigate("/admin/advanced?tab=backup");
  }, [navigate]);

  // 单人本机快捷键：命令面板 / 会话内搜索 / 快捷键帮助 / 新建会话 / 本机设置。
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const mod = event.metaKey || event.ctrlKey;
      if (!mod || event.defaultPrevented) return;
      const key = event.key.toLowerCase();
      // Ctrl/Cmd+F 与浏览器查找撞车：只有在有消息、且没有弹层时接管。
      if (key === "f" && !event.shiftKey && !event.altKey) {
        if (paletteOpen || shortcutHelpOpen || messages.length === 0) return;
        event.preventDefault();
        setSearchOpen(true);
        setSearchHitIndex(0);
        return;
      }
      if (event.key === "/") {
        if (paletteOpen) return;
        event.preventDefault();
        setShortcutHelpOpen((open) => !open);
        return;
      }
      if (key === "k" && !event.shiftKey) {
        event.preventDefault();
        setPaletteOpen(true);
        return;
      }
      if (key === "o" && event.shiftKey) {
        event.preventDefault();
        handleNewChat();
        return;
      }
      if (key === "m" && event.shiftKey) {
        event.preventDefault();
        setPaletteOpen(true);
        return;
      }
      if (event.key === ",") {
        event.preventDefault();
        openLocalSettings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    handleNewChat,
    openLocalSettings,
    paletteOpen,
    shortcutHelpOpen,
    messages.length,
  ]);

  // 搜索条失焦后仍能用 Esc 退出；弹层自己的 Esc 优先级更高。
  useEffect(() => {
    if (!searchOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (paletteOpen || shortcutHelpOpen) return;
      // 先关搜索，别让同一次 Esc 顺带收起移动端侧栏。
      event.preventDefault();
      closeMessageSearch();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [searchOpen, paletteOpen, shortcutHelpOpen, closeMessageSearch]);

  // 桌面壳退出守卫：输入框内容与排队中的消息都算「未保存」；
  // 流式生成不算，由壳的「后端繁忙」判断覆盖，避免每次生成都弹窗。
  const [composerDirty, setComposerDirty] = useState(false);
  const hasUnsavedContent = composerDirty || displayQueuedItems.length > 0;
  useEffect(() => {
    getDesktopBridge()?.setUnsavedContent?.(hasUnsavedContent);
  }, [hasUnsavedContent]);
  useEffect(() => {
    return () => {
      getDesktopBridge()?.setUnsavedContent?.(false);
    };
  }, []);

  // 桌面壳的全局 Ctrl/Cmd+Shift+N：由壳层转发，渲染层负责真正的新建会话。
  useEffect(() => {
    const bridge = getDesktopBridge();
    if (!bridge?.onNewSessionShortcut) return;
    return bridge.onNewSessionShortcut(handleNewChat);
  }, [handleNewChat]);

  useEffect(() => {
    return chatStore.onSlashAction((ev) => {
      if (ev.action === "switch_agent" && ev.agent_id) {
        navigateToAgent(ev.agent_id);
      }
      if (
        ev.action === "set_conversation_mode" &&
        (ev.mode === "ask" || ev.mode === "plan" || ev.mode === "craft")
      ) {
        handleConversationModeChange(ev.mode);
      }
    });
  }, [navigateToAgent, handleConversationModeChange]);

  const handlePromptClick = useCallback(
    (text: string, options?: { prefill?: boolean }) => {
      const trimmed = text.trim();
      if (!trimmed) return;
      if (options?.prefill || promptNeedsUserInput(text)) {
        prefillInputRef.current = trimmed;
        chatInputRef.current?.setPrefillText(trimmed);
        return;
      }
      wrappedHandleSend(trimmed);
    },
    [wrappedHandleSend],
  );

  const handleAcpPermissionSelect = useCallback(
    (permissionMessage: string) => {
      wrappedHandleSend(permissionMessage);
    },
    [wrappedHandleSend],
  );

  const handleHitlDecision = useCallback(
    (
      decisions: Array<{ type: string; message?: string }>,
      policy?: HitlSessionPolicy,
      pendingId?: string,
    ) => {
      if (policy) {
        const next =
          policy.mode === "allow_tools"
            ? mergeAllowTools(hitlPolicy, policy.tools ?? [])
            : policy;
        const pending = findAutoResumableApproval(next, messages);
        if (pending && activeThreadId) {
          autoResumedApprovalRef.current = `${activeThreadId}:${pending.messageId}`;
        }
        handleHitlPolicyChange(next, { persist: false });
        resumeHitl(
          decisions,
          activeThreadId ?? undefined,
          undefined,
          next,
          pendingId ?? pending?.pendingId,
        );
        return;
      }
      resumeHitl(
        decisions,
        activeThreadId ?? undefined,
        undefined,
        undefined,
        pendingId,
      );
    },
    [resumeHitl, activeThreadId, handleHitlPolicyChange, hitlPolicy, messages],
  );

  const handleComposerHitlPolicyChange = useCallback(
    (policy: HitlSessionPolicy) => {
      const pending = findAutoResumableApproval(policy, messages);
      handleHitlPolicyChange(policy, { persist: !pending });
      if (!pending) return;
      if (activeThreadId) {
        autoResumedApprovalRef.current = `${activeThreadId}:${pending.messageId}`;
      }
      resumeHitl(
        pending.actions.map(() => ({ type: "approve" })),
        activeThreadId ?? undefined,
        undefined,
        policy,
        pending.pendingId,
      );
    },
    [handleHitlPolicyChange, messages, resumeHitl, activeThreadId],
  );

  useEffect(() => {
    if (isStreaming || !activeThreadId) return;
    const sessionPolicy = parseHitlSessionPolicy(composerSession?.hitlPolicy);
    const threadId = activeThreadId;
    // A pause can be projected twice. Wait until the latest card is the one
    // we resume, instead of approving an id the next frame already expired.
    const timer = window.setTimeout(() => {
      const pending = findAutoResumableApproval(
        sessionPolicy,
        chatStore.getSnapshot(threadId).messages,
      );
      if (!pending?.pendingId) {
        autoResumedApprovalRef.current = null;
        return;
      }
      const resumeKey = `${threadId}:${pending.messageId}`;
      if (autoResumedApprovalRef.current === resumeKey) return;
      autoResumedApprovalRef.current = resumeKey;
      resumeHitl(
        pending.actions.map(() => ({ type: "approve" })),
        threadId,
        undefined,
        sessionPolicy,
        pending.pendingId,
      );
    }, 50);
    return () => window.clearTimeout(timer);
  }, [
    composerSession?.hitlPolicy,
    messages,
    activeThreadId,
    resumeHitl,
    isStreaming,
  ]);

  /** Close an ask pause without answering: ``respond`` is the only decision
   *  the agent allows for ``ask_user_question``, so tell it to wrap up. */
  const handleAskDismiss = useCallback(
    (actions: unknown[]) => {
      resumeHitl(
        actions.map(() => ({
          type: "respond",
          message: t("chat.ask.dismissMessage"),
        })),
        activeThreadId ?? undefined,
        true,
      );
    },
    [resumeHitl, activeThreadId, t],
  );

  useEffect(() => {
    let cancelled = false;
    browserApi
      .recordReplayStatus()
      .then((status) => {
        if (cancelled) return;
        setBrowserRecording(Boolean(status.active));
        setBrowserRecordingId(status.active?.recordingId ?? null);
        if (status.latestRecordingId) {
          setBrowserLastRecordingId(status.latestRecordingId);
        }
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  // Regenerate: re-send the last user message before this assistant message
  const handleRegenerate = useCallback(
    (messageId: string) => {
      if (hasPendingHitlPause) {
        antMessage.warning(t("chat.hitl.finishPendingFirst"));
        return;
      }
      const idx = messages.findIndex((m) => m.id === messageId);
      if (idx < 0) return;
      // Find the user message that preceded this assistant response
      let userMsg: (typeof messages)[0] | undefined;
      for (let i = idx - 1; i >= 0; i--) {
        if (messages[i].role === "user") {
          userMsg = messages[i];
          break;
        }
      }
      if (!userMsg) return;
      wrappedHandleSend(userMsg.content, userMsg.attachments);
    },
    [messages, wrappedHandleSend, hasPendingHitlPause, t],
  );

  const handleDisableStreamUsage = useCallback(async () => {
    let lastUserModel: string | null = null;
    for (let i = messages.length - 1; i >= 0; i -= 1) {
      if (messages[i].role === "user") {
        lastUserModel = messages[i].composerContext?.model ?? null;
        break;
      }
    }
    const providerId = providerIdForTurn(availableModels, [
      lastUserModel,
      selectedModel,
      activeAgent?.default_model,
      preferredModel,
      activeModelRef,
    ]);
    if (providerId == null) {
      antMessage.error(t("chat.disableStreamUsageFailed"));
      return false;
    }
    try {
      await disableProviderStreamUsage(providerId);
      antMessage.success(t("chat.disableStreamUsageSuccess"));
      return true;
    } catch {
      antMessage.error(t("chat.disableStreamUsageFailed"));
      return false;
    }
  }, [
    availableModels,
    selectedModel,
    activeAgent?.default_model,
    preferredModel,
    activeModelRef,
    messages,
    t,
  ]);

  // Edit user message: truncate history from that message onwards, replace
  // its content, and re-send — mirrors Claude / ChatGPT "edit message" behaviour.
  const handleEditUserMessage = useCallback(
    (messageId: string, newText: string) => {
      if (!activeThreadId) return;
      if (hasPendingHitlPause) {
        antMessage.warning(t("chat.hitl.finishPendingFirst"));
        return;
      }
      editAndResend(messageId, newText, "", resolvedAgentId ?? "");
    },
    [activeThreadId, editAndResend, resolvedAgentId, hasPendingHitlPause, t],
  );

  const [forking, setForking] = useState(false);
  const forkDisabled = forking || isStreaming || hasPendingHitlPause;
  const forkDisabledHint =
    !forking && (isStreaming || hasPendingHitlPause)
      ? t("chat.forkDisabledWhileBusy")
      : undefined;
  const hasAssistantReply = useMemo(
    () =>
      messages.some(
        (message) =>
          message.role === "assistant" &&
          !message.toolData &&
          Boolean(
            (message.content && message.content.trim()) ||
              (message.attachments && message.attachments.length > 0),
          ),
      ),
    [messages],
  );
  const sessionForkDisabled = forkDisabled || !hasAssistantReply;
  const sessionForkDisabledHint = !hasAssistantReply
    ? t("chat.forkNoAssistant")
    : forkDisabledHint;

  const navigateToForkedThread = useCallback(
    async (
      agent: string,
      created: { thread_id: string; copied_messages: number },
    ) => {
      await ensureThreadInList(created.thread_id);
      navigate(`/chat/${agent}/${created.thread_id}`);
      antMessage.success(
        created.copied_messages > 0
          ? t("chat.forkSuccess")
          : t("chat.forkSuccessEmpty"),
      );
    },
    [ensureThreadInList, navigate, t],
  );

  const handleForkAssistantMessage = useCallback(
    async (messageId: string) => {
      const agent = resolvedAgentId;
      if (!agent || !activeThreadId || forkDisabled) return;
      const idx = messages.findIndex((message) => message.id === messageId);
      if (idx < 0) return;
      const assistantMsg = messages[idx];
      if (assistantMsg.role !== "assistant" || assistantMsg.toolData) return;
      const turnsFromEnd = assistantTurnsFromEnd(messages, messageId);
      if (turnsFromEnd < 1) return;
      setForking(true);
      try {
        const created = await happyclawThreadsApi.fork(agent, activeThreadId, {
          message_id: messageId,
          content: assistantMsg.content,
          assistant_turns_from_end: turnsFromEnd,
        });
        await navigateToForkedThread(agent, created);
      } catch (error) {
        antMessage.error(apiErrorMessage(error, t("chat.forkFailed"), t));
      } finally {
        setForking(false);
      }
    },
    [
      activeThreadId,
      forkDisabled,
      messages,
      navigateToForkedThread,
      resolvedAgentId,
      t,
    ],
  );

  const handleForkSession = useCallback(
    async (threadId: string, agentId?: string | null) => {
      const agent = agentId || resolvedAgentId;
      if (!agent || !threadId || forking) return;
      if (threadId === activeThreadId && (isStreaming || hasPendingHitlPause)) {
        antMessage.warning(t("chat.forkDisabledWhileBusy"));
        return;
      }
      if (threadId === activeThreadId && !hasAssistantReply) {
        antMessage.warning(t("chat.forkNoAssistant"));
        return;
      }
      setForking(true);
      try {
        const created = await happyclawThreadsApi.fork(agent, threadId, {
          assistant_turns_from_end: 1,
        });
        await navigateToForkedThread(agent, created);
      } catch (error) {
        antMessage.error(apiErrorMessage(error, t("chat.forkFailed"), t));
      } finally {
        setForking(false);
      }
    },
    [
      activeThreadId,
      forking,
      hasAssistantReply,
      hasPendingHitlPause,
      isStreaming,
      navigateToForkedThread,
      resolvedAgentId,
      t,
    ],
  );

  const hasMessages = messages.length > 0;
  // On hard refresh / deep-link into a thread, messages start empty. Showing
  // Welcome until history returns looks like a full page flash. Keep the list
  // shell while that thread is still hydrating.
  const awaitingThreadHistory = Boolean(
    activeThreadId &&
      !hasMessages &&
      !historyError &&
      (historyLoading || !historyHydrated),
  );
  const showWelcome = !hasMessages && !awaitingThreadHistory;

  useEffect(() => {
    if (showWelcome || !agentChatReady || noAgents) {
      setTurnRailVisible(false);
    }
  }, [showWelcome, agentChatReady, noAgents]);

  const activeSession = useMemo(() => {
    if (!activeThreadId || showWelcome) return null;
    return (
      sessions.find((s) => s.id === activeThreadId) ?? {
        id: activeThreadId,
        name: "New Chat",
        threadId: activeThreadId,
        updatedAt: null,
        channelType: "dashboard",
        isActive: true,
        hasActivity: true,
        pinned: false,
      }
    );
  }, [activeThreadId, sessions, showWelcome]);

  const activeSessionTitle = useMemo(() => {
    if (!activeSession) return null;
    const name = activeSession.name?.trim();
    if (!name || name === "New Chat") return t("chatWelcome.newChat");
    return name;
  }, [activeSession, t]);

  // 导出当前会话为 Markdown（标题栏“更多”菜单入口）。
  const serverTimezone = useServerTimezone();
  const handleExportTranscript = useCallback(() => {
    if (!messages.length) return;
    const title = activeSessionTitle ?? activeThreadId ?? "";
    if (!title) return;
    // 导出前先说明范围：只含消息文本，不含附件原始文件。
    modal.confirm({
      title: t("chat.exportNoticeTitle", "导出为 Markdown"),
      content: t(
        "chat.exportNoticeBody",
        "将导出当前会话已加载的消息文本，不含附件原始文件。",
      ),
      okText: t("common.confirm", "确认"),
      cancelText: t("common.cancel", "取消"),
      onOk: () => {
        const markdown = buildTranscriptMarkdown(
          title,
          buildTranscriptLines(
            messages,
            {
              user: t("chat.exportTranscriptUser", "我"),
              assistant: t("chat.exportTranscriptAssistant", "助手"),
              failed: t("chat.exportTranscriptFailed", "发送失败"),
            },
            (ts) => formatMessageTime(ts, serverTimezone),
          ),
          t("chat.exportTranscriptMeta", "导出于 {{time}}", {
            time: formatMessageTime(Date.now(), serverTimezone),
          }),
        );
        downloadTextFile(
          sanitizeTranscriptFileName(
            title,
            t("chat.exportTranscriptFallback", "会话导出"),
          ),
          markdown,
        );
        antMessage.success(t("chat.exportDone", "已导出 Markdown 文件"));
      },
    });
  }, [messages, activeSessionTitle, activeThreadId, t, serverTimezone, modal]);

  const chatSidebarPanel = (
    <ChatSidebarPanel
      isMobile={isMobile}
      sidebarOpen={sidebarOpen}
      sidebarWidth={sidebarWidth}
      isSidebarResizing={isSidebarResizing}
      sidebarElRef={sidebarElRef}
      agents={sidebarAgents}
      unreadyExperts={unreadyExperts}
      sessions={sessions}
      activeThreadId={activeThreadId}
      resolvedAgentId={resolvedAgentId}
      sessionsHasMore={sessionsHasMore}
      sessionsLoadingMore={sessionsLoadingMore}
      onLoadMoreSessions={handleLoadMoreSessions}
      onFetchAllSessions={handleFetchAllSessions}
      onSelectSession={(sessionId, agentId) => {
        setActiveAgent(agentId);
        const quick =
          sessions.find((session) => session.id === sessionId)?.quickChat ===
          true;
        if (agentId && agentId !== resolvedAgentId) {
          void happyclawThreadsApi.rebind(agentId, sessionId).catch(() => {});
          navigate(`/chat/${agentId}/${sessionId}${quick ? "?quick=1" : ""}`);
          if (isMobile) setSidebarOpen(false);
          return;
        }
        handleSelectSession(sessionId, quick);
      }}
      onAgentSelect={navigateToAgent}
      onNewChatWithAgent={(agentId, projectId) => {
        clearQueued();
        handleNewChatWithAgent(agentId, projectId);
      }}
      onNewProject={() => {
        setWorkspacePickerMode("agent");
        setWorkspacePickerOpen(true);
      }}
      onDeleteSession={handleDeleteSession}
      onRenameSession={renameSession}
      onPinSession={pinSession}
      onForkSession={handleForkSession}
      forkDisabled={sessionForkDisabled}
      forkDisabledHint={sessionForkDisabledHint}
      onSidebarOpenChange={setSidebarOpen}
      onSidebarResizeStart={handleSidebarResizeStart}
      layoutRail={!isMinimalLayout}
      navEmbedded={isMinimalLayout}
    />
  );

  return (
    <ChatFilePreviewProvider
      openFilePreview={openFileAt}
      openKnowledgeCitation={openKnowledgeCitation}
    >
      <ChatToolDockProvider
        dockOpen={dockOpen}
        openTabs={openTabs}
        activeTabId={activeTabId}
        openToolUiPanel={openToolUiTab}
        closeToolUiPanel={closeToolUiPanel}
        focusToolUiPanel={focusToolUiTab}
      >
        {chatHistoryRail
          ? createPortal(chatSidebarPanel, chatHistoryRail)
          : null}
        <div
          className={cx(
            styles.chatPage,
            dockIsResizing && styles.panelResizeActive,
            dockOpen && dockMode === "bottom" && styles.chatPageWithBottomDock,
          )}
        >
          {/* Main chat area */}
          <div
            className={cx(
              styles.chatMain,
              turnRailVisible && styles.chatMainWithTurnRail,
            )}
          >
            {/* Mobile header — session drawer, agent + title, overflow sheet */}
            {isMobile && (
              <header className={styles.mobileChatBar}>
                <button
                  type="button"
                  className={styles.mobileBarBtn}
                  onClick={() => {
                    if (isMinimalLayout) {
                      window.dispatchEvent(new Event(OPEN_NAV_RECORDS_EVENT));
                      return;
                    }
                    setSidebarOpen(!sidebarOpen);
                  }}
                  aria-label={t("nav.chatHistory", "会话列表")}
                  aria-expanded={sidebarOpen}
                >
                  <PanelLeftOpen size={20} strokeWidth={1.8} />
                </button>

                <div className={styles.mobileChatHeading}>
                  {isQuickThread ? (
                    /* Quick chats never bind a workspace; the app header has no
                       room for the desktop scope chip, so the mode lives in the
                       eyebrow line where it is always visible. */
                    <span
                      className={cx(
                        styles.mobileChatEyebrow,
                        styles.mobileQuickScope,
                      )}
                    >
                      <Zap size={12} strokeWidth={2} aria-hidden />
                      <span className={styles.mobileQuickScopeText}>
                        {t("chat.quickChatNoWorkspace", {
                          defaultValue: "快速对话 · 不使用工作区",
                        })}
                      </span>
                    </span>
                  ) : activeAgent?.name ? (
                    <span className={styles.mobileChatEyebrow}>
                      {activeAgent.name}
                    </span>
                  ) : null}
                  <span
                    className={styles.mobileChatTitleRow}
                    title={activeSessionTitle ?? undefined}
                  >
                    <span className={styles.mobileChatTitle}>
                      {activeSessionTitle ?? t("chatWelcome.newChat", "新对话")}
                    </span>
                    {activeSession ? (
                      <span className={styles.mobileChatMarks}>
                        <SessionShareMark
                          contributed={activeSession.contributed}
                          owned={activeSession.owned}
                        />
                        <TeamChatBadge show={isTeamChat} />
                        <RemoteExpertHint agent={activeAgent} />
                      </span>
                    ) : null}
                  </span>
                </div>

                <div className={styles.mobileBarActions}>
                  {/* Start a conversation without opening the drawer first. */}
                  <button
                    type="button"
                    className={styles.mobileNewBtn}
                    onClick={() => setNewSessionOpen(true)}
                    aria-label={t("chat.newSessionTitle", "新建会话")}
                    aria-haspopup="dialog"
                  >
                    <Plus size={20} strokeWidth={2.1} />
                  </button>
                  {resolvedAgentId && !sharedExpertViewer && (
                    <button
                      type="button"
                      className={styles.mobileAvatarBtn}
                      onClick={() => setAgentProfileOpen(true)}
                      title={profileOpenLabel}
                      aria-label={profileOpenLabel}
                    >
                      <ProfileIcon size={18} strokeWidth={1.8} />
                    </button>
                  )}
                  <button
                    type="button"
                    className={styles.mobileBarBtn}
                    onClick={() => setMobileActionsOpen(true)}
                    aria-label={t("common.moreActions", "更多操作")}
                    aria-haspopup="dialog"
                  >
                    <MoreHorizontal size={20} strokeWidth={1.8} />
                  </button>
                </div>
              </header>
            )}

            {isMobile && (
              <MobileActionSheet
                open={mobileActionsOpen}
                onClose={() => setMobileActionsOpen(false)}
                title={t("chat.mobileActionsTitle", "会话操作")}
                subtitle={activeSessionTitle ?? undefined}
                items={[
                  {
                    key: "search",
                    label: t("chat.searchInConversation", "搜索对话"),
                    icon: <Search size={18} strokeWidth={1.8} />,
                    disabled: !hasMessages,
                    onSelect: () => setSearchOpen(true),
                  },
                  {
                    key: "workspace",
                    label: t("chat.openWorkspace", "工作区"),
                    icon: <FolderOpen size={18} strokeWidth={1.8} />,
                    hint: agentChatReady
                      ? undefined
                      : t("workspace.requiresRunning"),
                    disabled: !agentChatReady,
                    onSelect: toggleWorkspacePanel,
                  },
                  {
                    key: "browser",
                    label: t("chat.openBrowser", "查看浏览器"),
                    icon: <Globe size={18} strokeWidth={1.8} />,
                    onSelect: () => void handleToggleBrowserPanel(),
                  },
                  ...(!sharedExpertViewer && panelFilePaths.length > 0
                    ? [
                        {
                          key: "files",
                          label: t("chat.modifiedFiles", {
                            count: panelFilePaths.length,
                            defaultValue: "已修改文件（{{count}}）",
                          }),
                          icon: <FilePen size={18} strokeWidth={1.8} />,
                          onSelect: () => openFileList(),
                        },
                      ]
                    : []),
                  {
                    key: "export",
                    label: t("chat.exportTranscript", "导出为 Markdown"),
                    icon: <Download size={18} strokeWidth={1.8} />,
                    disabled: !hasMessages,
                    onSelect: handleExportTranscript,
                  },
                  ...(resolvedAgentId && !sharedExpertViewer
                    ? [
                        {
                          key: "profile",
                          label: profileOpenLabel,
                          icon: <ProfileIcon size={18} strokeWidth={1.8} />,
                          onSelect: () => setAgentProfileOpen(true),
                        },
                      ]
                    : []),
                ]}
              />
            )}

            {isMobile && (
              <NewSessionSheet
                open={newSessionOpen}
                onClose={() => setNewSessionOpen(false)}
                experts={chatAgentOptionsPickable}
                activeAgentId={resolvedAgentId}
                onStart={(agentId, projectId) => {
                  setNewSessionOpen(false);
                  handleNewChatWithAgent(agentId, projectId);
                }}
              />
            )}

            {!isMobile &&
              (activeSession && activeSessionTitle ? (
                <ChatTitleBar
                  session={activeSession}
                  title={activeSessionTitle}
                  onRename={renameSession}
                  onPin={pinSession}
                  onFork={handleForkSession}
                  onDelete={handleDeleteSession}
                  forkDisabled={sessionForkDisabled}
                  forkDisabledHint={sessionForkDisabledHint}
                  onExportTranscript={
                    hasMessages ? handleExportTranscript : undefined
                  }
                  onOpenSolo={() => navigate("/solo")}
                  isTeam={isTeamChat}
                  agent={activeAgent}
                  workspaceChip={workspaceChip}
                />
              ) : (
                /* Empty chat: same row, same bounds — the composer must not
                   jump up before the first message exists. The workspace chip
                   stays reachable so a fresh workspace can be switched back. */
                <div className={styles.chatTitleBarEmpty}>{workspaceChip}</div>
              ))}

            {activeSession && !isTeamChat && !sharedExpertViewer && (
              <WorkspaceNoticeBar
                session={activeSession}
                converting={sessionConverting}
                onConvert={() => convertActiveToProject()}
                onChooseFolder={() => {
                  setWorkspacePickerMode("thread");
                  setWorkspacePickerOpen(true);
                }}
              />
            )}

            {memoryMaintVisible && memoryMaint && (
              <MemoryMaintenanceBanner
                status={memoryMaint}
                blocking={memoryMaintBlocking}
                connectionLost={memoryMaintConnectionLost}
              />
            )}

            {historyMigration.visible && historyMigration.status && (
              <HistoryMigrationBanner
                status={historyMigration.status}
                starting={historyMigration.starting}
                startFailed={historyMigration.startFailed}
                onStart={() => void historyMigration.start()}
              />
            )}

            {historyError && (
              <Alert
                type="error"
                showIcon
                message={t("chat.historyLoadFailed")}
                action={
                  <Button
                    size="small"
                    loading={
                      historyLoading || historyRefreshing || historyLoadingMore
                    }
                    onClick={() => void retryHistory()}
                  >
                    {t("chat.historyRetry")}
                  </Button>
                }
              />
            )}
            <div className={styles.chatContent}>
              {!agentChatReady || noAgents ? (
                <AgentNotReadyScreen
                  agent={activeAgent}
                  noAgents={noAgents}
                  loading={agentsLoading || defaultEntryPending}
                  canConfigureModels={canConfigureModels}
                  hasUsableModels={
                    modelsReady ? availableModels.length > 0 : undefined
                  }
                />
              ) : showWelcome && modelsReady && availableModels.length === 0 ? (
                <ModelConfigEmpty canConfigure={canConfigureModels} />
              ) : showWelcome ? (
                <WelcomeScreen
                  agentName={activeAgent?.name ?? null}
                  welcomeSuffix={welcomeSuffix}
                  quickCards={expertQuickCards}
                  onPromptClick={handlePromptClick}
                  onStartChat={() => chatInputRef.current?.focusComposer()}
                  hideMascot={isStreaming || liveSpeakers.length > 0}
                  isTeam={isTeamChat}
                />
              ) : (
                <>
                  <ChatAgentProfileProvider
                    canOpen={Boolean(resolvedAgentId) && !sharedExpertViewer}
                    onOpen={(agentId) => {
                      setProfileAgentId(
                        agentId && agentId !== resolvedAgentId ? agentId : null,
                      );
                      setAgentProfileOpen(true);
                    }}
                    isTeam={isTeamChat}
                  >
                    <PluginSurfaceSlot slot="chat.messages.top" />
                    <MessageList
                      messages={messages}
                      agentId={resolvedAgentId}
                      composerLookups={composerLookups}
                      loading={awaitingThreadHistory}
                      historyHasMore={historyHasMore}
                      historyLoadingMore={historyLoadingMore}
                      historyRefreshing={historyRefreshing}
                      onLoadMoreHistory={loadMoreHistory}
                      onRefreshHistory={refreshHistory}
                      isStreaming={isStreaming}
                      liveSpeakers={liveSpeakers}
                      thinkingStartedAt={thinkingStartedAt}
                      sessionKey={activeThreadId ?? undefined}
                      onRegenerate={handleRegenerate}
                      onDisableStreamUsage={handleDisableStreamUsage}
                      onEditUserMessage={handleEditUserMessage}
                      onWithdrawSteer={handleWithdrawSteer}
                      onForkAssistantMessage={handleForkAssistantMessage}
                      forkDisabled={forkDisabled}
                      forkDisabledHint={forkDisabledHint}
                      onAcpPermissionSelect={handleAcpPermissionSelect}
                      onHitlDecision={handleHitlDecision}
                      onTurnRailVisibilityChange={setTurnRailVisible}
                      searchOpen={searchOpen}
                      searchQuery={searchQuery}
                      searchHit={activeSearchHit}
                      onOpenBrowser={
                        hasBrowserTool ? openBrowserTab : undefined
                      }
                      onEditFile={
                        !sharedExpertViewer && panelFilePaths.length > 0
                          ? openFileList
                          : undefined
                      }
                    />
                  </ChatAgentProfileProvider>
                </>
              )}
            </div>

            {!isMobile &&
              !dockOpen &&
              !agentProfileOpen &&
              !trajectoryDrawerOpen && (
                <div className={styles.chatFloatActions}>
                  {/* PWA install first when available — same column as browser / experts. */}
                  <PwaInstallPrompt appearance="chatFloat" />
                  {resolvedAgentId && !sharedExpertViewer && (
                    <>
                      <Tooltip
                        title={profileOpenLabel}
                        mouseEnterDelay={0.35}
                        placement="left"
                      >
                        <span className={styles.chatFloatBtnWrap}>
                          <button
                            type="button"
                            className={styles.agentProfileBtn}
                            onClick={() => setAgentProfileOpen(true)}
                            aria-label={profileOpenLabel}
                          >
                            <ProfileIcon size={20} strokeWidth={2.1} />
                          </button>
                        </span>
                      </Tooltip>
                      <Tooltip
                        title={
                          agentChatReady
                            ? t("chat.openWorkspace", "工作区")
                            : t("workspace.requiresRunning")
                        }
                        mouseEnterDelay={0.35}
                        placement="left"
                      >
                        <span className={styles.chatFloatBtnWrap}>
                          <button
                            type="button"
                            className={styles.chatFloatBtn}
                            disabled={!agentChatReady}
                            onClick={toggleWorkspacePanel}
                            aria-label={t("chat.openWorkspace", "工作区")}
                          >
                            <FolderOpen size={20} strokeWidth={2.1} />
                          </button>
                        </span>
                      </Tooltip>
                    </>
                  )}
                  {!sharedExpertViewer && panelFilePaths.length > 0 && (
                    <Tooltip
                      title={t("chat.modifiedFiles", {
                        count: panelFilePaths.length,
                        defaultValue: "已修改文件（{{count}}）",
                      })}
                      mouseEnterDelay={0.35}
                      placement="left"
                    >
                      <span className={styles.chatFloatBtnWrap}>
                        <button
                          type="button"
                          className={styles.chatFloatBtn}
                          onClick={() => openFileList()}
                          aria-label={t("chat.modifiedFiles", {
                            count: panelFilePaths.length,
                            defaultValue: "已修改文件（{{count}}）",
                          })}
                        >
                          <FilePen size={20} strokeWidth={2.1} />
                        </button>
                        {panelFilePaths.length > 1 && (
                          <span className={styles.chatFloatBadge}>
                            {panelFilePaths.length > 99
                              ? "99+"
                              : panelFilePaths.length}
                          </span>
                        )}
                      </span>
                    </Tooltip>
                  )}
                  {canTerminal && (
                    <Tooltip
                      title={t("chat.openTerminal", "打开终端")}
                      mouseEnterDelay={0.35}
                      placement="left"
                    >
                      <span className={styles.chatFloatBtnWrap}>
                        <button
                          type="button"
                          className={styles.terminalFloatBtn}
                          onClick={toggleTerminalPanel}
                          aria-label={t("chat.openTerminal", "打开终端")}
                        >
                          <Terminal size={20} strokeWidth={2.1} />
                        </button>
                      </span>
                    </Tooltip>
                  )}
                  {trajectoryEnabled && (
                    <Tooltip
                      title={
                        !agentChatReady
                          ? t("workspace.requiresRunning")
                          : !activeThreadId
                          ? t(
                              "chat.trajectorySelectSession",
                              "Select a session to view trajectory",
                            )
                          : t("chat.openTrajectory", "运行轨迹")
                      }
                      mouseEnterDelay={0.35}
                      placement="left"
                    >
                      <span className={styles.chatFloatBtnWrap}>
                        <button
                          type="button"
                          className={styles.chatFloatBtn}
                          disabled={!activeThreadId || !agentChatReady}
                          onClick={() => setTrajectoryDrawerOpen(true)}
                          aria-label={t("chat.openTrajectory", "运行轨迹")}
                        >
                          <Activity size={20} strokeWidth={2.1} />
                        </button>
                      </span>
                    </Tooltip>
                  )}
                  <Tooltip
                    title={
                      browserSessionId
                        ? t("browserWorkspace.browserStatusActive", {
                            owner:
                              browserControlOwner === "agent"
                                ? t("browserWorkspace.agentControl")
                                : t("browserWorkspace.userTakeover"),
                          })
                        : t("browserWorkspace.browserStatusIdle")
                    }
                    mouseEnterDelay={0.35}
                    placement="left"
                  >
                    <span className={styles.chatFloatBtnWrap}>
                      <button
                        type="button"
                        className={cx(
                          styles.browserStatusBtn,
                          browserSessionId && styles.browserStatusActive,
                          browserSessionId &&
                            (browserSessionState === "awaiting_user_auth" ||
                              browserSessionState === "authenticating") &&
                            styles.browserStatusAuth,
                          browserSessionId &&
                            browserControlOwner === "user" &&
                            styles.browserStatusTakeover,
                        )}
                        onClick={() => void handleToggleBrowserPanel()}
                        aria-label={t("chat.openBrowser")}
                      >
                        <Globe size={20} strokeWidth={2.1} />
                        {browserSessionId && (
                          <span
                            className={cx(
                              styles.browserStatusDot,
                              styles[`browserStatus_${browserControlOwner}`],
                            )}
                          />
                        )}
                      </button>
                    </span>
                  </Tooltip>
                </div>
              )}

            <ChatComposerChrome sessionUsageLabel={sessionUsageLabel} />
            {pendingAsk ? (
              <div className={styles.askQuestionDock}>
                <div className={styles.askQuestionDockInner}>
                  <AskQuestionCard
                    key={pendingAsk.messageId}
                    questions={pendingAsk.questions}
                    status="pending"
                    docked
                    onSubmit={(answer) =>
                      handleHitlDecision(
                        pendingAsk.actions.map(() => ({
                          type: "respond",
                          message: answer,
                        })),
                      )
                    }
                    onDismiss={() => handleAskDismiss(pendingAsk.actions)}
                  />
                </div>
              </div>
            ) : null}
            {conversationMode === "plan" && pendingPlanPath ? (
              <div className={styles.askQuestionDock}>
                <div className={styles.askQuestionDockInner}>
                  <PlanReadyCard
                    path={pendingPlanPath}
                    onExecute={() => {
                      const path = pendingPlanPath;
                      if (activeThreadId) {
                        chatStore.setPendingPlanPath(activeThreadId, null);
                      }
                      handleConversationModeChange("craft", { persist: false });
                      wrappedHandleSend(
                        t("chat.conversationMode.executeUtterance", { path }),
                        undefined,
                        { conversationMode: "craft" },
                      );
                    }}
                    onKeepEditing={() => chatInputRef.current?.focusComposer()}
                  />
                </div>
              </div>
            ) : null}
            {!showWelcome && modelsReady && availableModels.length === 0 ? (
              <div className={styles.modelConfigDock}>
                <div className={styles.modelConfigDockInner}>
                  <Alert
                    type="info"
                    showIcon
                    message={t("modelConfig.promptTitle")}
                    description={
                      canConfigureModels
                        ? t("modelConfig.promptMessage")
                        : t("modelConfig.promptMessageNoPermission")
                    }
                    action={
                      canConfigureModels ? (
                        <Button
                          type="primary"
                          size="small"
                          onClick={() => navigate("/admin/models")}
                        >
                          {t("modelConfig.configureButton")}
                        </Button>
                      ) : null
                    }
                  />
                </div>
              </div>
            ) : null}
            <ChatInput
              ref={chatInputRef}
              onSend={wrappedHandleSend}
              onQueue={enqueueUnlessSharedBusy}
              queuedItems={displayQueuedItems}
              onRemoveQueued={removeQueued}
              onReclaimQueued={reclaimQueued}
              onSteerQueued={handleSteerQueued}
              onCancel={cancelStream}
              onNewChat={handleNewChat}
              isStreaming={isStreaming}
              holdSend={membersStillTalking}
              isTeam={isTeamChat}
              disabled={
                !agentChatReady ||
                noAgents ||
                memoryMaintBlocking ||
                !modelsReady ||
                availableModels.length === 0
              }
              initialText={prefillInputRef.current}
              onComposerCleared={() => {
                prefillInputRef.current = "";
              }}
              onDirtyChange={setComposerDirty}
              availableModels={availableModels}
              selectedModel={selectedModel}
              onModelChange={setSelectedModel}
              showModelChip
              reasoningMode={reasoningMode}
              reasoningEffort={reasoningEffort}
              onReasoningChange={handleReasoningChange}
              conversationMode={conversationMode}
              onConversationModeChange={handleConversationModeChange}
              hitlPolicy={hitlPolicy}
              onHitlPolicyChange={
                hitlEnabled ? handleComposerHitlPolicyChange : undefined
              }
              lockThreadSettings={composerSession?.owned === false}
              availableConnectors={isTeamChat ? undefined : chatConnectors}
              selectedConnectors={isTeamChat ? [] : selectedConnectors}
              onConnectorsChange={
                isTeamChat ? undefined : handleConnectorsChange
              }
              availableKnowledgeBases={
                isTeamChat ? undefined : chatKnowledgeBases
              }
              selectedKnowledgeBaseIds={
                isTeamChat ? [] : selectedKnowledgeBaseIds
              }
              onKnowledgeBaseIdsChange={
                isTeamChat ? undefined : handleKnowledgeBaseIdsChange
              }
              availableSkills={isTeamChat ? undefined : chatSkills}
              availableAgents={chatAgentOptions}
              availableExperts={
                isTeamChat ? teamExpertOptions : chatAgentOptionsPickable
              }
              availableSubagents={isTeamChat ? undefined : chatSubagents}
              agentId={resolvedAgentId}
              threadId={activeThreadId}
              defaultModel={activeAgent?.default_model ?? null}
              contextUsedTokens={contextUsedTokens}
              contextMaxTokens={contextMaxTokens}
              decisionSaved={decisionSaved}
            />
            {searchOpen && !showWelcome ? (
              <MessageSearchBar
                query={searchQuery}
                total={searchHits.length}
                activeIndex={Math.min(
                  searchHitIndex,
                  Math.max(0, searchHits.length - 1),
                )}
                onQueryChange={setSearchQuery}
                onPrev={() => stepMessageSearch(-1)}
                onNext={() => stepMessageSearch(1)}
                onClose={closeMessageSearch}
              />
            ) : null}
          </div>

          <ChatDockPanels
            isMobile={isMobile}
            dockOpen={dockOpen}
            dockMode={dockMode}
            isResizing={dockIsResizing}
            panelSizes={dockPanelSizes}
            agentId={resolvedAgentId ?? ""}
            filePaths={sharedExpertViewer ? [] : panelFilePaths}
            agentNameById={dockAgentNameById}
            openTabs={openTabs}
            activeTabId={activeTabId}
            onSelectTab={setDockActiveTab}
            onCloseTab={closeDockTab}
            onOpenFile={openFileAt}
            browserEnvironment={browserEnvironment}
            bridgeConnectionId={bridgeConnectionId}
            threadId={activeThreadId}
            isStreamingTurn={isStreaming}
            onModeChange={handleDockModeChange}
            onClose={handleDockClose}
            onResizeStart={dockHandleResizeStart}
            addTab={dockAddTab}
          />

          {!sharedExpertViewer && (
            <AgentProfileDrawer
              open={agentProfileOpen}
              agent={profileAgent}
              isMobile={isMobile}
              onClose={() => {
                setAgentProfileOpen(false);
                setProfileAgentId(null);
              }}
            />
          )}
          <WorkspaceFolderPicker
            open={workspacePickerOpen}
            mode={workspacePickerMode === "thread" ? "project" : "agent"}
            submitting={workspaceSubmitting || sessionConverting}
            onCancel={() => {
              setWorkspacePickerOpen(false);
              setWorkspacePickerMode("agent");
            }}
            onConfirm={(path) => {
              setWorkspacePickerOpen(false);
              if (workspacePickerMode === "thread") {
                void convertActiveToProject(path);
                return;
              }
              void handleChooseWorkspace(path);
            }}
          />
          {trajectoryEnabled && (
            <TrajectoryDrawer
              agentId={resolvedAgentId ?? ""}
              threadId={activeThreadId}
              open={trajectoryDrawerOpen}
              onClose={() => setTrajectoryDrawerOpen(false)}
            />
          )}
          <CommandPalette
            open={paletteOpen}
            sessions={sessions}
            models={paletteModels}
            modelsReady={modelsReady}
            currentModel={selectedModel}
            onClose={() => setPaletteOpen(false)}
            onNewChat={handleNewChat}
            onSelectSession={selectSessionWithQuick}
            onSelectModel={setSelectedModel}
            onOpenSettings={openLocalSettings}
            onOpenBackup={openLocalBackup}
            onOpenExperts={() => navigate("/experts")}
            onOpenConnectors={() => navigate("/connectors")}
            onOpenMemory={() => navigate("/memory")}
            onExportTranscript={
              hasMessages ? handleExportTranscript : undefined
            }
            onOpenShortcuts={() => {
              setPaletteOpen(false);
              setShortcutHelpOpen(true);
            }}
          />
          <ShortcutHelpDialog
            open={shortcutHelpOpen}
            onClose={() => setShortcutHelpOpen(false)}
          />
        </div>
      </ChatToolDockProvider>
    </ChatFilePreviewProvider>
  );
}
