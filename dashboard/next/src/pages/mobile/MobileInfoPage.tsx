import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Copy, RefreshCw, Smartphone } from "lucide-react";
import { deviceLinkApi, phoneAccessApi } from "@/api/control";
import type { DeviceLinkStatus, PhoneAccessState } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { Button, Empty, Field, Input, Skeleton, Switch, Tag, toast } from "@/ui";
import { formatRelative } from "@/lib/format";

export default function MobileInfoPage() {
  const { t } = useTranslation();
  const [access, setAccess] = useState<PhoneAccessState | null>(null);
  const [device, setDevice] = useState<DeviceLinkStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [pairCode, setPairCode] = useState("");
  const [pairHost, setPairHost] = useState("");
  const [pairPort, setPairPort] = useState("8765");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [accessState, deviceState] = await Promise.all([
        phoneAccessApi.get().catch(() => null),
        deviceLinkApi.status().catch(() => null),
      ]);
      setAccess(accessState);
      setDevice(deviceState);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const toggleAccess = async (enabled: boolean) => {
    setBusy(true);
    try {
      setAccess(await phoneAccessApi.set(enabled));
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const rotate = async () => {
    setBusy(true);
    try {
      setAccess(await phoneAccessApi.rotateToken());
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const pair = async () => {
    if (!pairCode.trim() || !pairHost.trim()) return;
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
        title={t("mobile.info")}
        description={t("mobile.infoDesc")}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} />}
            onClick={() => void load()}
          >
            {t("common.refresh")}
          </Button>
        }
      />

      {loading ? (
        <Skeleton height={200} />
      ) : (
        <div className="hc-grid hc-grid--2">
          <SectionCard title={t("mobile.access")} description={t("mobile.accessDesc")}>
            <div className="hc-stack">
              <div className="hc-row-between">
                <span>{t("mobile.access")}</span>
                <Switch
                  label={t("mobile.access")}
                  checked={Boolean(access?.enabled)}
                  disabled={busy}
                  onChange={(checked) => void toggleAccess(checked)}
                />
              </div>
              <div className="hc-row-between">
                <span className="hc-muted">{t("mobile.token")}</span>
                <div className="hc-row">
                  <span className="hc-mono" style={{ fontSize: "var(--hc-fs-2xs)" }}>
                    {access?.token ? `${access.token.slice(0, 8)}…` : "—"}
                  </span>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Copy size={12} />}
                    onClick={() => {
                      if (!access?.token) return;
                      void navigator.clipboard.writeText(access.token);
                      toast.success(t("common.copied"));
                    }}
                  >
                    {t("common.copy")}
                  </Button>
                  <Button
                    size="sm"
                    variant="secondary"
                    icon={<RefreshCw size={12} />}
                    loading={busy}
                    onClick={() => void rotate()}
                  >
                    {t("mobile.rotateToken")}
                  </Button>
                </div>
              </div>
              {access?.urls?.length ? (
                <div>
                  <div className="hc-section-title">{t("mobile.accessUrls")}</div>
                  {access.urls.map((url) => (
                    <div key={url} className="hc-mono" style={{ fontSize: "var(--hc-fs-xs)" }}>
                      {url}
                    </div>
                  ))}
                </div>
              ) : null}
              <Tag tone="warning">{t("mobile.accessWarning")}</Tag>
              <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                {t("mobile.restartHint")}
              </div>
            </div>
          </SectionCard>

          <SectionCard title={t("mobile.deviceLink")} description={t("mobile.deviceLinkDesc")}>
            <div className="hc-stack">
              <div className="hc-row-between">
                <span>{t("common.status")}</span>
                <Tag tone={device?.paired ? "success" : "neutral"}>
                  {device?.paired ? t("mobile.paired") : t("mobile.notPaired")}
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
              <Field label={t("mobile.pair")} htmlFor="pair-code">
                <div className="hc-stack">
                  <div className="hc-row">
                    <Input
                      id="pair-host"
                      value={pairHost}
                      placeholder={t("mobile.pairHost")}
                      aria-label={t("mobile.pairHost")}
                      onChange={(event) => setPairHost(event.target.value)}
                    />
                    <Input
                      id="pair-port"
                      value={pairPort}
                      placeholder="8765"
                      aria-label={t("mobile.pairPort")}
                      onChange={(event) => setPairPort(event.target.value)}
                      style={{ maxWidth: 100 }}
                    />
                  </div>
                  <div className="hc-row">
                    <Input
                      id="pair-code"
                      value={pairCode}
                      placeholder={t("mobile.pairPlaceholder")}
                      onChange={(event) => setPairCode(event.target.value)}
                    />
                    <Button variant="primary" loading={busy} onClick={() => void pair()}>
                      {t("mobile.pair")}
                    </Button>
                  </div>
                </div>
              </Field>
              {device?.paired ? (
                <Button
                  variant="danger-ghost"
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
              ) : (
                <Empty icon={<Smartphone size={18} />} title={t("mobile.noDevice")} />
              )}
            </div>
          </SectionCard>
        </div>
      )}
    </div>
  );
}
