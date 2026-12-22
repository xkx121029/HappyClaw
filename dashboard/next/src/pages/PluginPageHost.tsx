import { useEffect, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { useParams } from "react-router-dom";
import { Puzzle } from "lucide-react";
import i18n from "@/i18n";
import { pluginsApi } from "@/api/resources";
import { PageHeader } from "@/components/PageHeader";
import { Empty, Skeleton } from "@/ui";
import { SurfaceBoundary } from "@/plugins/surfaces";
import {
  getPluginPage,
  getPluginPageVersion,
  subscribePluginPages,
} from "@/plugins/pages/registry";

const MISSING_GRACE_MS = 2500;

/**
 * Host container for plugin pages (`/plugins/:pluginId/:pageId`).
 *
 * A plugin declares pages in its manifest and its ESM registers them at boot;
 * until that finishes (or when the plugin is missing/disabled) we show an
 * explicit empty state instead of a blank route.
 */
export default function PluginPageHost() {
  const { t } = useTranslation();
  const { pluginId = "", pageId = "" } = useParams<{ pluginId: string; pageId: string }>();
  useSyncExternalStore(subscribePluginPages, getPluginPageVersion, getPluginPageVersion);
  const page = getPluginPage(pluginId, pageId);
  const [graceElapsed, setGraceElapsed] = useState(false);
  const [pluginState, setPluginState] = useState<"unknown" | "installed" | "missing" | "disabled">(
    "unknown",
  );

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
        const row = rows.find((item) => (item.plugin_id || item.id) === pluginId);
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

  const locale = i18n.language || "zh";
  const theme: "light" | "dark" =
    document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light";

  const PageComponent = page?.component;

  return (
    <div className="hc-page">
      <PageHeader
        title={t("pluginPage.title")}
        description={`${pluginId}${pageId ? ` / ${pageId}` : ""}`}
      />
      {page && PageComponent ? (
        <SurfaceBoundary pluginId={pluginId} surfaceId={`page:${pageId}`}>
          <PageComponent
            pluginId={pluginId}
            pageId={pageId}
            host={page.host}
            locale={locale}
            theme={theme}
          />
        </SurfaceBoundary>
      ) : !graceElapsed ? (
        <Skeleton height={240} />
      ) : (
        <Empty
          icon={<Puzzle size={20} />}
          title={
            pluginState === "disabled"
              ? t("pluginPage.disabled")
              : t("pluginPage.notInstalled")
          }
          description={`${pluginId}${pageId ? ` / ${pageId}` : ""}`}
        />
      )}
    </div>
  );
}
