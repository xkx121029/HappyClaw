import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Wrench } from "lucide-react";
import { toolsApi } from "@/api/insights";
import { Empty, Skeleton, Switch, Tag, toast } from "@/ui";

interface ToolRow {
  name: string;
  enabled: boolean;
  description?: string;
}

export function ToolsPanel({ agentId }: { agentId: string }) {
  const { t } = useTranslation();
  const [tools, setTools] = useState<ToolRow[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setTools(await toolsApi.list(agentId));
    } finally {
      setLoading(false);
    }
  }, [agentId]);

  useEffect(() => {
    void load();
  }, [load]);

  if (loading) return <Skeleton height={160} />;
  if (tools.length === 0) {
    return <Empty icon={<Wrench size={18} />} title={t("personalization.toolsEmpty")} />;
  }

  return (
    <div className="hc-list">
      {tools.map((tool) => (
        <div className="hc-list-row" key={tool.name}>
          <div className="hc-grow" style={{ minWidth: 0 }}>
            <div className="hc-mono" style={{ fontSize: "var(--hc-fs-xs)" }}>
              {tool.name}
            </div>
            {tool.description ? (
              <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                {tool.description}
              </div>
            ) : null}
          </div>
          <Tag tone={tool.enabled ? "success" : "neutral"}>
            {tool.enabled ? t("common.enabled") : t("common.disabled")}
          </Tag>
          <Switch
            label={tool.name}
            checked={tool.enabled}
            onChange={(checked) => {
              void toolsApi
                .toggle(agentId, tool.name, checked)
                .then(() =>
                  setTools((prev) =>
                    prev.map((row) =>
                      row.name === tool.name ? { ...row, enabled: checked } : row,
                    ),
                  ),
                )
                .catch((error: unknown) =>
                  toast.error(error instanceof Error ? error.message : t("errors.saveFailed")),
                );
            }}
          />
        </div>
      ))}
    </div>
  );
}
