import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Notebook, Search } from "lucide-react";
import { memoryApi, type MemoryCounts } from "@/api/insights";
import { Button, Empty, Input, Skeleton, Tag } from "@/ui";
import { formatRelative } from "@/lib/format";

export function MemoryPanel({ agentId }: { agentId: string }) {
  const { t } = useTranslation();
  const [counts, setCounts] = useState<MemoryCounts | null>(null);
  const [atoms, setAtoms] = useState<Array<Record<string, unknown>>>([]);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);

  const load = useCallback(
    async (search?: string) => {
      setLoading(true);
      try {
        const [stats, list] = await Promise.all([
          memoryApi.counts(agentId).catch(() => null),
          memoryApi
            .atoms(agentId, search ? { query: search } : {})
            .catch(() => ({ items: [] })),
        ]);
        setCounts(stats);
        setAtoms(list.items ?? []);
      } finally {
        setLoading(false);
      }
    },
    [agentId],
  );

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className="hc-stack">
      <div className="hc-grid hc-grid--4">
        {(
          [
            ["atoms", counts?.atoms],
            ["entities", counts?.entities],
            ["episodes", counts?.episodes],
            ["candidates", counts?.candidates_pending],
          ] as const
        ).map(([key, value]) => (
          <div className="hc-card hc-card--pad" key={key}>
            <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>{key}</div>
            <div style={{ fontSize: "var(--hc-fs-xl)", fontWeight: "var(--hc-fw-semibold)" }}>
              {value ?? 0}
            </div>
          </div>
        ))}
      </div>

      <div className="hc-row">
        <Input
          size="sm"
          value={query}
          placeholder={t("common.search")}
          aria-label={t("common.search")}
          icon={<Search size={13} />}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void load(query.trim() || undefined);
          }}
        />
        <Button size="sm" variant="secondary" onClick={() => void load(query.trim() || undefined)}>
          {t("common.search")}
        </Button>
      </div>

      {loading ? (
        <Skeleton height={140} />
      ) : atoms.length === 0 ? (
        <Empty icon={<Notebook size={18} />} title={t("personalization.memoryEmpty")} />
      ) : (
        <div className="hc-list">
          {atoms.map((atom, index) => (
            <div className="hc-list-row" key={String(atom.atom_id ?? atom.id ?? index)}>
              <div className="hc-grow" style={{ minWidth: 0 }}>
                <div className="hc-truncate">
                  {String(atom.text ?? atom.content ?? atom.summary ?? atom.atom_id ?? index)}
                </div>
                <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                  {String(atom.kind ?? atom.candidate_type ?? "atom")} ·{" "}
                  {formatRelative(
                    (atom.created_at as number | undefined) ??
                      (atom.occurred_at as number | undefined),
                  )}
                </div>
              </div>
              {atom.importance ? <Tag tone="info">{String(atom.importance)}</Tag> : null}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
