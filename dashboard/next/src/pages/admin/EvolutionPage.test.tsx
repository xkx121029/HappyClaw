import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const evolutionMock = vi.hoisted(() => ({
  status: vi.fn(async () => ({
    enabled: true,
    running: false,
    last_run_at: 1_700_000_000,
    current_version: "v1.2.3",
    code_lab: { enabled: true },
    counts: { proposals: 1, pending: 1 },
  })),
  policy: vi.fn(async () => ({
    trust_level: "L1",
    auto_apply: true,
    eval_on_apply: false,
    mine_interval_s: 3600,
    daily_issue_limit: 5,
    daily_apply_limit: 3,
    task_timeout_s: 600,
    max_consecutive_failures: 3,
    build_enabled: true,
    canary_timeout_s: 300,
    paused: false,
    effective_level: "L1",
    downgrade_reason: null,
    trust_root_ok: true,
  })),
  signals: vi.fn(async () => [
    {
      source: "runtime",
      count: 2,
      latest_at: 1_700_000_000,
      sample: "timeout",
      message: "连续出现工具超时",
    },
  ]),
  proposals: vi.fn(async () => [
    {
      id: "p-1",
      proposal_id: "p-1",
      agent_id: "main",
      kind: "soul",
      target_path: "SOUL.md",
      title: "优化回复风格",
      status: "pending",
      gate: { status: "pass", issues: [] },
      created_at: 1_700_000_000,
    },
  ]),
  issues: vi.fn(async () => [
    {
      id: "i-1",
      agent_id: "main",
      target_path: "SOUL.md",
      kind: "soul",
      title: "重复失败模式",
      score: 0.8,
      status: "open",
      created_at: 1_700_000_000,
      updated_at: 1_700_000_000,
    },
  ]),
  codeJobs: vi.fn(async () => [
    {
      id: "job-1",
      agent_id: "main",
      goal: "补充单测",
      source_root: "/src",
      work_dir: "/work",
      status: "done",
      stage: "checks",
      created_at: 1_700_000_000,
      updated_at: 1_700_000_000,
    },
  ]),
  versions: vi.fn(async () => ({
    current: "v1.2.3",
    versions: [{ version: "v1.2.3", current: true, created_at: 1_700_000_000 }],
  })),
  putPolicy: vi.fn(),
  runOnce: vi.fn(),
  getProposal: vi.fn(),
  apply: vi.fn(),
  revert: vi.fn(),
  reject: vi.fn(),
  createProposal: vi.fn(),
  claimIssue: vi.fn(),
  dismissIssue: vi.fn(),
  rollbackVersion: vi.fn(),
  createCodeJob: vi.fn(),
  getCodeJob: vi.fn(),
  codeFiles: vi.fn(),
  codeJobDiff: vi.fn(),
  readCodeFile: vi.fn(),
  writeCodeFile: vi.fn(),
  runCodeChecks: vi.fn(),
  approveCodeJob: vi.fn(),
  discardCodeJob: vi.fn(),
  mergeCodeJob: vi.fn(),
  buildCodeJob: vi.fn(),
  promoteCodeJob: vi.fn(),
}));

vi.mock("@/api/advanced", () => ({ evolutionApi: evolutionMock }));

const { default: EvolutionPage } = await import("@/pages/admin/EvolutionPage");
const { default: i18n, initI18n } = await import("@/i18n");

beforeAll(async () => {
  await initI18n();
});

describe("EvolutionPage", () => {
  it("loads status, policy and counts on the overview section", async () => {
    render(<EvolutionPage />);
    expect(await screen.findByText("v1.2.3")).toBeInTheDocument();
    await waitFor(() => {
      expect(evolutionMock.status).toHaveBeenCalled();
      expect(evolutionMock.policy).toHaveBeenCalled();
      expect(evolutionMock.proposals).toHaveBeenCalled();
    });
    expect(screen.getAllByText(i18n.t("evolution.title")).length).toBeGreaterThan(0);
    expect(screen.getByText("L1")).toBeInTheDocument();
  });

  it("switches to proposals and issues sections", async () => {
    const user = userEvent.setup();
    render(<EvolutionPage />);
    await screen.findByText("v1.2.3");

    await user.click(
      screen.getByRole("button", { name: new RegExp(i18n.t("admin.proposals")) }),
    );
    expect(await screen.findByText("优化回复风格")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: new RegExp(i18n.t("evolution.issues")) }));
    expect(await screen.findByText("重复失败模式")).toBeInTheDocument();
  });
});
