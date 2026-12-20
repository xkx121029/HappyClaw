import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Send, Sparkles } from "lucide-react";
import { baoApi } from "@/api/bao";
import type { BaoTask } from "@/api/types";
import { Button, Empty, Skeleton, Tag, Textarea, toast } from "@/ui";
import { formatRelative } from "@/lib/format";

export function BaoPanel() {
  const { t } = useTranslation();
  const [tasks, setTasks] = useState<BaoTask[]>([]);
  const [loading, setLoading] = useState(true);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setTasks(await baoApi.tasks({ limit: 20 }));
    } catch {
      setTasks([]);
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
      await baoApi.dispatch({ text: text.trim() });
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
    <div className="hc-stack">
      <Textarea
        value={text}
        rows={3}
        placeholder={t("bao.dispatchPlaceholder")}
        aria-label={t("bao.dispatch")}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="hc-row" style={{ justifyContent: "flex-end" }}>
        <Button
          variant="primary"
          icon={<Send size={13} />}
          loading={busy}
          onClick={() => void dispatch()}
        >
          {t("bao.send")}
        </Button>
      </div>

      {loading ? (
        <Skeleton height={100} />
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
              <Tag tone={task.status === "done" ? "success" : "info"}>{task.status}</Tag>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
