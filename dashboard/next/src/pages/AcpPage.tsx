import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Bot, Plus, Trash2 } from "lucide-react";
import { acpApi } from "@/api/control";
import type { AcpRunner } from "@/api/types";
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
  Switch,
  Tag,
  toast,
} from "@/ui";

export default function AcpPage() {
  const { t } = useTranslation();
  const [runners, setRunners] = useState<AcpRunner[]>([]);
  const [loading, setLoading] = useState(true);
  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [command, setCommand] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<AcpRunner | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setRunners(await acpApi.list());
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
      setRunners([]);
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    if (!name.trim() || !command.trim()) return;
    setBusy(true);
    try {
      await acpApi.update(name.trim(), {
        enabled: true,
        command: command.trim(),
        args: [],
        env: {},
        trusted: true,
      });
      setCreateOpen(false);
      setName("");
      setCommand("");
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
      await acpApi.remove(deleteTarget.runner);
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
        title={t("acp.title")}
        description={t("acp.subtitle")}
        actions={
          <Button variant="primary" icon={<Plus size={15} />} onClick={() => setCreateOpen(true)}>
            {t("acp.add")}
          </Button>
        }
      />

      {loading ? (
        <Skeleton height={120} />
      ) : runners.length === 0 ? (
        <Empty
          icon={<Bot size={20} />}
          title={t("acp.empty")}
          action={
            <Button variant="primary" onClick={() => setCreateOpen(true)}>
              {t("acp.add")}
            </Button>
          }
        />
      ) : (
        <div className="hc-stack">
          {runners.map((runner) => (
            <div className="hc-card hc-card--pad" key={runner.runner}>
              <div className="hc-row-between">
                <div>
                  <div style={{ fontWeight: "var(--hc-fw-medium)" }}>{runner.name || runner.runner}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {runner.description || runner.runner}
                  </div>
                </div>
                <div className="hc-row">
                  {runner.installed ? (
                    <Tag tone="success">{t("common.enabled")}</Tag>
                  ) : (
                    <Tag tone="warning">{t("common.disabled")}</Tag>
                  )}
                  <Switch
                    label={runner.runner}
                    checked={Boolean(runner.installed)}
                    onChange={(checked) => {
                      void acpApi
                        .update(runner.runner, { ...(runner.raw ?? {}), enabled: checked })
                        .then(() => load())
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        );
                    }}
                  />
                  <IconButton
                    label={t("common.delete")}
                    size="sm"
                    icon={<Trash2 size={13} />}
                    onClick={() => setDeleteTarget(runner)}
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
        title={t("acp.add")}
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
          <Field label={t("common.name")} required htmlFor="acp-name">
            <Input id="acp-name" value={name} onChange={(event) => setName(event.target.value)} autoFocus />
          </Field>
          <Field label={t("acp.command")} required htmlFor="acp-command">
            <Input
              id="acp-command"
              value={command}
              className="hc-mono"
              onChange={(event) => setCommand(event.target.value)}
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
