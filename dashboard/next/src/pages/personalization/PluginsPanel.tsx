import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Puzzle } from "lucide-react";
import { agentPluginsApi, type AgentPluginTool } from "@/api/resources";
import { Empty, Skeleton, Switch, Tag, toast } from "@/ui";
import { PluginSurfaceSlot } from "@/plugins/surfaces";

export function PluginsPanel({ agentId }: { agentId: string }) {
  const { t } = useTranslation();
  const [tools, setTools] = useState<AgentPluginTool[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setTools(await agentPluginsApi.tools(agentId));
    } catch {
      setTools([]);
    } finally {
      setLoading(false);
    }
  }, [agentId]);

  useEffect(() => {
    void load();
  }, [load]);

  if (loading) return <Skeleton height={160} />;
  if (tools.length === 0) {
    return (
      <div className="hc-stack">
        <Empty icon={<Puzzle size={18} />} title={t("personalization.pluginsEmpty")} />
        <PluginSurfaceSlot slot="settings.plugins.tab" context={{ agentId }} />
      </div>
    );
  }

  const grouped = tools.reduce<Record<string, AgentPluginTool[]>>((acc, tool) => {
    (acc[tool.plugin_id] ??= []).push(tool);
    return acc;
  }, {});

  return (
    <div className="hc-stack">
      {Object.entries(grouped).map(([pluginId, rows]) => (
        <div key={pluginId}>
          <div className="hc-section-title">{pluginId}</div>
          <div className="hc-list">
            {rows.map((tool) => (
              <div className="hc-list-row" key={`${tool.plugin_id}:${tool.name}`}>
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
                    void agentPluginsApi
                      .patch(agentId, {
                        [tool.plugin_id]: { tools: { [tool.name]: { enabled: checked } } },
                      })
                      .then(() =>
                        setTools((prev) =>
                          prev.map((row) =>
                            row.plugin_id === tool.plugin_id && row.name === tool.name
                              ? { ...row, enabled: checked }
                              : row,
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
        </div>
      ))}
      <PluginSurfaceSlot slot="settings.plugins.tab" context={{ agentId }} />
    </div>
  );
}
