import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Bot, Plus, Search } from "lucide-react";
import { subagentsApi } from "@/api/insights";
import { Button, Empty, Input, Skeleton, Tag, toast } from "@/ui";

interface CatalogRow {
  slug: string;
  name: string;
  description?: string;
  division?: string;
}

export function SubagentsPanel({ agentId }: { agentId: string }) {
  const { t } = useTranslation();
  const [installed, setInstalled] = useState<Array<{ slug: string; name: string }>>([]);
  const [catalog, setCatalog] = useState<CatalogRow[]>([]);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [mine, all] = await Promise.all([
        subagentsApi.list(agentId),
        subagentsApi.catalog().catch(() => []),
      ]);
      setInstalled(mine);
      setCatalog(all);
    } finally {
      setLoading(false);
    }
  }, [agentId]);

  useEffect(() => {
    void load();
  }, [load]);

  const installedSlugs = useMemo(
    () => new Set(installed.map((row) => row.slug)),
    [installed],
  );

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (!needle) return catalog;
    return catalog.filter(
      (row) =>
        row.slug.toLowerCase().includes(needle) ||
        row.name.toLowerCase().includes(needle) ||
        (row.description ?? "").toLowerCase().includes(needle),
    );
  }, [catalog, query]);

  if (loading) return <Skeleton height={200} />;

  return (
    <div className="hc-stack">
      <div>
        <div className="hc-section-title">{t("personalization.installedSubagents")}</div>
        {installed.length === 0 ? (
          <Empty icon={<Bot size={18} />} title={t("personalization.subagentsEmpty")} />
        ) : (
          <div className="hc-list">
            {installed.map((row) => (
              <div className="hc-list-row" key={row.slug}>
                <Bot size={14} style={{ color: "var(--hc-text-4)" }} />
                <div className="hc-grow">
                  <div>{row.name || row.slug}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {row.slug}
                  </div>
                </div>
                <Tag tone="success">{t("common.enabled")}</Tag>
              </div>
            ))}
          </div>
        )}
      </div>

      <div>
        <div className="hc-row-between" style={{ marginBottom: 8 }}>
          <span className="hc-section-title">{t("personalization.subagentCatalog")}</span>
          <Input
            size="sm"
            value={query}
            placeholder={t("common.search")}
            aria-label={t("common.search")}
            icon={<Search size={13} />}
            onChange={(event) => setQuery(event.target.value)}
            style={{ maxWidth: 220 }}
          />
        </div>
        {filtered.length === 0 ? (
          <Empty title={t("common.noResult")} />
        ) : (
          <div className="hc-list">
            {filtered.slice(0, 60).map((row) => (
              <div className="hc-list-row" key={row.slug}>
                <div className="hc-grow" style={{ minWidth: 0 }}>
                  <div>{row.name}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {row.division ? `${row.division} · ` : ""}
                    {row.description}
                  </div>
                </div>
                {installedSlugs.has(row.slug) ? (
                  <Tag tone="success">{t("common.installed")}</Tag>
                ) : (
                  <Button
                    size="sm"
                    variant="soft"
                    icon={<Plus size={12} />}
                    loading={busy === row.slug}
                    onClick={() => {
                      setBusy(row.slug);
                      void subagentsApi
                        .install(agentId, row.slug)
                        .then(() => load())
                        .catch((error: unknown) =>
                          toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                        )
                        .finally(() => setBusy(null));
                    }}
                  >
                    {t("common.install")}
                  </Button>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
