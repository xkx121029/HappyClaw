import { afterEach, describe, expect, it, vi } from "vitest";

import { acpApi } from "./control";
import { baoApi } from "./bao";
import { systemApi } from "./system";
import { mbtiApi, subagentsApi, toolsApi } from "./insights";
import { chatApi } from "./agents";
import { modelsApi } from "./models";

function mockJson(payload: unknown, status = 200) {
  const response = new Response(JSON.stringify(payload), {
    status,
    headers: { "Content-Type": "application/json" },
  });
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(response));
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("ACP runners", () => {
  it("flattens the runner map into an array and keeps the raw config", async () => {
    mockJson({
      runners: {
        codex: { enabled: true, command: "npx", args: ["-y", "codex-acp"] },
        pi: { enabled: false, command: "npx", args: ["-y", "pi-acp"] },
      },
    });
    const runners = await acpApi.list();
    expect(runners).toHaveLength(2);
    expect(runners[0]).toMatchObject({ runner: "codex", installed: true });
    expect(runners[0].description).toBe("npx -y codex-acp");
    expect(runners[0].raw).toMatchObject({ enabled: true });
  });
});

describe("Bao", () => {
  it("unwraps the tasks envelope", async () => {
    mockJson({ tasks: [{ id: "t1", task_text: "demo", status: "done" }] });
    const response = await baoApi.tasks();
    expect(response.tasks).toHaveLength(1);
    expect(response.tasks[0].id).toBe("t1");
  });

  it("derives overview counters from totals and runs", async () => {
    mockJson({
      totals: { running_agents: 2, awaiting_user: 1, failed_agents: 0 },
      runs: [{ status: "done" }, { status: "done" }, { status: "running" }],
    });
    const overview = await baoApi.overview();
    expect(overview.totals).toMatchObject({ running_agents: 2, awaiting_user: 1, failed_agents: 0 });
    expect(overview.runs?.filter((run) => run.status === "done")).toHaveLength(2);
  });
});

describe("system", () => {
  it("unwraps backup items", async () => {
    mockJson({ dir: "/tmp", items: [{ filename: "a.zip", size: 10, created_at: 1 }] });
    const backups = await systemApi.backups();
    expect(backups).toHaveLength(1);
    expect(backups[0].filename).toBe("a.zip");
  });

  it("maps has_update to update_available", async () => {
    mockJson({ current_version: "1.0.0", latest_version: "1.1.0", has_update: true });
    const status = await systemApi.updateStatus();
    expect(status.update_available).toBe(true);
    expect(status.latest_version).toBe("1.1.0");
  });

  it("normalizes guard rules", async () => {
    mockJson({
      rules: [
        { id: "r1", patterns: ["rm -rf"], severity: "block", description: "danger" },
      ],
    });
    const rules = await systemApi.guardRules();
    expect(rules[0]).toMatchObject({ id: "r1", pattern: "rm -rf", action: "block" });
  });
});

describe("insights", () => {
  it("maps localized MBTI fields", async () => {
    mockJson([{ code: "INTJ", name_zh: "建筑师", summary_zh: "理性" }]);
    const types = await mbtiApi.types();
    expect(types[0]).toMatchObject({ code: "INTJ", name: "建筑师", description: "理性" });
  });

  it("maps localized subagent names", async () => {
    mockJson([{ slug: "writer", name: { zh: "写手", en: "Writer" }, division: "content" }]);
    const catalog = await subagentsApi.catalog();
    expect(catalog[0]).toMatchObject({ slug: "writer", name: "写手" });
  });

  it("unwraps tool settings", async () => {
    mockJson({ tools: [{ name: "shell", enabled: true }] });
    const tools = await toolsApi.list("main");
    expect(tools).toEqual([{ name: "shell", enabled: true, description: undefined }]);
  });
});

describe("chat", () => {
  it("returns the first pending approval", async () => {
    mockJson({ ok: true, items: [{ id: "a1", tool: "shell" }] });
    const pending = await chatApi.hitlPending("main");
    expect(pending).toMatchObject({ id: "a1" });
  });

  it("returns null when nothing is pending", async () => {
    mockJson({ ok: true, items: [] });
    expect(await chatApi.hitlPending("main")).toBeNull();
  });
});

describe("models", () => {
  it("treats an empty active model as null", async () => {
    mockJson({ provider_name: "", model: "" });
    expect(await modelsApi.activeModel()).toBeNull();
  });

  it("returns the active model when set", async () => {
    mockJson({ provider_name: "openai", model: "gpt-4o" });
    expect(await modelsApi.activeModel()).toEqual({
      provider_name: "openai",
      model: "gpt-4o",
    });
  });
});
