import { afterEach, describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { PluginSurfaceSlot } from "./PluginSurfaceSlot";
import { clearPluginSurfaces, registerPluginSurface } from "./registry";
import type { SurfaceProps } from "./types";
import type { HappyClawPluginUIHost } from "../toolRenderers/types";

const host = {} as HappyClawPluginUIHost;

afterEach(() => {
  clearPluginSurfaces();
});

describe("PluginSurfaceSlot", () => {
  it("renders nothing when no plugin targets the slot", () => {
    const { container } = render(<PluginSurfaceSlot slot="home.sidebar" />);
    expect(container).toBeEmptyDOMElement();
  });

  it("renders registered surfaces with their context", () => {
    const Card = ({ title, context }: SurfaceProps) => (
      <div data-testid="surface">
        {title}:{context?.agentId}
      </div>
    );
    registerPluginSurface(
      "demo",
      { id: "progress", slot: "home.sidebar", title: "任务进度", component: Card },
      host,
    );

    render(<PluginSurfaceSlot slot="home.sidebar" context={{ agentId: "main" }} />);
    expect(screen.getByTestId("surface")).toHaveTextContent("任务进度:main");
  });

  it("isolates a crashing surface from the rest of the slot", () => {
    const warn = console.error;
    console.error = () => {};
    const Broken = () => {
      throw new Error("boom");
    };
    const Good = () => <div data-testid="good">ok</div>;
    registerPluginSurface("bad", { id: "bad", slot: "chat.messages.top", component: Broken }, host);
    registerPluginSurface("good", { id: "good", slot: "chat.messages.top", component: Good }, host);

    render(<PluginSurfaceSlot slot="chat.messages.top" />);
    expect(screen.getByTestId("good")).toBeInTheDocument();
    console.error = warn;
  });
});
