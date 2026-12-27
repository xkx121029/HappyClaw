import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

const migrationMock = vi.hoisted(() => ({
  scan: vi.fn(),
  detail: vi.fn(),
  start: vi.fn(),
  job: vi.fn(),
  jobs: vi.fn(),
}));

vi.mock("@/api/migration", () => ({ happyclawMigrationApi: migrationMock }));
vi.mock("@/stores/agents", () => ({ refreshAgents: vi.fn(async () => undefined) }));

const { default: MigratePage } = await import("@/pages/admin/MigratePage");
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
  providers: [{ name: "openai", kind: "openai", base_url: "https://api.openai.com/v1" }],
  size_bytes: 1024,
  file_count: 12,
};

const baseDetail = {
  source: baseSource,
  assets: [{ name: "agents", size_bytes: 1024, file_count: 12 }],
  target: { home: "/home/user/.happyclaw", has_data: true, agents: 1, threads: 0, users: 1 },
  replaces_target: true,
  backup: true,
  warnings: [],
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

describe("MigratePage", () => {
  it("scans sources, previews them and runs a one-click migration", async () => {
    const user = userEvent.setup();
    migrationMock.scan.mockResolvedValue({
      sources: [baseSource],
      warnings: [],
      scanned_at: 1_700_000_000,
      target: { home: "/home/user/.happyclaw", has_data: true, agents: 1, threads: 0, users: 1 },
    });
    migrationMock.detail.mockResolvedValue(baseDetail);
    migrationMock.start.mockResolvedValue({ ...finishedJob, status: "queued", progress: 0 });
    migrationMock.job.mockResolvedValue(finishedJob);

    render(<MigratePage />);

    expect(await screen.findByText("~/.happyclaw")).toBeInTheDocument();
    await waitFor(() => {
      expect(migrationMock.scan).toHaveBeenCalled();
      expect(migrationMock.detail).toHaveBeenCalledWith("local-abc");
    });
    expect(screen.getByText("Main · Helper")).toBeInTheDocument();

    const buttons = screen.getAllByRole("button", { name: i18n.t("migration.oneClick") });
    await user.click(buttons[0]!);
    expect(await screen.findByText(i18n.t("migration.confirmTitle"))).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: i18n.t("migration.confirmButton") }));

    await waitFor(() => {
      expect(migrationMock.start).toHaveBeenCalledWith("local-abc");
    });
    expect(await screen.findByText(i18n.t("migration.jobSucceeded"))).toBeInTheDocument();
    expect(screen.getByText(i18n.t("migration.reload"))).toBeInTheDocument();
  });

  it("shows an empty state and Docker warning when nothing is detected", async () => {
    migrationMock.scan.mockResolvedValue({
      sources: [],
      warnings: [{ code: "docker_unavailable", detail: "daemon down" }],
      scanned_at: 1_700_000_000,
      target: { home: "/home/user/.happyclaw", has_data: false, agents: 0, threads: 0, users: 0 },
    });
    migrationMock.detail.mockReset();
    migrationMock.start.mockReset();
    migrationMock.job.mockReset();

    render(<MigratePage />);

    expect(await screen.findByText(i18n.t("migration.emptyTitle"))).toBeInTheDocument();
    expect(
      screen.getByText(i18n.t("migration.warnDockerUnavailable")),
    ).toBeInTheDocument();
  });
});
