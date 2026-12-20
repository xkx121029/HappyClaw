import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
} from "react";
import {
  Alert,
  Button,
  Checkbox,
  Collapse,
  Drawer,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Segmented,
  Space,
  Switch,
  Tag,
  Tooltip,
  Typography,
} from "antd";
import { message } from "@/utils/antdMessage";

import {
  BookOpen,
  LayoutGrid,
  List,
  Package,
  Plus,
  Store,
  Trash2,
  Upload,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { useSearchParams } from "react-router-dom";
import cx from "classnames";
import {
  pluginsApi,
  type InstalledPlugin,
  type UnifiedPluginRow,
} from "../../../api/modules/plugins";

import { ResizableTable } from "../../../components/ResizableTable";
import { CardSkeleton } from "../../../components/Skeleton";
import { useCardTableView } from "../../../hooks/useCardTableView";
import {
  ensureBuiltinToolRenderers,
  reloadPluginToolUis,
} from "../../../plugins/toolRenderers";
import { updateToolPluginIndex } from "../../../plugins/toolRenderers/toolPluginIndex";
import { apiErrorMessage } from "../../../utils/apiError";
import styles from "./index.module.less";
import { PluginIconView } from "./PluginIconView";
import { PluginGroupTag } from "./PluginGroupTag";
import { PluginCardMeta } from "./PluginCardMeta";
import { notifyPluginsChanged, PLUGINS_CHANGED_EVENT } from "./pluginsEvents";

const { Text, Paragraph } = Typography;

async function syncPluginUis(rows: InstalledPlugin[]): Promise<void> {
  ensureBuiltinToolRenderers();
  updateToolPluginIndex(rows);
  await reloadPluginToolUis(rows);
}

function statusTag(row: InstalledPlugin, t: (key: string) => string) {
  if (row.error)
    return (
      <Tag color="error" bordered={false}>
        {t("plugins.statusError")}
      </Tag>
    );
  if (row.enabled === false)
    return (
      <Tag color="default" bordered={false}>
        {t("plugins.statusDisabled")}
      </Tag>
    );
  return (
    <Tag color={row.loaded ? "success" : "default"} bordered={false}>
      {row.loaded ? t("plugins.statusLoaded") : t("plugins.statusIdle")}
    </Tag>
  );
}

/** Which ecosystem owns the row: the host plugin dir or the DSH market root. */
function sourceTag(row: UnifiedPluginRow, t: (key: string) => string) {
  if (row.source === "dsh")
    return (
      <Tag bordered={false} color="purple">
        {t("plugins.sourceDsh")}
      </Tag>
    );
  return <Tag bordered={false}>{t("plugins.sourceOctop")}</Tag>;
}

/** Runtime readiness for a DSH row merged from /plugins/unified. */
function dshStatusTag(row: UnifiedPluginRow, t: (key: string) => string) {
  const hint = row.reason || row.reason_code || undefined;
  if (row.state === "broken")
    return (
      <Tag color="error" bordered={false} title={hint}>
        {t("plugins.dsh.runtimeBroken")}
      </Tag>
    );
  if (row.loaded)
    return (
      <Tag color="success" bordered={false} title={hint}>
        {t("plugins.dsh.runtimeVisible")}
      </Tag>
    );
  return (
    <Tag color="warning" bordered={false} title={hint}>
      {t("plugins.dsh.runtimeNotVisible")}
    </Tag>
  );
}

function rowStatusTag(row: UnifiedPluginRow, t: (key: string) => string) {
  return row.source === "dsh"
    ? dshStatusTag(row, t)
    : statusTag(row, t);
}

function happyclawSurfacesNotice(
  row: InstalledPlugin,
  t: (key: string, options?: Record<string, unknown>) => string,
) {
  const surfaces = row.ui?.surfaces ?? [];
  if (surfaces.length === 0) return null;
  const supported = surfaces
    .filter((surface) => surface.supported)
    .map((surface) => surface.title || surface.id);
  const unsupported = surfaces.filter((surface) => !surface.supported);
  return (
    <div style={{ marginTop: 6, fontSize: "var(--fn-text-2xs)", opacity: 0.7, lineHeight: 1.5 }}>
      {supported.length > 0 ? (
        <div>{t("plugins.uiSurfaceAt", { slots: supported.join("、") })}</div>
      ) : null}
      {unsupported.map((surface) => (
        <div key={surface.id}>
          {t("plugins.uiSurfaceUnsupported", {
            slot: surface.slot,
            code: surface.reason_code || "SURFACE_SLOT_UNKNOWN",
          })}
        </div>
      ))}
    </div>
  );
}

/**
 * Effective enable state for a merged row. Octop rows toggle per plugin;
 * DSH rows follow the global DSH runtime switch (no per-plugin endpoint), so
 * the switch is rendered disabled with an explanation instead of pretending.
 */
function EnabledControl({
  row,
  t,
  togglingId,
  onToggle,
}: {
  row: UnifiedPluginRow;
  t: (key: string) => string;
  togglingId: string | null;
  onToggle: (row: UnifiedPluginRow, enabled: boolean) => void;
}) {
  if (row.source === "dsh") {
    return (
      <Tooltip title={t("plugins.dshRuntimeControlled")}>
        <Switch
          size="small"
          checked={row.enabled !== false}
          disabled
          aria-label={t("plugins.dshRuntimeControlled")}
        />
      </Tooltip>
    );
  }
  return (
    <Switch
      size="small"
      checked={row.enabled !== false}
      loading={togglingId === row.id}
      disabled={!!row.error}
      onChange={(checked) => onToggle(row, checked)}
    />
  );
}

/** Server-wide plugin install, reload, enable, detail, and uninstall surface. */
export function InstalledPluginsPanel() {
  const { t } = useTranslation();
  const [, setSearchParams] = useSearchParams();
  const [plugins, setPlugins] = useState<UnifiedPluginRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [installOpen, setInstallOpen] = useState(false);
  const [installUrl, setInstallUrl] = useState("");
  const [installing, setInstalling] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [uploading, setUploading] = useState(false);
  const [overwrite, setOverwrite] = useState(false);
  const [reloading, setReloading] = useState(false);
  const [togglingId, setTogglingId] = useState<string | null>(null);
  const [detail, setDetail] = useState<UnifiedPluginRow | null>(null);
  const { viewMode, setViewMode, showCardView } = useCardTableView("card");

  const fetchPlugins = useCallback(async () => {
    setLoading(true);
    try {
      // One request covers both ecosystems; `source` tells the UI which
      // badge and actions apply to each row.
      const data = await pluginsApi.listUnified();
      setPlugins(data.plugins);
      void syncPluginUis(data.plugins).catch((err) =>
        console.warn("[plugin-ui] sync after list failed:", err),
      );
    } catch (err) {
      message.error(t("plugins.loadError"));
      console.error(err);
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void fetchPlugins();
  }, [fetchPlugins]);

  useEffect(() => {
    const onChanged = () => {
      void fetchPlugins();
    };
    window.addEventListener(PLUGINS_CHANGED_EVENT, onChanged);
    return () => window.removeEventListener(PLUGINS_CHANGED_EVENT, onChanged);
  }, [fetchPlugins]);

  const handleInstall = async () => {
    const url = installUrl.trim();
    if (!url) return;
    setInstalling(true);
    try {
      await pluginsApi.install(url);
      message.success(t("plugins.installSuccess"));
      setInstallOpen(false);
      setInstallUrl("");
      notifyPluginsChanged();
      await fetchPlugins();
    } catch (err) {
      message.error(apiErrorMessage(err, t("plugins.installFailed"), t));
    } finally {
      setInstalling(false);
    }
  };

  const handleFileSelected = async (event: ChangeEvent<HTMLInputElement>) => {
    const next = event.target.files?.[0] ?? null;
    event.target.value = "";
    if (!next) return;
    if (!next.name.toLowerCase().endsWith(".zip")) {
      message.error(t("plugins.zipOnly"));
      return;
    }
    setUploading(true);
    try {
      await pluginsApi.upload(next, overwrite);
      message.success(t("plugins.installSuccess"));
      notifyPluginsChanged();
      await fetchPlugins();
    } catch (err) {
      message.error(apiErrorMessage(err, t("plugins.installFailed"), t));
    } finally {
      setUploading(false);
    }
  };

  const handleReload = async () => {
    setReloading(true);
    try {
      await pluginsApi.reload();
      message.success(t("plugins.reloadSuccess"));
      await fetchPlugins();
    } catch (err) {
      message.error(apiErrorMessage(err, t("plugins.reloadFailed"), t));
    } finally {
      setReloading(false);
    }
  };

  const handleUninstall = async (pluginId: string) => {
    try {
      await pluginsApi.uninstall(pluginId);
      message.success(t("plugins.uninstallSuccess"));
      if (detail?.id === pluginId) setDetail(null);
      notifyPluginsChanged();
      await fetchPlugins();
    } catch (err) {
      message.error(apiErrorMessage(err, t("plugins.uninstallFailed"), t));
    }
  };

  const handleUninstallDsh = async (pluginId: string) => {
    try {
      await pluginsApi.uninstallDsh(pluginId);
      message.success(t("plugins.dshUninstallSuccess"));
      if (detail?.id === pluginId) setDetail(null);
      notifyPluginsChanged();
      await fetchPlugins();
    } catch (err) {
      message.error(
        apiErrorMessage(err, t("plugins.dshUninstallFailed"), t),
      );
    }
  };

  const handleToggleEnabled = async (
    row: UnifiedPluginRow,
    enabled: boolean,
  ) => {
    setTogglingId(row.id);
    try {
      const updated = await pluginsApi.setEnabled(row.id, enabled);
      setPlugins((prev) =>
        prev.map((item) =>
          item.id === row.id ? { ...item, ...updated } : item,
        ),
      );
      setDetail((prev) =>
        prev?.id === row.id ? { ...prev, ...updated } : prev,
      );
      message.success(
        enabled ? t("plugins.enabledSuccess") : t("plugins.disabledSuccess"),
      );
      await fetchPlugins();
    } catch (err) {
      message.error(apiErrorMessage(err, t("plugins.enableFailed"), t));
    } finally {
      setTogglingId(null);
    }
  };

  const columns = [
    {
      title: t("plugins.colName"),
      key: "name",
      width: 220,
      ellipsis: true,
      render: (_: unknown, row: UnifiedPluginRow) => (
        <span className={styles.tableNameCell}>
          <PluginIconView icon={row.icon} size={28} />
          <span className={styles.tableNameText}>{row.name || row.id}</span>
        </span>
      ),
    },
    {
      title: t("plugins.colId"),
      dataIndex: "id",
      key: "id",
      width: 160,
      ellipsis: true,
      render: (id: string) => <span className={styles.tableMono}>{id}</span>,
    },
    {
      title: t("plugins.colVersion"),
      dataIndex: "version",
      key: "version",
      width: 96,
      render: (version: string | undefined) => (
        <span className={styles.tableCellSingle}>{version || "—"}</span>
      ),
    },
    {
      title: t("plugins.colSource"),
      key: "source",
      width: 92,
      render: (_: unknown, row: UnifiedPluginRow) => sourceTag(row, t),
    },
    {
      title: t("plugins.colKind"),
      dataIndex: "kind",
      key: "kind",
      width: 100,
      render: (kind: string | undefined) => <Tag>{kind || "—"}</Tag>,
    },
    {
      title: t("plugins.colGroup"),
      dataIndex: "group",
      key: "group",
      width: 100,
      render: (group: string | null | undefined) =>
        group ? <PluginGroupTag group={group} /> : "—",
    },
    {
      title: t("plugins.colStatus"),
      key: "status",
      width: 110,
      render: (_: unknown, row: UnifiedPluginRow) => rowStatusTag(row, t),
    },
    {
      title: t("plugins.colEnabled"),
      key: "enabled",
      width: 88,
      render: (_: unknown, row: UnifiedPluginRow) => (
        <EnabledControl
          row={row}
          t={t}
          togglingId={togglingId}
          onToggle={(target, checked) =>
            void handleToggleEnabled(target, checked)
          }
        />
      ),
    },
    {
      title: t("plugins.colActions"),
      key: "actions",
      width: 128,
      render: (_: unknown, row: UnifiedPluginRow) => (
        <div className={styles.tableActions}>
          <Button type="link" size="small" onClick={() => setDetail(row)}>
            {t("plugins.viewDetails")}
          </Button>
          {row.source === "dsh" ? (
            <Popconfirm
              title={t("plugins.dshUninstallConfirm", { id: row.id })}
              onConfirm={() => void handleUninstallDsh(row.id)}
            >
              <Button
                type="text"
                danger
                size="small"
                className={styles.iconBtn}
                icon={<Trash2 size={15} />}
                aria-label={t("plugins.uninstall")}
              />
            </Popconfirm>
          ) : (
            <Popconfirm
              title={t("plugins.uninstallConfirm", { id: row.id })}
              onConfirm={() => void handleUninstall(row.id)}
            >
              <Button
                type="text"
                danger
                size="small"
                className={styles.iconBtn}
                icon={<Trash2 size={15} />}
                aria-label={t("plugins.uninstall")}
              />
            </Popconfirm>
          )}
        </div>
      ),
    },
  ];

  return (
    <div className={styles.panel}>
      <Collapse
        className={styles.guide}
        items={[
          {
            key: "guide",
            label: (
              <span className={styles.guideLabel}>
                <BookOpen size={15} />
                {t("plugins.guideTitle")}
              </span>
            ),
            children: (
              <div className={styles.guideBody}>
                <div className={styles.guideSection}>
                  <Text strong>{t("plugins.guideDevelopTitle")}</Text>
                  <Paragraph className={styles.guideText}>
                    {t("plugins.guideDevelopBody")}
                  </Paragraph>
                </div>
                <div className={styles.guideSection}>
                  <Text strong>{t("plugins.guidePackageTitle")}</Text>
                  <Paragraph className={styles.guideText}>
                    {t("plugins.guidePackageBody")}
                  </Paragraph>
                </div>
                <div className={styles.guideSection}>
                  <Text strong>{t("plugins.guideImportTitle")}</Text>
                  <Paragraph className={styles.guideText}>
                    {t("plugins.guideImportBody")}
                  </Paragraph>
                </div>
                <div className={styles.guideSection}>
                  <Text strong>{t("plugins.guideExampleTitle")}</Text>
                  <pre className={styles.codeBlock}>
                    {t("plugins.guideExampleYaml")}
                  </pre>
                </div>
              </div>
            ),
          },
        ]}
      />

      <Alert
        type="info"
        showIcon
        style={{ marginBottom: 12 }}
        message={t("plugins.uiTrustTitle")}
        description={t("plugins.uiTrustNotice")}
      />

      <div className={styles.toolbar}>
        <div className={styles.toolbarLeft}>
          <span className={styles.toolbarCount}>
            {t("plugins.totalPlugins", { count: plugins.length })}
          </span>
        </div>
        <div className={styles.toolbarRight}>
          <Segmented
            size="small"
            value={viewMode}
            onChange={(v) => setViewMode(v as "card" | "table")}
            options={[
              {
                value: "card",
                label: (
                  <span className={styles.viewModeLabel}>
                    <LayoutGrid size={14} />
                    {t("plugins.viewCard")}
                  </span>
                ),
              },
              {
                value: "table",
                label: (
                  <span className={styles.viewModeLabel}>
                    <List size={14} />
                    {t("plugins.viewTable")}
                  </span>
                ),
              },
            ]}
          />
          <Checkbox
            checked={overwrite}
            onChange={(e) => setOverwrite(e.target.checked)}
          >
            {t("plugins.overwriteInstall")}
          </Checkbox>
          <Button loading={reloading} onClick={() => void handleReload()}>
            {t("plugins.reload")}
          </Button>
          <Button
            icon={<Upload size={16} />}
            loading={uploading}
            onClick={() => fileInputRef.current?.click()}
          >
            {t("plugins.installFromZip")}
          </Button>
          <Button
            type="primary"
            icon={<Plus size={16} />}
            onClick={() => setInstallOpen(true)}
          >
            {t("plugins.install")}
          </Button>
        </div>
      </div>

      {showCardView ? (
        loading ? (
          <div className={styles.loadingSkeleton}>
            <CardSkeleton count={3} />
          </div>
        ) : plugins.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description={
              <div className={styles.emptyWithAction}>
                <div>{t("plugins.empty")}</div>
                <div className={styles.emptyHint}>{t("plugins.emptyHint")}</div>
                <Button
                  type="primary"
                  icon={<Store size={16} />}
                  onClick={() =>
                    setSearchParams({ tab: "market" }, { replace: true })
                  }
                >
                  {t("plugins.goToMarket")}
                </Button>
              </div>
            }
          />
        ) : (
          <div className={styles.cardGrid}>
            {plugins.map((row) => {
              const enabled = row.enabled !== false;
              return (
                <article
                  key={row.id}
                  className={cx(styles.card, !enabled && styles.cardDisabled)}
                >
                  <div className={styles.cardBody}>
                    <div className={styles.cardTop}>
                      <PluginIconView
                        icon={row.icon}
                        size={32}
                        className={styles.cardIcon}
                      />
                      <div className={styles.cardTitleCol}>
                        <h3 className={styles.cardName}>
                          {row.name || row.id}
                        </h3>
                        <PluginCardMeta
                          kind={row.kind}
                          group={row.group}
                          version={row.version}
                          trailing={
                            <>
                              {sourceTag(row, t)}
                              {rowStatusTag(row, t)}
                            </>
                          }
                        />
                      </div>
                    </div>
                    <p className={styles.cardDesc}>
                      {row.source === "dsh"
                        ? row.reason ||
                          row.description ||
                          t("plugins.noDescription")
                        : row.error ||
                          row.description ||
                          t("plugins.noDescription")}
                    </p>
                    {happyclawSurfacesNotice(row, t)}
                  </div>
                  <div className={styles.cardFooter}>
                    <button
                      type="button"
                      className={styles.detailLink}
                      onClick={() => setDetail(row)}
                    >
                      {t("plugins.viewDetails")}
                    </button>
                    <span className={styles.cardFooterSpacer} />
                    <EnabledControl
                      row={row}
                      t={t}
                      togglingId={togglingId}
                      onToggle={(target, checked) =>
                        void handleToggleEnabled(target, checked)
                      }
                    />
                    {row.source === "dsh" ? (
                      <Popconfirm
                        title={t("plugins.dshUninstallConfirm", { id: row.id })}
                        onConfirm={() => void handleUninstallDsh(row.id)}
                      >
                        <Button
                          type="text"
                          danger
                          size="small"
                          className={styles.iconBtn}
                          icon={<Trash2 size={15} />}
                          aria-label={t("plugins.uninstall")}
                        />
                      </Popconfirm>
                    ) : (
                      <Popconfirm
                        title={t("plugins.uninstallConfirm", { id: row.id })}
                        onConfirm={() => void handleUninstall(row.id)}
                      >
                        <Button
                          type="text"
                          danger
                          size="small"
                          className={styles.iconBtn}
                          icon={<Trash2 size={15} />}
                          aria-label={t("plugins.uninstall")}
                        />
                      </Popconfirm>
                    )}
                  </div>
                </article>
              );
            })}
          </div>
        )
      ) : (
        <ResizableTable
          storageKey="admin-plugins"
          className={styles.table}
          rowKey="id"
          loading={loading}
          columns={columns}
          dataSource={plugins}
          pagination={false}
          scroll={{ x: 960 }}
          locale={{
            emptyText: (
              <Empty
                image={Empty.PRESENTED_IMAGE_SIMPLE}
                description={
                  <div className={styles.emptyWithAction}>
                    <div>{t("plugins.empty")}</div>
                    <div className={styles.emptyHint}>
                      {t("plugins.emptyHint")}
                    </div>
                    <Button
                      type="primary"
                      icon={<Store size={16} />}
                      onClick={() =>
                        setSearchParams({ tab: "market" }, { replace: true })
                      }
                    >
                      {t("plugins.goToMarket")}
                    </Button>
                  </div>
                }
              />
            ),
          }}
        />
      )}

      <Drawer
        title={
          detail ? (
            <div className={styles.drawerTitleBar}>
              <PluginIconView icon={detail.icon} size={32} />
              <div className={styles.drawerTitleMeta}>
                <div className={styles.drawerTitleText}>
                  {detail.name || detail.id}
                </div>
                <div className={styles.drawerTitleId}>{detail.id}</div>
              </div>
            </div>
          ) : (
            t("plugins.detailTitle")
          )
        }
        open={!!detail}
        onClose={() => setDetail(null)}
        width={500}
        destroyOnHidden
        styles={{ body: { paddingTop: 12, paddingBottom: 24 } }}
      >
        {detail ? (
          <div className={styles.drawerContent}>
            {detail.source === "dsh" &&
            (detail.reason || detail.reason_code) ? (
              <Alert
                type={detail.state === "broken" ? "error" : "warning"}
                showIcon
                message={detail.reason || detail.reason_code}
                className={styles.drawerAlert}
              />
            ) : detail.error ? (
              <Alert
                type="error"
                showIcon
                message={detail.error}
                className={styles.drawerAlert}
              />
            ) : null}

            <p className={styles.drawerDesc}>
              {detail.description || t("plugins.noDescription")}
            </p>

            <PluginCardMeta
              kind={detail.kind}
              group={detail.group}
              version={detail.version}
              trailing={
                <>
                  {sourceTag(detail, t)}
                  {rowStatusTag(detail, t)}
                  {detail.source !== "dsh" && detail.ui?.entry ? (
                    <Tag color="blue" bordered={false}>
                      {t("plugins.hasUi")}
                    </Tag>
                  ) : null}
                </>
              }
            />
            {detail.source === "dsh" ? (
              <div className={styles.dshNoSurfaceNote}>
                {t("plugins.uiNoSurfaceHint")}
              </div>
            ) : null}

            <div className={styles.drawerEnableRow}>
              <div className={styles.drawerEnableText}>
                <span className={styles.drawerEnableLabel}>
                  {t("plugins.colEnabled")}
                </span>
                <span className={styles.drawerEnableHint}>
                  {detail.source === "dsh"
                    ? t("plugins.dshRuntimeControlled")
                    : t("plugins.detailEnableHint")}
                </span>
              </div>
              <EnabledControl
                row={detail}
                t={t}
                togglingId={togglingId}
                onToggle={(target, checked) =>
                  void handleToggleEnabled(target, checked)
                }
              />
            </div>

            <section className={styles.drawerSection}>
              <h4 className={styles.drawerSectionTitle}>
                {t("plugins.detailInfo")}
              </h4>
              <div className={styles.detailList}>
                <div className={styles.detailRow}>
                  <span className={styles.detailLabel}>
                    {t("plugins.colSource")}
                  </span>
                  <span className={styles.detailValue}>
                    {sourceTag(detail, t)}
                  </span>
                </div>
                <div className={styles.detailRow}>
                  <span className={styles.detailLabel}>
                    {t("plugins.colPath")}
                  </span>
                  <span className={cx(styles.detailValue, styles.detailMono)}>
                    {detail.path || detail.install_dir || "—"}
                  </span>
                </div>
                {detail.source === "dsh" ? (
                  <div className={styles.detailRow}>
                    <span className={styles.detailLabel}>
                      {t("plugins.dshSourceUrlLabel")}
                    </span>
                    <span className={cx(styles.detailValue, styles.detailMono)}>
                      {detail.source_url ||
                        t("plugins.dshInstalledLocalSource")}
                    </span>
                  </div>
                ) : (
                  <div className={styles.detailRow}>
                    <span className={styles.detailLabel}>
                      {t("plugins.colUi")}
                    </span>
                    <span className={cx(styles.detailValue, styles.detailMono)}>
                      {detail.ui?.entry || "—"}
                    </span>
                  </div>
                )}
                <div className={styles.detailRow}>
                  <span className={styles.detailLabel}>
                    {t("plugins.colRequires")}
                  </span>
                  <span className={styles.detailValue}>
                    {(detail.requires || []).length > 0 ? (
                      <span className={styles.requiresTags}>
                        {detail.requires!.map((req) => (
                          <Tag key={req}>{req}</Tag>
                        ))}
                      </span>
                    ) : (
                      "—"
                    )}
                  </span>
                </div>
              </div>
            </section>
          </div>
        ) : null}
      </Drawer>

      <Modal
        title={t("plugins.installTitle")}
        open={installOpen}
        onCancel={() => setInstallOpen(false)}
        onOk={() => void handleInstall()}
        confirmLoading={installing}
        okText={t("plugins.install")}
      >
        <Space direction="vertical" style={{ width: "100%" }} size="middle">
          <Alert type="info" showIcon message={t("plugins.installUrlHint")} />
          <Input
            prefix={<Package size={16} />}
            placeholder={t("plugins.installUrlPlaceholder")}
            value={installUrl}
            onChange={(e) => setInstallUrl(e.target.value)}
            onPressEnter={() => void handleInstall()}
          />
        </Space>
      </Modal>

      <input
        ref={fileInputRef}
        type="file"
        accept=".zip,application/zip"
        style={{ display: "none" }}
        onChange={(e) => void handleFileSelected(e)}
      />
    </div>
  );
}
