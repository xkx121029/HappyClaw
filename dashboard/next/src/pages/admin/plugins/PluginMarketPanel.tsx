import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowUpCircle, Check, Download, Puzzle, RefreshCw, Search, Trash2 } from "lucide-react";
import { pluginsApi } from "@/api/resources";
import type { MarketPlugin } from "@/api/types";
import {
  Button,
  ConfirmDialog,
  Empty,
  IconButton,
  Input,
  Skeleton,
  Tag,
  toast,
} from "@/ui";
import { notifyPluginsChanged } from "./pluginsEvents";

const GROUP_ORDER = ["lifestyle", "news", "finance", "media", "fun", "games", "tools", "ops"];

function matches(row: MarketPlugin, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  return [row.plugin_id, row.id, row.name, row.description, row.kind, row.group, row.version]
    .filter(Boolean)
    .join(" ")
    .toLowerCase()
    .includes(q);
}

export function PluginMarketPanel() {
  const { t } = useTranslation();
  const [items, setItems] = useState<MarketPlugin[]>([]);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [keyword, setKeyword] = useState("");
  const [group, setGroup] = useState("all");
  const [busyId, setBusyId] = useState<string | null>(null);
  const [removing, setRemoving] = useState<MarketPlugin | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setItems(await pluginsApi.listMarket());
      setFailed(false);
    } catch (error) {
      console.warn("[plugins] market failed:", error);
      setFailed(true);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const groups = useMemo(() => {
    const present = new Set(items.map((row) => (row.group || "").trim().toLowerCase()).filter(Boolean));
    const ordered = GROUP_ORDER.filter((item) => present.has(item));
    const extra = [...present].filter((item) => !GROUP_ORDER.includes(item)).sort();
    return [
      { value: "all", label: t("plugins.groupAll") },
      ...ordered.map((item) => ({ value: item, label: t(`plugins.groups.${item}`) })),
      ...extra.map((item) => ({ value: item, label: item })),
    ];
  }, [items, t]);

  const filtered = useMemo(() => {
    const byGroup = keyword.trim() || group === "all"
      ? items
      : items.filter((row) => (row.group || "").trim().toLowerCase() === group);
    return byGroup.filter((row) => matches(row, keyword));
  }, [group, items, keyword]);

  const idOf = (row: MarketPlugin) => row.plugin_id || row.id || "";

  const install = async (row: MarketPlugin) => {
    setBusyId(idOf(row));
    try {
      const bundled = row.install_kind === "bundled" || row.source === "bundled";
      if (bundled) await pluginsApi.installBundled(idOf(row), Boolean(row.installed));
      else await pluginsApi.installFromMarket(idOf(row), row.version ?? undefined);
      toast.success(t(row.update_available ? "plugins.marketUpdateSuccess" : "plugins.installSuccess"));
      notifyPluginsChanged();
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.installFailed"));
    } finally {
      setBusyId(null);
    }
  };

  const uninstall = async () => {
    if (!removing) return;
    setBusyId(idOf(removing));
    try {
      await pluginsApi.uninstall(idOf(removing));
      toast.success(t("plugins.marketUninstallSuccess", { name: removing.name || idOf(removing) }));
      setRemoving(null);
      notifyPluginsChanged();
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.marketUninstallFailed"));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div>
      <div className="hc-padmin__notice">
        <b>{t("plugins.uiTrustTitle")}</b>
        {t("plugins.uiTrustNotice")}
      </div>

      <div className="hc-padmin__toolbar">
        <span style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-3)" }}>
          {t("plugins.totalMarket", { count: filtered.length })}
        </span>
        <span className="hc-padmin__spacer" />
        <Input
          size="sm"
          icon={<Search size={13} />}
          value={keyword}
          placeholder={t("plugins.marketSearchPlaceholder")}
          onChange={(event) => setKeyword(event.target.value)}
        />
        <IconButton
          size="sm"
          label={t("plugins.marketRefresh")}
          icon={<RefreshCw size={13} />}
          onClick={() => void load()}
        />
      </div>

      {!keyword.trim() && groups.length > 1 ? (
        <div className="hc-padmin__pillrow">
          {groups.map((option) => (
            <button
              key={option.value}
              type="button"
              className={`hc-padmin__pill${group === option.value ? " hc-padmin__pill--active" : ""}`}
              aria-pressed={group === option.value}
              onClick={() => setGroup(option.value)}
            >
              {option.label}
            </button>
          ))}
        </div>
      ) : null}

      {loading ? (
        <Skeleton height={160} />
      ) : failed ? (
        <Empty
          icon={<Puzzle size={18} />}
          title={t("plugins.marketLoadError")}
          description={t("plugins.marketUnavailable")}
          action={<Button variant="primary" onClick={() => void load()}>{t("common.retry")}</Button>}
        />
      ) : filtered.length === 0 ? (
        <Empty
          icon={<Puzzle size={18} />}
          title={t(items.length === 0 ? "plugins.marketEmpty" : keyword.trim() ? "plugins.marketSearchEmpty" : "plugins.emptyGroup")}
        />
      ) : (
        <div className="hc-padmin__grid">
          {filtered.map((row) => {
            const id = idOf(row);
            const canUpdate = Boolean(row.update_available);
            return (
              <article className="hc-padmin__card" key={id}>
                <div className="hc-padmin__card-head">
                  <span className="hc-empty__icon" style={{ width: 32, height: 32 }}>
                    <Puzzle size={15} />
                  </span>
                  <div className="hc-padmin__card-body">
                    <h3 className="hc-padmin__card-name">{row.name || id}</h3>
                    <div className="hc-padmin__card-meta">
                      {row.install_kind === "bundled" || row.source === "bundled" ? (
                        <Tag>{t("plugins.marketBundled")}</Tag>
                      ) : null}
                      {canUpdate ? <Tag tone="brand">{t("plugins.marketUpdateAvailable")}</Tag> : null}
                      {!canUpdate && row.installed ? <Tag tone="success">{t("plugins.marketInstalled")}</Tag> : null}
                      {row.kind ? <span>{row.kind}</span> : null}
                      {row.group ? <span>{row.group}</span> : null}
                      {row.version ? <span>v{row.version}</span> : null}
                    </div>
                  </div>
                </div>
                <p className="hc-padmin__card-desc">
                  {row.error || row.description || t("plugins.noDescription")}
                </p>
                <div className="hc-padmin__card-foot">
                  <code style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>{id}</code>
                  <span className="hc-padmin__spacer" />
                  {canUpdate ? (
                    <Button size="sm" variant="primary" icon={<ArrowUpCircle size={12} />} loading={busyId === id} onClick={() => void install(row)}>
                      {t("plugins.marketUpdate")}
                    </Button>
                  ) : row.installed ? (
                    <>
                      <Button size="sm" variant="soft" icon={<Check size={12} />} disabled>
                        {t("plugins.marketInstalled")}
                      </Button>
                      <IconButton size="sm" label={t("plugins.marketUninstall")} icon={<Trash2 size={13} />} onClick={() => setRemoving(row)} />
                    </>
                  ) : (
                    <Button size="sm" variant="primary" icon={<Download size={12} />} loading={busyId === id} onClick={() => void install(row)}>
                      {t("plugins.marketInstall")}
                    </Button>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}

      <ConfirmDialog
        open={Boolean(removing)}
        title={t("plugins.marketUninstall")}
        description={t("plugins.marketUninstallConfirm", { name: removing?.name || "" })}
        danger
        busy={busyId !== null}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        onConfirm={() => void uninstall()}
        onCancel={() => setRemoving(null)}
      />
    </div>
  );
}
