import { useEffect, useMemo, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Button, Empty, message, Popover, Space, Switch, Tabs, Tooltip } from "antd";
import { Boxes, Puzzle, Store } from "lucide-react";
import PageShell from "../../../layouts/PageShell";
import TabLabel from "../../../components/TabLabel";
import { PluginBackendSelect } from "../../../components/PluginBackendSelect";
import { pluginsApi } from "../../../api/modules/plugins";
import { projectsApi, type Project } from "../../../api/modules/projects";
import { DshMarketPanel } from "./DshMarketPanel";
import { InstalledPluginsPanel } from "./InstalledPluginsPanel";
import { PluginMarketPanel } from "./PluginMarketPanel";
import { useCurrentUser } from "../../../hooks/useCurrentUser";
import { PLUGIN_TAB_PERMISSIONS, userCan } from "../../../utils/permissions";

type TabKey = "installed" | "market" | "dsh";

function ProjectBackendPopover() {
  const { t } = useTranslation();
  const [projects, setProjects] = useState<Project[]>([]);

  useEffect(() => {
    let cancelled = false;
    projectsApi
      .list()
      .then((rows) => {
        if (!cancelled) setProjects(rows);
      })
      .catch(() => {
        if (!cancelled) setProjects([]);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <Popover
      trigger="click"
      placement="bottomRight"
      content={
        <div style={{ width: 380, maxHeight: 340, overflow: "auto" }}>
          {projects.length === 0 ? (
            <Empty
              image={Empty.PRESENTED_IMAGE_SIMPLE}
              description={t("plugins.backend.noProjects")}
            />
          ) : (
            projects.map((project) => (
              <div
                key={project.project_id}
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 12,
                  marginBottom: 10,
                }}
              >
                <span
                  style={{
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                  }}
                  title={project.root_dir ?? project.name}
                >
                  {project.name}
                </span>
                <PluginBackendSelect
                  scope="project"
                  scopeId={project.project_id}
                  projectId={project.project_id}
                  size="small"
                />
              </div>
            ))
          )}
        </div>
      }
    >
      <Button size="small">{t("plugins.backend.projectLabel")}</Button>
    </Popover>
  );
}

function GlobalBackendActions() {
  const { t } = useTranslation();
  const [runtime, setRuntime] = useState<boolean | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    let cancelled = false;
    pluginsApi
      .getDshRuntime()
      .then((result) => {
        if (!cancelled) setRuntime(result.enabled);
      })
      .catch(() => {
        if (!cancelled) setRuntime(null);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const toggleRuntime = async (next: boolean) => {
    setSaving(true);
    try {
      const result = await pluginsApi.setDshRuntime(next);
      setRuntime(result.enabled);
    } catch {
      message.error(t("plugins.dshRuntimeFailed"));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Space size={12} wrap>
      <PluginBackendSelect scope="global" />
      <ProjectBackendPopover />
      <Tooltip title={t("plugins.dshRuntimeHint")}>
        <Space size={6}>
          <span>{t("plugins.dshRuntimeToggle")}</span>
          <Switch
            size="small"
            checked={runtime === true}
            loading={saving}
            disabled={runtime === null}
            onChange={(checked) => void toggleRuntime(checked)}
          />
        </Space>
      </Tooltip>
    </Space>
  );
}

function parseTab(raw: string | null): TabKey {
  if (raw === "market") return "market";
  if (raw === "dsh") return "dsh";
  // Legacy ?tab=agent-tools redirects to installed (tools live in plugin detail).
  return "installed";
}

export default function AdminPluginsPage() {
  const { t } = useTranslation();
  const user = useCurrentUser();
  const [searchParams, setSearchParams] = useSearchParams();
  const [activeTab, setActiveTab] = useState<TabKey>(() =>
    parseTab(searchParams.get("tab")),
  );
  const visibleTabs = useMemo(
    () =>
      (["installed", "market", "dsh"] as const).filter((key) =>
        userCan(user, PLUGIN_TAB_PERMISSIONS[key]),
      ),
    [user],
  );
  const resolvedTab = visibleTabs.includes(activeTab)
    ? activeTab
    : visibleTabs[0] ?? "installed";

  useEffect(() => {
    setActiveTab(parseTab(searchParams.get("tab")));
  }, [searchParams]);

  const selectTab = (key: string) => {
    const next = parseTab(key);
    setActiveTab(next);
    if (next === "installed") {
      searchParams.delete("tab");
      setSearchParams(searchParams, { replace: true });
    } else {
      setSearchParams({ tab: next }, { replace: true });
    }
  };

  return (
    <PageShell.FillTabs
      title={t("pageShell.adminPlugins.title")}
      subtitle={t("pageShell.adminPlugins.subtitle")}
      actions={
        visibleTabs.includes("installed") ? <GlobalBackendActions /> : undefined
      }
    >
      <Tabs
        activeKey={resolvedTab}
        onChange={selectTab}
        items={[
          ...(visibleTabs.includes("installed")
            ? [
                {
                  key: "installed",
                  label: (
                    <TabLabel icon={Puzzle}>
                      {t("plugins.tabInstalled")}
                    </TabLabel>
                  ),
                  children: <InstalledPluginsPanel />,
                },
              ]
            : []),
          ...(visibleTabs.includes("market")
            ? [
                {
                  key: "market",
                  label: (
                    <TabLabel icon={Store}>{t("plugins.tabMarket")}</TabLabel>
                  ),
                  children: <PluginMarketPanel />,
                },
              ]
            : []),
          ...(visibleTabs.includes("dsh")
            ? [
                {
                  key: "dsh",
                  label: (
                    <TabLabel icon={Boxes}>{t("plugins.tabDsh")}</TabLabel>
                  ),
                  children: <DshMarketPanel />,
                },
              ]
            : []),
        ]}
      />
    </PageShell.FillTabs>
  );
}
