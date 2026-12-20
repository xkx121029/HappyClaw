import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import type { BaoPlan } from "../../api/modules/bao";
import { BaoPlanCard } from "./BaoPlanCard";

function makePlan(partial: Partial<BaoPlan> = {}): BaoPlan {
  return {
    mode: "single",
    members: [
      {
        agent_id: "writer",
        name: "周报专家",
        role: "写作",
        reason: "领域匹配",
        score: 0.9,
      },
    ],
    confidence: 0.9,
    reason: "单专家即可完成",
    domains: ["writing"],
    needs_target: false,
    candidates: [],
    generated: null,
    ...partial,
  };
}

describe("BaoPlanCard", () => {
  it("renders members, reasons and confidence", () => {
    render(
      <BaoPlanCard
        plan={makePlan()}
        onExecute={() => {}}
        onCancel={() => {}}
      />,
    );
    expect(screen.getByText("周报专家")).toBeInTheDocument();
    expect(screen.getByText(/领域匹配/)).toBeInTheDocument();
    expect(screen.getByText("置信度 90%")).toBeInTheDocument();
  });

  it("renders a generated expert and enables execute", () => {
    render(
      <BaoPlanCard
        plan={makePlan({
          members: [],
          generated: {
            name: "税务专家",
            description: "按需求生成的临时专家",
            visibility: "run",
            origin: "generated",
          },
        })}
        onExecute={() => {}}
        onCancel={() => {}}
      />,
    );
    expect(screen.getByText(/税务专家/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /执\s*行/ })).toBeEnabled();
  });

  it("disables execute when there is no member or generated spec", () => {
    render(
      <BaoPlanCard
        plan={makePlan({ members: [], generated: null })}
        onExecute={() => {}}
        onCancel={() => {}}
      />,
    );
    expect(screen.getByRole("button", { name: /执\s*行/ })).toBeDisabled();
  });

  it("calls execute and cancel", async () => {
    const onExecute = vi.fn();
    const onCancel = vi.fn();
    render(
      <BaoPlanCard
        plan={makePlan()}
        onExecute={onExecute}
        onCancel={onCancel}
      />,
    );
    await userEvent.click(screen.getByRole("button", { name: /执\s*行/ }));
    await userEvent.click(screen.getByRole("button", { name: /取\s*消/ }));
    expect(onExecute).toHaveBeenCalledTimes(1);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });
});
