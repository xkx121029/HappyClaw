import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, Plus, RefreshCw, Search, Trash2, UploadCloud, Wrench } from "lucide-react";
import { pluginsApi } from "@/api/resources";
import type {
  DshDependencyReport,
  DshInstallProgress,
  DshInstallResult,
  DshMarketEntry,
  DshMarketView,
  DshStatusView,
} from "@/api/types";
import {
  Button,
  ConfirmDialog,
  Empty,
  IconButton,
  Input,
  Progress,
  Select,
  Skeleton,
  Tag,
  toast,
  Tooltip,
  type Tone,
} from "@/ui";
import { notifyPluginsChanged } from "./pluginsEvents";

const PAGE_SIZE = 24;
const POLL_MS = 700;

type Outcome =
  | { kind: "installed"; name: string; version: string }
  | { kind: "not_ready"; name: string; reason: string; code: string | null }
  | { kind: "deps_failed"; name: string; reason: string; code: string | null; missing: string[]; cause: DshDependencyReport["cause"] }
  | { kind: "failed"; name: string; reason: string; code: string | null };

function runtimeTone(status: string): Tone {
  if (status === "visible") return "success";
  if (status === "broken") return "danger";
  if (status === "missing") return "neutral";
  return "warning";
}

function runtimeLabel(status: string, t: (key: string) => string): string {
  if (status === "visible") return t("plugins.dsh.runtimeVisible");
  if (status === "broken") return t("plugins.dsh.runtimeBroken");
  if (status === "missing") return t("plugins.dsh.runtimeMissing");
  return t("plugins.dsh.runtimeNotVisible");
}

function sourceTone(status: string): Tone {
  if (status === "ok") return "success";
  if (status === "stale" || status === "slow") return "warning";
  if (status === "error") return "danger";
  return "neutral";
}

export function DshMarketPanel() {
  const { t } = useTranslation();
  const [view, setView] = useState<DshMarketView | null>(null);
  const [status, setStatus] = useState<DshStatusView | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [failed, setFailed] = useState(false);
  const [sourceDraft, setSourceDraft] = useState("");
  const [queryDraft, setQueryDraft] = useState("");
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(1);
  const [selected, setSelected] = useState<Record<string, string>>({});
  const [busyId, setBusyId] = useState<string | null>(null);
  const [progress, setProgress] = useState<DshInstallProgress | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [removingSource, setRemovingSource] = useState<string | null>(null);
  const [removingEntry, setRemovingEntry] = useState<DshMarketEntry | null>(null);
  const pollRef = useRef<number | null>(null);

  const stopPolling = useCallback(() => {
    if (pollRef.current !== null) {
      window.clearInterval(pollRef.current);
      pollRef.current = null;
    }
  }, []);

  useEffect(() => stopPolling, [stopPolling]);

  const loadMarket = useCallback(async (force = false) => {
    if (force) setRefreshing(true);
    else setLoading(true);
    try {
      const params = { q: query, page, pageSize: PAGE_SIZE };
      setView(force ? await pluginsApi.refreshDshMarket(params) : await pluginsApi.listDshMarket(params));
      setFailed(false);
    } catch (error) {
      console.warn("[plugins] dsh market failed:", error);
      setFailed(true);
    } finally {
      setLoading(false);
      setRefreshing(false);
    }
  }, [page, query]);

  const loadStatus = useCallback(async (probe = false) => {
    try {
      setStatus(await pluginsApi.dshStatus(probe));
      if (probe) toast.success(t("common.success"));
    } catch (error) {
      if (probe) toast.error(error instanceof Error ? error.message : t("plugins.dsh.statusFailed"));
    }
  }, [t]);

  useEffect(() => { void loadMarket(); }, [loadMarket]);
  useEffect(() => { void loadStatus(); }, [loadStatus]);

  const startPolling = useCallback((pluginId: string) => {
    stopPolling();
    const poll = async () => {
      try {
        const result = await pluginsApi.dshInstallProgress(pluginId);
        setProgress(result.progress);
      } catch {
        /* progress is advisory */
      }
    };
    void poll();
    pollRef.current = window.setInterval(() => void poll(), POLL_MS);
  }, [stopPolling]);

  const addSource = async () => {
    const url = sourceDraft.trim();
    if (!url) return;
    try {
      await pluginsApi.addDshSource(url);
      setSourceDraft("");
      await loadMarket(true);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.dsh.addSourceFailed"));
    }
  };

  const removeSource = async () => {
    if (!removingSource) return;
    try {
      await pluginsApi.removeDshSource(removingSource);
      setRemovingSource(null);
      await loadMarket(true);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.dsh.removeSourceFailed"));
    }
  };

  const versionFor = (row: DshMarketEntry): string =>
    selected[row.plugin_id] || row.installed_version || row.recommended_version || row.versions[0] || "";

  const record = (row: DshMarketEntry, result: DshInstallResult, action: "install" | "upgrade") => {
    const name = row.name || row.plugin_id;
    if (result.status.includes("dependency_failed")) {
      const dependency = result.dependency;
      setOutcome({
        kind: "deps_failed",
        name,
        reason: dependency?.message || result.runtime.reason,
        code: dependency?.code ?? "DSH_DEP_INSTALL_FAILED",
        missing: dependency?.missing ?? [],
        cause: dependency?.cause ?? "unknown",
      });
      toast.warning(t("plugins.dsh.dependencyFailed"));
    } else if (result.runtime.status === "visible") {
      setOutcome({ kind: "installed", name, version: result.version });
      toast.success(t(action === "upgrade" ? "plugins.dsh.upgradeSuccess" : "plugins.dsh.installSuccess"));
    } else {
      setOutcome({
        kind: "not_ready",
        name,
        reason: result.runtime.reason || result.runtime.notes.join("; "),
        code: result.runtime.error_code,
      });
      toast.warning(t("plugins.dsh.installedNotReady"));
    }
    notifyPluginsChanged();
  };

  const install = async (row: DshMarketEntry, force = false) => {
    setBusyId(row.plugin_id);
    setOutcome(null);
    setProgress(null);
    startPolling(row.plugin_id);
    try {
      const version = force ? row.installed_version || versionFor(row) : versionFor(row);
      record(row, await pluginsApi.installDsh(row.plugin_id, version, force), "install");
      await loadMarket();
      await loadStatus();
    } catch (error) {
      setOutcome({
        kind: "failed",
        name: row.name || row.plugin_id,
        reason: error instanceof Error ? error.message : t("plugins.installFailed"),
        code: null,
      });
      toast.error(error instanceof Error ? error.message : t("plugins.installFailed"));
    } finally {
      stopPolling();
      setBusyId(null);
    }
  };

  const upgrade = async (row: DshMarketEntry) => {
    setBusyId(row.plugin_id);
    setOutcome(null);
    setProgress(null);
    startPolling(row.plugin_id);
    try {
      record(row, await pluginsApi.upgradeDsh(row.plugin_id, versionFor(row)), "upgrade");
      await loadMarket();
      await loadStatus();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.installFailed"));
    } finally {
      stopPolling();
      setBusyId(null);
    }
  };

  const uninstall = async () => {
    if (!removingEntry) return;
    const row = removingEntry;
    setBusyId(row.plugin_id);
    try {
      const result = await pluginsApi.uninstallDsh(row.plugin_id, row.installed_version ?? undefined);
      toast[result.cleaned ? "success" : "info"](
        result.cleaned
          ? t("plugins.dsh.cleanupDone")
          : t("plugins.dsh.cleanupPartial", {
              version: result.version,
              versions: result.remaining_versions.join(", "),
            }),
      );
      setRemovingEntry(null);
      notifyPluginsChanged();
      await loadMarket();
      await loadStatus();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("plugins.uninstallFailed"));
    } finally {
      setBusyId(null);
    }
  };

  const sources = useMemo(() => view?.sources ?? [], [view]);
  const totalPages = Math.max(1, view?.total_pages ?? 1);

  return (
    <div>
      <div className="hc-padmin__toolbar">
        <div>
          <h3 style={{ margin: 0 }}>{t("plugins.dsh.title")}</h3>
          <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>
            {t("plugins.dsh.subtitle")}
          </span>
        </div>
        <span className="hc-padmin__spacer" />
        {sources.length > 0 ? (
          <span style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-3)" }}>
            {t("plugins.dsh.sourceCount", { count: sources.length })}
          </span>
        ) : null}
        <Button size="sm" variant="secondary" icon={<RefreshCw size={12} />} loading={refreshing} onClick={() => void loadMarket(true)}>
          {t("plugins.dsh.refresh")}
        </Button>
      </div>

      {status ? (
        <div className="hc-padmin__monitor">
          <Tag tone={status.runtime.ready ? "success" : "neutral"}>
            {t(status.runtime.ready ? "plugins.dsh.runtimeReady" : "plugins.dsh.runtimeNotReady")}
          </Tag>
          {status.runtime.reason_code ? (
            <span title={status.runtime.reason}>
              {status.runtime.reason_code} · {status.runtime.reason}
            </span>
          ) : null}
          {status.stages.some((stage) => stage.effective) ? (
            <span>
              {t("plugins.dsh.stagesLabel")}: {status.stages.filter((stage) => stage.effective).map((stage) => stage.name).join(" · ")}
            </span>
          ) : null}
          <span className="hc-padmin__spacer" />
          <Button size="sm" variant="ghost" onClick={() => void loadStatus(true)}>
            {t("plugins.dsh.probe")}
          </Button>
        </div>
      ) : null}

      {busyId && progress ? (
        <div style={{ marginBottom: "var(--hc-sp-md)" }}>
          <Progress value={Math.round((progress.progress || 0) * 100)} />
          <div className="hc-padmin__card-meta">
            {t(`plugins.dsh.phase.${progress.phase}`, { defaultValue: progress.message })}
            {progress.detail ? <span title={progress.detail}>{progress.detail}</span> : null}
          </div>
        </div>
      ) : null}

      {status?.last_failure ? (
        <div className="hc-padmin__notice">
          {t("plugins.dsh.lastFailure")} · {t(status.last_failure.kind === "execute" ? "plugins.dsh.failureExecute" : "plugins.dsh.failureLoad")} · {status.last_failure.code}
          {" — "}
          {status.last_failure.plugin_id}: {status.last_failure.reason}
        </div>
      ) : null}

      <div className="hc-padmin__toolbar">
        <Input
          size="sm"
          value={sourceDraft}
          icon={<Plus size={13} />}
          placeholder={t("plugins.dsh.sourcePlaceholder")}
          onChange={(event) => setSourceDraft(event.target.value)}
          onKeyDown={(event) => { if (event.key === "Enter") void addSource(); }}
        />
        <Button size="sm" variant="primary" loading={busyId === "@source"} disabled={!sourceDraft.trim()} onClick={() => void addSource()}>
          {t("plugins.dsh.addSource")}
        </Button>
      </div>

      {loading && !view ? (
        <Skeleton height={160} />
      ) : failed && !view ? (
        <Empty icon={<Download size={18} />} title={t("plugins.dsh.loadFailed")} action={<Button variant="primary" onClick={() => void loadMarket(true)}>{t("common.retry")}</Button>} />
      ) : sources.length === 0 ? (
        <Empty icon={<Download size={18} />} title={t("plugins.dsh.emptyTitle")} description={t("plugins.dsh.emptyHint")} />
      ) : (
        <>
          <div style={{ marginBottom: "var(--hc-sp-md)" }}>
            {sources.map((source) => (
              <div className="hc-padmin__source" key={source.url}>
                <span className="hc-padmin__source-url" title={source.url}>{source.url}</span>
                <Tag tone={sourceTone(source.status)}>
                  {t(`plugins.dsh.source${source.status.charAt(0).toUpperCase()}${source.status.slice(1)}` as "plugins.dsh.sourceOk")}
                </Tag>
                {source.builtin ? <Tag>{t("plugins.dsh.builtin")}</Tag> : null}
                <span>{t("plugins.dsh.entryCount", { count: source.entry_count })}</span>
                <span className="hc-padmin__spacer" />
                <IconButton size="sm" label={t("plugins.dsh.remove")} icon={<Trash2 size={13} />} onClick={() => setRemovingSource(source.url)} />
              </div>
            ))}
          </div>

          <div className="hc-padmin__toolbar">
            <Input
              size="sm"
              value={queryDraft}
              icon={<Search size={13} />}
              placeholder={t("plugins.dsh.searchPlaceholder")}
              onChange={(event) => setQueryDraft(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  setQuery(queryDraft.trim());
                  setPage(1);
                }
              }}
            />
            <Button size="sm" variant="secondary" onClick={() => { setQuery(queryDraft.trim()); setPage(1); }}>
              {t("common.search")}
            </Button>
            <span style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-3)" }}>
              {t("plugins.dsh.resultCount", { count: view?.total ?? 0 })}
            </span>
          </div>

          {outcome ? (
            <div className="hc-padmin__notice">
              {outcome.kind === "installed"
                ? t("plugins.dsh.loadInstalled", { name: outcome.name, version: outcome.version })
                : `${t(outcome.kind === "deps_failed" ? "plugins.dsh.loadDepsFailed" : outcome.kind === "not_ready" ? "plugins.dsh.loadNotReady" : "plugins.dsh.loadFailed")} · ${outcome.code ?? "UNKNOWN"} — ${outcome.name}: ${outcome.reason}`}
              {outcome.kind === "deps_failed" && outcome.missing.length > 0
                ? ` · ${t("plugins.dsh.missingPackages", { packages: outcome.missing.join(", ") })}`
                : ""}
            </div>
          ) : null}

          {(view?.entries.length ?? 0) === 0 ? (
            <Empty icon={<Download size={18} />} title={t(query ? "plugins.dsh.searchEmpty" : "plugins.dsh.emptyTitle")} />
          ) : (
            <div className="hc-padmin__grid">
              {(view?.entries ?? []).map((row) => {
                const selectedVersion = versionFor(row);
                const canUpgrade = row.installed && selectedVersion !== row.installed_version;
                return (
                  <article className="hc-padmin__card" key={row.plugin_id}>
                    <div className="hc-padmin__card-head">
                      <span className="hc-empty__icon" style={{ width: 32, height: 32 }}>
                        <Download size={15} />
                      </span>
                      <div className="hc-padmin__card-body">
                        <h3 className="hc-padmin__card-name">{row.name || row.plugin_id}</h3>
                        <div className="hc-padmin__card-meta">
                          <Tag>DSH</Tag>
                          <Tooltip label={row.runtime.surface_reason || t("plugins.uiNoSurfaceHint")}>
                            <Tag>{t("plugins.uiNoSurface")}</Tag>
                          </Tooltip>
                          {row.installed ? (
                            <Tag tone={runtimeTone(row.runtime.status)}>{runtimeLabel(row.runtime.status, t)}</Tag>
                          ) : (
                            <Tag>{t("plugins.dsh.notInstalled")}</Tag>
                          )}
                          {row.update_available ? <Tag tone="brand">{t("plugins.marketUpdateAvailable")}</Tag> : null}
                        </div>
                      </div>
                    </div>
                    <p className="hc-padmin__card-desc">{row.description || t("plugins.dsh.noDescription")}</p>
                    {row.source_url ? (
                      <div className="hc-padmin__card-meta" title={row.source_url}>
                        {t("plugins.dsh.sourceLabel")}: {row.source_url}
                      </div>
                    ) : null}
                    {row.installed && row.runtime.status !== "visible" ? (
                      <div className="hc-padmin__surfaces">
                        {row.runtime.error_code ? t("plugins.dsh.errorCode", { code: row.runtime.error_code }) : t("plugins.dsh.runtimeNotVisible")}
                        {" — "}{row.runtime.reason}
                      </div>
                    ) : null}
                    <div className="hc-padmin__version">
                      <span>{t("plugins.dsh.versionLabel")}</span>
                      <Select
                        size="sm"
                        value={selectedVersion}
                        options={(row.versions ?? []).map((version) => ({
                          value: version,
                          label: version === row.recommended_version
                            ? `${version} · ${t("plugins.dsh.recommended")}`
                            : version,
                        }))}
                        onChange={(event) => setSelected((prev) => ({ ...prev, [row.plugin_id]: event.target.value }))}
                      />
                      {row.installed ? <span>{t("plugins.dsh.installed", { version: row.installed_version || "" })}</span> : null}
                    </div>
                    <div className="hc-padmin__card-foot">
                      <code style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-3)" }}>{row.plugin_id}</code>
                      <span className="hc-padmin__spacer" />
                      {row.installed ? (
                        <>
                          {row.runtime.status !== "visible" ? (
                            <Button size="sm" variant="secondary" icon={<Wrench size={12} />} loading={busyId === row.plugin_id} onClick={() => void install(row, true)}>
                              {t("plugins.dsh.repair")}
                            </Button>
                          ) : null}
                          <Button size="sm" variant="danger" loading={busyId === row.plugin_id} onClick={() => setRemovingEntry(row)}>
                            {t("plugins.dsh.uninstall")}
                          </Button>
                          <Button size="sm" variant="primary" icon={<UploadCloud size={12} />} disabled={!canUpgrade} loading={busyId === row.plugin_id} onClick={() => void upgrade(row)}>
                            {t("plugins.dsh.upgrade")}
                          </Button>
                        </>
                      ) : (
                        <Button size="sm" variant="primary" icon={<Download size={12} />} loading={busyId === row.plugin_id} onClick={() => void install(row)}>
                          {t("plugins.dsh.loadNow")}
                        </Button>
                      )}
                    </div>
                  </article>
                );
              })}
            </div>
          )}

          {totalPages > 1 ? (
            <div className="hc-padmin__toolbar" style={{ justifyContent: "center" }}>
              <Button size="sm" variant="secondary" disabled={page <= 1} onClick={() => setPage((prev) => Math.max(1, prev - 1))}>
                {t("common.back")}
              </Button>
              <span style={{ fontSize: "var(--hc-fs-xs)", color: "var(--hc-text-3)" }}>{page} / {totalPages}</span>
              <Button size="sm" variant="secondary" disabled={page >= totalPages} onClick={() => setPage((prev) => Math.min(totalPages, prev + 1))}>
                {t("common.next")}
              </Button>
            </div>
          ) : null}
        </>
      )}

      <ConfirmDialog
        open={Boolean(removingSource)}
        title={t("plugins.dsh.remove")}
        description={t("plugins.dsh.removeConfirm")}
        confirmText={t("common.confirm")}
        cancelText={t("plugins.dsh.cancel")}
        danger
        onConfirm={() => void removeSource()}
        onCancel={() => setRemovingSource(null)}
      />
      <ConfirmDialog
        open={Boolean(removingEntry)}
        title={t("plugins.dsh.uninstall")}
        description={t("plugins.dsh.uninstallConfirm", {
          name: removingEntry?.name || "",
          version: removingEntry?.installed_version || "",
        })}
        confirmText={t("plugins.dsh.uninstall")}
        cancelText={t("plugins.dsh.cancel")}
        danger
        busy={busyId !== null}
        onConfirm={() => void uninstall()}
        onCancel={() => setRemovingEntry(null)}
      />
    </div>
  );
}
