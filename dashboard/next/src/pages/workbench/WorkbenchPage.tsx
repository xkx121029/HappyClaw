import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { Cloud, Globe, RefreshCw, Server, Smartphone, TerminalSquare } from "lucide-react";
import { browserApi, deviceLinkApi } from "@/api/control";
import type { DeviceLinkStatus } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { Button, Empty, Skeleton, Tabs, Tag, toast } from "@/ui";
import { formatRelative } from "@/lib/format";
import { usePathTabs } from "@/hooks/usePathTabs";
import { useActiveAgent, useAgents } from "@/stores/agents";
import { TerminalPanel } from "./TerminalPanel";
import { CloudHostsPanel } from "./CloudHostsPanel";

const TABS = ["terminal", "browser", "cloud", "devices"] as const;
type TabKey = (typeof TABS)[number];

interface BrowserSession {
  session_id: string;
  title?: string;
  url?: string;
  active?: boolean;
}

export default function WorkbenchPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { activeId } = useAgents();
  const activeAgent = useActiveAgent();
  const { activeTab, handleTabChange } = usePathTabs<TabKey>({
    basePath: "/workbench",
    tabs: TABS,
    defaultTab: "terminal",
    storageKey: "hc:workbench:tab",
  });

  const [sessions, setSessions] = useState<BrowserSession[]>([]);
  const [envStatus, setEnvStatus] = useState<{ available: boolean; engine?: string } | null>(null);
  const [device, setDevice] = useState<DeviceLinkStatus | null>(null);
  const [loading, setLoading] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      if (activeTab === "browser") {
        const [status, list] = await Promise.all([
          browserApi.envStatus().catch(() => null),
          browserApi.sessions().catch(() => []),
        ]);
        setEnvStatus(status);
        setSessions(list);
      }
      if (activeTab === "devices") {
        setDevice(await deviceLinkApi.status().catch(() => null));
      }
    } finally {
      setLoading(false);
    }
  }, [activeTab]);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className="hc-page">
      <PageHeader
        title={t("workbench.title")}
        description={
          activeAgent
            ? `${t("workbench.subtitle")} · ${activeAgent.name}`
            : t("workbench.subtitle")
        }
        actions={
          <Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={() => void load()}>
            {t("workbench.refresh")}
          </Button>
        }
      />

      <Tabs
        ariaLabel={t("workbench.title")}
        value={activeTab}
        onChange={(value) => handleTabChange(value as TabKey)}
        items={[
          { key: "terminal", label: t("workbench.terminal"), icon: <TerminalSquare size={14} /> },
          { key: "browser", label: t("workbench.browser"), icon: <Globe size={14} /> },
          { key: "cloud", label: t("workbench.cloud"), icon: <Server size={14} /> },
          { key: "devices", label: t("workbench.devices"), icon: <Smartphone size={14} /> },
        ]}
      />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        {activeTab === "terminal" ? (
          <SectionCard title={t("workbench.terminal")} description={t("workbench.terminalHint")}>
            {activeId ? (
              <TerminalPanel agentId={activeId} />
            ) : (
              <Empty
                icon={<TerminalSquare size={18} />}
                title={t("shell.noAgents")}
                action={
                  <Button variant="primary" onClick={() => navigate("/experts")}>
                    {t("shell.goExperts")}
                  </Button>
                }
              />
            )}
          </SectionCard>
        ) : activeTab === "browser" ? (
          <SectionCard
            title={t("workbench.browser")}
            actions={
              envStatus ? (
                <Tag tone={envStatus.available ? "success" : "warning"}>
                  {envStatus.available ? t("common.enabled") : t("common.disabled")}
                </Tag>
              ) : null
            }
            padded={false}
          >
            {loading ? (
              <div style={{ padding: 16 }}>
                <Skeleton height={80} />
              </div>
            ) : sessions.length === 0 ? (
              <Empty
                icon={<Globe size={18} />}
                title={t("workbench.browserEmpty")}
                description={t("workbench.browserEmptyDesc")}
              />
            ) : (
              <div className="hc-list">
                {sessions.map((session) => (
                  <div className="hc-list-row" key={session.session_id}>
                    <div className="hc-grow">
                      <div>{session.title || session.session_id}</div>
                      <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                        {session.url}
                      </div>
                    </div>
                    <Tag tone={session.active ? "success" : "neutral"}>
                      {session.active ? t("common.active") : t("common.inactive")}
                    </Tag>
                  </div>
                ))}
              </div>
            )}
          </SectionCard>
        ) : activeTab === "cloud" ? (
          <SectionCard title={t("workbench.cloud")} description={t("workbench.cloudDesc")}>
            <CloudHostsPanel />
          </SectionCard>
        ) : (
          <SectionCard title={t("workbench.devices")}>
            {loading ? (
              <Skeleton height={80} />
            ) : device?.paired ? (
              <div className="hc-stack">
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.name")}</span>
                  <span>{device.device_name || "—"}</span>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.status")}</span>
                  <Tag tone={device.connected ? "success" : "neutral"}>
                    {device.connected ? t("common.connected") : t("common.disconnected")}
                  </Tag>
                </div>
                <div className="hc-row-between">
                  <span className="hc-muted">{t("common.updatedAt")}</span>
                  <span>{formatRelative(device.last_seen)}</span>
                </div>
                <div className="hc-row">
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      void deviceLinkApi
                        .connect()
                        .then(() => load())
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {t("workbench.connect")}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Cloud size={12} />}
                    onClick={() => navigate("/remote-desktop/link")}
                  >
                    {t("mobile.openDeviceLink")}
                  </Button>
                </div>
              </div>
            ) : (
              <Empty
                icon={<Smartphone size={18} />}
                title={t("workbench.devicesEmpty")}
                action={
                  <Button variant="primary" onClick={() => navigate("/mobile/control")}>
                    {t("mobile.control")}
                  </Button>
                }
              />
            )}
          </SectionCard>
        )}
      </div>
    </div>
  );
}
