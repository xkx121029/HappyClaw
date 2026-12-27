import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";

const migrationMock = vi.hoisted(() => ({
  scan: vi.fn(),
  detail: vi.fn(),
  start: vi.fn(),
  job: vi.fn(),
  jobs: vi.fn(),
}));

const modelsMock = vi.hoisted(() => ({
  presets: vi.fn(),
  fetchModels: vi.fn(),
  create: vi.fn(),
}));

const agentsMock = vi.hoisted(() => ({
  create: vi.fn(),
  list: vi.fn(),
}));

const navigateMock = vi.hoisted(() => ({ navigate: vi.fn() }));
const refreshAgentsMock = vi.hoisted(() => vi.fn(async () => undefined));

vi.mock("react-router-dom", async () => {
  const actual =
    await vi.importActual<typeof import("react-router-dom")>(
      "react-router-dom",
    );
  return { ...actual, useNavigate: () => navigateMock.navigate };
});
vi.mock("@/api/migration", () => ({ happyclawMigrationApi: migrationMock }));
vi.mock("@/api/models", () => ({ modelsApi: modelsMock }));
vi.mock("@/api/agents", () => ({ agentsApi: agentsMock }));
vi.mock("@/stores/agents", () => ({ refreshAgents: refreshAgentsMock }));

const { default: SetupPage } = await import("@/pages/SetupPage");
const { default: i18n, initI18n } = await import("@/i18n");

const baseSource = {
  id: "local-abc",
  kind: "local",
  label: "~/.happyclaw",
  home: "/home/user/.happyclaw",
  data_dir: "/home/user/.happyclaw",
  container: null,
  version: null,
  schema_version: 31,
  readable: true,
  is_target: false,
  warnings: [],
  stats: {
    agents: 3,
    threads: 12,
    thread_messages: 48,
    providers: 1,
    users: 1,
    knowledge_bases: 0,
    skill_packages: 0,
    published_experts: 0,
    cron_jobs: 0,
    channels: 0,
    connectors: 0,
    projects: 0,
    sessions: 2,
  },
  agents: [
    { agent_id: "main", name: "Main" },
    { agent_id: "helper", name: "Helper" },
  ],
  providers: [
    { name: "openai", kind: "openai", base_url: "https://api.openai.com/v1" },
  ],
  size_bytes: 1024,
  file_count: 12,
};

const finishedJob = {
  job_id: "job-1",
  source_id: "local-abc",
  source_label: "~/.happyclaw",
  source_kind: "local",
  status: "succeeded",
  stage: "verify",
  message: "migration complete",
  progress: 100,
  steps: [
    { key: "validate", status: "done" },
    { key: "snapshot", status: "done" },
    { key: "backup", status: "done" },
    { key: "files", status: "done" },
    { key: "database", status: "done" },
    { key: "verify", status: "done" },
  ],
  started_at: 1_700_000_000,
  finished_at: 1_700_000_010,
  error: null,
  result: {
    source_id: "local-abc",
    source_kind: "local",
    source_data_dir: "/home/user/.happyclaw",
    target_home: "/home/user/.happyclaw",
    backup_dir: "/home/user/.happyclaw/migration-backups/happyclaw-1",
    stats: { ...baseSource.stats, agents: 3, threads: 12, thread_messages: 48 },
    paths_rewritten: 4,
    elapsed_seconds: 1.2,
    restart_recommended: true,
  },
};

beforeAll(async () => {
  await initI18n();
});

beforeEach(() => {
  vi.clearAllMocks();
  modelsMock.presets.mockResolvedValue([]);
});

describe("SetupPage", () => {
  it("puts HappyClaw migration on the second step and finishes after a one-click migration", async () => {
    const user = userEvent.setup();
    migrationMock.scan.mockResolvedValue({
      sources: [baseSource],
      warnings: [],
      scanned_at: 1_700_000_000,
      target: {
        home: "/home/user/.happyclaw",
        has_data: false,
        agents: 0,
        threads: 0,
        users: 0,
      },
    });
    migrationMock.start.mockResolvedValue({
      ...finishedJob,
      status: "queued",
      progress: 0,
    });
    migrationMock.job.mockResolvedValue(finishedJob);

    render(
      <MemoryRouter>
        <SetupPage />
      </MemoryRouter>,
    );

    expect(
      screen.getByRole("heading", { name: i18n.t("setup.title") }),
    ).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: new RegExp(i18n.t("setup.next")) }),
    );

    expect(
      screen.getByRole("heading", { name: i18n.t("setup.stepMigrate") }),
    ).toBeInTheDocument();
    expect(await screen.findByText("~/.happyclaw")).toBeInTheDocument();
    expect(migrationMock.scan).toHaveBeenCalled();

    await user.click(
      screen.getByRole("button", {
        name: new RegExp(i18n.t("migration.oneClick")),
      }),
    );
    await waitFor(() => {
      expect(migrationMock.start).toHaveBeenCalledWith("local-abc");
    });

    await waitFor(
      () => {
        expect(
          screen.getAllByText(i18n.t("migration.jobSucceeded")).length,
        ).toBeGreaterThan(0);
      },
      { timeout: 4000 },
    );

    await user.click(
      screen.getByRole("button", { name: new RegExp(i18n.t("setup.finish")) }),
    );
    expect(navigateMock.navigate).toHaveBeenCalledWith("/home");
    expect(refreshAgentsMock).toHaveBeenCalled();
  });

  it("skips the migration step when no HappyClaw data is found", async () => {
    const user = userEvent.setup();
    migrationMock.scan.mockResolvedValue({
      sources: [],
      warnings: [],
      scanned_at: 1_700_000_000,
      target: {
        home: "/home/user/.happyclaw",
        has_data: false,
        agents: 0,
        threads: 0,
        users: 0,
      },
    });

    render(
      <MemoryRouter>
        <SetupPage />
      </MemoryRouter>,
    );

    await user.click(
      screen.getByRole("button", { name: new RegExp(i18n.t("setup.next")) }),
    );

    expect(
      await screen.findByText(i18n.t("setup.migrateEmpty")),
    ).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: i18n.t("setup.skip") }),
    );
    expect(
      screen.getByRole("heading", { name: i18n.t("setup.stepProvider") }),
    ).toBeInTheDocument();
  });
});
