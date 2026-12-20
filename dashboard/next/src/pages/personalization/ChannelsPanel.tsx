import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus, Trash2, Waypoints, Zap } from "lucide-react";
import {
  BUILTIN_CHANNEL_KINDS,
  channelsApi,
  type ChannelRow,
  type PluginChannelKind,
} from "@/api/channels";
import {
  Button,
  ConfirmDialog,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Select,
  Skeleton,
  Switch,
  Tag,
  Textarea,
  toast,
} from "@/ui";

export function ChannelsPanel({ agentId }: { agentId: string }) {
  const { t } = useTranslation();
  const [channels, setChannels] = useState<ChannelRow[]>([]);
  const [pluginKinds, setPluginKinds] = useState<PluginChannelKind[]>([]);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [kind, setKind] = useState<string>("feishu");
  const [name, setName] = useState("");
  const [configText, setConfigText] = useState("{}");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<ChannelRow | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [rows, kinds] = await Promise.all([
        channelsApi.list(agentId).catch(() => []),
        channelsApi.pluginKinds().catch(() => []),
      ]);
      setChannels(rows);
      setPluginKinds(kinds);
    } finally {
      setLoading(false);
    }
  }, [agentId]);

  useEffect(() => {
    void load();
  }, [load]);

  const parseConfig = (): Record<string, unknown> | null => {
    try {
      const parsed = JSON.parse(configText || "{}") as unknown;
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
        toast.error(t("channels.configInvalid"));
        return null;
      }
      return parsed as Record<string, unknown>;
    } catch {
      toast.error(t("channels.configInvalid"));
      return null;
    }
  };

  const create = async () => {
    if (!name.trim()) return;
    const config = parseConfig();
    if (!config) return;
    setBusy(true);
    try {
      await channelsApi.create(agentId, { kind, name: name.trim(), config });
      setCreateOpen(false);
      setName("");
      setConfigText("{}");
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    setBusy(true);
    try {
      await channelsApi.remove(agentId, deleteTarget.id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const kindOptions = [
    ...BUILTIN_CHANNEL_KINDS.map((value) => ({ value, label: value })),
    ...pluginKinds.map((row) => ({ value: row.kind, label: row.label || row.kind })),
  ];

  return (
    <div className="hc-stack">
      <div className="hc-row-between">
        <span className="hc-muted" style={{ fontSize: "var(--hc-fs-xs)" }}>
          {t("channels.desc")}
        </span>
        <Button
          size="sm"
          variant="primary"
          icon={<Plus size={13} />}
          onClick={() => setCreateOpen(true)}
        >
          {t("channels.add")}
        </Button>
      </div>

      {loading ? (
        <Skeleton height={140} />
      ) : channels.length === 0 ? (
        <Empty icon={<Waypoints size={18} />} title={t("channels.empty")} />
      ) : (
        <div className="hc-list">
          {channels.map((channel) => (
            <div className="hc-list-row" key={channel.id}>
              <span className="hc-empty__icon" style={{ width: 30, height: 30 }}>
                <Waypoints size={14} />
              </span>
              <div className="hc-grow" style={{ minWidth: 0 }}>
                <div>{channel.name}</div>
                <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                  {channel.kind}
                  {channel.runtime?.status ? ` · ${channel.runtime.status}` : ""}
                </div>
              </div>
              <Tag tone={channel.enabled ? "success" : "neutral"}>
                {channel.enabled ? t("common.enabled") : t("common.disabled")}
              </Tag>
              <Switch
                label={channel.name}
                checked={channel.enabled}
                onChange={(checked) => {
                  void channelsApi
                    .patch(agentId, channel.id, { enabled: checked })
                    .then(() => load())
                    .catch((error: unknown) =>
                      toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                    );
                }}
              />
              <Button
                size="sm"
                variant="ghost"
                icon={<Zap size={12} />}
                onClick={() => {
                  void channelsApi
                    .test(agentId, channel.id)
                    .then((result) =>
                      result.ok
                        ? toast.success(t("models.testOk"))
                        : toast.error(result.reason || result.message || t("models.testFail")),
                    )
                    .catch((error: unknown) =>
                      toast.error(error instanceof Error ? error.message : t("models.testFail")),
                    );
                }}
              >
                {t("resources.connectorTest")}
              </Button>
              <IconButton
                label={t("common.delete")}
                size="sm"
                icon={<Trash2 size={13} />}
                onClick={() => setDeleteTarget(channel)}
              />
            </div>
          ))}
        </div>
      )}

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("channels.add")}
        size="lg"
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreateOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void create()}>
              {t("common.create")}
            </Button>
          </>
        }
      >
        <div className="hc-stack">
          <Field label={t("channels.kind")} required htmlFor="channel-kind">
            <Select
              id="channel-kind"
              value={kind}
              onChange={(event) => setKind(event.target.value)}
              options={kindOptions}
            />
          </Field>
          <Field label={t("common.name")} required htmlFor="channel-name">
            <Input
              id="channel-name"
              value={name}
              onChange={(event) => setName(event.target.value)}
              autoFocus
            />
          </Field>
          <Field label={t("channels.config")} htmlFor="channel-config">
            <Textarea
              id="channel-config"
              rows={8}
              value={configText}
              className="hc-mono"
              onChange={(event) => setConfigText(event.target.value)}
            />
          </Field>
          <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
            {t("channels.configHint")}
          </div>
        </div>
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t("common.delete")}
        description={t("common.irreversible")}
        danger
        busy={busy}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        onConfirm={() => void remove()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}
