import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { ErrorBoundary } from "./ErrorBoundary";
import { initI18n } from "@/i18n";

function Broken({ message }: { message: string }): React.ReactElement {
  throw new Error(message);
}

beforeAll(async () => {
  localStorage.setItem("hc.locale", "zh");
  await initI18n();
});

describe("ErrorBoundary", () => {
  it("renders children when nothing throws", () => {
    render(
      <ErrorBoundary>
        <span data-testid="child">ok</span>
      </ErrorBoundary>,
    );
    expect(screen.getByTestId("child")).toHaveTextContent("ok");
  });

  it("shows localized fallback and the error message when a child throws", () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <ErrorBoundary>
        <Broken message="kaboom" />
      </ErrorBoundary>,
    );
    expect(screen.getByRole("heading")).toHaveTextContent("界面出现了一个错误");
    expect(screen.getByText("kaboom")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重试" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重新加载" })).toBeInTheDocument();
    consoleSpy.mockRestore();
  });

  it("exposes a retry and reload action", () => {
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <ErrorBoundary>
        <Broken message="failed" />
      </ErrorBoundary>,
    );
    expect(screen.getAllByRole("button")).toHaveLength(2);
    consoleSpy.mockRestore();
  });
});
