import { useState, useEffect, useCallback, useRef } from "react";
import type { Dayjs } from "dayjs";
import { useTranslation } from "react-i18next";
import { happyclawCronApi } from "../../../api/modules/cronjob";
import { useAgent } from "../../../context/AgentContext";
import type {
  CronJobSpecOutput,
  HappyClawCronRow,
  HappyClawCronRun,
} from "../../../api/types";
import { channelFromSessionKey, cronMetaValue } from "./cronDisplay";
import { presetToCron, cronToPreset } from "./components/constants";
import {
  isOnceTrigger,
  onceRunAtFromTrigger,
  scheduleFieldFromTrigger,
} from "./onceSchedule";
import { message } from "@/utils/antdMessage";

import {
  defaultModelFromForm,
  defaultModelToForm,
} from "../../../utils/modelOptions";

type CronJob = CronJobSpecOutput;

/** Poll the run ledger until it reaches a terminal state (max ~60s). */
async function waitForRun(
  agentId: string,
  cronId: string,
  runId: string,
): Promise<HappyClawCronRun | null> {
  const deadline = Date.now() + 60_000;
  while (Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 1000));
    try {
      const runs = await happyclawCronApi.runs(agentId, cronId, 10);
      const run = runs.find((item) => item.run_id === runId);
      if (run && run.status !== "running") return run;
    } catch {
      return null;
    }
  }
  return null;
}

/** HappyClaw-aligned form values for create / edit drawer. */
export interface CronJobFormValues {
  id?: string;
  name: string;
  enabled: boolean;
  schedule: {
    type: "cron";
    cron?: string;
    timezone: string;
  };
  _scheduleMode?: "preset" | "custom" | "agently" | "once";
  mail_instance_id?: string;
  /** Server-timezone wall clock (`YYYY-MM-DDTHH:mm:ss`) or a DatePicker value. */
  run_at?: string | Dayjs;
  _preset?: string;
  prompt: string;
  task_type: "text" | "agent";
  model?: string;
  fresh_thread: boolean;
  session_key?: string | null;
  mcp_servers?: string[];
  max_retries: number;
  retry_backoff_seconds: number;
  catch_up_misses: number;
}

function promptLabel(prompt: string, id: string): string {
  const text = prompt.trim();
  if (!text) return id;
  return text.length > 40 ? `${text.slice(0, 40)}…` : text;
}

export function fromHappyClaw(row: HappyClawCronRow, timezone: string): CronJob {
  const cron = scheduleFieldFromTrigger(row.trigger);
  const channel = channelFromSessionKey(row.session_key);
  const jobTimezone = row.timezone?.trim() || timezone;

  return {
    id: row.id,
    name: row.name?.trim() || promptLabel(row.prompt, row.id),
    enabled: row.enabled,
    schedule: {
      type: "cron",
      cron,
      timezone: jobTimezone,
    },
    task_type: row.task_type === "text" ? "text" : "agent",
    model: row.model ?? undefined,
    request: {
      input: [
        {
          role: "user",
          content: [{ text: row.prompt || "", type: "text" }],
        },
      ],
    },
    dispatch: {
      type: "channel",
      channel,
      target: {
        user_id: "admin",
        session_id: "default",
      },
      mode: "final",
    },
    meta: {
      happyclaw_agent_id: row.agent_id,
      happyclaw_fresh_thread: row.fresh_thread,
      happyclaw_session_key: row.session_key,
      happyclaw_model: row.model,
      happyclaw_task_type: row.task_type,
      happyclaw_mcp_servers: row.mcp_servers ?? [],
      happyclaw_last_run_at: row.last_run_at,
      happyclaw_last_status: row.last_status,
      happyclaw_last_error: row.last_error,
      happyclaw_timezone: jobTimezone,
      happyclaw_next_run_at: row.next_run_at ?? null,
      happyclaw_max_retries: row.max_retries ?? 0,
      happyclaw_retry_backoff_seconds: row.retry_backoff_seconds ?? 60,
      happyclaw_catch_up_misses: row.catch_up_misses ?? 0,
      happyclaw_consecutive_failures: row.consecutive_failures ?? 0,
    },
  };
}

export function jobToFormValues(
  job: CronJob,
  timezone: string,
): CronJobFormValues {
  const meta = (job.meta as Record<string, unknown> | undefined) ?? {};
  const input = job.request?.input;
  let prompt = "";
  if (Array.isArray(input) && input.length > 0) {
    const last = input[input.length - 1] as
      | { content?: Array<{ type: string; text: string }> }
      | undefined;
    const part = last?.content?.find?.((c) => c.type === "text");
    if (part?.text) prompt = part.text;
  }
  const rawTrigger = job.schedule?.cron || "";
  const once = isOnceTrigger(rawTrigger);
  const mail = rawTrigger.startsWith("agently:");
  const cronExpr = once || mail ? "" : rawTrigger;
  const matchedPreset = cronToPreset(cronExpr);
  const timezoneMeta = cronMetaValue(meta, "timezone");
  const modelMeta = cronMetaValue(meta, "model");
  const sessionKeyMeta = cronMetaValue(meta, "session_key");
  const mcpServersMeta = cronMetaValue(meta, "mcp_servers");
  const maxRetriesMeta = cronMetaValue(meta, "max_retries");
  const retryBackoffMeta = cronMetaValue(meta, "retry_backoff_seconds");
  const catchUpMissesMeta = cronMetaValue(meta, "catch_up_misses");
  return {
    id: job.id,
    name: job.name || "",
    enabled: Boolean(job.enabled),
    schedule: {
      type: "cron",
      cron: cronExpr,
      timezone:
        typeof timezoneMeta === "string" && timezoneMeta ? timezoneMeta : timezone,
    },
    run_at: once ? onceRunAtFromTrigger(rawTrigger) : undefined,
    prompt,
    task_type: job.task_type === "text" ? "text" : "agent",
    model: defaultModelToForm(
      job.model ?? (typeof modelMeta === "string" ? modelMeta : undefined),
    ),
    fresh_thread: Boolean(cronMetaValue(meta, "fresh_thread")),
    session_key: typeof sessionKeyMeta === "string" ? sessionKeyMeta : null,
    mcp_servers: Array.isArray(mcpServersMeta)
      ? (mcpServersMeta as string[])
      : [],
    max_retries: typeof maxRetriesMeta === "number" ? maxRetriesMeta : 0,
    retry_backoff_seconds:
      typeof retryBackoffMeta === "number" ? retryBackoffMeta : 60,
    catch_up_misses:
      typeof catchUpMissesMeta === "number" ? catchUpMissesMeta : 0,
    _scheduleMode: once
      ? "once"
      : mail
      ? "agently"
      : matchedPreset
      ? "preset"
      : "custom",
    mail_instance_id: mail ? rawTrigger.slice("agently:".length) : undefined,
    _preset: matchedPreset || "daily_9am",
  };
}

function onceTriggerFromForm(values: CronJobFormValues): string {
  const raw = values.run_at;
  const text =
    typeof raw === "string"
      ? raw.trim()
      : raw?.format("YYYY-MM-DDTHH:mm:ss") ?? "";
  return `date:${text.replace(" ", "T")}`;
}

function resolveCronExpression(values: CronJobFormValues): string {
  if (values._scheduleMode === "once") {
    return onceTriggerFromForm(values);
  }
  if (values._scheduleMode === "agently") {
    return `agently:${values.mail_instance_id || ""}`;
  }
  if (values._scheduleMode === "preset" && values._preset) {
    const presetCron = presetToCron(values._preset);
    if (presetCron) return `cron:${presetCron}`;
  }
  const cron = values.schedule?.cron || "";
  return /^(cron|interval|date|agently):/.test(cron) ? cron : `cron:${cron}`;
}

function toHappyClawCreateBody(values: CronJobFormValues) {
  return {
    name: (values.name || "").trim(),
    trigger: resolveCronExpression(values),
    prompt: values.prompt.trim(),
    task_type: values.task_type,
    session_key: values.fresh_thread ? null : values.session_key || null,
    fresh_thread: Boolean(values.fresh_thread),
    enabled: Boolean(values.enabled),
    model: defaultModelFromForm(values.model),
    mcp_servers: values.mcp_servers ?? [],
    timezone: values.schedule?.timezone?.trim() || null,
    max_retries: values.max_retries ?? 0,
    retry_backoff_seconds: values.retry_backoff_seconds ?? 60,
    catch_up_misses: values.catch_up_misses ?? 0,
  };
}

function toHappyClawPatchBody(values: CronJobFormValues) {
  return {
    ...toHappyClawCreateBody(values),
    enabled: Boolean(values.enabled),
  };
}

export function useCronJobs() {
  const { t } = useTranslation();
  const { activeAgentId, activeAgent } = useAgent();
  const canManageJobs = activeAgent?.is_owner === true;
  const [jobs, setJobs] = useState<CronJob[]>([]);
  /** Which agent the currently painted `jobs` belong to (may lag activeAgent). */
  const [jobsOwnerId, setJobsOwnerId] = useState<string | null>(null);
  /**
   * Only true on cold start with nothing to paint.
   * Expert switches never flip this — they keep shell + previous list until new data.
   */
  const [loading, setLoading] = useState(false);
  /** Background revalidate / expert switch in flight. */
  const [refreshing, setRefreshing] = useState(false);
  const [cronTimezone, setCronTimezone] = useState("UTC");
  const fetchGenRef = useRef(0);
  const timezoneRef = useRef(cronTimezone);
  timezoneRef.current = cronTimezone;
  const activeAgentRef = useRef(activeAgentId);
  activeAgentRef.current = activeAgentId;
  const canManageRef = useRef(canManageJobs);
  canManageRef.current = canManageJobs;
  const jobsOwnerRef = useRef<string | null>(null);
  jobsOwnerRef.current = jobsOwnerId;
  /** Per-agent list cache — instant paint when hopping back to an expert. */
  const jobsCacheRef = useRef(new Map<string, CronJob[]>());

  const writeJobs = useCallback((agentId: string, next: CronJob[]) => {
    jobsCacheRef.current.set(agentId, next);
    if (activeAgentRef.current === agentId) {
      setJobs(next);
      setJobsOwnerId(agentId);
      jobsOwnerRef.current = agentId;
    }
  }, []);

  const patchJobs = useCallback(
    (agentId: string, updater: (prev: CronJob[]) => CronJob[]) => {
      const prev =
        activeAgentRef.current === agentId
          ? undefined
          : jobsCacheRef.current.get(agentId) ?? [];
      if (activeAgentRef.current === agentId) {
        setJobs((live) => {
          const next = updater(live);
          jobsCacheRef.current.set(agentId, next);
          return next;
        });
        setJobsOwnerId(agentId);
        jobsOwnerRef.current = agentId;
      } else {
        jobsCacheRef.current.set(agentId, updater(prev ?? []));
      }
    },
    [],
  );

  useEffect(() => {
    let cancelled = false;
    void happyclawCronApi
      .settings()
      .then((s) => {
        if (!cancelled) setCronTimezone(s.timezone || "UTC");
      })
      .catch((error) => {
        console.error("Failed to load cron settings", error);
      });
    return () => {
      cancelled = true;
    };
  }, [activeAgentId]);

  // Timezone is display-only — remap without APIs or loading toggles.
  useEffect(() => {
    const agentId = activeAgentRef.current;
    setJobs((prev) => {
      if (prev.length === 0) return prev;
      let changed = false;
      const next = prev.map((job) => {
        // Jobs that already carry their own persisted zone must not be re-pinned
        // to the server default when the settings response arrives late.
        if (job.meta?.happyclaw_timezone) return job;
        if (job.schedule.timezone === cronTimezone) return job;
        changed = true;
        return {
          ...job,
          schedule: { ...job.schedule, timezone: cronTimezone },
        };
      });
      if (changed && agentId) {
        jobsCacheRef.current.set(agentId, next);
      }
      return changed ? next : prev;
    });
  }, [cronTimezone]);

  const fetchJobs = useCallback(
    async (opts?: { soft?: boolean }) => {
      const agentId = activeAgentRef.current;
      if (!agentId || !canManageRef.current) {
        setJobs([]);
        setJobsOwnerId(null);
        jobsOwnerRef.current = null;
        setLoading(false);
        setRefreshing(false);
        return;
      }

      const soft = Boolean(opts?.soft);
      const gen = ++fetchGenRef.current;
      const cached = jobsCacheRef.current.get(agentId);
      const hasCache = cached !== undefined;
      // Keep previous expert's rows as a placeholder so the list chrome
      // never unmounts on the first hop to an unseen expert.
      const hasPlaceholder = jobsOwnerRef.current != null || hasCache;

      if (soft) {
        setLoading(false);
        setRefreshing(true);
      } else if (hasCache) {
        setJobs(cached);
        setJobsOwnerId(agentId);
        jobsOwnerRef.current = agentId;
        setLoading(false);
        setRefreshing(true);
      } else if (hasPlaceholder) {
        setLoading(false);
        setRefreshing(true);
      } else {
        setLoading(true);
        setRefreshing(false);
      }

      try {
        const data = await happyclawCronApi.list(agentId);
        if (gen !== fetchGenRef.current) return;
        const mapped = (data || []).map((row) =>
          fromHappyClaw(row, timezoneRef.current),
        );
        writeJobs(agentId, mapped);
      } catch (error) {
        if (gen !== fetchGenRef.current) return;
        console.error("Failed to load cron jobs", error);
        message.error(t("cronJobs.loadFailed"));
        if (!hasCache && jobsOwnerRef.current !== agentId) {
          setJobs([]);
          setJobsOwnerId(agentId);
          jobsOwnerRef.current = agentId;
        }
      } finally {
        if (gen === fetchGenRef.current) {
          setLoading(false);
          setRefreshing(false);
        }
      }
    },
    [t, writeJobs],
  );

  // Expert switch: paint cache immediately, revalidate in background.
  useEffect(() => {
    void fetchJobs({ soft: false });
  }, [activeAgentId, canManageJobs, fetchJobs]);

  const createJob = async (values: CronJobFormValues) => {
    if (!activeAgentId) return false;
    try {
      const created = await happyclawCronApi.create(
        activeAgentId,
        toHappyClawCreateBody(values),
      );
      const row = fromHappyClaw(created, cronTimezone);
      patchJobs(activeAgentId, (prev) => [row, ...prev]);
      if (values.enabled && !row.enabled && isOnceTrigger(row.schedule?.cron)) {
        message.warning(t("cronJobs.oneShotEnableBlocked"));
      } else {
        message.success(t("cronJobs.createdSuccess"));
      }
      return true;
    } catch (error) {
      console.error("Failed to create cron job", error);
      message.error(t("common.saveFailed"));
      return false;
    }
  };

  const updateJob = async (jobId: string, values: CronJobFormValues) => {
    if (!activeAgentId) return false;
    const original = jobs.find((j) => j.id === jobId);
    const body = toHappyClawPatchBody(values);
    const optimistic = {
      ...original,
      name: (values.name || "").trim(),
      enabled: values.enabled,
      task_type: values.task_type,
      model: values.model ?? undefined,
      schedule: {
        ...original?.schedule,
        cron: scheduleFieldFromTrigger(body.trigger),
      },
      request: {
        input: [
          { role: "user", content: [{ text: values.prompt, type: "text" }] },
        ],
      },
      meta: {
        ...(original?.meta as object),
        happyclaw_fresh_thread: values.fresh_thread,
        happyclaw_session_key: values.session_key,
        happyclaw_model: values.model,
      },
    } as CronJob;
    patchJobs(activeAgentId, (prev) =>
      prev.map((j) => (j.id === jobId ? optimistic : j)),
    );

    try {
      const updated = await happyclawCronApi.patch(activeAgentId, jobId, body);
      const row = fromHappyClaw(updated, cronTimezone);
      patchJobs(activeAgentId, (prev) =>
        prev.map((j) => (j.id === jobId ? row : j)),
      );
      if (values.enabled && !row.enabled && isOnceTrigger(row.schedule?.cron)) {
        message.warning(t("cronJobs.oneShotEnableBlocked"));
      } else {
        message.success(t("cronJobs.updatedSuccess"));
      }
      return true;
    } catch (error) {
      console.error("Failed to update cron job", error);
      if (original) {
        patchJobs(activeAgentId, (prev) =>
          prev.map((j) => (j.id === jobId ? original : j)),
        );
      }
      message.error(t("common.saveFailed"));
      return false;
    }
  };

  const deleteJob = async (jobId: string) => {
    if (!activeAgentId) return false;
    const original = jobs.find((j) => j.id === jobId);
    patchJobs(activeAgentId, (prev) => prev.filter((j) => j.id !== jobId));

    try {
      await happyclawCronApi.delete(activeAgentId, jobId);
      message.success(t("cronJobs.deletedSuccess"));
      return true;
    } catch (error) {
      console.error("Failed to delete cron job", error);
      if (original) {
        patchJobs(activeAgentId, (prev) => [...prev, original]);
      }
      message.error(t("cronJobs.deleteFailed"));
      return false;
    }
  };

  const toggleEnabled = async (job: CronJob) => {
    if (!activeAgentId) return false;
    const nextEnabled = !job.enabled;
    const optimistic = { ...job, enabled: nextEnabled };
    patchJobs(activeAgentId, (prev) =>
      prev.map((j) => (j.id === job.id ? optimistic : j)),
    );

    try {
      const returned = await happyclawCronApi.patch(activeAgentId, job.id, {
        enabled: nextEnabled,
      });
      const row = fromHappyClaw(returned, cronTimezone);
      patchJobs(activeAgentId, (prev) =>
        prev.map((j) => (j.id === job.id ? row : j)),
      );
      if (nextEnabled && !row.enabled && isOnceTrigger(row.schedule?.cron)) {
        message.warning(t("cronJobs.oneShotEnableBlocked"));
      } else {
        message.success(
          nextEnabled ? t("common.enabled") : t("common.disabled"),
        );
      }
      return true;
    } catch (error) {
      console.error("Failed to toggle cron job", error);
      patchJobs(activeAgentId, (prev) =>
        prev.map((j) => (j.id === job.id ? job : j)),
      );
      message.error(t("cronJobs.operationFailed"));
      return false;
    }
  };

  const executeNow = async (jobId: string) => {
    if (!activeAgentId) return false;
    const agentId = activeAgentId;
    try {
      const { run_id: runId } = await happyclawCronApi.runNow(agentId, jobId);
      message.success(t("cronJobs.triggeredSuccess"));
      await fetchJobs({ soft: true });
      // Follow the run record the backend just created instead of assuming the
      // call means success: retries and failures land on the same row.
      void (async () => {
        const terminal = await waitForRun(agentId, jobId, runId);
        if (activeAgentRef.current === agentId) {
          await fetchJobs({ soft: true });
        }
        if (terminal?.status === "error") {
          message.error(
            t("cronJobs.runFailedToast", {
              error: terminal.error || t("cronJobs.executeFailed"),
            }),
          );
        } else if (terminal?.status === "skipped") {
          message.warning(t("cronJobs.runSkippedToast"));
        }
      })();
      return true;
    } catch (error) {
      console.error("Failed to execute cron job", error);
      message.error(t("cronJobs.executeFailed"));
      return false;
    }
  };

  const listStale =
    Boolean(activeAgentId) &&
    jobsOwnerId != null &&
    jobsOwnerId !== activeAgentId;

  return {
    jobs,
    loading,
    listRefreshing: refreshing,
    listStale,
    cronTimezone,
    activeAgentId,
    createJob,
    updateJob,
    deleteJob,
    toggleEnabled,
    executeNow,
    refetchJobs: (soft = true) => fetchJobs({ soft }),
    jobToFormValues,
  };
}
