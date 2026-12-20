import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { CalendarClock, Play, Plus, Trash2 } from "lucide-react";
import { cronApi } from "@/api/automation";
import type { CronJob, CronRun } from "@/api/types";
import { PageHeader } from "@/components/PageHeader";
import {
  Button,
  ConfirmDialog,
  Drawer,
  Empty,
  Field,
  IconButton,
  Input,
  Modal,
  Skeleton,
  Switch,
  Table,
  Tag,
  Textarea,
  toast,
} from "@/ui";
import { formatDateTime, formatRelative } from "@/lib/format";
import { useServerTimezone } from "@/lib/useServerTimezone";
import { useActiveAgent, useAgents } from "@/stores/agents";

function runTone(status: string): "success" | "danger" | "warning" | "neutral" {
  if (status === "ok") return "success";
  if (status === "error") return "danger";
  if (status === "running") return "warning";
  return "neutral";
}

export default function TasksPage() {
  const { t } = useTranslation();
  const { activeId } = useAgents();
  const activeAgent = useActiveAgent();
  const timeZone = useServerTimezone();
  const [jobs, setJobs] = useState<CronJob[]>([]);
  const [loading, setLoading] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [name, setName] = useState("");
  const [schedule, setSchedule] = useState("0 9 * * *");
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<CronJob | null>(null);
  const [runsFor, setRunsFor] = useState<CronJob | null>(null);
  const [runs, setRuns] = useState<CronRun[]>([]);

  const load = useCallback(async () => {
    if (!activeId) {
      setJobs([]);
      return;
    }
    setLoading(true);
    try {
      setJobs(await cronApi.list(activeId));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.loadFailed"));
      setJobs([]);
    } finally {
      setLoading(false);
    }
  }, [activeId, t]);

  useEffect(() => {
    void load();
  }, [load]);

  const create = async () => {
    if (!activeId || !name.trim() || !schedule.trim() || !prompt.trim()) return;
    setBusy(true);
    try {
      await cronApi.create(activeId, {
        name: name.trim(),
        schedule: schedule.trim(),
        prompt: prompt.trim(),
        enabled: true,
      });
      setCreateOpen(false);
      setName("");
      setPrompt("");
      await load();
      toast.success(t("common.success"));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const toggle = async (job: CronJob, enabled: boolean) => {
    if (!activeId) return;
    try {
      await cronApi.patch(activeId, job.cron_id, { enabled });
      setJobs((prev) =>
        prev.map((row) => (row.cron_id === job.cron_id ? { ...row, enabled } : row)),
      );
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    }
  };

  const runNow = async (job: CronJob) => {
    if (!activeId) return;
    try {
      await cronApi.runNow(activeId, job.cron_id);
      toast.success(t("tasks.runNow"));
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    }
  };

  const remove = async () => {
    if (!activeId || !deleteTarget) return;
    setBusy(true);
    try {
      await cronApi.remove(activeId, deleteTarget.cron_id);
      setDeleteTarget(null);
      await load();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : t("errors.saveFailed"));
    } finally {
      setBusy(false);
    }
  };

  const openRuns = async (job: CronJob) => {
    if (!activeId) return;
    setRunsFor(job);
    setRuns([]);
    try {
      setRuns(await cronApi.runs(activeId, job.cron_id, 30));
    } catch {
      setRuns([]);
    }
  };

  return (
    <div className="hc-page">
      <PageHeader
        title={t("tasks.title")}
        description={
          activeAgent ? `${t("tasks.subtitle")} · ${activeAgent.name}` : t("tasks.subtitle")
        }
        actions={
          <Button
            variant="primary"
            icon={<Plus size={15} />}
            disabled={!activeId}
            onClick={() => setCreateOpen(true)}
          >
            {t("tasks.create")}
          </Button>
        }
      />

      {loading ? (
        <div className="hc-stack">
          <Skeleton height={56} />
          <Skeleton height={56} />
        </div>
      ) : jobs.length === 0 ? (
        <Empty
          icon={<CalendarClock size={20} />}
          title={t("tasks.empty")}
          description={t("tasks.emptyDesc")}
          action={
            <Button variant="primary" disabled={!activeId} onClick={() => setCreateOpen(true)}>
              {t("tasks.create")}
            </Button>
          }
        />
      ) : (
        <Table
          columns={[
            {
              key: "name",
              header: t("tasks.name"),
              render: (job) => (
                <div>
                  <div style={{ color: "var(--hc-text-1)" }}>{job.name}</div>
                  <div style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                    {job.schedule}
                  </div>
                </div>
              ),
            },
            {
              key: "last",
              header: t("tasks.lastRun"),
              render: (job) => (
                <div>
                  <div>{job.last_run_at ? formatRelative(job.last_run_at) : t("common.never")}</div>
                  {job.last_status ? (
                    <Tag tone={runTone(job.last_status)}>{job.last_status}</Tag>
                  ) : null}
                </div>
              ),
            },
            {
              key: "next",
              header: t("tasks.nextRun"),
              render: (job) => (job.next_run_at ? formatDateTime(job.next_run_at, timeZone) : "—"),
            },
            {
              key: "enabled",
              header: t("tasks.enabled"),
              render: (job) => (
                <Switch
                  label={job.name}
                  checked={job.enabled}
                  onChange={(checked) => void toggle(job, checked)}
                />
              ),
            },
            {
              key: "actions",
              header: t("common.actions"),
              align: "right",
              render: (job) => (
                <div className="hc-row" style={{ justifyContent: "flex-end" }}>
                  <IconButton
                    label={t("tasks.runNow")}
                    size="sm"
                    icon={<Play size={13} />}
                    onClick={() => void runNow(job)}
                  />
                  <Button size="sm" variant="ghost" onClick={() => void openRuns(job)}>
                    {t("tasks.history")}
                  </Button>
                  <IconButton
                    label={t("common.delete")}
                    size="sm"
                    icon={<Trash2 size={13} />}
                    onClick={() => setDeleteTarget(job)}
                  />
                </div>
              ),
            },
          ]}
          rows={jobs}
          rowKey={(job) => job.cron_id}
        />
      )}

      <Modal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        title={t("tasks.createTitle")}
        footer={
          <>
            <Button variant="ghost" onClick={() => setCreateOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button variant="primary" loading={busy} onClick={() => void create()}>
              {t("common.create")}
            </Button>
          </>
        }
      >
        <div className="hc-stack">
          <Field label={t("tasks.name")} required htmlFor="task-name">
            <Input
              id="task-name"
              value={name}
              onChange={(event) => setName(event.target.value)}
              autoFocus
            />
          </Field>
          <Field label={t("tasks.schedule")} hint={t("tasks.scheduleHint")} required htmlFor="task-schedule">
            <Input
              id="task-schedule"
              value={schedule}
              onChange={(event) => setSchedule(event.target.value)}
              className="hc-mono"
            />
          </Field>
          <Field label={t("tasks.prompt")} hint={t("tasks.promptHint")} required htmlFor="task-prompt">
            <Textarea
              id="task-prompt"
              value={prompt}
              rows={5}
              onChange={(event) => setPrompt(event.target.value)}
            />
          </Field>
        </div>
      </Modal>

      <Drawer
        open={Boolean(runsFor)}
        onClose={() => setRunsFor(null)}
        title={`${t("tasks.history")} · ${runsFor?.name ?? ""}`}
      >
        {runs.length === 0 ? (
          <Empty title={t("tasks.historyEmpty")} />
        ) : (
          <div className="hc-list">
            {runs.map((run) => (
              <div className="hc-list-row" key={run.run_id} style={{ alignItems: "flex-start" }}>
                <div className="hc-grow">
                  <div className="hc-row">
                    <Tag tone={runTone(run.status)}>{run.status}</Tag>
                    <span style={{ fontSize: "var(--hc-fs-2xs)", color: "var(--hc-text-4)" }}>
                      {formatDateTime(run.started_at, timeZone)}
                    </span>
                  </div>
                  {run.error ? (
                    <div style={{ color: "var(--hc-danger)", fontSize: "var(--hc-fs-xs)" }}>
                      {run.error}
                    </div>
                  ) : run.output ? (
                    <div
                      style={{
                        fontSize: "var(--hc-fs-xs)",
                        color: "var(--hc-text-2)",
                        whiteSpace: "pre-wrap",
                        marginTop: 4,
                      }}
                    >
                      {run.output.slice(0, 600)}
                    </div>
                  ) : null}
                </div>
              </div>
            ))}
          </div>
        )}
      </Drawer>

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t("common.delete")}
        description={t("tasks.deleteConfirm")}
        danger
        busy={busy}
        confirmText={t("common.delete")}
        cancelText={t("common.cancel")}
        onConfirm={() => void remove()}
        onCancel={() => setDeleteTarget(null)}
      />
    </div>
  );
}
