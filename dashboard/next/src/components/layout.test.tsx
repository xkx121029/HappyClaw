import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { PageHeader } from "./PageHeader";
import { SectionCard } from "./SectionCard";
import { StatTile } from "./StatTile";
import NotFoundPage from "@/pages/NotFoundPage";
import { initI18n } from "@/i18n";

const navigateMock = vi.hoisted(() => ({ navigate: vi.fn() }));
vi.mock("react-router-dom", async () => {
  const actual = await vi.importActual<typeof import("react-router-dom")>("react-router-dom");
  return { ...actual, useNavigate: () => navigateMock.navigate };
});

beforeAll(async () => {
  await initI18n();
});

describe("layout primitives", () => {
  it("renders page header title, description and actions", () => {
    render(
      <PageHeader title="Plugins" description="Manage plugins" actions={<button type="button">Add</button>} />,
    );
    expect(screen.getByRole("heading", { name: "Plugins" })).toBeInTheDocument();
    expect(screen.getByText("Manage plugins")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add" })).toBeInTheDocument();
  });

  it("renders a section card with actions", () => {
    render(<SectionCard title="Overview" actions={<span>extra</span>}><p>body</p></SectionCard>);
    expect(screen.getByText("Overview")).toBeInTheDocument();
    expect(screen.getByText("extra")).toBeInTheDocument();
    expect(screen.getByText("body")).toBeInTheDocument();
  });

  it("renders a stat tile with hint", () => {
    render(<StatTile label="Agents" value={3} hint="running" tone="success" />);
    expect(screen.getByText("Agents")).toBeInTheDocument();
    expect(screen.getByText("3")).toBeInTheDocument();
    expect(screen.getByText("running")).toBeInTheDocument();
  });

  it("navigates home from the not-found page", async () => {
    const user = userEvent.setup();
    render(<MemoryRouter><NotFoundPage /></MemoryRouter>);
    await user.click(screen.getByRole("button", { name: /Back to home|回到主页/ }));
    expect(navigateMock.navigate).toHaveBeenCalledWith("/home");
  });
});
