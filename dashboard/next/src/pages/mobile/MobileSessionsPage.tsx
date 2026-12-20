import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { RefreshCw, Send, Smartphone } from "lucide-react";
import { pairingApi, type PairedPhone, type PhoneReply } from "@/api/pairing";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { Button, Empty, Skeleton, Tag, Textarea, toast } from "@/ui";
import { formatDateTime } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";

export default function MobileSessionsPage() {
  const { t } = useTranslation();
  const timeZone = useServerTimezone();
  const [devices, setDevices] = useState<PairedPhone[]>([]);
  const [replies, setReplies] = useState<PhoneReply[]>([]);
  const [loading, setLoading] = useState(true);
  const [draft, setDraft] = useState("");
  const [sending, setSending] = useState(false);

  const loadReplies = useCallback(async () => {
    try {
      const list = await pairingApi.replies(50);
      setReplies([...list].sort((a, b) => a.receivedAtMs - b.receivedAtMs));
    } catch {
      /* keep the previous list */
    }
  }, []);

  const loadDevices = useCallback(async () => {
    try {
      setDevices(await pairingApi.devices());
    } catch {
      setDevices([]);
    }
  }, []);

  useEffect(() => {
    void Promise.all([loadReplies(), loadDevices()]).finally(() => setLoading(false));
  }, [loadReplies, loadDevices]);

  useEffect(() => {
    const timer = window.setInterval(() => void loadReplies(), 5000);
    return () => window.clearInterval(timer);
  }, [loadReplies]);

  const send = async () => {
    const text = draft.trim();
    if (!text) return;
    setSending(true);
    try {
      const result = await pairingApi.pushMessage(text);
      setDraft("");
      toast.success(t("mobile.sentTo", { count: result.delivered }));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setSending(false);
    }
  };

  const hasDevices = devices.length > 0;

  return (
    <div className="hc-page">
      <PageHeader
        title={t("mobile.sessions")}
        description={t("mobile.sessionsDesc")}
        actions={
          <Button
            size="sm"
            variant="ghost"
            icon={<RefreshCw size={13} />}
            onClick={() => {
              void Promise.all([loadReplies(), loadDevices()]);
            }}
          >
            {t("common.refresh")}
          </Button>
        }
      />

      <div className="hc-grid hc-grid--2" style={{ marginBottom: "var(--hc-sp-md)" }}>
        <SectionCard
          title={t("mobile.pairedDevices")}
          actions={<Tag tone={hasDevices ? "brand" : "neutral"}>{devices.length}</Tag>}
        >
          {loading ? (
            <Skeleton height={60} />
          ) : hasDevices ? (
            <div className="hc-row" style={{ flexWrap: "wrap" }}>
              {devices.map((device) => (
                <Tag key={device.deviceId} tone="brand">
                  {device.name || device.deviceId}
                </Tag>
              ))}
            </div>
          ) : (
            <Empty icon={<Smartphone size={18} />} title={t("mobile.noDevices")} />
          )}
        </SectionCard>

        <SectionCard title={t("mobile.compose")} description={t("mobile.composeHint")}>
          <div className="hc-stack">
            <Textarea
              value={draft}
              rows={4}
              maxLength={8000}
              placeholder={t("mobile.composePlaceholder")}
              aria-label={t("mobile.compose")}
              onChange={(event) => setDraft(event.target.value)}
            />
            <div className="hc-row-between">
              <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                {hasDevices ? t("mobile.composeHint") : t("mobile.composeDisabled")}
              </span>
              <Button
                variant="primary"
                icon={<Send size={13} />}
                loading={sending}
                disabled={!hasDevices || !draft.trim()}
                onClick={() => void send()}
              >
                {t("mobile.send")}
              </Button>
            </div>
          </div>
        </SectionCard>
      </div>

      <SectionCard title={t("mobile.messages")} padded={false}>
        {loading ? (
          <div style={{ padding: 16 }}>
            <Skeleton height={80} />
          </div>
        ) : replies.length === 0 ? (
          <Empty title={t("mobile.messagesEmpty")} />
        ) : (
          <div style={{ padding: 16, maxHeight: 460, overflowY: "auto" }}>
            {replies.map((item) => (
              <div key={item.id} style={{ marginBottom: 12 }}>
                <div className="hc-row" style={{ gap: 8, marginBottom: 4 }}>
                  <strong style={{ fontSize: "var(--hc-fs-xs)" }}>
                    {item.deviceName || item.deviceId}
                  </strong>
                  <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {formatDateTime(item.receivedAtMs, timeZone)}
                  </span>
                </div>
                <div
                  style={{
                    background: "var(--hc-bg-raised)",
                    borderRadius: "var(--hc-r-md)",
                    padding: "8px 12px",
                    fontSize: "var(--hc-fs-xs)",
                    lineHeight: 1.6,
                    whiteSpace: "pre-wrap",
                    wordBreak: "break-word",
                  }}
                >
                  {item.text}
                </div>
              </div>
            ))}
          </div>
        )}
      </SectionCard>
    </div>
  );
}
