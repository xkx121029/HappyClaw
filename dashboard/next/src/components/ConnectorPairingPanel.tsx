import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, RefreshCw, Smartphone, X } from "lucide-react";
import { pairingApi, type PendingPairRequest } from "@/api/pairing";
import { Button, Empty, Skeleton, Tag, toast } from "@/ui";
import { formatRelative } from "@/lib/format";

/**
 * Pending phone-pairing requests. Polls while mounted so a request raised on
 * the phone shows up without a manual refresh.
 */
export function ConnectorPairingPanel({
  onPendingCount,
}: {
  onPendingCount?: (count: number) => void;
}) {
  const { t } = useTranslation();
  const [requests, setRequests] = useState<PendingPairRequest[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(
    async (silent = false) => {
      if (!silent) setLoading(true);
      try {
        const list = await pairingApi.pending();
        setRequests(list);
        onPendingCount?.(list.length);
      } catch {
        if (!silent) setRequests([]);
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [onPendingCount],
  );

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(true), 10_000);
    return () => window.clearInterval(timer);
  }, [load]);

  const decide = async (item: PendingPairRequest, approve: boolean) => {
    setBusy(item.requestId);
    try {
      if (approve) await pairingApi.approve(item);
      else await pairingApi.reject(item);
      await load(true);
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(null);
    }
  };

  if (loading) return <Skeleton height={80} />;

  if (requests.length === 0) {
    return (
      <Empty
        icon={<Smartphone size={18} />}
        title={t("mobile.noPendingPair")}
        description={t("mobile.noPendingPairDesc")}
      />
    );
  }

  return (
    <div className="hc-stack">
      <div className="hc-row-between">
        <span className="hc-muted" style={{ fontSize: "var(--hc-fs-xs)" }}>
          {t("mobile.pendingPair")}
        </span>
        <Button
          size="sm"
          variant="ghost"
          icon={<RefreshCw size={12} />}
          onClick={() => void load()}
        >
          {t("common.refresh")}
        </Button>
      </div>
      {requests.map((item) => (
        <div className="hc-card hc-card--pad" key={item.requestId}>
          <div className="hc-row-between">
            <div style={{ minWidth: 0 }}>
              <div style={{ fontWeight: "var(--hc-fw-medium)" }}>
                {item.deviceName || item.deviceId}
              </div>
              <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                {item.platform} {item.appVersion} · {formatRelative(item.createdAtMs)}
              </div>
            </div>
            <Tag tone="warning">{item.code}</Tag>
          </div>
          <div className="hc-row" style={{ marginTop: 10 }}>
            <Button
              size="sm"
              variant="primary"
              icon={<Check size={12} />}
              loading={busy === item.requestId}
              onClick={() => void decide(item, true)}
            >
              {t("mobile.approvePair")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              icon={<X size={12} />}
              disabled={busy === item.requestId}
              onClick={() => void decide(item, false)}
            >
              {t("mobile.rejectPair")}
            </Button>
          </div>
        </div>
      ))}
    </div>
  );
}
