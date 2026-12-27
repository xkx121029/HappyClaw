import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Puzzle, Search, Trash2 } from "lucide-react";
import { pluginsApi } from "@/api/resources";
import type { PluginBackendResolution, UnifiedPluginRow } from "@/api/types";
import {
  Button,
  ConfirmDialog,
  Drawer,
  Empty,
  IconButton,
  Input,
  Segmented,
  Skeleton,
  Switch,
  Table,
  Tag,
  toast,
  Tooltip,
  type Column,
  type Tone,
} from "@/ui";
import { reloadPluginToolUis } from "@/plugins/toolRenderers/loader";
import { updateToolPluginIndex } from "@/plugins/toolRenderers/toolPluginIndex";
import { PLUGINS_CHANGED_EVENT } from "./pluginsEvents";

function idOf(row: UnifiedPluginRow): string {
  return row.plugin_id || row.id || "";
}

function statusInfo(row: UnifiedPluginRow, t: (key: string) => string): { label: string; tone: Tone } {
  if (row.source === "dsh") {
    if (row.state === "broken") return { label: t("plugins.dsh.runtimeBroken"), tone: "danger" };
    if (row.loaded) return { label: t("plugins.dsh.runtimeVisible"), tone: "success" };
    return { label: t("plugins.dsh.runtimeNotVisible"), tone: "warning" };
  }
  if (row.error) return { label: t("plugins.statusError"), tone: "danger" };
  if (row.enabled === false) return { label: t("plugins.statusDisabled"), tone: "neutral" };
  return {
    label: row.loaded ? t("plugins.statusLoaded") : t("plugins.statusIdle"),
    tone: row.loaded ? "success" : "neutral",
  };
}

function surfaceNotes(row: UnifiedPluginRow, t: (key: string, options?: Record<string, unknown>) => string) {
  const surfaces = row.ui?.surfaces ?? [];
  if (surfaces.length === 0) {
    return row.source === "dsh" ? (
      <div className="hc-padmin__surfaces">{t("plugins.uiNoSurfaceHint")}</div>
    ) : null;
  }
  const supported = surfaces.filter((item) => item.supported).map((item) => item.title || item.id);
  const unsupported = surfaces.filter((item) => !item.supported);
  return (
    <div className="hc-padmin__surfaces">
      {supported.length > 0 ? <div>{t("plugins.uiSurfaceAt", { slots: supported.join("、") })}</div> : null}
      {unsupported.map((item) => (
        <div key={item.id}>
          {t("plugins.uiSurfaceUnsupported", {
            slot: item.slot,
            code: item.reason_code || "SURFACE_SLOT_UNKNOWN",
          })}
        </div>
      ))}
    </div>
  );
}

export function InstalledPluginsPanel() {
  const { t } = useTranslation();
  const [rows, setRows] = useState<UnifiedPluginRow[]>([]);
  const [backend, setBackend] = useState<PluginBackendResolution | null>(null);
  const [loading, setLoading] = useState(true);
  const [keyword, setKeyword] = useState("");
  const [view, setView] = useState("card");
  const [detail, setDetail] = useState<UnifiedPluginRow | null>(null);
  const [togglingId, setTogglingId] = useState<string | null>(null);
  const [removing, setRemoving] = useState<UnifiedPluginRow | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async (syncUis = false) => {
    setLoading(true);
    try {
      const next = await pluginsApi.unified();
      const list = next.plugins ?? [];
      setRows(list);
      setBackend(next.backend ?? null);
      updateToolPluginIndex(list);
      if (syncUis) {
        void reloadPluginToolUis(list).catch((error: unknown) =>
          console.warn("[plugin-ui] reload after change failed:", error),
        );
      }
    } catch (error) {
      console.warn("[plugins] list failed:", error);
      toast.error(t("plugins.loadError"));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    const onChange = () => void load(true);
    window.addEventListener(PLUGINS_CHANGED_EVENT, onChange);
    return () => window.removeEventListener(PLUGINS_CHANGED_EVENT, onChange);
  }, [load]);

  const filtered = useMemo(() => {
    const q = keyword.trim().toLowerCase();
    if (!q) return rows;
    return rows.filter((row) =>
      [idOf(row), row.name, row.description, row.kind, row.group, row.version]
        .filter(Boolean)
        .join(" ")
        .toLowerCase()
        .includes(q),
    );
  }, [keyword, rows]);

  const toggle = async (row: UnifiedPluginRow, enabled: boolean) => {
    setTogglingId(idOf(row));
    try {
      const updated = await pluginsApi.setEnabled(idOf(row), enabled);
      setRows((prev) =>
        prev.map((item) =>
          idOf(item) === idOf(row)
            ? { ...item, ...updated, source: updated.source ?? item.source }
            : item,
        ),
      );
      toast.success(t(enabled ? "plugins.enabledSuccess" : "plugins.disabledSuccess"));
      await load(true);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.enableFailed"));
    } finally {
      setTogglingId(null);
    }
  };

  const remove = async () => {
    if (!removing) return;
    setBusy(true);
    try {
      const id = idOf(removing);
      if (removing.source === "dsh") await pluginsApi.uninstallDsh(id, removing.version ?? undefined);
      else await pluginsApi.uninstall(id);
      setRemoving(null);
      setDetail(null);
      toast.success(t(removing.source === "dsh" ? "plugins.dshUninstallSuccess" : "plugins.uninstallSuccess"));
      window.dispatchEvent(new Event(PLUGINS_CHANGED_EVENT));
      await load(true);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.uninstallFailed"));
    } finally {
      setBusy(false);
    }
  };

  const enabledControl = (row: UnifiedPluginRow) =>
    row.source === "dsh" ? (
      <Tooltip label={t("plugins.dshRuntimeControlled")}>
        <Switch checked={row.enabled !== false} onChange={() => undefined} disabled label={t("plugins.dshRuntimeControlled")} />
      </Tooltip>
    ) : (
      <Switch
        checked={row.enabled !== false}
        onChange={(checked) => void toggle(row, checked)}
        disabled={Boolean(row.error) || togglingId === idOf(row)}
        label={`${t("plugins.colEnabled")} ${row.name || idOf(row)}`}
      />
    );

  const columns: Column<UnifiedPluginRow>[] = [
    {
      key: "name",
      header: t("plugins.colName"),
      render: (row) => <span className="hc-truncate">{row.name || idOf(row)}</span>,
    },
    { key: "id", header: t("plugins.colId"), render: (row) => <code>{idOf(row)}</code> },
    { key: "version", header: t("plugins.colVersion"), render: (row) => row.version || "—" },
    {
      key: "source",
      header: t("plugins.colSource"),
      render: (row) => (
        <Tag tone={row.source === "dsh" ? "info" : "neutral"}>
          {t(row.source === "dsh" ? "plugins.sourceDsh" : "plugins.sourceHappyClaw")}
        </Tag>
      ),
    },
    { key: "kind", header: t("plugins.colKind"), render: (row) => row.kind || "—" },
    { key: "group", header: t("plugins.colGroup"), render: (row) => row.group || "—" },
    {
      key: "status",
      header: t("plugins.colStatus"),
      render: (row) => {
        const info = statusInfo(row, t);
        return <Tag tone={info.tone}>{info.label}</Tag>;
      },
    },
    { key: "enabled", header: t("plugins.colEnabled"), render: (row) => enabledControl(row) },
    {
      key: "actions",
      header: t("plugins.colActions"),
      render: (row) => (
        <span className="hc-row">
          <Button size="sm" variant="ghost" onClick={() => setDetail(row)}>
            {t("plugins.viewDetails")}
          </Button>
          <IconButton size="sm" label={t("plugins.uninstall")} icon={<Trash2 size={13} />} onClick={() => setRemoving(row)} />
        </span>
      ),
    },
  ];

  return (
    <div>
      <div className="hc-padmin__toolbar">
        <span style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-3)" }}>
          {t("plugins.totalPlugins", { count: filtered.length })}
        </span>
        {backend ? (
          <Tag tone="brand">
            {t("plugins.backend.hint", {
              mode: t(`plugins.backend.mode.${backend.mode}`),
              source: t(`plugins.backend.source.${backend.source}`),
            })}
          </Tag>
        ) : null}
        <span className="hc-padmin__spacer" />
        <Input
          size="sm"
          value={keyword}
          icon={<Search size={13} />}
          placeholder={t("plugins.marketSearchPlaceholder")}
          onChange={(event) => setKeyword(event.target.value)}
        />
        <Segmented
          ariaLabel={t("plugins.viewCard")}
          value={view}
          onChange={setView}
          options={[
            { value: "card", label: t("plugins.viewCard") },
            { value: "table", label: t("plugins.viewTable") },
          ]}
        />
      </div>

      {loading ? (
        <Skeleton height={140} />
      ) : view === "table" ? (
        <Table
          columns={columns}
          rows={filtered}
          rowKey={(row) => idOf(row)}
          empty={<Empty icon={<Puzzle size={18} />} title={t("plugins.empty")} description={t("plugins.emptyHint")} />}
        />
      ) : filtered.length === 0 ? (
        <Empty icon={<Puzzle size={18} />} title={t("plugins.empty")} description={t("plugins.emptyHint")} />
      ) : (
        <div className="hc-padmin__grid">
          {filtered.map((row) => {
            const status = statusInfo(row, t);
            return (
              <article className="hc-padmin__card" key={idOf(row)}>
                <div className="hc-padmin__card-head">
                  <span className="hc-empty__icon" style={{ width: 32, height: 32 }}>
                    <Puzzle size={15} />
                  </span>
                  <div className="hc-padmin__card-body">
                    <h3 className="hc-padmin__card-name">{row.name || idOf(row)}</h3>
                    <div className="hc-padmin__card-meta">
                      <Tag tone={row.source === "dsh" ? "info" : "neutral"}>
                        {t(row.source === "dsh" ? "plugins.sourceDsh" : "plugins.sourceHappyClaw")}
                      </Tag>
                      <Tag tone={status.tone}>{status.label}</Tag>
                      {row.version ? <span>v{row.version}</span> : null}
                      {row.group ? <span>{row.group}</span> : null}
                    </div>
                  </div>
                </div>
                <p className="hc-padmin__card-desc">
                  {row.error || row.reason || row.description || t("plugins.noDescription")}
                </p>
                {surfaceNotes(row, t)}
                <div className="hc-padmin__card-foot">
                  <Button size="sm" variant="ghost" onClick={() => setDetail(row)}>
                    {t("plugins.viewDetails")}
                  </Button>
                  <span className="hc-padmin__spacer" />
                  {enabledControl(row)}
                  <IconButton size="sm" label={t("plugins.uninstall")} icon={<Trash2 size={13} />} onClick={() => setRemoving(row)} />
                </div>
              </article>
            );
          })}
        </div>
      )}

      <Drawer open={Boolean(detail)} onClose={() => setDetail(null)} title={t("plugins.detailTitle")}>
        {detail ? (
          <div>
            <p className="hc-padmin__card-desc">{detail.description || t("plugins.noDescription")}</p>
            <div className="hc-padmin__detail-row">
              <span className="hc-padmin__detail-label">{t("plugins.colSource")}</span>
              <span className="hc-padmin__detail-value">
                <Tag tone={detail.source === "dsh" ? "info" : "neutral"}>
                  {t(detail.source === "dsh" ? "plugins.sourceDsh" : "plugins.sourceHappyClaw")}
                </Tag>
              </span>
            </div>
            <div className="hc-padmin__detail-row">
              <span className="hc-padmin__detail-label">{t("plugins.colPath")}</span>
              <span className="hc-padmin__detail-value">
                <code>{detail.path || detail.install_dir || "—"}</code>
              </span>
            </div>
            <div className="hc-padmin__detail-row">
              <span className="hc-padmin__detail-label">{t("plugins.colUi")}</span>
              <span className="hc-padmin__detail-value"><code>{detail.ui?.entry || "—"}</code></span>
            </div>
            <div className="hc-padmin__detail-row">
              <span className="hc-padmin__detail-label">{t("plugins.colRequires")}</span>
              <span className="hc-padmin__detail-value">
                {(detail.requires ?? []).length > 0 ? detail.requires?.join(", ") : "—"}
              </span>
            </div>
            <div className="hc-padmin__detail-row">
              <span className="hc-padmin__detail-label">{t("plugins.colEnabled")}</span>
              <span className="hc-padmin__detail-value">
                {enabledControl(detail)}
                <span style={{ marginLeft: 8, color: "var(--hc-text-3)" }}>
                  {detail.source === "dsh" ? t("plugins.dshRuntimeControlled") : t("plugins.detailEnableHint")}
                </span>
              </span>
            </div>
            {surfaceNotes(detail, t)}
          </div>
        ) : null}
      </Drawer>

      <ConfirmDialog
        open={Boolean(removing)}
        title={t("plugins.uninstall")}
        description={t("plugins.uninstallConfirm", { id: removing ? idOf(removing) : "" })}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        danger
        busy={busy}
        onConfirm={() => void remove()}
        onCancel={() => setRemoving(null)}
      />
    </div>
  );
}
