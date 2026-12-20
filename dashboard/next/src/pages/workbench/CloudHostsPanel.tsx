import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Cloud, Play, RefreshCw, RotateCcw, Square } from "lucide-react";
import {
  cloudApi,
  type CloudInstance,
  type CloudMetrics,
  type CloudRegion,
  type CloudStatus,
} from "@/api/cloud";
import { Button, Empty, Select, Skeleton, Table, Tag, toast } from "@/ui";
import { formatDateTime } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";

function stateTone(state: string): "success" | "warning" | "neutral" | "danger" {
  if (state === "RUNNING") return "success";
  if (state === "STOPPED") return "neutral";
  if (state === "STARTING" || state === "STOPPING" || state === "REBOOTING") return "warning";
  return "danger";
}

export function CloudHostsPanel() {
  const { t } = useTranslation();
  const timeZone = useServerTimezone();
  const [status, setStatus] = useState<CloudStatus | null>(null);
  const [regions, setRegions] = useState<CloudRegion[]>([]);
  const [region, setRegion] = useState("");
  const [instances, setInstances] = useState<CloudInstance[]>([]);
  const [metrics, setMetrics] = useState<Record<string, CloudMetrics>>({});
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);

  const loadStatus = useCallback(async () => {
    setLoading(true);
    try {
      const next = await cloudApi.status().catch(() => null);
      setStatus(next);
      if (next?.authorized) {
        const list = await cloudApi.regions().catch(() => []);
        setRegions(list);
        setRegion((prev) => prev || list[0]?.id || "");
      }
    } finally {
      setLoading(false);
    }
  }, []);

  const loadInstances = useCallback(async (regionId: string) => {
    if (!regionId) return;
    setBusy("instances");
    try {
      const list = await cloudApi.instances({ region: regionId });
      setInstances(list);
      if (list.length > 0) {
        const batch = await cloudApi
          .metricsBatch({ region: regionId, instance_ids: list.map((row) => row.instance_id) })
          .catch(() => ({ metrics: [] }));
        const map: Record<string, CloudMetrics> = {};
        for (const item of batch.metrics ?? []) map[item.instance_id] = item;
        setMetrics(map);
      }
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
      setInstances([]);
    } finally {
      setBusy(null);
    }
  }, [t]);

  useEffect(() => {
    void loadStatus();
  }, [loadStatus]);

  useEffect(() => {
    if (region) void loadInstances(region);
  }, [region, loadInstances]);

  const metricValue = (instanceId: string, key: string): string => {
    const series = metrics[instanceId]?.series?.[key];
    const last = series?.[series.length - 1];
    return last ? `${Math.round(last.v)}%` : "—";
  };

  const runAction = async (instance: CloudInstance, action: "start" | "stop" | "reboot") => {
    setBusy(instance.instance_id);
    try {
      await cloudApi.action({ region: instance.region, instance_id: instance.instance_id, action });
      await loadInstances(region);
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(null);
    }
  };

  if (loading) return <Skeleton height={200} />;

  if (!status?.authorized) {
    return (
      <Empty
        icon={<Cloud size={20} />}
        title={t("cloud.notAuthorized")}
        description={t("cloud.notAuthorizedDesc")}
        action={
          <div className="hc-row">
            <Button
              variant="primary"
              onClick={() => {
                void cloudApi
                  .authorize()
                  .then((result) => {
                    window.open(result.auth_url, "_blank", "noopener,noreferrer");
                  })
                  .catch((error: unknown) =>
                    toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                  );
              }}
            >
              {t("cloud.authorize")}
            </Button>
            <Button
              variant="secondary"
              onClick={() => {
                void cloudApi
                  .importFromTccli()
                  .then(() => loadStatus())
                  .catch((error: unknown) =>
                    toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                  );
              }}
            >
              {t("cloud.importTccli")}
            </Button>
          </div>
        }
      />
    );
  }

  return (
    <div className="hc-stack">
      <div className="hc-row-between">
        <div className="hc-row">
          <Select
            aria-label={t("cloud.region")}
            value={region}
            onChange={(event) => setRegion(event.target.value)}
            options={regions.map((row) => ({ value: row.id, label: row.name || row.id }))}
            style={{ minWidth: 180 }}
          />
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} />}
            loading={busy === "instances"}
            onClick={() => void loadInstances(region)}
          >
            {t("common.refresh")}
          </Button>
        </div>
        <div className="hc-row">
          <Tag tone={status.state === "valid" ? "success" : "warning"}>{status.state}</Tag>
          {status.expires_at ? (
            <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
              {formatDateTime(status.expires_at, timeZone)}
            </span>
          ) : null}
          <Button
            size="sm"
            variant="secondary"
            onClick={() => {
              void cloudApi
                .refresh()
                .then(setStatus)
                .catch((error: unknown) =>
                  toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                );
            }}
          >
            {t("cloud.refreshAuth")}
          </Button>
        </div>
      </div>

      {instances.length === 0 ? (
        <Empty icon={<Cloud size={18} />} title={t("cloud.noInstances")} />
      ) : (
        <Table
          columns={[
            {
              key: "name",
              header: t("common.name"),
              render: (row) => (
                <div>
                  <div>{row.name || row.instance_id}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {row.instance_id} · {row.zone}
                  </div>
                </div>
              ),
            },
            {
              key: "state",
              header: t("common.status"),
              render: (row) => <Tag tone={stateTone(row.state)}>{row.state}</Tag>,
            },
            {
              key: "spec",
              header: t("cloud.spec"),
              render: (row) => `${row.cpu}C / ${row.memory_gb}G`,
            },
            { key: "cpu", header: "CPU", render: (row) => metricValue(row.instance_id, "cpu") },
            { key: "mem", header: "MEM", render: (row) => metricValue(row.instance_id, "mem") },
            {
              key: "ip",
              header: "IP",
              render: (row) => row.public_ips?.[0] || row.private_ips?.[0] || "—",
            },
            {
              key: "actions",
              header: t("common.actions"),
              align: "right",
              render: (row) => (
                <div className="hc-row" style={{ justifyContent: "flex-end" }}>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Play size={12} />}
                    disabled={row.state === "RUNNING" || busy === row.instance_id}
                    onClick={() => void runAction(row, "start")}
                  >
                    {t("cloud.start")}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<Square size={12} />}
                    disabled={row.state !== "RUNNING" || busy === row.instance_id}
                    onClick={() => void runAction(row, "stop")}
                  >
                    {t("cloud.stop")}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    icon={<RotateCcw size={12} />}
                    disabled={row.state !== "RUNNING" || busy === row.instance_id}
                    onClick={() => void runAction(row, "reboot")}
                  >
                    {t("cloud.reboot")}
                  </Button>
                </div>
              ),
            },
          ]}
          rows={instances}
          rowKey={(row) => row.instance_id}
        />
      )}
    </div>
  );
}
