import { useEffect, useState, type ComponentType } from "react";
import { useTranslation } from "react-i18next";
import { useParams } from "react-router-dom";
import { Puzzle } from "lucide-react";
import { getApiUrl } from "@/api/client";
import { pluginsApi } from "@/api/resources";
import { PageHeader } from "@/components/PageHeader";
import { Empty, Skeleton } from "@/ui";

interface PluginPageProps {
  pluginId: string;
  pageId: string;
  locale: string;
  theme: "light" | "dark";
}

type PluginPageModule = { default?: ComponentType<PluginPageProps> };

/**
 * Host for plugin-owned pages (`/plugins/:pluginId/:pageId`).
 *
 * Plugins ship a same-origin ESM bundle; we import it lazily and render its
 * default export. A missing bundle or a plugin that is disabled shows an
 * explicit empty state instead of a blank route.
 */
export default function PluginPageHost() {
  const { t, i18n } = useTranslation();
  const { pluginId = "", pageId = "" } = useParams<{ pluginId: string; pageId: string }>();
  const [Page, setPage] = useState<ComponentType<PluginPageProps> | null>(null);
  const [state, setState] = useState<"loading" | "missing" | "disabled" | "ready">("loading");

  useEffect(() => {
    let alive = true;
    setState("loading");
    setPage(null);

    const load = async () => {
      try {
        const plugins = await pluginsApi.list();
        const plugin = plugins.find((row) => row.plugin_id === pluginId);
        if (!plugin) {
          if (alive) setState("missing");
          return;
        }
        if (plugin.enabled === false) {
          if (alive) setState("disabled");
          return;
        }
        const url = getApiUrl(
          `/plugins/${encodeURIComponent(pluginId)}/ui/${encodeURIComponent(pageId || "index")}.js`,
        );
        const module = (await import(/* @vite-ignore */ url)) as PluginPageModule;
        if (!module.default) {
          if (alive) setState("missing");
          return;
        }
        if (alive) {
          setPage(() => module.default as ComponentType<PluginPageProps>);
          setState("ready");
        }
      } catch {
        if (alive) setState("missing");
      }
    };

    void load();
    return () => {
      alive = false;
    };
  }, [pluginId, pageId]);

  const theme: "light" | "dark" =
    document.documentElement.getAttribute("data-theme") === "dark" ? "dark" : "light";

  return (
    <div className="hc-page">
      <PageHeader title={t("pluginPage.title")} description={`${pluginId} / ${pageId}`} />
      {state === "loading" ? (
        <Skeleton height={240} />
      ) : state === "ready" && Page ? (
        <Page pluginId={pluginId} pageId={pageId} locale={i18n.language || "zh"} theme={theme} />
      ) : (
        <Empty
          icon={<Puzzle size={20} />}
          title={state === "disabled" ? t("pluginPage.disabled") : t("pluginPage.notInstalled")}
          description={`${pluginId}${pageId ? ` / ${pageId}` : ""}`}
        />
      )}
    </div>
  );
}
