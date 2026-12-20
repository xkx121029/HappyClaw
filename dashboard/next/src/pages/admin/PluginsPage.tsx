import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, Plus, Puzzle, RefreshCw, Trash2, Upload } from "lucide-react";
import { pluginsApi } from "@/api/resources";
import type { PluginInfo } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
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
  Tabs,
  Tag,
  toast,
} from "@/ui";

type TabKey = "installed" | "market";

export default function PluginsPage() {
  const { t } = useTranslation();
  const [tab, setTab] = useState<TabKey>("installed");
  const [plugins, setPlugins] = useState<PluginInfo[]>([]);
  const [market, setMarket] = useState<PluginInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [installOpen, setInstallOpen] = useState(false);
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<PluginInfo | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [installed, catalog] = await Promise.all([
        pluginsApi.list().catch(() => []),
        pluginsApi.market().catch(() => []),
      ]);
      setPlugins(installed);
      setMarket(catalog);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const install = async () => {
    if (!url.trim()) return;
    setBusy(true);
    try {
      await pluginsApi.install({ url: url.trim() });
      setInstallOpen(false);
      setUrl("");
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const upload = async (file: File | undefined) => {
    if (!file) return;
    setBusy(true);
    try {
      await pluginsApi.upload(file);
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
      if (fileRef.current) fileRef.current.value = "";
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    setBusy(true);
    try {
      await pluginsApi.remove(deleteTarget.plugin_id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const renderRow = (plugin: PluginInfo, installed: boolean) => (
    <div className="hc-list-row" key={plugin.plugin_id}>
      <span className="hc-empty__icon" style={{ width: 30, height: 30 }}>
        <Puzzle size={14} />
      </span>
      <div className="hc-grow" style={{ minWidth: 0 }}>
        <div className="hc-truncate">{plugin.name || plugin.plugin_id}</div>
        <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
          {plugin.plugin_id}
          {plugin.version ? ` · v${plugin.version}` : ""}
          {plugin.description ? ` · ${plugin.description}` : ""}
        </div>
      </div>
      {plugin.error ? <Tag tone="danger">{plugin.error}</Tag> : null}
      {installed ? (
        <>
          <Switch
            label={plugin.name || plugin.plugin_id}
            checked={plugin.enabled !== false}
            onChange={(checked) => {
              void pluginsApi
                .update(plugin.plugin_id, { enabled: checked })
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
            onClick={() => setDeleteTarget(plugin)}
          />
        </>
      ) : (
        <Button
          size="sm"
          variant="soft"
          icon={<Download size={12} />}
          onClick={() => {
            void pluginsApi
              .install({ url: plugin.plugin_id })
              .then(() => load())
              .catch((error: unknown) =>
                toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
              );
          }}
        >
          {t("resources.install")}
        </Button>
      )}
    </div>
  );

  return (
    <div className="hc-page">
      <PageHeader
        title={t("admin.plugins")}
        description={t("admin.pluginsDesc")}
        actions={
          <>
            <input
              ref={fileRef}
              type="file"
              hidden
              accept=".zip"
              onChange={(event) => void upload(event.target.files?.[0])}
            />
            <Button
              variant="secondary"
              icon={<Upload size={14} />}
              onClick={() => fileRef.current?.click()}
            >
              {t("admin.uploadPlugin")}
            </Button>
            <Button
              variant="secondary"
              icon={<RefreshCw size={14} />}
              onClick={() => {
                void pluginsApi
                  .reload()
                  .then(() => load())
                  .catch((error: unknown) =>
                    toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                  );
              }}
            >
              {t("admin.reloadPlugins")}
            </Button>
            <Button variant="primary" icon={<Plus size={14} />} onClick={() => setInstallOpen(true)}>
              {t("admin.installPlugin")}
            </Button>
          </>
        }
      />

      <Tabs
        ariaLabel={t("admin.plugins")}
        value={tab}
        onChange={(value) => setTab(value as TabKey)}
        items={[
          { key: "installed", label: t("admin.installedPlugins"), badge: plugins.length },
          { key: "market", label: t("admin.pluginMarket"), badge: market.length },
        ]}
      />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        <SectionCard
          title={tab === "installed" ? t("admin.installedPlugins") : t("admin.pluginMarket")}
          padded={false}
        >
          {loading ? (
            <div style={{ padding: 16 }}>
              <Skeleton height={80} />
            </div>
          ) : (tab === "installed" ? plugins : market).length === 0 ? (
            <Empty icon={<Puzzle size={18} />} title={t("admin.pluginsEmpty")} />
          ) : (
            <div className="hc-list">
              {(tab === "installed" ? plugins : market).map((plugin) =>
                renderRow(plugin, tab === "installed"),
              )}
            </div>
          )}
        </SectionCard>
      </div>

      <Modal
        open={installOpen}
        onClose={() => setInstallOpen(false)}
        title={t("admin.installPlugin")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setInstallOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void install()}>
              {t("common.install")}
            </Button>
          </>
        }
      >
        <Field label={t("admin.pluginUrl")} htmlFor="plugin-url">
          <Input
            id="plugin-url"
            value={url}
            onChange={(event) => setUrl(event.target.value)}
            placeholder="https://…"
            autoFocus
          />
        </Field>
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
