import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plug, Plus, Trash2, Zap } from "lucide-react";
import { connectorsApi } from "@/api/resources";
import type { ConnectorInstance } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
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
  Tag,
  toast,
} from "@/ui";

export default function ConnectorsPage() {
  const { t } = useTranslation();
  const [catalog, setCatalog] = useState<Array<{ kind: string; name: string; description?: string }>>([]);
  const [instances, setInstances] = useState<ConnectorInstance[]>([]);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [kind, setKind] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<ConnectorInstance | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [list, rows] = await Promise.all([
        connectorsApi.catalog().catch(() => []),
        connectorsApi.instances().catch(() => []),
      ]);
      setCatalog(list);
      setInstances(rows);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    if (!kind || !name.trim()) return;
    setBusy(true);
    try {
      await connectorsApi.create({ kind, name: name.trim() });
      setCreateOpen(false);
      setName("");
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
      await connectorsApi.remove(deleteTarget.instance_id);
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
        title={t("resources.connectors")}
        description={t("resources.subtitle")}
        actions={
          <Button variant="primary" icon={<Plus size={15} />} onClick={() => setCreateOpen(true)}>
            {t("common.add")}
          </Button>
        }
      />

      {loading ? (
        <Skeleton height={140} />
      ) : instances.length === 0 ? (
        <Empty
          icon={<Plug size={20} />}
          title={t("resources.connectorsEmpty")}
          description={t("resources.connectorsEmptyDesc")}
          action={
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              {t("common.add")}
            </Button>
          }
        />
      ) : (
        <div className="hc-grid hc-grid--auto">
          {instances.map((instance) => (
            <article className="hc-card hc-card--pad" key={instance.instance_id}>
              <div className="hc-row-between">
                <div className="hc-row">
                  <span className="hc-empty__icon" style={{ width: 32, height: 32 }}>
                    <Plug size={16} />
                  </span>
                  <div>
                    <div style={{ fontWeight: "var(--hc-fw-medium)" }}>{instance.name}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {instance.kind}
                    </div>
                  </div>
                </div>
                <IconButton
                  label={t("common.delete")}
                  size="sm"
                  icon={<Trash2 size={13} />}
                  onClick={() => setDeleteTarget(instance)}
                />
              </div>
              <div className="hc-row" style={{ marginTop: 10 }}>
                <Tag tone={instance.status === "connected" ? "success" : "neutral"}>
                  {instance.status === "connected"
                    ? t("resources.connectorConnected")
                    : t("resources.connectorDisconnected")}
                </Tag>
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<Zap size={12} />}
                  onClick={() => {
                    void connectorsApi
                      .test(instance.instance_id)
                      .then((result) =>
                        result.ok ? toast.success(t("models.testOk")) : toast.error(result.message || t("models.testFail")),
                      )
                      .catch((error: unknown) =>
                        toast.error(error instanceof Error ? error.message : t("models.testFail")),
                      );
                  }}
                >
                  {t("resources.connectorTest")}
                </Button>
              </div>
            </article>
          ))}
        </div>
      )}

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("common.add")}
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
          <Field label={t("resources.connectorKind")} required htmlFor="connector-kind">
            <Select
              id="connector-kind"
              value={kind}
              placeholder={t("common.all")}
              onChange={(event) => setKind(event.target.value)}
              options={catalog.map((row) => ({ value: row.kind, label: row.name }))}
            />
          </Field>
          <Field label={t("common.name")} required htmlFor="connector-name">
            <Input
              id="connector-name"
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </Field>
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
