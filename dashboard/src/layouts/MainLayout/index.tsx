import { Layout } from "antd";
import { lazy, Suspense, useEffect, useState, useCallback } from "react";
import { Routes, Route, useLocation, useNavigate } from "react-router-dom";
import Sidebar from "../Sidebar";
import Header from "../Header";
import PageLoading from "../../components/PageLoading";
import { ServiceRestartProvider } from "../../context/ServiceRestartContext";
import { BackupOperationProvider } from "../../context/BackupOperationContext";
import { PwaAutoPrompt } from "../../components/PwaInstallPrompt";
import {
  routeConfigs,
  resolveSelectedKey,
  FULLSCREEN_PATHS,
  MOBILE_FULLSCREEN_PATHS,
  SELF_HEADER_PATHS,
  isRemoteDesktopPath,
  isWorkbenchPath,
} from "../../routes";
import { CHAT_HISTORY_RAIL_ID, isChatPath } from "../chatHistoryRail";
import { PageStage } from "../../page-transitions";
import { useIsMobile } from "../../hooks/useIsMobile";
import { useKeyboardOffset } from "../../hooks/useKeyboardOffset";
import { useMobileKeyboardOpen } from "../../hooks/useMobileKeyboardOpen";
import MobileTabBar from "../MobileTabBar";
import { useChatSidebarOpen } from "../../pages/Chat/hooks/useChatSidebarState";
import { EXPAND_CHAT_RAIL_EVENT } from "../../pages/Chat/chatRailEvents";
import RailEdgeControl from "../../components/RailEdgeControl";
import {
  isMacPlatform,
  railShortcutAria,
  railShortcutLabel,
} from "../../utils/railShortcuts";
import { useTranslation } from "react-i18next";
import DesktopWindowDragBand from "../../components/DesktopWindowDragBand";
import { useLayoutMode } from "../../context/LayoutModeContext";
import { useDashboardPushToast } from "../../hooks/useDashboardPushToast";
import { useRailShortcuts } from "../../hooks/useRailShortcuts";
import { DESKTOP_CHROME_HEIGHT } from "../../utils/desktopChrome";
import { BaoProvider } from "../../components/Bao/BaoContext";
import { usePluginToolUis } from "../../plugins/toolRenderers";
import { useShellPaletteShortcut } from "../../components/CommandPalette/useShellPaletteShortcut";
import { SHELL_PALETTE_EVENT } from "../../components/CommandPalette/paletteEvents";

const LazyShellCommandPalette = lazy(
  () => import("../../components/CommandPalette/ShellCommandPalette"),
);
const LazyShortcutSheet = lazy(() => import("../ShortcutSheet"));

const Chat = lazy(() => import("../../pages/Chat"));
const WorkbenchPage = lazy(() => import("../../pages/Control/Workbench"));

const { Content } = Layout;

const SIDEBAR_COLLAPSED_KEY = "happyclaw:sidebar:collapsed";

function getSavedCollapsed(): boolean {
  try {
    const saved = localStorage.getItem(SIDEBAR_COLLAPSED_KEY);
    if (saved !== null) return saved === "true";
  } catch {
    // localStorage may be unavailable (e.g. private browsing restrictions)
  }
  return false; // Default: expanded on both desktop and mobile.
}

/**
 * Chat route wrapper. Intentionally does NOT key on threadId — switching
 * conversations updates URL params only; chatStore + useChat load history
 * per thread without remounting the whole page.
 */
function ChatWithKey() {
  return <Chat />;
}

export default function MainLayout() {
  const location = useLocation();
  const navigate = useNavigate();
  const { t } = useTranslation();
  const currentPath = location.pathname;
  const selectedKey = resolveSelectedKey(currentPath);
  const isMobile = useIsMobile();
  const { layoutMode } = useLayoutMode();
  useDashboardPushToast();
  // Plugin UI surfaces (e.g. the Home sidebar task-progress card) must load on
  // every authenticated page, not only after visiting Chat.
  usePluginToolUis({ agentId: null, threadId: null });
  useKeyboardOffset();
  const isMinimalLayout = layoutMode === "minimal";
  const isFullscreen =
    FULLSCREEN_PATHS.has(currentPath) ||
    [...FULLSCREEN_PATHS].some((p) => currentPath.startsWith(p + "/")) ||
    (isMobile && MOBILE_FULLSCREEN_PATHS.has(currentPath));
  const onWorkbench = isWorkbenchPath(currentPath);
  // Web and desktop share one top row, not a native spacer + a page header.
  // Fullscreen keeps that layout but disables window dragging.
  const shellTopBand = isMobile ? 0 : DESKTOP_CHROME_HEIGHT;

  const [collapsed, setCollapsed] = useState(() => getSavedCollapsed());
  const [chatSidebarOpen, setChatSidebarOpen] = useChatSidebarOpen();
  const [workbenchMounted, setWorkbenchMounted] = useState(() => onWorkbench);

  useEffect(() => {
    if (onWorkbench) {
      setWorkbenchMounted(true);
    }
  }, [onWorkbench]);

  const persistNavCollapsed = useCallback((next: boolean) => {
    setCollapsed(next);
    try {
      localStorage.setItem(SIDEBAR_COLLAPSED_KEY, String(next));
    } catch {
      /* ignore */
    }
  }, []);

  /** Mobile header / overlay: simple nav toggle. */
  const toggleCollapsed = useCallback(() => {
    persistNavCollapsed(!collapsed);
  }, [collapsed, persistNavCollapsed]);

  /**
   * Desktop nav edge, matching upstream: expanding the nav while the classic
   * history rail is closed opens both; collapsing the nav leaves history alone.
   */
  const handleNavRailToggle = useCallback(() => {
    if (collapsed) {
      persistNavCollapsed(false);
      if (!isMinimalLayout && isChatPath(currentPath) && !chatSidebarOpen) {
        setChatSidebarOpen(true);
      }
      return;
    }
    persistNavCollapsed(true);
  }, [
    collapsed,
    chatSidebarOpen,
    currentPath,
    isMinimalLayout,
    persistNavCollapsed,
    setChatSidebarOpen,
  ]);

  /**
   * History rail toggle, shared by the nav row button, the rail's own edge
   * pill and ⇧⌘B.
   *
   * Opening from anywhere else lands on /chat first: the rail only exists on
   * that route (classic layout), so toggling it from /tasks would otherwise
   * flip a boolean nobody can see.
   */
  const handleHistoryRailToggle = useCallback(() => {
    if (isMinimalLayout) return; // Minimal has one rail; history lives inside it.
    if (isChatPath(currentPath)) {
      if (chatSidebarOpen) {
        setChatSidebarOpen(false);
        return;
      }
      // MainLayout's listener also re-opens the nav when it was collapsed.
      window.dispatchEvent(new Event(EXPAND_CHAT_RAIL_EVENT));
      return;
    }
    window.dispatchEvent(new Event(EXPAND_CHAT_RAIL_EVENT));
    navigate("/chat");
  }, [
    chatSidebarOpen,
    currentPath,
    isMinimalLayout,
    navigate,
    setChatSidebarOpen,
  ]);

  useRailShortcuts({
    onToggleNav: isMobile ? toggleCollapsed : handleNavRailToggle,
    onToggleHistory: handleHistoryRailToggle,
  });

  // Global command palette + shortcut cheatsheet. React runs effects bottom-up,
  // so the chat page registers its richer ⌘K palette first and calls
  // preventDefault; this handler then sees the event as handled and yields.
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [shortcutSheetOpen, setShortcutSheetOpen] = useState(false);
  useShellPaletteShortcut(true, () => setPaletteOpen(true));

  // The sidebar's ⌘K affordance dispatches this instead of receiving a prop.
  useEffect(() => {
    const open = () => setPaletteOpen(true);
    window.addEventListener(SHELL_PALETTE_EVENT, open);
    return () => window.removeEventListener(SHELL_PALETTE_EVENT, open);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      const target = event.target as HTMLElement | null;
      // `?` is a printable character: never hijack it inside a text field.
      if (
        target &&
        (target.isContentEditable ||
          target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT")
      ) {
        return;
      }
      if (event.key !== "?") return;
      event.preventDefault();
      setShortcutSheetOpen((open) => !open);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const navEdgeLabel = t(
    collapsed ? "layout.expandNav" : "layout.collapseNav",
    collapsed ? "展开导航栏" : "收起导航栏",
  );
  const navEdgeHint = `${navEdgeLabel} (${railShortcutLabel(
    "toggle-nav",
    isMacPlatform(),
  )})`;

  // When switching to mobile, always collapse; restore saved preference on desktop
  useEffect(() => {
    if (isMobile) {
      setCollapsed(true);
    } else {
      setCollapsed(getSavedCollapsed());
    }
  }, [isMobile]);

  // Escape closes whichever mobile rail is covering the page. Desktop rails
  // stay put: there they are part of the layout, not an overlay.
  useEffect(() => {
    if (!isMobile) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      // Dialogs (and the composer's popovers) close first, on their own.
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) {
        return;
      }
      if (chatSidebarOpen && isChatPath(currentPath)) {
        setChatSidebarOpen(false);
        return;
      }
      if (!collapsed) setCollapsed(true);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [chatSidebarOpen, collapsed, currentPath, isMobile, setChatSidebarOpen]);

  // On mobile, collapse sidebar when navigating to a new page
  useEffect(() => {
    if (isMobile) {
      setCollapsed(true);
    }
  }, [currentPath, isMobile]);

  // Listen for custom event from ChatPage mobile header to toggle the global
  // navigation sidebar (since the global Header is hidden on mobile fullscreen).
  useEffect(() => {
    const handler = () => setCollapsed((prev) => !prev);
    window.addEventListener("happyclaw:toggle-nav", handler);
    return () => window.removeEventListener("happyclaw:toggle-nav", handler);
  }, []);

  // Chat history rail expand: if nav is also collapsed, open both rails.
  // Minimal layout has no second rail — Sidebar handles records pane itself.
  useEffect(() => {
    if (isMinimalLayout) return;
    const handler = () => {
      setChatSidebarOpen(true);
      if (collapsed) {
        persistNavCollapsed(false);
      }
    };
    window.addEventListener(EXPAND_CHAT_RAIL_EVENT, handler);
    return () => window.removeEventListener(EXPAND_CHAT_RAIL_EVENT, handler);
  }, [collapsed, isMinimalLayout, persistNavCollapsed, setChatSidebarOpen]);

  const routes = (
    <Suspense fallback={<PageLoading />}>
      <Routes>
        {routeConfigs.map((rc) => {
          const el = rc.useWrapper ? <ChatWithKey /> : rc.element;
          return <Route key={rc.path} path={rc.path} element={el} />;
        })}
      </Routes>
    </Suspense>
  );

  const isChatRoute = isChatPath(currentPath);
  // SOLO is a standalone full-screen workspace: no main sidebar, no shell nav.
  const isSoloRoute = currentPath === "/solo";
  // Workbench / Remote Desktop paint their own full-bleed surfaces.
  const isImmersiveRoute =
    isSoloRoute ||
    isWorkbenchPath(currentPath) ||
    isRemoteDesktopPath(currentPath);
  const softKeyboardOpen = useMobileKeyboardOpen(isMobile);
  /* Chat owns the full screen: a tab bar under the composer would compete
     with the input and the home indicator, so it steps aside there too. */
  const showMobileTabBar =
    isMobile && !isImmersiveRoute && !isChatRoute && !softKeyboardOpen;

  /**
   * Left-edge swipe opens the app drawer, mirroring native apps. Chat owns its
   * own session drawer, so it is excluded here.
   */
  useEffect(() => {
    if (!isMobile || isSoloRoute || isChatPath(currentPath) || !collapsed) {
      return;
    }
    let startX = 0;
    let startY = 0;
    let tracking = false;

    const onStart = (event: TouchEvent) => {
      if (event.touches.length !== 1) return;
      const touch = event.touches[0];
      if (touch.clientX > 24) return;
      tracking = true;
      startX = touch.clientX;
      startY = touch.clientY;
    };
    const onMove = (event: TouchEvent) => {
      if (!tracking) return;
      const touch = event.touches[0];
      const dx = touch.clientX - startX;
      const dy = touch.clientY - startY;
      if (Math.abs(dy) > 40 && Math.abs(dy) >= Math.abs(dx)) {
        tracking = false;
        return;
      }
      if (dx > 56 && Math.abs(dy) < 40) {
        tracking = false;
        persistNavCollapsed(false);
      }
    };
    const onEnd = () => {
      tracking = false;
    };

    window.addEventListener("touchstart", onStart, { passive: true });
    window.addEventListener("touchmove", onMove, { passive: true });
    window.addEventListener("touchend", onEnd, { passive: true });
    return () => {
      window.removeEventListener("touchstart", onStart);
      window.removeEventListener("touchmove", onMove);
      window.removeEventListener("touchend", onEnd);
    };
  }, [collapsed, currentPath, isMobile, isSoloRoute, persistNavCollapsed]);

  useEffect(() => {
    document.documentElement.classList.toggle("happyclaw-chat-open", isChatRoute);
    return () => {
      document.documentElement.classList.remove("happyclaw-chat-open");
    };
  }, [isChatRoute]);

  return (
    <ServiceRestartProvider>
      <BackupOperationProvider>
        <BaoProvider>
          {/* Shell column: the window's title band floats over the workbench row,
            so every column paints its own surface to the top edge. */}
          <div
            className={`happyclaw-window-shell${
              showMobileTabBar ? " has-mobile-tabbar" : ""
            }`}
            style={
              {
                height: "100%",
                boxSizing: "border-box",
                /* iOS PWA landscape sides. Top is owned by Header (#664/#746),
                 bottom is handled per-surface. */
                paddingLeft: "env(safe-area-inset-left, 0px)",
                paddingRight: "env(safe-area-inset-right, 0px)",
                display: "flex",
                flexDirection: "column",
                background: isChatRoute
                  ? "var(--fn-bg-elevated, #fff)"
                  : "var(--fn-bg-primary)",
                transition: "background var(--fn-transition)",
                overflow: "hidden",
                position: "relative",
                /* The title row's height, for columns that paint their own
                 surface behind it (see the band below). */
                "--happyclaw-shell-top-band": `${shellTopBand}px`,
              } as React.CSSProperties
            }
          >
            {/* macOS only: one drag strip beside the traffic lights. Windows drags
              from the caption menu row, not from the page. */}
            {shellTopBand > 0 && <DesktopWindowDragBand position="absolute" />}

            <div
              style={{
                flex: 1,
                minHeight: 0,
                display: "flex",
                flexDirection: "row",
                overflow: "hidden",
              }}
            >
              {/* Mobile overlay backdrop */}
              {isMobile && !collapsed && !isSoloRoute && (
                <div
                  onClick={toggleCollapsed}
                  role="presentation"
                  style={{
                    position: "fixed",
                    inset: 0,
                    background: "rgba(0, 0, 0, 0.40)",
                    zIndex: 99,
                  }}
                />
              )}

              {!isSoloRoute && (
                <div
                  style={{
                    position: "relative",
                    flexShrink: 0,
                    alignSelf: "stretch",
                    display: "flex",
                    minHeight: 0,
                  }}
                >
                  <Sidebar
                    selectedKey={selectedKey}
                    collapsed={collapsed}
                    onToggle={toggleCollapsed}
                    isMobile={isMobile}
                  />
                  {!isMobile && (
                    <RailEdgeControl
                      expanded={!collapsed}
                      onToggle={handleNavRailToggle}
                      side="end"
                      placement="center"
                      label={navEdgeLabel}
                      hint={navEdgeHint}
                      shortcut={railShortcutAria("toggle-nav")}
                    />
                  )}
                </div>
              )}

              {isChatRoute && !isMinimalLayout && (
                <div
                  id={CHAT_HISTORY_RAIL_ID}
                  style={{
                    flexShrink: 0,
                    display: "flex",
                    alignSelf: "stretch",
                    minHeight: 0,
                    height: "100%",
                    position: "relative",
                  }}
                />
              )}

              {/* Right column: mobile header (if any) + page content */}
              <div
                style={{
                  flex: 1,
                  minWidth: 0,
                  minHeight: 0,
                  display: "flex",
                  flexDirection: "column",
                  overflow: "hidden",
                }}
              >
                {isMobile &&
                  !isSoloRoute &&
                  !(
                    SELF_HEADER_PATHS.has(currentPath) ||
                    [...SELF_HEADER_PATHS].some((p) =>
                      currentPath.startsWith(p + "/"),
                    )
                  ) && (
                    <Header
                      selectedKey={selectedKey}
                      collapsed={collapsed}
                      onToggle={toggleCollapsed}
                      isMobile={isMobile}
                    />
                  )}

                <Layout
                  style={{
                    background: "transparent",
                    flex: 1,
                    display: "flex",
                    flexDirection: "column",
                    overflow: "hidden",
                    minWidth: 0,
                    minHeight: 0,
                  }}
                >
                  <Content
                    className="page-container"
                    style={{
                      background: isChatRoute
                        ? "var(--fn-bg-elevated, #fff)"
                        : "var(--fn-bg-layout)",
                      transition: "background var(--fn-transition)",
                      flex: 1,
                      overflow: "hidden",
                      display: "flex",
                      flexDirection: "column",
                      minHeight: 0,
                    }}
                  >
                    <PwaAutoPrompt />

                    {workbenchMounted && (
                      <div
                        style={{
                          flex: 1,
                          minHeight: 0,
                          overflow: "hidden",
                          display: onWorkbench ? "flex" : "none",
                          flexDirection: "column",
                        }}
                      >
                        <Suspense fallback={<PageLoading />}>
                          <WorkbenchPage isVisible={onWorkbench} />
                        </Suspense>
                      </div>
                    )}

                    {/* Keep Routes mounted when visiting Workbench so leaving/re-entering
                  does not remount every lazy page (lag + lost UI state). */}
                    <div
                      style={{
                        flex: 1,
                        minHeight: 0,
                        overflow: "hidden",
                        display: onWorkbench ? "none" : "flex",
                        flexDirection: "column",
                      }}
                    >
                      {isFullscreen ? (
                        <PageStage>{routes}</PageStage>
                      ) : (
                        <PageStage className="page-content">{routes}</PageStage>
                      )}
                    </div>
                  </Content>
                </Layout>
              </div>
            </div>

            {showMobileTabBar && <MobileTabBar />}

            {/* Shell-level ⌘K palette and the `?` cheatsheet live above every
                route so they work on pages that never mount the chat shell.
                Loaded on demand to keep them out of the first-screen chunk. */}
            <Suspense fallback={null}>
              {paletteOpen && (
                <LazyShellCommandPalette
                  open={paletteOpen}
                  onClose={() => setPaletteOpen(false)}
                  onOpenShortcuts={() => {
                    setPaletteOpen(false);
                    setShortcutSheetOpen(true);
                  }}
                />
              )}
              {shortcutSheetOpen && (
                <LazyShortcutSheet
                  open={shortcutSheetOpen}
                  onClose={() => setShortcutSheetOpen(false)}
                  includeComposer={isChatRoute}
                />
              )}
            </Suspense>
          </div>
        </BaoProvider>
      </BackupOperationProvider>
    </ServiceRestartProvider>
  );
}
