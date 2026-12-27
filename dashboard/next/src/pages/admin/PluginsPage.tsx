import { useCallback, useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Boxes, Plus, Puzzle, RefreshCw, Store, Upload } from "lucide-react";
import { pluginsApi } from "@/api/resources";
import type { PluginBackendResolution } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import {
  Button,
  Checkbox,
  Field,
  Input,
  Modal,
  Select,
  Switch,
  Tabs,
  toast,
  Tooltip,
} from "@/ui";
import { InstalledPluginsPanel } from "./plugins/InstalledPluginsPanel";
import { PluginMarketPanel } from "./plugins/PluginMarketPanel";
import { DshMarketPanel } from "./plugins/DshMarketPanel";
import { notifyPluginsChanged } from "./plugins/pluginsEvents";
import "./plugins/plugins.css";

type TabKey = "installed" | "market" | "dsh";

function parseTab(raw: string | null): TabKey {
  if (raw === "market" || raw === "dsh") return raw;
  return "installed";
}

export default function PluginsPage() {
  const { t } = useTranslation();
  const [params, setParams] = useSearchParams();
  const [tab, setTab] = useState<TabKey>(() => parseTab(params.get("tab")));
  const [installOpen, setInstallOpen] = useState(false);
  const [url, setUrl] = useState("");
  const [overwrite, setOverwrite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [dshEnabled, setDshEnabled] = useState<boolean | null>(null);
  const [backend, setBackend] = useState<PluginBackendResolution | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setTab(parseTab(params.get("tab")));
  }, [params]);

  useEffect(() => {
    void pluginsApi.getDshRuntime().then((result) => setDshEnabled(result.enabled)).catch(() => undefined);
    void pluginsApi.getBackend().then(setBackend).catch(() => undefined);
  }, []);

  const selectTab = (key: string) => {
    const next = parseTab(key);
    setTab(next);
    setParams(next === "installed" ? {} : { tab: next }, { replace: true });
  };

  const afterChange = useCallback(async () => {
    notifyPluginsChanged();
    try {
      await pluginsApi.reload();
    } catch {
      /* reload is best-effort; the panels will still list the new plugin */
    }
  }, []);

  const install = async () => {
    const value = url.trim();
    if (!value) return;
    setBusy(true);
    try {
      await pluginsApi.install({ url: value });
      setInstallOpen(false);
      setUrl("");
      await afterChange();
      toast.success(t("plugins.installSuccess"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.installFailed"));
    } finally {
      setBusy(false);
    }
  };

  const upload = async (file: File | undefined) => {
    if (!file) return;
    setBusy(true);
    try {
      await pluginsApi.upload(file, overwrite);
      await afterChange();
      toast.success(t("plugins.installSuccess"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.installFailed"));
    } finally {
      setBusy(false);
      if (fileRef.current) fileRef.current.value = "";
    }
  };

  const reload = async () => {
    setBusy(true);
    try {
      await pluginsApi.reload();
      notifyPluginsChanged();
      toast.success(t("plugins.reloadSuccess"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.reloadFailed"));
    } finally {
      setBusy(false);
    }
  };

  const toggleDsh = async (enabled: boolean) => {
    try {
      setDshEnabled((await pluginsApi.setDshRuntime(enabled)).enabled);
      notifyPluginsChanged();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.dshRuntimeFailed"));
    }
  };

  const changeBackend = async (mode: string) => {
    if (!mode) return;
    try {
      setBackend(
        await pluginsApi.setBackend({
          scope: "global",
          mode: mode as PluginBackendResolution["mode"],
        }),
      );
      notifyPluginsChanged();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("common.error"));
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("admin.plugins")}
        description={t("admin.pluginsDesc")}
        actions={
          <>
            <Tooltip label={t("plugins.dshRuntimeHint")}>
              <span className="hc-padmin__toolbar" style={{ margin: 0 }}>
                <span style={{ fontSize: "var(--hc-fs-xs)" }}>{t("plugins.dshRuntimeToggle")}</span>
                <Switch
                  label={t("plugins.dshRuntimeToggle")}
                  checked={dshEnabled === true}
                  disabled={dshEnabled === null}
                  onChange={(checked) => void toggleDsh(checked)}
                />
              </span>
            </Tooltip>
            <Select
              size="sm"
              value={backend?.mode ?? ""}
              aria-label={t("plugins.backend.globalLabel")}
              options={[
                { value: "", label: t("plugins.backend.inherit") },
                { value: "happyclaw", label: t("plugins.backend.mode.happyclaw") },
                { value: "dsh", label: t("plugins.backend.mode.dsh") },
                { value: "fusion", label: t("plugins.backend.mode.fusion") },
              ]}
              onChange={(event) => void changeBackend(event.target.value)}
            />
            <input
              ref={fileRef}
              type="file"
              hidden
              accept=".zip,application/zip"
              onChange={(event) => void upload(event.target.files?.[0])}
            />
            <Button variant="secondary" icon={<Upload size={14} />} loading={busy} onClick={() => fileRef.current?.click()}>
              {t("plugins.installFromZip")}
            </Button>
            <Button variant="secondary" icon={<RefreshCw size={14} />} loading={busy} onClick={() => void reload()}>
              {t("plugins.reload")}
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
        onChange={selectTab}
        items={[
          { key: "installed", label: t("plugins.tabInstalled"), icon: <Puzzle size={14} /> },
          { key: "market", label: t("plugins.tabMarket"), icon: <Store size={14} /> },
          { key: "dsh", label: t("plugins.tabDsh"), icon: <Boxes size={14} /> },
        ]}
      />

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        {tab === "installed" ? <InstalledPluginsPanel /> : null}
        {tab === "market" ? <PluginMarketPanel /> : null}
        {tab === "dsh" ? <DshMarketPanel /> : null}
      </div>

      <Modal
        open={installOpen}
        onClose={() => setInstallOpen(false)}
        title={t("plugins.installTitle")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setInstallOpen(false)}>{t("common.cancel")}</Button>
            <Button variant="primary" loading={busy} onClick={() => void install()}>{t("common.install")}</Button>
          </>
        }
      >
        <Field label={t("admin.pluginUrl")} htmlFor="plugin-url" hint={t("plugins.installUrlHint")}>
          <Input
            id="plugin-url"
            value={url}
            onChange={(event) => setUrl(event.target.value)}
            onKeyDown={(event) => { if (event.key === "Enter") void install(); }}
            placeholder={t("plugins.installUrlPlaceholder")}
            autoFocus
          />
        </Field>
        <div style={{ marginTop: "var(--hc-sp-sm)" }}>
          <Checkbox checked={overwrite} onChange={setOverwrite} label={t("plugins.overwriteInstall")} />
        </div>
      </Modal>
    </div>
  );
}
