import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import DocumentPreview, { clampAbsurdDocxCssLengths, EXCEL_MAX_BYTES } from "./DocumentPreview";
import { initI18n } from "@/i18n";

beforeAll(async () => {
  await initI18n();
});

describe("DocumentPreview", () => {
  it("refuses to parse oversized Excel files", async () => {
    const oversized = {
      type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
      arrayBuffer: async () => new ArrayBuffer(EXCEL_MAX_BYTES + 1),
    } as Blob;
    render(
      <DocumentPreview
        kind="excel"
        filename="big.xlsx"
        fetchBlob={vi.fn(async () => oversized)}
      />,
    );
    expect(await screen.findByText(/20 MiB|20MiB/)).toBeInTheDocument();
  });

  it("shows a download hint for formats without an in-browser renderer", async () => {
    render(
      <DocumentPreview kind="ppt" filename="slides.ppt" fetchBlob={vi.fn()} />,
    );
    expect(await screen.findByText(/cannot be previewed|不支持在线预览/)).toBeInTheDocument();
  });

  it("clamps absurd DOCX CSS lengths but leaves normal values alone", () => {
    expect(clampAbsurdDocxCssLengths("min-height:2147483647pt;line-height:1.5")).toBe(
      "min-height:0pt;line-height:1.5",
    );
    expect(clampAbsurdDocxCssLengths("width:120px")).toBe("width:120px");
  });
});
