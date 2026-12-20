import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { App, Modal } from "antd";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ApiHttpError } from "../../../api/request";
import EvolutionPanel from "./EvolutionPanel";

const getStatus = vi.fn();
const listProposals = vi.fn();
const listTargets = vi.fn();
const listSignals = vi.fn();
const applyProposal = vi.fn();
const getPolicy = vi.fn();
const patchPolicy = vi.fn();
const listIssues = vi.fn();
const listVersions = vi.fn();

vi.mock("../../../api/modules/evolution", () => ({
  evolutionApi: {
    getStatus: () => getStatus(),
    listProposals: () => listProposals(),
    listTargets: () => listTargets(),
    listSignals: () => listSignals(),
    listCodeFiles: () => Promise.resolve({ path: "", entries: [] }),
    readCodeFile: vi.fn(),
    writeCodeFile: vi.fn(),
    readTarget: vi.fn(),
    createProposal: vi.fn(),
    evaluateProposal: vi.fn(),
    applyProposal: (...args: unknown[]) => applyProposal(...args),
    revertProposal: vi.fn(),
    rejectProposal: vi.fn(),
    getProposal: vi.fn(),
    listCodeJobs: () => Promise.resolve({ jobs: [] }),
    createCodeJob: vi.fn(),
    runCodeChecks: vi.fn(),
    codeJobDiff: vi.fn(),
    approveCodeJob: vi.fn(),
    discardCodeJob: vi.fn(),
    listUpgradeAttempts: () =>
      Promise.resolve({
        attempts: [],
        last_good_version: null,
        rollback_target: null,
      }),
    getUpdatePolicy: () =>
      Promise.resolve({
        auto_check: true,
        auto_install: false,
        rollback_on_failure: true,
      }),
    patchUpdatePolicy: vi.fn(),
    rollbackUpgrade: vi.fn(),
    getPolicy: () => getPolicy(),
    patchPolicy: (...args: unknown[]) => patchPolicy(...args),
    listIssues: () => listIssues(),
    claimIssue: vi.fn(),
    dismissIssue: vi.fn(),
    runOnce: vi.fn(),
    buildCodeJob: vi.fn(),
    promoteCodeJob: vi.fn(),
    listVersions: () => listVersions(),
    rollbackVersion: vi.fn(),
    getProposalEval: vi.fn(),
  },
}));

const POLICY = {
  trust_level: "L1",
  auto_apply: false,
  eval_on_apply: true,
  mine_interval_s: 21600,
  daily_issue_limit: 5,
  daily_apply_limit: 2,
  task_timeout_s: 900,
  max_consecutive_failures: 3,
  build_enabled: false,
  canary_timeout_s: 120,
  paused: false,
  effective_level: "L1",
  downgrade_reason: null,
  trust_root_ok: true,
};

beforeEach(() => {
  getStatus.mockResolvedValue({
    enabled: true,
    code_lab: { enabled: false, root: null },
    counts: { proposals: 0, pending: 0 },
    current_version: "1.0.4",
  });
  listProposals.mockResolvedValue({ proposals: [] });
  listTargets.mockResolvedValue({
    agent_id: "main",
    targets: [{ kind: "soul", path: "SOUL.md", exists: true, size: 12, sha256: "abc" }],
  });
  listSignals.mockResolvedValue({
    agent_id: "main",
    signals: [
      {
        source: "bao_failed",
        count: 2,
        latest_at: 100,
        sample: "timeout",
        message: "任务失败 2 次：timeout",
      },
    ],
  });
  getPolicy.mockResolvedValue(POLICY);
  patchPolicy.mockResolvedValue(POLICY);
  listIssues.mockResolvedValue({ issues: [] });
  listVersions.mockResolvedValue({ current: null, versions: [] });
});

describe("<EvolutionPanel />", () => {
  it("renders the proposal workspace by default", async () => {
    render(<App><EvolutionPanel /></App>);

    expect(
      await screen.findByText("advancedSettings.evolution.title"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("tab", {
        name: "advancedSettings.evolution.tabs.proposals",
      }),
    ).toHaveAttribute("aria-selected", "true");
    expect(
      await screen.findByText("advancedSettings.evolution.listTitle"),
    ).toBeInTheDocument();
  });

  it("offers observed failures as proposal rationale", async () => {
    render(<App><EvolutionPanel /></App>);

    expect(
      await screen.findByText("advancedSettings.evolution.signalBaoFailed"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "advancedSettings.evolution.useAsReason",
      }),
    ).toBeInTheDocument();
  });

  it("explains how to enable the code sandbox when it is off", async () => {
    const user = userEvent.setup();
    render(<App><EvolutionPanel /></App>);

    await user.click(
      screen.getByRole("tab", {
        name: "advancedSettings.evolution.tabs.code",
      }),
    );

    expect(
      await screen.findByText("advancedSettings.evolution.code.disabledHint"),
    ).toBeInTheDocument();
  });

  it("asks once more before applying a proposal the gate warned about", async () => {
    const user = userEvent.setup();
    const confirmSpy = vi.spyOn(Modal, "confirm").mockImplementation(
      () =>
        ({ destroy: () => {}, update: () => {} }) as unknown as ReturnType<
          typeof Modal.confirm
        >,
    );
    const proposal = {
      id: "p1",
      agent_id: "main",
      kind: "soul",
      target_path: "SOUL.md",
      title: "精简人格",
      rationale: "",
      content: "# x\n",
      base_sha256: "abc",
      status: "ready",
      gate: { status: "warn", issues: [{ level: "warn", code: "shrunk", message: "缩水" }] },
      evidence: {},
      versions: [],
      created_at: 1,
      updated_at: 1,
      applied_at: null,
      rejected_reason: null,
    };
    listProposals.mockResolvedValue({ proposals: [proposal] });
    applyProposal
      .mockRejectedValueOnce(
        new ApiHttpError(409, "gate", "EVOLUTION_GATE_FAILED", {
          issues: [{ level: "warn", code: "shrunk", message: "缩水" }],
        }),
      )
      .mockResolvedValue({ ...proposal, status: "applied", gate: proposal.gate });

    render(<App><EvolutionPanel /></App>);

    const applyButtons = await screen.findAllByRole("button", {
      name: /advancedSettings\.evolution\.actions\.apply/,
    });
    await user.click(applyButtons[0]);

    expect(confirmSpy).toHaveBeenCalledTimes(1);
    const first = confirmSpy.mock.calls[0][0];
    expect(first.title).toBe("advancedSettings.evolution.actions.applyConfirmTitle");

    await act(async () => {
      await first.onOk?.(undefined as never);
    });

    // The gate refused: a second, warning-specific confirmation must appear and
    // the retry must carry force=true.
    expect(confirmSpy).toHaveBeenCalledTimes(2);
    const second = confirmSpy.mock.calls[1][0];
    expect(second.title).toBe("advancedSettings.evolution.actions.warnConfirmTitle");
    expect(applyProposal).toHaveBeenLastCalledWith("p1", false);

    await act(async () => {
      await second.onOk?.(undefined as never);
    });
    expect(applyProposal).toHaveBeenLastCalledWith("p1", true);
    confirmSpy.mockRestore();
  });

  it("shows the trust level and the effective level", async () => {
    const user = userEvent.setup();
    render(<App><EvolutionPanel /></App>);

    await user.click(
      screen.getByRole("tab", {
        name: "advancedSettings.evolution.tabs.policy",
      }),
    );

    expect(
      await screen.findByText("advancedSettings.evolution.policy.title"),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/advancedSettings\.evolution\.policy\.effective/),
    ).toBeInTheDocument();
    expect(
      screen.getByText("advancedSettings.evolution.policy.issuesEmpty"),
    ).toBeInTheDocument();
  });

  it("pauses self-evolution from the policy tab", async () => {
    const user = userEvent.setup();
    render(<App><EvolutionPanel /></App>);

    await user.click(
      screen.getByRole("tab", {
        name: "advancedSettings.evolution.tabs.policy",
      }),
    );

    const switches = await screen.findAllByRole("switch");
    await user.click(switches[0]);

    expect(patchPolicy).toHaveBeenCalledWith({ paused: true });
  });
});
