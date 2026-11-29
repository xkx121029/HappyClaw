import { describe, expect, it } from "vitest";

import type { HappyClawCronRow } from "../../../api/types";
import { cronAgentIdFromMeta, cronMetaValue } from "./cronDisplay";
import { fromHappyClaw, jobToFormValues } from "./useCronJobs";

function row(overrides: Partial<HappyClawCronRow> = {}): HappyClawCronRow {
  return {
    id: "cron-1",
    name: "daily",
    agent_id: "agent-a",
    trigger: "cron:0 9 * * *",
    prompt: "ping",
    session_key: "dashboard:main",
    fresh_thread: false,
    enabled: true,
    task_type: "agent",
    model: null,
    last_run_at: null,
    last_status: null,
    last_error: null,
    ...overrides,
  };
}

describe("cron view-model agent id", () => {
  it("writes the current happyclaw_agent_id key", () => {
    const job = fromHappyClaw(row(), "Asia/Shanghai");
    const meta = job.meta as Record<string, unknown>;
    expect(meta.happyclaw_agent_id).toBe("agent-a");
    expect(meta).not.toHaveProperty("orca_agent_id");
  });

  it("reads jobs painted before the rename (legacy orca_agent_id)", () => {
    expect(cronAgentIdFromMeta({ orca_agent_id: "agent-legacy" })).toBe(
      "agent-legacy",
    );
  });

  it("still loads the run history for a job built by the current mapper", () => {
    const meta = fromHappyClaw(row(), "Asia/Shanghai").meta;
    expect(cronAgentIdFromMeta(meta)).toBe("agent-a");
  });

  it("prefers the current key and tolerates missing meta", () => {
    expect(
      cronAgentIdFromMeta({
        happyclaw_agent_id: "agent-new",
        orca_agent_id: "agent-legacy",
      }),
    ).toBe("agent-new");
    expect(cronAgentIdFromMeta({ happyclaw_agent_id: "" })).toBe("");
    expect(cronAgentIdFromMeta(undefined)).toBe("");
  });

  it("reads octop_agent_id jobs from before the brand rename", () => {
    expect(cronAgentIdFromMeta({ octop_agent_id: "agent-octop" })).toBe(
      "agent-octop",
    );
  });
});

describe("cronMetaValue", () => {
  it("reads fields persisted only under the legacy octop_* keys", () => {
    const meta = {
      octop_session_key: "dashboard:main",
      octop_last_status: "error",
      octop_last_error: "boom",
      octop_last_run_at: 1735689600,
    };
    expect(cronMetaValue(meta, "session_key")).toBe("dashboard:main");
    expect(cronMetaValue(meta, "last_status")).toBe("error");
    expect(cronMetaValue(meta, "last_error")).toBe("boom");
    expect(cronMetaValue(meta, "last_run_at")).toBe(1735689600);
  });

  it("prefers happyclaw_* when both keys exist", () => {
    const meta = {
      happyclaw_session_key: "dashboard:new",
      octop_session_key: "dashboard:old",
    };
    expect(cronMetaValue(meta, "session_key")).toBe("dashboard:new");
  });

  it("falls back when the current key is blank", () => {
    expect(
      cronMetaValue(
        { happyclaw_last_status: "", octop_last_status: "ok" },
        "last_status",
      ),
    ).toBe("ok");
  });

  it("returns nothing when neither key exists", () => {
    expect(cronMetaValue({}, "session_key")).toBeUndefined();
    expect(cronMetaValue(undefined, "last_status")).toBeUndefined();
  });
});

describe("cron job form values from legacy meta", () => {
  it("fills session key, retries and catch-up misses from octop_*", () => {
    const job = fromHappyClaw(row(), "Asia/Shanghai");
    job.meta = {
      octop_session_key: "dashboard:legacy",
      octop_max_retries: 3,
      octop_retry_backoff_seconds: 30,
      octop_catch_up_misses: 2,
      octop_fresh_thread: true,
    };
    const values = jobToFormValues(job, "UTC");
    expect(values.session_key).toBe("dashboard:legacy");
    expect(values.max_retries).toBe(3);
    expect(values.retry_backoff_seconds).toBe(30);
    expect(values.catch_up_misses).toBe(2);
    expect(values.fresh_thread).toBe(true);
  });
});
