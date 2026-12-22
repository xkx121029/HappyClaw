import { beforeAll, describe, expect, it } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { Markdown } from "./Markdown";
import { initI18n } from "@/i18n";

beforeAll(async () => {
  await initI18n();
});

describe("Markdown", () => {
  it("renders GFM tables and safe external links", () => {
    const { container } = render(
      <Markdown text={"| a | b |\n| - | - |\n| 1 | 2 |\n\n[docs](https://example.com)"} />,
    );
    expect(container.querySelector("table")).not.toBeNull();
    const link = screen.getByRole("link", { name: "docs" });
    expect(link).toHaveAttribute("href", "https://example.com");
    expect(link).toHaveAttribute("rel", "noreferrer noopener");
  });

  it("renders math with KaTeX", () => {
    const { container } = render(<Markdown text={"$E = mc^2$"} />);
    expect(container.querySelector(".katex")).not.toBeNull();
  });

  it("lazy-loads a highlighted code block", async () => {
    const { container } = render(<Markdown text={"```js\nconst a = 1;\n```"} />);
    await waitFor(() => expect(container.querySelector("pre")).not.toBeNull());
    expect(screen.getByText(/const/)).toBeInTheDocument();
  });
});
