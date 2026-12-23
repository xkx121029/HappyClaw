import { Suspense, useEffect } from "react";
import { useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { cx } from "@/lib/cx";
import { Spinner } from "@/ui";
import { AppRoutes, isFullscreenPath, isOverlayPath } from "@/app/routes";
import { Sidebar } from "@/app/Sidebar";
import { TopBar } from "@/app/TopBar";
import { MobileTabBar } from "@/app/MobileTabBar";
import { MobileNavSheet } from "@/app/MobileNavSheet";
import { CommandPalette } from "@/app/CommandPalette";
import { UpdatePrompt } from "@/app/UpdatePrompt";
import { refreshAgents } from "@/stores/agents";
import { usePluginToolUis } from "@/plugins/toolRenderers";
import { uiActions } from "@/stores/ui";

function PageFallback() {
  return (
    <div
      style={{
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        height: "100%",
        minHeight: 240,
      }}
    >
      <Spinner large />
    </div>
  );
}

export function AppShell() {
  const { t } = useTranslation();
  const location = useLocation();
  usePluginToolUis({});
  const fullscreen = isFullscreenPath(location.pathname);
  const overlay = isOverlayPath(location.pathname);

  useEffect(() => {
    void refreshAgents();
    const onFocus = () => void refreshAgents({ silent: true });
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const meta = event.metaKey || event.ctrlKey;
      if (meta && event.key.toLowerCase() === "k") {
        event.preventDefault();
        uiActions.setCommandOpen(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // Full-screen overlays (e.g. first-run setup) own the entire viewport with
  // no sidebar, top bar, or navigation chrome.
  if (overlay) {
    return (
      <Suspense fallback={<PageFallback />}>
        <AppRoutes />
      </Suspense>
    );
  }

  return (
    <div className="hc-app">
      <a className="hc-skip-link" href="#hc-main">
        {t("shell.skipToContent")}
      </a>
      <Sidebar />
      <div className="hc-main">
        <TopBar />
        <main id="hc-main" tabIndex={-1} className={cx("hc-content", fullscreen && "hc-content--flush")}>
          <Suspense fallback={<PageFallback />}>
            <AppRoutes />
          </Suspense>
        </main>
        <MobileTabBar />
      </div>
      <MobileNavSheet />
      <CommandPalette />
      <UpdatePrompt />
    </div>
  );
}
