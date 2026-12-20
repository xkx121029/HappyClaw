import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { ArrowUpRight, RefreshCw, Settings2, Trash2 } from "lucide-react";
import { pairingApi, type PairedPhone } from "@/api/pairing";
import { ConnectorPairingPanel } from "@/components/ConnectorPairingPanel";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Button,
  ConfirmDialog,
  Empty,
  IconButton,
  Skeleton,
  Table,
  Tag,
  toast,
} from "@/ui";
import { formatDateTime } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";

export default function MobileControlPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const timeZone = useServerTimezone();
  const [devices, setDevices] = useState<PairedPhone[]>([]);
  const [loading, setLoading] = useState(true);
  const [revokeTarget, setRevokeTarget] = useState<PairedPhone | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setDevices(await pairingApi.devices());
    } catch {
      setDevices([]);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const revoke = async () => {
    if (!revokeTarget) return;
    setBusy(true);
    try {
      await pairingApi.revokeDevice(revokeTarget.deviceId);
      setRevokeTarget(null);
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
        title={t("mobile.control")}
        description={t("mobile.controlDesc")}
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

      <div className="hc-stack">
        <SectionCard title={t("mobile.pendingPair")} description={t("mobile.pendingPairDesc")}>
          <ConnectorPairingPanel />
        </SectionCard>

        <SectionCard
          title={t("mobile.pairedDevices")}
          actions={<Tag tone="brand">{devices.length}</Tag>}
          padded={false}
        >
          {loading ? (
            <div style={{ padding: 16 }}>
              <Skeleton height={80} />
            </div>
          ) : devices.length === 0 ? (
            <Empty title={t("mobile.noDevices")} description={t("mobile.noDevicesDesc")} />
          ) : (
            <Table
              columns={[
                {
                  key: "device",
                  header: t("mobile.device"),
                  render: (row) => (
                    <div>
                      <div>{row.name || row.deviceId}</div>
                      <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                        {row.deviceId}
                      </div>
                    </div>
                  ),
                },
                {
                  key: "platform",
                  header: t("mobile.platform"),
                  render: (row) => (
                    <div className="hc-row">
                      {row.platform ? <Tag>{row.platform}</Tag> : null}
                      <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                        {row.appVersion}
                      </span>
                    </div>
                  ),
                },
                {
                  key: "lastSeen",
                  header: t("mobile.lastSeen"),
                  render: (row) => formatDateTime(row.lastSeenAtMs, timeZone),
                },
                {
                  key: "actions",
                  header: t("common.actions"),
                  align: "right",
                  render: (row) => (
                    <IconButton
                      label={t("mobile.revoke")}
                      size="sm"
                      icon={<Trash2 size={13} />}
                      onClick={() => setRevokeTarget(row)}
                    />
                  ),
                },
              ]}
              rows={devices}
              rowKey={(row) => row.deviceId}
            />
          )}
        </SectionCard>

        <SectionCard title={t("mobile.deviceTools")} description={t("mobile.deviceToolsDesc")}>
          <div className="hc-row" style={{ flexWrap: "wrap" }}>
            <Button
              variant="primary"
              icon={<ArrowUpRight size={13} />}
              onClick={() => navigate("/remote-desktop/link")}
            >
              {t("mobile.openDeviceLink")}
            </Button>
            <Button
              variant="secondary"
              icon={<Settings2 size={13} />}
              onClick={() => navigate("/mobile/info")}
            >
              {t("mobile.openPhoneAccess")}
            </Button>
          </div>
        </SectionCard>
      </div>

      <ConfirmDialog
        open={Boolean(revokeTarget)}
        title={t("mobile.revoke")}
        description={t("mobile.revokeConfirm")}
        danger
        busy={busy}
        confirmText={t("mobile.revoke")}
        cancelText={t("common.cancel")}
        onConfirm={() => void revoke()}
        onCancel={() => setRevokeTarget(null)}
      />
    </div>
  );
}
