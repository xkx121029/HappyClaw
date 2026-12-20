import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Send, Sparkles } from "lucide-react";
import { baoApi, type BaoOverview } from "@/api/bao";
import type { BaoTask } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import { SectionCard } from "@/components/SectionCard";
import { StatTile } from "@/components/StatTile";
import { Button, Empty, Select, Skeleton, Tag, Textarea, toast } from "@/ui";
import { formatRelative } from "@/lib/format";
import { useAgents } from "@/stores/agents";

function taskTone(status: string): "success" | "warning" | "danger" | "neutral" | "brand" {
  if (status === "done") return "success";
  if (status === "running") return "brand";
  if (status === "failed") return "danger";
  if (status === "blocked") return "warning";
  return "neutral";
}

export default function BaoPage() {
  const { t } = useTranslation();
  const { agents } = useAgents();
  const [overview, setOverview] = useState<BaoOverview | null>(null);
  const [tasks, setTasks] = useState<BaoTask[]>([]);
  const [loading, setLoading] = useState(true);
  const [text, setText] = useState("");
  const [target, setTarget] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      const [summary, list] = await Promise.all([
        baoApi.overview().catch(() => null),
        baoApi.tasks({ limit: 40 }).catch(() => []),
      ]);
      setOverview(summary);
      setTasks(list);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const dispatch = async () => {
    if (!text.trim()) return;
    setBusy(true);
    try {
      await baoApi.dispatch({ text: text.trim(), target_agent_id: target || null });
      setText("");
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="hc-page">
      <PageHeader title={t("bao.title")} description={t("bao.subtitle")} />

      <div className="hc-grid hc-grid--4" style={{ marginBottom: "var(--hc-sp-md)" }}>
        <StatTile label={t("bao.running")} value={overview?.running ?? 0} tone="brand" icon={<Sparkles size={16} />} />
        <StatTile label={t("common.pending")} value={overview?.pending ?? 0} tone="warning" />
        <StatTile label={t("bao.done")} value={overview?.done ?? 0} tone="success" />
        <StatTile label={t("bao.failed")} value={overview?.failed ?? 0} tone="danger" />
      </div>

      <SectionCard title={t("bao.dispatch")} description={t("bao.dispatchPlaceholder")}>
        <div className="hc-stack">
          <Textarea
            value={text}
            rows={4}
            placeholder={t("bao.dispatchPlaceholder")}
            aria-label={t("bao.dispatch")}
            onChange={(event) => setText(event.target.value)}
          />
          <div className="hc-row">
            <Select
              aria-label={t("bao.target")}
              value={target}
              placeholder={t("bao.autoRoute")}
              onChange={(event) => setTarget(event.target.value)}
              options={agents.map((agent) => ({ value: agent.agent_id, label: agent.name }))}
              style={{ maxWidth: 240 }}
            />
            <Button variant="primary" icon={<Send size={14} />} loading={busy} onClick={() => void dispatch()}>
              {t("bao.send")}
            </Button>
          </div>
        </div>
      </SectionCard>

      <div style={{ marginTop: "var(--hc-sp-md)" }}>
        <SectionCard title={t("bao.tasks")} padded={false}>
          {loading ? (
            <div style={{ padding: 16 }}>
              <Skeleton height={80} />
            </div>
          ) : tasks.length === 0 ? (
            <Empty icon={<Sparkles size={18} />} title={t("bao.tasksEmpty")} />
          ) : (
            <div className="hc-list">
              {tasks.map((task) => (
                <div className="hc-list-row" key={task.task_id}>
                  <div className="hc-grow" style={{ minWidth: 0 }}>
                    <div className="hc-truncate">{task.title}</div>
                    <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {task.target_name || task.target_agent_id || "—"} ·{" "}
                      {formatRelative(task.updated_at ?? task.created_at)}
                    </div>
                  </div>
                  <Tag tone={taskTone(task.status)}>{task.status}</Tag>
                </div>
              ))}
            </div>
          )}
        </SectionCard>
      </div>
    </div>
  );
}
