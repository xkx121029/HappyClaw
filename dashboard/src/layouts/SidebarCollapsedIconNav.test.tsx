import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import SidebarCollapsedIconNav from "./SidebarCollapsedIconNav";
import type { NavSection } from "./sidebarNav";

vi.mock("../routes/prefetch", () => ({ prefetchRoute: vi.fn() }));

function section(id?: string, keys: string[] = ["home"]): NavSection {
  return {
    id,
    groupKey: id ? `nav.${id}` : undefined,
    items: keys.map((key) => ({
      key,
      path: `/${key}`,
      icon: <span data-testid={`icon-${key}`} />,
      label: key,
    })),
  };
}

describe("SidebarCollapsedIconNav", () => {
  it("renders grouped sections with dividers and grouped tooltips", () => {
    render(
      <SidebarCollapsedIconNav
        sections={[
          section(undefined),
          section("settings", ["personalization"]),
        ]}
        selectedKey="home"
        onNavigate={vi.fn()}
        hasUpdate={false}
        t={
          ((key: string) =>
            key === "nav.settings" ? "Settings" : key) as never
        }
      />,
    );

    expect(screen.getByTestId("icon-home")).toBeDefined();
    expect(screen.getByTestId("icon-personalization")).toBeDefined();
    expect(document.querySelectorAll('[role="separator"]')).toHaveLength(1);
    expect(screen.getByLabelText(/settings.*personalization/i)).toBeDefined();
  });
});
