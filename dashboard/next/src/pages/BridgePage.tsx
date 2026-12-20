import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Link2, Network, Plus, Trash2 } from "lucide-react";
import { bridgeApi } from "@/api/control";
import type { BridgeConnection } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import {
  Button,
  ConfirmDialog,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Skeleton,
  Tag,
  toast,
} from "@/ui";

export default function BridgePage() {
  const { t } = useTranslation();
  const [connections, setConnections] = useState<BridgeConnection[]>([]);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [address, setAddress] = useState("");
  const [password, setPassword] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<BridgeConnection | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setConnections(await bridgeApi.list());
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
      setConnections([]);
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    if (!address.trim()) return;
    setBusy(true);
    try {
      await bridgeApi.create({
        address: address.trim(),
        password: password || undefined,
        display_name: displayName.trim() || undefined,
      });
      setCreateOpen(false);
      setAddress("");
      setPassword("");
      setDisplayName("");
      await load();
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
      await bridgeApi.remove(deleteTarget.connection_id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("bridge.title")}
        description={t("bridge.subtitle")}
        actions={
          <Button variant="primary" icon={<Plus size={15} />} onClick={() => setCreateOpen(true)}>
            {t("bridge.add")}
          </Button>
        }
      />

      {loading ? (
        <Skeleton height={120} />
      ) : connections.length === 0 ? (
        <Empty
          icon={<Network size={20} />}
          title={t("bridge.empty")}
          description={t("bridge.emptyDesc")}
          action={
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              {t("bridge.add")}
            </Button>
          }
        />
      ) : (
        <div className="hc-stack">
          {connections.map((connection) => (
            <div className="hc-card hc-card--pad" key={connection.connection_id}>
              <div className="hc-row-between">
                <div className="hc-row">
                  <span className="hc-empty__icon" style={{ width: 32, height: 32 }}>
                    <Link2 size={16} />
                  </span>
                  <div>
                    <div style={{ fontWeight: "var(--hc-fw-medium)" }}>{connection.display_name}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {connection.connection_id}
                    </div>
                  </div>
                </div>
                <div className="hc-row">
                  <Tag tone={connection.status === "connected" ? "success" : "neutral"}>
                    {connection.status === "connected"
                      ? t("common.connected")
                      : t("common.disconnected")}
                  </Tag>
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => {
                      const action =
                        connection.status === "connected"
                          ? bridgeApi.disconnect(connection.connection_id)
                          : bridgeApi.connect(connection.connection_id);
                      void action
                        .then(() => load())
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  >
                    {connection.status === "connected" ? t("bridge.disconnect") : t("bridge.connect")}
                  </Button>
                  <IconButton
                    label={t("common.delete")}
                    size="sm"
                    icon={<Trash2 size={13} />}
                    onClick={() => setDeleteTarget(connection)}
                  />
                </div>
              </div>
            </div>
          ))}
        </div>
      )}

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("bridge.add")}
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
          <Field label={t("bridge.address")} required htmlFor="bridge-address">
            <Input
              id="bridge-address"
              value={address}
              placeholder="http://192.168.1.10:8088"
              onChange={(event) => setAddress(event.target.value)}
              autoFocus
            />
          </Field>
          <Field label={t("bridge.password")} htmlFor="bridge-password">
            <Input
              id="bridge-password"
              type="password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          </Field>
          <Field label={t("common.name")} htmlFor="bridge-name">
            <Input
              id="bridge-name"
              value={displayName}
              onChange={(event) => setDisplayName(event.target.value)}
            />
          </Field>
        </div>
      </Modal>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t("common.delete")}
        description={t("bridge.deleteConfirm")}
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
