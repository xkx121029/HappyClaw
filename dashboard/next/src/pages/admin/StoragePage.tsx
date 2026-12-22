import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Database, HardDrive, RefreshCw, Trash2, Upload } from "lucide-react";
import { systemApi, type BackupArchive } from "@/api/system";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import {
  Button,
  ConfirmDialog,
  Empty,
  Field,
  IconButton,
  Input,
  Skeleton,
  Switch,
  Table,
  Tag,
  toast,
} from "@/ui";
import { formatBytes, formatDateTime } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";

interface AutoBackupSettings {
  auto_enabled?: boolean;
  schedule?: string;
  retention_count?: number;
  include_config?: boolean;
  include_workspaces?: boolean;
  include_skill_packages?: boolean;
  include_plugins?: boolean;
  include_knowledge?: boolean;
}

export default function StoragePage() {
  const { t } = useTranslation();
  const timeZone = useServerTimezone();
  const [backups, setBackups] = useState<BackupArchive[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [auto, setAuto] = useState<AutoBackupSettings | null>(null);
  const [restoreTarget, setRestoreTarget] = useState<BackupArchive | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<BackupArchive | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [list, settings] = await Promise.all([
        systemApi.backups().catch(() => []),
        systemApi.autoBackup().catch(() => null),
      ]);
      setBackups(list);
      setAuto(settings as AutoBackupSettings | null);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    setBusy(true);
    try {
      await systemApi.createBackup();
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const restore = async () => {
    if (!restoreTarget) return;
    setBusy(true);
    try {
      await systemApi.restoreBackup(restoreTarget.filename);
      setRestoreTarget(null);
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
      await systemApi.deleteBackup(deleteTarget.filename);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const importArchive = async (file: File | undefined) => {
    if (!file) return;
    setBusy(true);
    try {
      await systemApi.importBackup(file);
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
      if (fileRef.current) fileRef.current.value = "";
    }
  };

  const patchAuto = (patch: AutoBackupSettings) => {
    const next = { ...(auto ?? {}), ...patch };
    setAuto(next);
    void systemApi.putAutoBackup(next).catch((error: unknown) =>
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
    );
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("admin.storage")}
        description={t("admin.storageDesc")}
        actions={
          <>
            <input
              ref={fileRef}
              type="file"
              hidden
              accept=".zip,.tar,.gz,.tgz"
              onChange={(event) => void importArchive(event.target.files?.[0])}
            />
            <Button
              variant="secondary"
              icon={<Upload size={14} />}
              onClick={() => fileRef.current?.click()}
            >
              {t("admin.importBackup")}
            </Button>
            <Button
              variant="primary"
              icon={<Database size={14} />}
              loading={busy}
              onClick={() => void create()}
            >
              {t("admin.createBackup")}
            </Button>
          </>
        }
      />

      <div className="hc-grid hc-grid--2" style={{ marginBottom: "var(--hc-sp-md)" }}>
        <SectionCard title={t("admin.autoBackup")} description={t("admin.autoBackupDesc")}>
          {auto ? (
            <div className="hc-stack">
              <div className="hc-row-between">
                <span>{t("admin.autoBackup")}</span>
                <Switch
                  label={t("admin.autoBackup")}
                  checked={Boolean(auto.auto_enabled)}
                  onChange={(checked) => patchAuto({ auto_enabled: checked })}
                />
              </div>
              <Field label={t("tasks.schedule")} htmlFor="auto-schedule">
                <Input
                  id="auto-schedule"
                  value={auto.schedule ?? ""}
                  className="hc-mono"
                  onChange={(event) => patchAuto({ schedule: event.target.value })}
                />
              </Field>
              <Field label={t("admin.retention")} htmlFor="auto-retention">
                <Input
                  id="auto-retention"
                  type="number"
                  value={String(auto.retention_count ?? 7)}
                  onChange={(event) =>
                    patchAuto({ retention_count: Number(event.target.value) || 1 })
                  }
                />
              </Field>
              <div className="hc-row" style={{ flexWrap: "wrap" }}>
                {(
                  [
                    ["include_config", "admin.backupConfig"],
                    ["include_workspaces", "admin.backupWorkspaces"],
                    ["include_skill_packages", "admin.backupSkillPackages"],
                    ["include_plugins", "admin.backupPlugins"],
                    ["include_knowledge", "admin.backupKnowledge"],
                  ] as const
                ).map(([key, labelKey]) => (
                  <label key={key} className="hc-row" style={{ gap: 6, fontSize: "var(--hc-fs-xs)" }}>
                    <Switch
                      label={t(labelKey)}
                      checked={Boolean(auto[key])}
                      onChange={(checked) => patchAuto({ [key]: checked })}
                    />
                  </label>
                ))}
              </div>
              <Button
                size="sm"
                variant="soft"
                icon={<RefreshCw size={12} />}
                onClick={() => {
                  void systemApi
                    .runAutoBackup()
                    .then(() => load())
                    .catch((error: unknown) =>
                      toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                    );
                }}
              >
                {t("admin.runAutoBackup")}
              </Button>
            </div>
          ) : (
            <Skeleton height={120} />
          )}
        </SectionCard>

        <SectionCard title={t("admin.backup")} description={t("admin.backupDesc")}>
          <div className="hc-stack">
            <div className="hc-row-between">
              <span className="hc-muted">{t("admin.backupCount")}</span>
              <Tag tone="brand">{backups.length}</Tag>
            </div>
            <div className="hc-row-between">
              <span className="hc-muted">{t("admin.storageUsage")}</span>
              <span>{formatBytes(backups.reduce((sum, row) => sum + (row.size ?? 0), 0))}</span>
            </div>
            <div className="hc-row-between">
              <span className="hc-muted">{t("tasks.lastRun")}</span>
              <span>
                {backups[0] ? formatDateTime(backups[0].created_at, timeZone) : t("common.never")}
              </span>
            </div>
          </div>
        </SectionCard>
      </div>

      <SectionCard title={t("admin.backups")} padded={false}>
        {loading ? (
          <div style={{ padding: 16 }}>
            <Skeleton height={80} />
          </div>
        ) : backups.length === 0 ? (
          <Empty icon={<HardDrive size={18} />} title={t("admin.backupsEmpty")} />
        ) : (
          <Table
            columns={[
              { key: "name", header: t("common.name"), render: (row) => row.filename },
              {
                key: "size",
                header: t("admin.storageUsage"),
                align: "right",
                render: (row) => formatBytes(row.size),
              },
              {
                key: "created",
                header: t("common.createdAt"),
                render: (row) => formatDateTime(row.created_at, timeZone),
              },
              {
                key: "actions",
                header: t("common.actions"),
                align: "right",
                render: (row) => (
                  <div className="hc-row" style={{ justifyContent: "flex-end" }}>
                    <Button size="sm" variant="ghost" onClick={() => setRestoreTarget(row)}>
                      {t("admin.restore")}
                    </Button>
                    <IconButton
                      label={t("common.delete")}
                      size="sm"
                      icon={<Trash2 size={13} />}
                      onClick={() => setDeleteTarget(row)}
                    />
                  </div>
                ),
              },
            ]}
            rows={backups}
            rowKey={(row) => row.filename}
          />
        )}
      </SectionCard>

      <ConfirmDialog
        open={Boolean(restoreTarget)}
        title={t("admin.restore")}
        description={t("admin.restoreConfirm")}
        danger
        busy={busy}
        confirmText={t("admin.restore")}
        cancelText={t("common.cancel")}
        onConfirm={() => void restore()}
        onCancel={() => setRestoreTarget(null)}
      />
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
