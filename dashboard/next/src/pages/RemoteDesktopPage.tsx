import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Copy, Monitor, Plug, RefreshCw, Smartphone, Terminal } from "lucide-react";
import { deviceLinkApi } from "@/api/control";
import { desktopApi, type DesktopStatus } from "@/api/desktop";
import type { DeviceLinkStatus } from "@/api/types";
import { ConnectorPairingPanel } from "@/components/ConnectorPairingPanel";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Button,
  Empty,
  Field,
  Input,
  Skeleton,
  Tabs,
  Tag,
  Textarea,
  toast,
} from "@/ui";
import { formatRelative } from "@/lib/format";
import { usePathTabs } from "@/hooks/usePathTabs";

const TABS = ["desktop", "link", "pair"] as const;
type TabKey = (typeof TABS)[number];

export default function RemoteDesktopPage() {
  const { t } = useTranslation();
  const { activeTab, handleTabChange } = usePathTabs<TabKey>({
    basePath: "/remote-desktop",
    tabs: TABS,
    defaultTab: "desktop",
    storageKey: "hc:remote-desktop:tab",
  });

  const [desktop, setDesktop] = useState<DesktopStatus | null>(null);
  const [device, setDevice] = useState<DeviceLinkStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [log, setLog] = useState("");
  const [busy, setBusy] = useState(false);
  const [geometry, setGeometry] = useState("1280x800");
  const [pairHost, setPairHost] = useState("");
  const [pairPort, setPairPort] = useState("8765");
  const [pairCode, setPairCode] = useState("");
  const [commands, setCommands] = useState<Array<Record<string, unknown>>>([]);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [desktopState, deviceState, catalog] = await Promise.all([
        desktopApi.status().catch(() => null),
        deviceLinkApi.status().catch(() => null),
        deviceLinkApi.commands().catch(() => []),
      ]);
      setDesktop(desktopState);
      setDevice(deviceState);
      setCommands(catalog);
      if (desktopState?.geometry) setGeometry(desktopState.geometry);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const runInstall = (uninstall = false) => {
    setBusy(true);
    setLog("");
    const runner = uninstall ? desktopApi.uninstall : desktopApi.install;
    void runner(
      (line) => setLog((prev) => `${prev}${line}\n`),
      (success) => {
        setBusy(false);
        if (success) {
          toast.success(t("common.success"));
          void load();
        } else {
          toast.error(t("errors.saveFailed"));
        }
      },
    );
  };

  const pair = async () => {
    if (!pairHost.trim() || !pairCode.trim()) return;
    setBusy(true);
    try {
      await deviceLinkApi.pair({
        host: pairHost.trim(),
        port: Number(pairPort) || 8765,
        code: pairCode.trim(),
      });
      setPairCode("");
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("remote.title")}
        description={t("remote.subtitle")}
        actions={
          <Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} onClick={() => void load()}>
            {t("common.refresh")}
          </Button>
        }
      />

      <Tabs
        ariaLabel={t("remote.title")}
        value={activeTab}
        onChange={(value) => handleTabChange(value as TabKey)}
        items={[
          { key: "desktop", label: t("remote.desktop"), icon: <Monitor size={14} /> },
          { key: "link", label: t("remote.link"), icon: <Plug size={14} /> },
          { key: "pair", label: t("remote.pair"), icon: <Smartphone size={14} /> },
        ]}
      />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        {activeTab === "desktop" ? (
          <div className="hc-stack">
            <SectionCard title={t("remote.desktop")} description={t("remote.desktopDesc")}>
              {loading ? (
                <Skeleton height={140} />
              ) : desktop ? (
                <div className="hc-stack">
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("common.status")}</span>
                    <Tag tone={desktop.desktop_supported ? "success" : "warning"}>
                      {desktop.setup_state || (desktop.desktop_supported ? "ready" : "unsupported")}
                    </Tag>
                  </div>
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("remote.platform")}</span>
                    <span>{desktop.platform || "—"}</span>
                  </div>
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("remote.display")}</span>
                    <span>{desktop.display || "—"}</span>
                  </div>
                  {desktop.reason ? (
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {desktop.reason}
                    </div>
                  ) : null}
                  <Field label={t("remote.geometry")} htmlFor="desktop-geometry">
                    <div className="hc-row">
                      <Input
                        id="desktop-geometry"
                        value={geometry}
                        onChange={(event) => setGeometry(event.target.value)}
                        placeholder="1280x800"
                      />
                      <Button
                        variant="secondary"
                        onClick={() => {
                          void desktopApi
                            .setGeometry(geometry)
                            .then(() => toast.success(t("common.saved")))
                            .catch((error: unknown) =>
                              toast.error(
                                error instanceof Error ? error.message : t("errors.saveFailed"),
                              ),
                            );
                        }}
                      >
                        {t("common.save")}
                      </Button>
                    </div>
                  </Field>
                  <div className="hc-row" style={{ flexWrap: "wrap" }}>
                    <Button
                      variant="primary"
                      loading={busy}
                      onClick={() => runInstall(false)}
                    >
                      {t("remote.install")}
                    </Button>
                    <Button variant="ghost" disabled={busy} onClick={() => runInstall(true)}>
                      {t("remote.uninstall")}
                    </Button>
                    {desktop.start_command ? (
                      <Button
                        variant="secondary"
                        icon={<Copy size={12} />}
                        onClick={() => {
                          void navigator.clipboard.writeText(desktop.start_command);
                          toast.success(t("common.copied"));
                        }}
                      >
                        {t("remote.copyCommand")}
                      </Button>
                    ) : null}
                  </div>
                  {log ? (
                    <Textarea
                      readOnly
                      rows={8}
                      value={log}
                      aria-label={t("remote.installLog")}
                      style={{ fontFamily: "var(--hc-font-mono)", fontSize: "var(--hc-fs-2xs)" }}
                    />
                  ) : null}
                </div>
              ) : (
                <Empty icon={<Monitor size={18} />} title={t("common.empty")} />
              )}
            </SectionCard>
          </div>
        ) : activeTab === "link" ? (
          <div className="hc-stack">
            <SectionCard title={t("remote.link")} description={t("remote.linkDesc")}>
              {loading ? (
                <Skeleton height={140} />
              ) : (
                <div className="hc-stack">
                  <div className="hc-row-between">
                    <span className="hc-muted">{t("common.status")}</span>
                    <Tag tone={device?.connected ? "success" : device?.paired ? "warning" : "neutral"}>
                      {device?.connected
                        ? t("common.connected")
                        : device?.paired
                          ? t("mobile.paired")
                          : t("mobile.notPaired")}
                    </Tag>
                  </div>
                  {device?.device_name ? (
                    <div className="hc-row-between">
                      <span className="hc-muted">{t("common.name")}</span>
                      <span>{device.device_name}</span>
                    </div>
                  ) : null}
                  {device?.last_seen ? (
                    <div className="hc-row-between">
                      <span className="hc-muted">{t("common.updatedAt")}</span>
                      <span>{formatRelative(device.last_seen)}</span>
                    </div>
                  ) : null}

                  <div className="hc-row">
                    <Input
                      value={pairHost}
                      placeholder={t("mobile.pairHost")}
                      aria-label={t("mobile.pairHost")}
                      onChange={(event) => setPairHost(event.target.value)}
                    />
                    <Input
                      value={pairPort}
                      placeholder="8765"
                      aria-label={t("mobile.pairPort")}
                      onChange={(event) => setPairPort(event.target.value)}
                      style={{ maxWidth: 100 }}
                    />
                    <Input
                      value={pairCode}
                      placeholder={t("mobile.pairPlaceholder")}
                      aria-label={t("mobile.pairPlaceholder")}
                      onChange={(event) => setPairCode(event.target.value)}
                    />
                    <Button variant="primary" loading={busy} onClick={() => void pair()}>
                      {t("mobile.pair")}
                    </Button>
                  </div>

                  <div className="hc-row">
                    <Button
                      variant="secondary"
                      disabled={!device?.paired}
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
                      variant="ghost"
                      disabled={!device?.paired}
                      onClick={() => {
                        void deviceLinkApi
                          .disconnect()
                          .then(() => load())
                          .catch((error: unknown) =>
                            toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                          );
                      }}
                    >
                      {t("mobile.unpair")}
                    </Button>
                  </div>
                </div>
              )}
            </SectionCard>

            <SectionCard title={t("remote.commands")} description={t("remote.commandsDesc")} padded={false}>
              {commands.length === 0 ? (
                <Empty icon={<Terminal size={18} />} title={t("common.empty")} />
              ) : (
                <div className="hc-list">
                  {commands.map((command, index) => {
                    const name = String(command.name ?? command.id ?? index);
                    return (
                      <div className="hc-list-row" key={name}>
                        <div className="hc-grow" style={{ minWidth: 0 }}>
                          <div className="hc-mono" style={{ fontSize: "var(--hc-fs-xs)" }}>
                            {name}
                          </div>
                          <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                            {String(command.description ?? "")}
                          </div>
                        </div>
                        <Button
                          size="sm"
                          variant="soft"
                          disabled={!device?.connected}
                          onClick={() => {
                            void deviceLinkApi
                              .command({ name })
                              .then((result) =>
                                toast.success(
                                  result.ok ? t("common.success") : t("errors.saveFailed"),
                                ),
                              )
                              .catch((error: unknown) =>
                                toast.error(
                                  error instanceof Error ? error.message : t("errors.saveFailed"),
                                ),
                              );
                          }}
                        >
                          {t("remote.run")}
                        </Button>
                      </div>
                    );
                  })}
                </div>
              )}
            </SectionCard>
          </div>
        ) : (
          <SectionCard title={t("remote.pair")} description={t("remote.pairDesc")}>
            <ConnectorPairingPanel />
          </SectionCard>
        )}
      </div>
    </div>
  );
}
