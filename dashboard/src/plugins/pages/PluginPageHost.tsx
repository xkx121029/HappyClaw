import { useEffect, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { useParams } from "react-router-dom";

import i18n from "../../i18n";
import { pluginsApi } from "../../api/modules/plugins";
import { SurfaceBoundary } from "../surfaces/SurfaceBoundary";
import {
  getPluginPage,
  getPluginPageVersion,
  subscribePluginPages,
} from "./registry";

const MISSING_GRACE_MS = 2500;

/**
 * Host container for plugin pages.
 *
 * A plugin declares pages in its manifest and its ESM registers them at boot;
 * until that finishes (or when the plugin is missing/disabled) we show an
 * explicit empty state instead of a blank route.
 */
export function PluginPageHost() {
  const { t } = useTranslation();
  const { pluginId = "", pageId = "" } = useParams<{
    pluginId: string;
    pageId: string;
  }>();
  useSyncExternalStore(
    subscribePluginPages,
    getPluginPageVersion,
    getPluginPageVersion,
  );
  const page = getPluginPage(pluginId, pageId);
  const [graceElapsed, setGraceElapsed] = useState(false);
  const [pluginState, setPluginState] = useState<
    "unknown" | "installed" | "missing" | "disabled"
  >("unknown");

  useEffect(() => {
    setGraceElapsed(false);
    const timer = window.setTimeout(() => setGraceElapsed(true), MISSING_GRACE_MS);
    return () => window.clearTimeout(timer);
  }, [pluginId, pageId]);

  useEffect(() => {
    if (page) return;
    let cancelled = false;
    void pluginsApi
      .list()
      .then((rows) => {
        if (cancelled) return;
        const row = rows.find((item) => item.id === pluginId);
        if (!row || row.error) setPluginState("missing");
        else if (row.enabled === false) setPluginState("disabled");
        else setPluginState("installed");
      })
      .catch(() => {
        if (!cancelled) setPluginState("missing");
      });
    return () => {
      cancelled = true;
    };
  }, [pluginId, page, graceElapsed]);

  const locale = i18n.language || "en";
  const theme: "light" | "dark" =
    document.documentElement.getAttribute("data-theme") === "dark"
      ? "dark"
      : "light";

  if (page) {
    const PageComponent = page.component;
    return (
      <SurfaceBoundary pluginId={pluginId} surfaceId={`page:${pageId}`}>
        <PageComponent
          pluginId={pluginId}
          pageId={pageId}
          host={page.host}
          locale={locale}
          theme={theme}
        />
      </SurfaceBoundary>
    );
  }

  if (!graceElapsed) {
    return (
      <div className="flex h-full items-center justify-center text-sm text-[var(--text-secondary)]">
        {t("pluginPage.loading")}
      </div>
    );
  }

  const message =
    pluginState === "disabled"
      ? t("pluginPage.disabled")
      : pluginState === "missing"
        ? t("pluginPage.notInstalled")
        : t("pluginPage.loadFailed");

  return (
    <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
      <p className="text-sm font-medium">{message}</p>
      <p className="text-xs text-[var(--text-secondary)]">
        {pluginId}
        {pageId ? ` / ${pageId}` : ""}
      </p>
    </div>
  );
}
